# 0020 – Optimierungsphase, Etappe O3: abdeckender Index, Formatversion 2, Schreibmessung

**Status:** Entwurf (Plan freigegeben am 2026-12-18 mit den Empfehlungen E1–E11 und dem Zusatzwunsch W1; gebaut und gemessen; Befunde B1–B9 und die neue Grundlinie warten auf Bestätigung)  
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

Befehle je Aufruf in diesem Abschnitt: Valgrind 3.24 im Container `mesa-bench:s6`, kleiner Datensatz, `benches/instructions.sh`, jeder Stand frisch übersetzt. Diese Umgebung liegt 2–10 % unter der CI; maßgeblich sind die Verhältnisse. „Vorher“ ist `main` bei c7437d8 (nach O2b) mit dem Messprogramm von O3.

- **B1 – Warnungen gab es noch nicht.** `Diagnostic` hat jetzt eine Stufe. Warnungen kommen nur für ein fehlerfreies Programm, auf stderr als `warning[…]`, und `check`, `explain` und `build` enden trotzdem erfolgreich. Warnfälle liegen unter `tests/warn/`; der Test, der jedem Code einen Fall abverlangt, nimmt für Warncodes einen Warnfall. Die Regel von M2501 ist die einfachste ehrliche: eine Abfrage ohne Filter über einen Index, kein `str`-Feld des Indexschlüssels im Record, mindestens ein Record-Feld außerhalb von Zeilenschlüssel, Indexschlüssel und `include` (`spec/diagnostics.md`).
- **B2 – Generator vor der Laufzeit.** Bis Formatversion 2 in der Laufzeit stand, schrieb der Generator `IndexOnly` als `PrefixScan` mit `FetchRow` (gleiches Ergebnis). Das galt nur zwischen zwei Commits; jetzt liest `IndexOnly` nur den Index.
- **B3 – Teile des Indexschlüssels vor dem gebrauchten Feld** werden mit `KeyReader` gelesen, auch die des Präfixes (`list_id`). Das kostet etwa 15 Befehle je Zeile; ein `str` davor wird mit `KeyReader::skip_str` übersprungen.
- **B4 – Die Vorschläge aus O2b:**
  - Längen-varint eines Scans auf dem Stack statt in einem `Vec`: `im_prozess_open_todos_gross` 1 507 355 → 1 506 209, `klein` 22 117 → 21 979 (etwa 140 Befehle je Scan).
  - Vorbelegen des Antwortpuffers nach dem ersten Record: gross −0,24 %, klein ±0, im Rauschen des Codelayouts; zurückgenommen.
  - Indexschlüssel → `u64` → Bytes → Schlüssel: Bei `IndexOnly` entfällt das Holen ganz; die übrigen Scans (`all_lists`, `urgent_todos`) sind nicht im Benchmark. Nicht gebaut.
  - `KeyBuf` auf dem Heap: eine Allokation je Abfrage mit Index, nicht je Zeile. Beim Umbau nicht angefallen, nicht gebaut.
