# 0020 – Optimierungsphase, Etappe O3: abdeckender Index, Formatversion 2, Schreibmessung

**Status:** Entwurf (Plan freigegeben am 2026-12-18 mit den Empfehlungen E1–E11 und dem Zusatzwunsch W1; Bau läuft)  
**Datum:** 2026-12-18  
**Bezug:** MVP-Konzept 0.3, Abschnitte 5, 7, 10 und 11; Bauplan v0.13, Sekundärindizes mit `include` und Schreibhypothese (nur gelesen); ADR 0002, 0013, 0016, 0017, 0018 und 0019

## Problem

Nach O2 kostet `open_todos_gross` im Prozess 1 564 358 Befehle, also etwa 3 100 je Zeile (Grundlinie der CI). Der größte Posten ist der zufällige LMDB-Zugriff je Zeile: erst der Indexeintrag, dann über den Zeilenschlüssel die Zeile in `t/todos`. Dazu kommen die UTF-8-Prüfung auf beiden Seiten und die Prüfung der Zeile.

Ein Index, der die gebrauchten Felder selbst enthält, spart den zweiten Zugriff. Das ändert, was in `i/…` und `iu/…` gespeichert ist, also das Speicherlayout. Das gehört zu den Dingen, die schon jetzt richtig sein müssen (Konzept, Abschnitt 11), und braucht eine neue Formatversion mit Migration.

## Vormessung (Wegwerfkopie, 2026-12-18)

Fünf Varianten im gepatchten Generat:
- v0: Stand O2.
- v1: ganze Zeile im Indexwert, voll geprüft.
- v2: wie v1, ohne UTF-8-Prüfung im Server.
- v3: nur `include(title, priority, due)` im Indexwert, voll geprüft.
- v4: wie v3, ohne UTF-8-Prüfung im Server.

Befehle je Aufruf (Valgrind 3.24 in `mesa-bench:s6`, kleiner Datensatz; diese Umgebung liegt 2–9 % unter der CI, maßgeblich sind die Verhältnisse):

| Reihe | v0 | v1 | v2 | v3 | v4 |
| --- | ---: | ---: | ---: | ---: | ---: |
| `im_prozess_open_todos_gross` | 1 527 800 | 991 797 | 865 103 | 985 746 | 853 706 |
| nur Server, `open_todos_into` gross | 1 011 790 | 476 273 | 349 600 | 470 286 | 338 246 |
| `im_prozess_open_todos_klein` | 22 564 | 15 666 | 14 056 | 15 506 | 13 917 |
| `im_prozess_get_todo` | 4 671 | 4 671 | 4 671 | 4 671 | 4 671 |

Windows im Prozess, Median aus 3 abwechselnden Läufen: `open_todos` gross 314 → 126 µs (v3) bzw. 117 µs (v4), klein 55,1 → 22,7 bzw. 17,5 µs.

Schreiben (v0 → v3): Befehle `add_todo` +5 %, `set_done` +2 %, `rename_todo` +21 %, `delete_todo` ±0. Unter Windows mit synchronem Commit liegt der Durchsatz bei 0,96, 0,96, **0,84** und etwa 1,0 des alten Stands; `rename_todo` muss jetzt den Indexeintrag neu schreiben.

Speicher (voller Datensatz, `mdb_stat`): `i/todos/by_list` 5,5 MiB (v0), 21,4 MiB (ganze Zeile), 16,8 MiB (`include`); die ganze Datei +53 % bzw. +37 %.

PostgreSQL 19 mit `INCLUDE (id, title, priority, due)`: Index Only Scan statt Bitmap Heap Scan mit Sortierung, `open_todos` gross 0,83 → 0,38 ms, klein 0,21 → 0,14 ms (pgbench, 1 Client). SQLite mit dem Index `(list_id, done, created, title, priority, due)` nutzt ihn als „COVERING INDEX“.

Eine Migration von 109 000 Einträgen in einer Schreibtransaktion dauert unter Windows 1,0 bis 2,3 s.

## Optionen

**Wer entscheidet, ob ein Index abdeckt:**
1. **Automatisch nach den Abfragen.** Die Schema-Prüfsumme hinge dann an den Abfragen: Eine neue Abfrage änderte still das Speicherformat und verlangte eine Migration.
2. **Jeder Index enthält die ganze Zeile.** Ohne Sprachänderung, kostet aber für jeden Index Platz.
3. **Annotation `include(...)` am Index**, wie im Bauplan. Der Compiler entscheidet je Abfrage, ob der Index reicht.

**Was im Indexwert steht:** die ganze Zeile oder nur die `include`-Felder. Beim Lesen gleich teuer (v1 gegen v3), `include` ist 22 % kleiner.

## Entscheidung (freigegeben)

