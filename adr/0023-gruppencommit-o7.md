# 0023 – Optimierungsphase, Etappe O7: Gruppencommit auf LMDB

**Status:** angenommen (Entscheidung des Nutzers am 2026-12-19, siehe „Entscheidung“; gebaut, die Messung folgt nach Freigabe, siehe „Messen später“)  
**Datum:** 2026-12-18  
**Bezug:** MVP-Konzept 0.3, Abschnitte 6, 9, 10 und 11; Bauplan v0.13, Schreibhypothese (nur gelesen); ADR 0004, 0013, 0019 und 0020; `spec/storage.md`, Abschnitte 1 und 6; `spec/protocol.md`, Abschnitt 5

## Problem

Der Schreibthread führt jede Transaktion in einer eigenen LMDB-Schreibtransaktion aus und übernimmt sie synchron. LMDB synchronisiert je Commit zweimal: erst die Datenseiten, dann die Metaseite. Bei mehreren gleichzeitigen Schreibern wartet jeder auf seine eigenen zwei Synchronisierungen, und der Durchsatz ist durch die Latenz der Platte begrenzt. PostgreSQL verteilt in diesem Fall einen WAL-Sync auf mehrere Transaktionen (Bauplan, Schreibhypothese). Gruppencommit ist dafür nach Bauplan das erste Experiment, und das Konzept sieht ihn im Schreibthread vor (Abschnitt 6 und 10, ADR 0004).

## Rahmen, der gleich bleibt

- **Dauerhaftigkeit:** Kein Client bekommt eine Antwort, bevor der Commit, der seine Transaktion enthält, synchron übernommen ist. Keine LMDB-Flags, die das abschwächen (`spec/storage.md`, Abschnitt 1).
- **Speicherformat:** Jede Gruppe schreibt Byte für Byte dasselbe wie dieselben Transaktionen nacheinander. Keine neue Formatversion.
- **Protokoll, Rahmen, Methoden-IDs:** unverändert.
- **Kein neues `unsafe`, keine neue Crate.** Verschachtelte Transaktionen gibt es in `mesa-lmdb` schon (ADR 0019), sie lassen sich beliebig tief schachteln.

## Optionen

**Wie eine Gruppe isoliert:**
1. **Je Transaktion zwei Ebenen unter der Gruppe:** eine verschachtelte Transaktion für den Vorgang (Eintrag in `_requests`, `last_time`), darin eine für den Rumpf. Jeder Fehler trifft dann nur seinen Vorgang. Kostet je Transaktion eine weitere verschachtelte Transaktion; LMDB legt für jede eine Liste schmutziger Seiten an (etwa 2 MiB `malloc`) und kopiert berührte Seiten beim Zusammenführen.
2. **Eine Ebene wie heute, nur mit der Gruppe als äußerer Transaktion:** Der Rumpf läuft verschachtelt, Eintrag und `last_time` gehen in die Gruppe. Ein fachlicher Abbruch (`abort`) und ein Laufzeitfehler im Rumpf treffen nur ihren Vorgang. Scheitert ein Schreibzugriff auf die Gruppe selbst, scheitert die ganze Gruppe: Alle bekommen einen Fehler, nichts wird übernommen.
3. **Ohne Verschachtelung, mit Wiederholung einzeln nach einem Fehler.** Abbrüche verwerfen sich dann nicht mehr von selbst; ausgeschlossen.

**Wie eine Gruppe entsteht:**
- **a)** Der Schreibthread nimmt, was beim Start der Gruppe schon in der Warteschlange liegt, ohne zu warten.
- **b)** Er wartet eine kurze Zeit, um die Gruppe zu füllen. Das verlangsamt den einzelnen Schreiber; ausgeschlossen.

## Entscheidung