- **B5 – Der handgeschriebene Dienst der Laufzeittests** (S3) prüft seine Konstanten gegen `todo.mesa`. Er pflegt jetzt ebenfalls die Werte von `by_list`; der Eintragswert ist eine Zeile aus den drei `include`-Feldern.
- **B6 – Das Fixture aus O2b** (`tests/diff/fixtures/heed-0.23`, Formatversion 1) dient als echte alte Datenbank: Der Kompatibilitätstest migriert es und vergleicht den Inhalt mit `expected.txt`; ein eigenes Fixture war nicht nötig. Der Absturztest der Migration (60 000 Aufgaben, 12 harte Abbrüche zu verschiedenen Zeitpunkten, Migration etwa 0,5 s) sah je sechsmal Formatversion 1 unverändert und Formatversion 2 vollständig.
- **B7 – Messskript.** `git archive` setzt die Änderungszeit aller Dateien auf die Commit-Zeit; Cargo hielt dadurch einmal einen alten Bau für aktuell. Die Messungen oben sind mit erzwungenem Neubau wiederholt.
- **B8 – Stand der Befehlszahlen nach O3** (vorher → nachher):

  | Reihe | vorher | nachher | |
  | --- | ---: | ---: | ---: |
  | `im_prozess_open_todos_gross` | 1 499 039 | 905 784 | −39,6 % |
  | `im_prozess_open_todos_klein` | 22 032 | 14 220 | −35,5 % |
  | `im_prozess_get_todo` | 4 692 | 4 425 | −5,7 % |
  | `server_open_todos_gross` | 986 444 | 393 489 | −60,1 % |
  | `direkt_open_todos_gross` | 1 076 099 | 484 751 | −55,0 % |
  | `schreiben_add_todo` | 45 498 | 45 816 | +0,7 % |
  | `schreiben_set_done` | 47 963 | 48 524 | +1,2 % |
  | `schreiben_rename_todo` | 35 453 | 41 997 | +18,5 % |
  | `schreiben_delete_todo` | 41 330 | 41 127 | −0,5 % |

  Davon E5 allein: `im_prozess_open_todos_gross` 1 044 869 → 914 971 (−12 %), `get_todo` 4 663 → 4 395 (−5,7 %).

  Gegen die Abnahme in CI-Zahlen gerechnet (Faktor CI/hier vor O3: 1,04 bei gross, 1,07 bei klein, 1,10 bei `get_todo`): gross etwa 940 000 (Ziel ≤ 900 000, **voraussichtlich verfehlt**), klein etwa 15 200 (Ziel ≤ 15 000, **knapp verfehlt**), `get_todo` etwa 4 850 (Ziel ≤ 4 950, erfüllt), Schreiben in den Grenzen. Maßgeblich ist der CI-Lauf.

  Was bei gross je Zeile bleibt (callgrind, im Prozess, etwa 1 800 Befehle): der Client mit `from_utf8` (etwa 250), varints (etwa 245, Server und Client), Allokation und Freigabe des Titels (etwa 370), dazu im Server die Byte-Kopie (etwa 340), die LMDB-Iteration (etwa 200) und die Prüfung des Eintragswerts (etwa 75). Der Rest des Ziels liegt im Client und im Kodierpfad, nicht im Speicher.

## Ergebnis

**A/B unter Windows** am 2026-12-18:
- Alt 2d40b82 (main nach O2b, mit der Grundlinie) gegen neu 35be56c (`o3`), `OLD_SPIN=1 benches/ab.sh`, 3 abwechselnde Läufe; jede Seite mit ihrem eigenen Datensatz (Formatversion 1 bzw. 2).
- Rohdaten und `compare.md` liegen in `benches/results/2026-12-18-o3-windows/`.
- Energieschema „Ausbalanciert“, am Netz. Grundlast vor dem zweiten Lauf 87–100 % (parallel lief ein Bau im Worktree von O2c), sonst 2–88 %; Takt 82–101 % des Nenntakts. SQLite, auf beiden Seiten gleich, lag zwischen 0,97 und 1,06.
- **Nur Vergleichswerte, keine Aussage zum 25×-Ziel.**

| Messgröße (criterion, µs) | alt | neu | neu / alt |
| --- | ---: | ---: | ---: |
| `get_todo` im Prozess | 0,91 | 1,08 | 1,19 |
| `get_todo` Socket | 5,58 | 5,77 | 1,03 |
| `open_todos_klein` im Prozess | 47,91 | 15,84 | 0,33 |
| `open_todos_klein` Socket | 74,30 | 27,68 | 0,37 |
| `open_todos_gross` im Prozess | 244,70 | 100,75 | 0,41 |
| `open_todos_gross` Socket | 332,82 | 173,56 | 0,52 |

`bench-load`, Durchsatz neu / alt (`mesa_socket` mit aktivem Warten, 1 / 4 / 8 Clients): `get_todo` 1,07 / 0,85 / 0,98, `open_todos_klein` 2,92 / 2,52 / 2,50, `open_todos_gross` 2,13 / 1,97 / 1,72. Im Prozess `get_todo` 1,11 / 1,04 / 1,04.

Schreiben (`bench-stages`, Median, µs je Transaktion mit synchronem Commit):