- **E1:** Formatversion 2 (`spec/storage.md`), ausdrücklich freigegeben.
- **E2:** Option 3. Ein Index deckt nur über `include(...)` ab. Der Compiler wählt je Abfrage einen `IndexOnlyScan`, wenn sie keinen Filter hat und jedes Record-Feld der Zeilenschlüssel, ein Indexfeld fester Breite (`u64`, `i64`, `timestamp`, `bool`, Enum, `Id<T>`) oder ein `include`-Feld ist.
- **E3:** Der Indexwert enthält nur die `include`-Felder: Formatbyte `01`, danach die Felder im Datenformat von postcard 1.x in `include`-Reihenfolge. Ohne `include` bleibt der Wert wie in Formatversion 1.
- **E4:** `include` gibt es an eindeutigen und nicht eindeutigen Indizes. In `iu/` folgen die Felder auf den Zeilenschlüssel.
- **E5:** Der Server prüft beim Kopieren gespeicherter Zeichenketten kein UTF-8 mehr, nur noch die Form (Formatbyte, Längen, Varianten, Tags, keine übrigen Bytes). Das gilt für den Indexwert und für die Byte-Kopie aus der Zeile (`get_todo`). Das kehrt ADR 0018, Befund B3, um. Grund:
  - Der Server bildet aus den Bytes nie ein `&str`; er kopiert sie. Ohne Prüfung entsteht kein undefiniertes Verhalten und kein neues `unsafe`.
  - Jede gespeicherte Zeichenkette kam als geprüfter `String` herein (Dekodieren der Parameter, `spec/protocol.md`, Abschnitt 4).
  - Der Client prüft jede Zeichenkette selbst. Beschädigte Bytes enden dort als `BadResponse` statt als Fehler im Server; erkannt werden sie weiterhin.
  - Die Prüfung kostet etwa 260 Befehle je Zeile, im Prozess 13 % von `open_todos_gross`.
- **E6:** Die Migration läuft ausdrücklich über die generierte Server-Binary (`<server> --migrate`), nicht automatisch beim Start und nicht über ein eigenes Wartungsprogramm. Keine automatische Kopie vorher; die Meldung empfiehlt eine.
- **E7:** Schreibhypothese: in der Etappe A/B gegen den Stand vor O3, jeder Schreibfall mindestens 0,80 des Durchsatzes. Der Vergleich mit 80 % von PostgreSQL (Bauplan) folgt in der Schlussmessung.
- **E8:** Fairness: PostgreSQL bekommt `INCLUDE (id, title, priority, due)`, SQLite den abdeckenden Index `(list_id, done, created, title, priority, due)`, obwohl PostgreSQL dadurch 1,5- bis 2,2-mal schneller wird.
- **E9:** L-IR v2 (`Index.include`) und P-IR v2 (`IndexOnlyScan`, `Update.rewrite`).
- **E10:** Abfragen mit Filter lesen in O3 nicht nur aus dem Index.
- **E11:** Neue Schreibreihen und neue Werte in `benches/baseline/instructions.tsv` nur in eigenen Commits mit Freigabe (ADR 0017, E9).
- **W1 (Zusatzwunsch):** Der Compiler warnt, wenn `include` eine Abfrage aus dem Index beantworten könnte, und schlägt den `include`-Text vor. Neuer Diagnosecode M2501, Stufe Warnung; Warnungen brechen nichts ab. Die Regel steht in `spec/diagnostics.md`.

## Begründung

- Die Annotation hält das Speicherformat stabil: Abfragen ändern es nie. Sie ist die Schreibweise des Bauplans, es gibt also später keinen Umbau.
- Nur die `include`-Felder: gleich schnell, kleiner, und die Indexfelder stehen nicht doppelt.
- Ohne `include` bleibt jede Datenbank bis auf den Katalogeintrag `format` bytegleich. Die Migration ist dann ein einziger Schreibvorgang.
- Protokoll, Methoden-IDs und Nutzlasten ändern sich nicht. Der Client bleibt gleich.

## Abnahme (vorab festgelegt)

Befehle je Aufruf (CI-Job `instructions`), gegen die Grundlinie vor O3:

| Reihe | Ziel |
| --- | --- |
| `im_prozess_open_todos_gross` | ≤ 900 000 |
| `im_prozess_open_todos_klein` | ≤ 15 000 |
| `direkt_open_todos_gross` | ≤ Grundlinie + 3 % |
| `im_prozess_get_todo` | ≤ 4 950 |
| `leer_im_prozess` | ≤ Grundlinie + 3 % |
| neu `w_add_todo`, `w_set_done` | ≤ +8 % gegen den Stand vor O3 in derselben Umgebung |
| neu `w_rename_todo` | ≤ +25 % |
| neu `w_delete_todo` | ≤ +3 % |

A/B unter Windows gegen den Stand vor O3 (neu / alt):
- `open_todos_gross` im Prozess ≤ 0,50, `open_todos_klein` im Prozess ≤ 0,55;
- `open_todos_gross` über den Socket ≤ 0,75, `open_todos_klein` über den Socket ≤ 0,85;
- `get_todo` nicht schlechter, außerhalb der Drift von SQLite;
- jeder Schreibfall: Durchsatz ≥ 0,80.

Außerdem: `data.mdb` des vollen Datensatzes höchstens +45 %; Differentialtest auf beiden Ebenen, Absturztest, Migrationstests und `bench-check` auf allen vier Systemen grün; `examples/todo` ohne Warnung.

## Befunde beim Bau

(folgen)

## Ergebnis

(folgt)

## Folgen

- Neue Sprachform `include(...)`, Diagnosen M2308 (Fehler) und M2501 (Warnung). Die Diagnose-Infrastruktur kennt jetzt Warnungen.
- L-IR v2 und P-IR v2. Die kanonische Form der Schema-Prüfsumme nennt `include` nur, wenn es nicht leer ist.
- Formatversion 2 mit `--migrate`; der Benchmark-Datensatz bekommt einen neuen Stempel, `ab.sh` bereitet die Daten je Seite vor.
- Schreiben wird ab O3 mitgemessen.
- O3 baut auf O2b (ADR 0019) auf: Laufzeit und Migration erst nach `mesa-lmdb` auf `main`.