Angenommen am 2026-12-19 mit E1–E6 wie unten:
- **Eine Verschachtelungsebene** (Option 2) und die Grenze von **64 Transaktionen / 4 MiB** (E4).
- **Eine gescheiterte Gruppe bleibt gescheitert (E7).** Alle Transaktionen der Gruppe bekommen den Fehler. Die noch nicht gelaufenen werden nicht einzeln wiederholt. Das ist bewusst so entschieden, weil es die einfachere Variante ist. Die Folge: Bei `MapFull` (oder einem anderen Fehler an der Gruppe selbst) scheitern auch unbeteiligte Transaktionen derselben Gruppe, die einzeln gepasst hätten. Sie haben keine Wirkung und keinen Eintrag in `_requests`; der Client kann sie mit derselben Vorgangs-ID wiederholen.
- **PostgreSQL-Schreibpfad in `bench-load --write` (E8)**, siehe „Messen später“.


- **E1:** Option 2 mit a).
- **E2:** Ablauf im Schreibthread: blockierend die erste Transaktion empfangen, dann ohne Warten nehmen, was in der Warteschlange liegt, bis zur Grenze (E4). Eine LMDB-Schreibtransaktion für die Gruppe; darin jede Transaktion in Reihenfolge der Warteschlange genau wie bisher `Store::execute`:
  1. Wiederholung prüfen: Ein Eintrag in `_requests` aus einem früheren Commit **oder aus derselben Gruppe** liefert die gespeicherte Antwort bzw. `RequestIdReused`.
  2. Uhr einmal lesen, `now = max(Uhr, last_time + 1)`, wobei `last_time` die vorige Transaktion der Gruppe schon enthält.
  3. Rumpf in einer verschachtelten Transaktion: `Ok` übernimmt sie in die Gruppe, `Abort` und ein Laufzeitfehler verwerfen sie.
  4. Nach `Ok` bzw. `Abort`: `last_time` (nur nach `Ok`) und der Eintrag in `_requests` in die Gruppe.
  Danach ein synchroner Commit. Erst nach dem Commit bekommen alle ihre Antworten, in Reihenfolge der Gruppe.
- **E3:** Fehlerfälle:
  - Laufzeitfehler im Rumpf (auch `MapFull` beim Schreiben einer Zeile): nur diese Transaktion bekommt `Error(Internal)`, ohne Eintrag; die Gruppe läuft weiter. LMDB verwirft die verschachtelte Transaktion, die Gruppe bleibt unberührt (Sonde und Test in `mesa-lmdb`).
  - Fehler beim Zugriff auf die Gruppe selbst (Eintrag, `last_time`, Beginn oder Übernahme einer verschachtelten Transaktion): Die Gruppe wird verworfen. Jede Transaktion der Gruppe, auch die schon gelaufenen und die noch wartenden, bekommt `Error(Internal)`; nichts davon ist sichtbar.
  - Fehler im Commit, zum Beispiel `MapFull`: Alle bekommen `Error(Internal)` mit der Meldung von LMDB, nichts davon ist sichtbar. LMDB übernimmt die Gruppe ganz oder gar nicht.
  - Nach jedem dieser Fehler ist keine Vorgangs-ID gespeichert; eine Wiederholung führt die Transaktion neu aus.
- **E4:** Grenze einer Gruppe: höchstens **64 Transaktionen** und höchstens **4 MiB** Nutzlast zusammen; die erste Transaktion passt immer. Einstellbar mit `--group-max <n>` und `--group-bytes <größe>`. `--group-max 1` ergibt das Verhalten vor O7 (für den A/B-Vergleich in derselben Binary).
- **E5:** `Dispatcher::groups()` zählt die abgeschlossenen Gruppen. Tests zeigen damit, dass gebündelt wurde; `bench-load --write` gibt Transaktionen je Commit aus.
- **E6:** Ein Gruppencommit ohne geschriebene Seite (nur Wiederholungen oder Fehler) synchronisiert nicht; das tut LMDB von selbst.

## Begründung