| Reihe | alt | neu | Durchsatz neu / alt |
| --- | ---: | ---: | ---: |
| `add_todo` | 433,4 | 454,9 | 0,95 |
| `set_done` | 490,9 | 427,5 | 1,15 |
| `rename_todo` | 408,1 | 429,1 | 0,95 |
| `delete_todo` | 399,8 | 396,3 | 1,01 |

Abnahme gegen die Ziele aus dem Plan:

| Kriterium | Ergebnis |
| --- | --- |
| `open_todos_gross` im Prozess ≤ 0,50 | **erfüllt:** 0,41 |
| `open_todos_klein` im Prozess ≤ 0,55 | **erfüllt:** 0,33 |
| `open_todos_gross` Socket ≤ 0,75 | **erfüllt:** 0,52 |
| `open_todos_klein` Socket ≤ 0,85 | **erfüllt:** 0,37 |
| `get_todo` nicht schlechter, außerhalb der Drift von SQLite | **nicht eindeutig:** criterion im Prozess 1,19 (schlechter), `bench-load` im Prozess 1,04–1,11 (besser), Socket 1,03 bzw. 0,85–1,07; die Befehle sinken um 5,7 % |
| jeder Schreibfall ≥ 0,80 | **erfüllt:** 0,95–1,15 |
| Befehle `im_prozess_open_todos_gross` ≤ 900 000 (CI) | **voraussichtlich verfehlt:** etwa 932 000 (B8, hochgerechnet) |
| Befehle `im_prozess_open_todos_klein` ≤ 15 000 (CI) | **knapp erfüllt:** etwa 14 980 (hochgerechnet) |
| Befehle `im_prozess_get_todo` ≤ 4 950 (CI) | **erfüllt:** etwa 4 800 (hochgerechnet) |
| Schreiben in Befehlen | **erfüllt** (B8) |
| Differential-, Absturz-, Migrations- und Kompatibilitätstests | **erfüllt** |
| `data.mdb` ≤ +45 % | **erfüllt** nach der Vormessung (+37 %); im A/B nicht neu gemessen |

- **B9 – `get_todo` im Prozess (criterion 1,19):** Der Code von `get_todo` hat sich nur um die weggefallene UTF-8-Prüfung geändert, die Befehle sinken um 5,7 %, und `bench-load` misst im selben Prozess das Gegenteil (1,04–1,11). Ein Lauf lag unter Volllast. Eine Wiederholung unter ruhigen Bedingungen würde das klären; sie ist nicht gemacht.

**Vorschlag für die Grundlinie** (nur mit Freigabe, E11): die Werte des CI-Laufs nach dem Merge. Hochgerechnet aus B8 (Valgrind im Container × Verhältnis CI/Container vor O3) etwa:

| Reihe | Grundlinie | erwartet |
| --- | ---: | ---: |
| `direkt_get_todo` | 3 610 | 3 620 |
| `direkt_open_todos_klein` | 17 705 | 9 690 |
| `direkt_open_todos_gross` | 1 109 892 | 500 000 |
| `leer_im_prozess` | 1 324 | 1 324 |
| `im_prozess_get_todo` | 5 088 | 4 800 |
| `im_prozess_open_todos_klein` | 23 210 | 14 980 |
| `im_prozess_open_todos_gross` | 1 541 626 | 931 500 |
| `server_get_todo` | 3 974 | 3 690 |
| `server_open_todos_klein` | 17 218 | 8 980 |
| `server_open_todos_gross` | 1 019 755 | 406 800 |
| neu `schreiben_*` | – | Werte des CI-Laufs |

## Folgen

- Neue Sprachform `include(...)`, Diagnosen M2308 (Fehler) und M2501 (Warnung). Die Diagnose-Infrastruktur kennt jetzt Warnungen.
- L-IR v2 und P-IR v2. Die kanonische Form der Schema-Prüfsumme nennt `include` nur, wenn es nicht leer ist.
- Formatversion 2 mit `--migrate`; der Benchmark-Datensatz bekommt einen neuen Stempel, `ab.sh` bereitet die Daten je Seite vor.
- Schreiben wird ab O3 mitgemessen.
- O3 baut auf O2b (ADR 0019) auf: Laufzeit und Migration erst nach `mesa-lmdb` auf `main`.
