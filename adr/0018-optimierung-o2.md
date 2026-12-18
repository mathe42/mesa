# 0018 – Optimierungsphase, Etappe O2: Zeilen- und Kodierpfad ohne Formatwechsel

**Status:** Entwurf (Plan freigegeben am 2026-12-18; O2 gebaut und gemessen, Befunde B1–B4 warten auf Bestätigung)  
**Datum:** 2026-12-18  
**Bezug:** ADR 0002, 0014 und 0017; `spec/storage.md` (Abschnitt 4), `spec/protocol.md` (Abschnitt 4)

## Problem

Nach O1 kostet `get_todo` im Prozess 5 684 Befehle und `open_todos_gross` etwa 4 000 je Zeile (Grundlinie aus der CI). Ein großer Teil davon steckt in serde: Parameter dekodieren, Zeilen dekodieren, Ergebnisse kodieren und im Client wieder dekodieren. Bei `open_todos` kommt hinzu, dass jede Zeile erst ganz dekodiert und dann wieder kodiert wird, obwohl ihre Bytes zum größten Teil schon die Bytes der Antwort sind.

## Optionen

1. **serde behalten.** Das kostet nichts, bringt aber nichts.
2. **Generierte Kodierer und Dekodierer für das Datenformat von postcard 1.x.** Das Format bleibt bytegleich, serde bleibt als Rückfallweg für Fehlermeldungen.
3. **Eigenes Format mit Feldzugriff.** Das ist ein Formatwechsel und gehört zu O3 mit eigener Entscheidung.

## Entscheidung (Empfehlung, freigegeben)

Option 2:

1. **`mesa_proto::wire`:** Lesen und Schreiben der Grundtypen im Datenformat von postcard 1.x, ohne serde. Die Regeln sind genau die von postcard 1.2:
   - varint mit höchstens 10 Bytes (u64) bzw. 5 Bytes (u32);
   - im letzten Byte höchstens die übrigen Bits;
   - nicht kanonische Längen werden angenommen, wie bei postcard;
   - zigzag für i64;
   - Tag-Byte 0/1 für Option und bool;
   - Länge und UTF-8 für Zeichenketten.
2. **Das Generat** schreibt für Zeilen, Records, Enums und Parameter eine Implementierung von `Wire` (lesen und schreiben). Im heißen Pfad laufen nur noch diese:
   - Parameter einer Abfrage: `Args::fast`;
   - gelesene Zeilen: `StoredRow::fast`;
   - Ergebnisse auf dem Server;
   - Ergebnisse im Client.
3. **Byte-Kopie in der Projektion.** Eine Abfrage ohne Filter, deren Record nur aus dem Schlüssel und Spalten der Tabelle mit gleicher Kodierung besteht, kopiert die Bytes der Spalten aus der gespeicherten Zeile in die Antwort. Eine generierte Funktion je Tabelle prüft dafür die ganze Zeile (Formatbyte, jedes Feld, UTF-8, keine übrigen Bytes) und liefert die Grenzen der Felder. Was sie ablehnt, hätte auch serde abgelehnt; die Fehlermeldung kommt dann von serde wie bisher.
4. **Der Client** dekodiert Ergebnisse von Abfragen direkt in die generierten Records.
5. **Fehlerfälle unverändert:** Lehnt ein generierter Dekodierer Bytes ab, entscheidet der bisherige serde-Weg. Fehlermeldungen (`BadPayload`, `BadResponse`, beschädigte Zeilen) bleiben deshalb Wort für Wort gleich.
6. **Abgesichert durch Proptests** in `tests/diff`, für Zeilen, Parameter und Ergebnisse auf Server- und Client-Seite:
   - Generiert und postcard ergeben dieselben Bytes.
   - Für beliebige Bytes nehmen beide an und liefern dasselbe, oder beide lehnen ab.
   - Byte-Kopie und typisierter Weg liefern dieselben Antworten.

Kein Format ändert sich: Speicher, Rahmen, Methoden-IDs und Nutzlasten bleiben bytegleich. Keine neue Crate, kein neues `unsafe`.

## Abnahme (vorab festgelegt)

Befehle je Aufruf (Valgrind, kleiner Datensatz, CI-Job `instructions`; lokal in `ubuntu:24.04` nachgestellt, maßgeblich die CI):