- **Option 2 statt 1:** Ein Schreibzugriff auf die Gruppe scheitert praktisch nur, wenn die Map voll ist oder der Speicher fehlt. Dann scheitert der gemeinsame Commit ohnehin (die Sonde zeigt: nach `MapFull` im Rumpf scheitert der Commit der Gruppe mit `MapFull`). Option 1 kostet dafür bei jeder Transaktion, auch beim einzelnen Schreiber, eine zusätzliche verschachtelte Transaktion.
- **Sauber in jedem Fall:** LMDB übernimmt eine verschachtelte Transaktion entweder vollständig in die äußere, oder es lässt die äußere unverändert, oder es markiert sie als fehlerhaft, sodass ihr Commit scheitert (`mdb.c`, `_mdb_txn_commit`: „Failures after this must either undo the changes to the parent or set MDB_TXN_ERROR in the parent“). Eine halbe Transaktion kann also nicht sichtbar werden.
- **Serialisierbarkeit:** Die Gruppe ist eine serielle Ausführung in Reihenfolge der Warteschlange. Jede Transaktion sieht alle Wirkungen der vorigen, auch innerhalb der Gruppe; Zeit, Zähler und `_requests` werden genauso fortgeschrieben.
- **Einzelner Schreiber:** Die Warteschlange ist leer, die Gruppe hat eine Transaktion, die Schritte sind dieselben wie vorher. Dazu kommt ein `try_recv` je Gruppe.
- **Grenze 64:** Die Schreibmessung des Bauplans geht bis 32 gleichzeitige Schreiber; die Grenze greift dort nie, begrenzt aber Latenz und Seitenliste bei mehr Verbindungen. 4 MiB sind vier Anfragen der größten erlaubten Nutzlast (`max_request` 1 MiB).

## Prüfung

- `mesa-lmdb`: Nach `MapFull` in einer verschachtelten Transaktion bleibt die äußere benutzbar; ihr Commit gelingt oder scheitert ganz.
- `mesa-runtime`, Speicher: Gruppe mit gemischten Erfolgen und Abbrüchen; Wiederholung derselben Vorgangs-ID in derselben Gruppe (Byte für Byte dieselbe Antwort, eine Wirkung); andere Parameter in derselben Gruppe (`RequestIdReused`); Laufzeitfehler eines Mitglieds; `MapFull` in der Gruppe (alle oder keine).
- `mesa-runtime`, Schreibthread: Bündelung bis zur Grenze (Anzahl und Bytes); mit angehaltenem Schreibthread wartende Aufrufe landen in einer Gruppe.
- `tests/diff`, Differentialtest mit mehreren gleichzeitigen Schreibern: in Runden, jede Runde mit einer Schranke gestartet. Die Reihenfolge der Bestätigungen legt die Reihenfolge der Runden fest; innerhalb einer Runde, wo mehrere Antworten aus einem Commit kommen und die Threads in beliebiger Reihenfolge aufwachen, ergibt sich die serielle Reihenfolge aus der streng monotonen Zeit in `_requests` (feste Uhr: jedes `Ok` bekommt `last_time + 1`, ein `Abort` die Zeit des nächsten `Ok`). In dieser Reihenfolge muss `mesa-ref` jedes Ergebnis und den Endzustand gleich liefern. Dazu Wiederholungen derselben Vorgangs-ID in derselben Runde und aus früheren Runden.
- Absturztest mit 8 Schreibern statt 4, mehrere Runden, hartes Beenden.

## Befunde beim Bau

