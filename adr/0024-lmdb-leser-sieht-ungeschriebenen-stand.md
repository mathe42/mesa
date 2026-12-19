# 0023 – Ein Leser von LMDB sieht einen Stand, den er danach wieder verliert

**Status:** Entwurf, wartet auf Entscheidung  
**Datum:** 2026-12-19  
**Bezug:** ADR 0019 (`mesa-lmdb`), Test `many_readers_and_one_writer` in `crates/mesa-lmdb/tests/lmdb.rs`

## Problem

Der ASan-Job der CI war in Lauf 50470836118 (Zweig `ci-probe`, Stand 892e95e) rot: `cargo test -p mesa-lmdb` endete nach 9 s mit Code 101. Das Job-Protokoll ist ohne Anmeldung nicht lesbar. Die Annotationen nennen nur den Code.

Im Container (ubuntu:24.04, 4 CPUs) schlägt `many_readers_and_one_writer` sporadisch fehl, und zwar immer mit `reader N: back in time`:

| Lauf | Fehlschläge |
| --- | --- |
| ASan (nightly, wie in der CI), Temp-Verzeichnis auf overlayfs | 101 von 150 |
| ohne ASan (Debug, 1.98.1), overlayfs | 32 von 100 |
| ohne ASan, ext4 (Docker-Volume) | 11 von 40 |
| ohne ASan, tmpfs (`/dev/shm`) | 0 von 60 |

Eine Kopie des Tests mit genauerer Meldung zeigt, dass der Leser immer genau einen Commit zurückfällt, z. B. `last 310 now 309`. Das gilt für Leser mit `renew` und für Leser mit neuer Transaktion.

**Ursache (im Code von LMDB nachvollzogen, im Versuch bestätigt):**

- `mdb_txn_renew0` liest `mti_txnid` = t, trägt t in den Leser-Slot ein und kopiert danach die Metaseite `metas[t & 1]`.
- Wird der Leser zwischen diesen beiden Schritten verdrängt, kann der Schreiber Commit t+1 abschließen und mit Commit t+2 anfangen.
- Commit t+2 schreibt seine Metaseite in denselben Platz `metas[t & 1]`, und zwar per `pwrite`, also sofort sichtbar in der Map. Erst nach dem synchronen Schreiben (O_DSYNC, auf echter Platte Millisekunden) setzt er `mti_txnid` = t+2.
- Der Leser kopiert in dieser Zeit die Metaseite von t+2. Er sieht also einen Stand, der noch nicht veröffentlicht und noch nicht dauerhaft ist.
- Die nächste Lesetransaktion liest `mti_txnid` = t+1 und sieht einen älteren Stand.

Auf tmpfs ist das Fenster zwischen Metaseite und `mti_txnid` winzig, weil das Sync nichts kostet. In der CI (schnelle SSD) ist es klein, darum schlägt der Test dort nur selten fehl. Das Muster aus 9 s und Code 101 passt dazu, ist aber ohne das Protokoll nicht bewiesen.

**Folgen für Mesa:**

- Eine Abfrage kann einen Commit sehen, bevor er bestätigt ist, und die nächste Abfrage sieht ihn nicht mehr (nicht monoton).
- Scheitert das Schreiben der Metaseite (Plattenfehler), hat ein Leser einen Stand gesehen, den es nie gab.
- Ein halb geschriebenes `pwrite` könnte außerdem eine zerrissene Metaseite liefern.

Das liegt im C-Code von LMDB (gleicher Ablauf in 0.9 und mdb.master), nicht in `mesa-lmdb`. heed hatte es genauso.

## Optionen

1. **Prüfung in `mesa-lmdb` nach `mdb_txn_begin`/`mdb_txn_renew`:** `mdb_env_info` liefert die Transaktions-ID der neuesten Metaseite. Ist sie ≥ ID der Transaktion + 2, wurde der Platz der eigenen Metaseite womöglich überschrieben. Dann `mdb_txn_reset` und `mdb_txn_renew`, bis die Bedingung nicht mehr gilt.
   - Versuch: ext4, 30 Läufe, 0 Fehlschläge, 211 Wiederholungen.
   - Kosten: ein `mdb_env_info` je Lesetransaktion, wenige Dutzend Befehle. Die Befehlsgrundlinie ändert sich leicht.
   - Rest: Wird `pwrite` selbst mitten in der Metaseite verdrängt, steht die neue ID womöglich noch nicht da (die ID liegt am Ende der Seite). Das ist sehr unwahrscheinlich, aber nicht ausgeschlossen.
2. **Wie 1, aber streng mit ≥ ID + 1:** schließt auch den Rest aus. Dafür wartet ein Leser, solange der Schreiber die Metaseite synchron schreibt, also Millisekunden auf echter Platte. Das ist eine Latenzspitze beim Lesen.
3. **Den Fehler an LMDB melden und abwarten:** Bis dahin bleibt der Test rot-anfällig. Ihn zu lockern ist nach CLAUDE.md ausgeschlossen.
4. **Anderes Speicherbackend (z. B. libmdbx, das genau diese Prüfung eingebaut hat):** gehört nicht ins MVP.

## Empfehlung

Option 1 in `mesa-lmdb`, mit eigenem Test, der die Wiederholung erzwingt, und einem Vermerk in `spec/storage.md`. Dazu den Fehler bei LMDB (OpenLDAP ITS) melden. Die neue Befehlsgrundlinie erst nach dem Umbau aus der CI setzen.