| Reihe | Grundlinie | Ziel |
| --- | ---: | ---: |
| `im_prozess_get_todo` | 5 684 | etwa 4 000 (höchstens 4 300) |
| `im_prozess_open_todos_gross` (500 Zeilen) | 2 005 670 (≈ 4 011 je Zeile) | etwa 2 300 je Zeile (höchstens 1 150 000) |
| übrige Reihen | Grundlinie | keine schlechter als 3 % über der Grundlinie |

A/B unter Windows gegen 1fafd28, wie in O1. Das sind nur Vergleichswerte, keine Aussage zum 25×-Ziel:

- `get_todo` im Prozess (criterion) mindestens 20 % schneller;
- `open_todos_gross` im Prozess mindestens 15 % schneller;
- kein Fall über den Socket langsamer.

Dazu kommt: Der Differentialtest ist auf beiden Ebenen grün.

## Befunde beim Bau

- **B1 – Lesetransaktion je Verbindung:** `heed` 0.23 bietet `mdb_txn_reset`/`mdb_txn_renew` nicht an. Der Aufruf ginge nur über `lmdb-master-sys` direkt, also mit neuem `unsafe`, und das ist ausgeschlossen. Der Punkt ist **nicht gebaut** und wartet auf Entscheidung. Optionen:
  - (a) Die Lesetransaktion einer Verbindung bleibt offen, solange `env.info().last_txn_id` ihrer eigenen ID entspricht, also nichts übernommen wurde. Vor dem Blockieren der Verbindung wird sie freigegeben, damit kein alter Stand den Speicher festhält. Das geht mit sicherer API.
  - (b) Eine zweite freigegebene `unsafe`-Stelle neben `env.rs`.
  - (c) Eine Erweiterung in `heed` vorschlagen.

  Empfehlung: (a), mit dem Test „ein Schreiben ist beim nächsten Lesen derselben Verbindung sichtbar“.

- **B2 – Generierter Leser zuerst langsamer als serde:** Ein Mikrovergleich mit Valgrind zeigte, dass die ersten generierten Leser mehr Befehle brauchten als postcard. Den größten Anteil machten die langen varints aus: permutierte Schlüssel haben meist 10 Bytes, Zeitstempel 8. `Reader::u64` liest deshalb bis zu acht Bytes als ein Wort. Ein Proptest prüft Wert und Länge auf beliebigen Bytes gegen postcard.
- **B3 – UTF-8 kostet doppelt:** Der Server prüft gespeicherte Titel beim Kopieren, der Client beim Lesen. Im Profil von `open_todos_gross` ist `from_utf8` mit etwa 15 % der größte Einzelposten; die Titel des Datensatzes enthalten Umlaute. Die Prüfung im Server bleibt, weil sie beschädigte Zeilen erkennt wie bisher.
- **B4 – `ab.sh` und `bench-compare`:** Ein alter Stand mit dem aktiven Warten aus O1 wird mit `OLD_SPIN=1` mit Feature `spin` gebaut und auch ohne aktives Warten gemessen. `bench-compare` stellt dann gleichnamige Systeme gegenüber und lässt die Abnahmezeilen von O1 weg. In `env.txt` der Messung vom 2026-12-18 steht noch „ohne Feature spin“; tatsächlich war der alte Stand mit dem Feature gebaut. Das Skript ist korrigiert, `compare.md` neu erzeugt.

## Ergebnis

**Befehle je Aufruf.** Valgrind, kleiner Datensatz, CI-Job lokal in `ubuntu:24.04` nachgestellt. Der alte Stand 1fafd28 liegt dort höchstens 0,5 % neben der Grundlinie der CI. Maßgeblich ist die CI.

| Reihe | Grundlinie | neu | Ziel | |
| --- | ---: | ---: | ---: | --- |
| `im_prozess_get_todo` | 5 684 | 5 130 (−9,7 %) | ≤ 4 300 | **verfehlt** |
| `im_prozess_open_todos_gross` | 2 005 670 | 1 563 674 (−22 %, 3 127 je Zeile) | ≤ 1 150 000 | **verfehlt** |
| `im_prozess_open_todos_klein` | 27 599 | 23 671 (−14 %) | ≤ +3 % | erfüllt |
| `direkt_get_todo` | 3 655 | 3 603 | ≤ +3 % | erfüllt |
| `direkt_open_todos_klein` | 18 695 | 18 291 | ≤ +3 % | erfüllt |
| `direkt_open_todos_gross` | 1 169 890 | 1 136 274 | ≤ +3 % | erfüllt |
| `leer_im_prozess` | 1 294 | 1 298 | ≤ +3 % | erfüllt |