- **B1 – Rebase auf O2c.** O7 sitzt auf `main` nach O2c (`Exchange` mit geliehenen Puffern). Der Schreibthread ist davon nicht berührt; `tests/diff` ruft den generierten Client jetzt über eine freie Funktion auf, damit jeder Schreib-Thread seinen eigenen Client hat.
- **B2 – Welcher Weg bei voller Map?** Der Test `map_full_in_a_group_leaves_all_or_nothing` (Gruppen zu je 8 neuen Listen, Map 256 KiB) endet unter Windows mit einem gescheiterten Commit der Gruppe, nicht mit `MapFull` im Rumpf: Die Rümpfe passen noch, die Übernahme braucht dann zusätzliche Seiten für die Freiliste. Der Weg „`MapFull` im Rumpf, Gruppe läuft weiter“ ist im Test von `mesa-lmdb` abgedeckt.
- **B3 – Bündelung im Test.** Im festen Test mit 8 Schreibern über 40 Runden (Debug-Bau, Windows) kamen 320 Transaktionen in 76 Gruppen. Der Absturztest mit 8 Schreibern sah je Runde bis zu 5 offene Anfragen, die übernommen waren, ohne dass die Antwort ankam; alle Invarianten hielten (fünf Läufe zu je drei Runden).
- **B4 – Socketpfad.** Unter Windows ist der Pfad der Datenkopie für den Socket zu lang (Grenze 107 Bytes); `bench-load --write` nimmt den Socket des Datensatzes.
- **B5 – Rauchtest von `bench-load --write`** auf dem kleinen Datensatz mit Debug-Bau, je 0,3 s: alle Fälle laufen, `--group-max 1` ergibt 1,00 Transaktionen je Commit. Keine Leistungsaussage. Mit dem kleinen Datensatz sind die Aufgaben für `delete_todo` bei mehreren Clients schon im Aufwärmen verbraucht (0 Aufrufe); für die echte Messung ist der volle Datensatz gedacht.

## Messen später

Nicht in diesem Schritt; erst nach Freigabe, damit sich die Messungen nicht mit O4 überschneiden.
- `bench-load --write` mit 1, 8 und 32 Schreibern, Fälle `add_todo`, `set_done`, `rename_todo`, `delete_todo`, für `mesa_socket` und `mesa_inproc`, jeweils auf einer frischen Kopie der Daten.
- A/B in derselben Binary: `--group-max 1` gegen den Standard; dazu der Stand vor O7.
- **PostgreSQL (E8):** dieselben vier Fälle und Clientzahlen, `synchronous_commit = on`, vorbereitete Anweisungen, je Client eigene Aufgaben wie bei Mesa. Jede Messung schreibt in `todos_w`, eine frische Kopie von `todos` mit demselben Schlüssel und Index, danach `VACUUM ANALYZE` und ein Checkpoint. Jede Anweisung ist eine eigene Transaktion und muss genau eine Zeile ändern. Unterschiede, die bleiben: PostgreSQL hat keinen Wiederholungsschutz, keine Tabelle `lists` und vergibt die Schlüssel aus einer Sequenz; Mesa schreibt dazu den Eintrag in `_requests` und prüft die Liste. Gemessen wird im Linux-Container, weil der Rust-Client unter Windows keine Unix-Sockets kann.
- **Prüfung jeder Messung:** Nach dem Lauf liest `bench-load` jede geänderte oder neue Aufgabe zurück, auf jedem System; eine Abweichung lässt den Lauf scheitern.
- **Ablauf:** `benches/run.sh` (und damit `benches/docker/linux.sh`) ruft je Lauf `bench-load --write` auf dem vollen Datensatz auf: `postgres`, `mesa_socket` und `mesa_inproc` mit 1, 8 und 32 Clients, danach Mesa noch einmal mit `--group-max 1` als Vergleich vor O7 (Systeme `mesa_socket_g1`, `mesa_inproc_g1`). Abschalten mit `WRITE=0`, weitere Argumente mit `WRITE_ARGS`.
- **Auswertung:** `bench-summary --write` gibt die Schreibtabelle aus (Transaktionen/s, Spannweite, p50, p99, CPU, Transaktionen je Commit), dazu Mesa geteilt durch PostgreSQL gegen die Schwelle 0,80 und den Gewinn des Gruppencommits gegen `_g1`.
- Erwartung, nicht Abnahme: bei 1 Schreiber kein Unterschied, bei 8 und 32 Schreibern mehrfacher Durchsatz.

## Folgen

- `ServerConfig` bekommt `group`; der generierte `main` setzt den Standard (Generat-Schnappschuss neu).
- `spec/storage.md`, Abschnitt 6, nennt die Gruppe als äußere Transaktion.
- Eine gescheiterte Gruppe wird nicht einzeln wiederholt (E7); ein späterer Wunsch danach wäre eine Änderung nur im Schreibthread.