**Warum die Ziele verfehlt sind.** Profil mit callgrind, `get_todo` im Prozess, je Aufruf etwa:

| Posten | Befehle |
| --- | ---: |
| LMDB-Suche | 1 400 |
| Allokationen (Rahmen, Antwortpuffer, Titel des Clients, LMDB-Transaktion) | 800 |
| `from_utf8` (Server und Client) | 500 |
| varints | 470 |
| Lesetransaktion | 450 |

Der Plan rechnete mit der Wiederverwendung der Lesetransaktion (B1, nicht gebaut) und mit billigeren varints und UTF-8-Prüfungen.

Bei `open_todos_gross` bleiben je Zeile:
- der zufällige LMDB-Zugriff (wie geplant);
- die Prüfung der Zeile;
- die UTF-8-Prüfung auf beiden Seiten;
- das Lesen im Client mit einer Allokation je Titel.

**A/B unter Windows** am 2026-12-18:
- Alt 1fafd28 gegen neu d9474ea, `OLD_SPIN=1 benches/ab.sh`, 3 abwechselnde Läufe.
- Rohdaten und `compare.md` liegen in `benches/results/2026-12-18-o2-windows/`.
- Grundlast 0–90 %, Takt zwischen 42 und 105 % des Nenntakts.
- Nur Vergleichswerte, keine Aussage zum 25×-Ziel.

| Messgröße (criterion, µs) | alt | neu | neu / alt |
| --- | ---: | ---: | ---: |
| `get_todo` im Prozess | 1,62 | 1,42 | 0,88 |
| `open_todos_klein` im Prozess | 108,4 | 79,8 | 0,74 |
| `open_todos_gross` im Prozess | 515,4 | 428,5 | 0,83 |
| `get_todo` Socket | 9,56 | 9,21 | 0,96 |
| `open_todos_klein` Socket | 154,6 | 132,5 | 0,86 |
| `open_todos_gross` Socket | 643,9 | 529,7 | 0,82 |
| SQLite (unverändert), `open_todos_gross` | 681,7 | 841,8 | 1,23 |

Abnahme gegen die Ziele aus dem Plan:

| Kriterium | Ergebnis |
| --- | --- |
| `get_todo` im Prozess ≥ 20 % schneller | **verfehlt:** −12 % |
| `open_todos_gross` im Prozess ≥ 15 % schneller | **erfüllt:** −17 % |
| kein Fall über den Socket langsamer | **verfehlt** |
| Differentialtest auf beiden Ebenen | **erfüllt** |

Zum Socket: In criterion ist kein Socket-Fall langsamer. In `bench-load` liegen aber einige Socket-Fälle unter dem alten Stand: `get_todo` mit aktivem Warten bei 8 Clients 0,87, ohne aktives Warten bei 1 und 4 Clients 0,87 und 0,80. Andere liegen darüber, etwa `open_todos_gross` ohne aktives Warten bei 8 Clients mit 1,38. Der Code des Socketpfads hat sich in O2 nicht geändert, nur weniger Arbeit je Aufruf ist dazugekommen. Die Abweichungen liegen in der Größe der Drift dieser Sitzung (SQLite bis 1,23, Takt zwischen 42 und 105 %). Eine Wiederholung unter ruhigeren Bedingungen würde das klären; sie ist nicht gemacht.

## Folgen

- `Args` und die neue `StoredRow` haben einen schnellen Weg mit serde als Rückfall; handgeschriebene Services (Tests) brauchen nur `impl StoredRow for … {}`.
- Generat und Schnappschuss wachsen um die Kodierer; der Schnappschuss ändert sich über `MESA_BLESS`.
- Wird ein Format später geändert (O3), müssen Generator und `wire` mitziehen. Die Proptests zeigen jede Abweichung.
