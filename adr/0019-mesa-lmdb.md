# 0019 – Eigene LMDB-Bindung `mesa-lmdb` statt heed (Etappe O2b)

**Status:** Entwurf (Freigabe des Nutzers am 2026-12-18: „unsafe vorsichtig zu nutzen ist ok“; gebaut und gemessen, Befunde B1–B7 warten auf Bestätigung)  
**Datum:** 2026-12-18  
**Bezug:** ADR 0013 (Frage 1, `unsafe` für LMDB), ADR 0018 (Befund B1), `spec/storage.md` (Abschnitt 1)

## Problem

O2 hat gezeigt, dass eine Lesetransaktion etwa 450 Befehle je Aufruf kostet (ADR 0018, B1). LMDB kann eine Lesetransaktion mit `mdb_txn_reset`/`mdb_txn_renew` wiederverwenden, aber `heed` 0.23 bietet das nicht an. Dazu kommt: `heed` bringt Typschichten, ein eigenes Register und unter Windows `url` mit, von denen Mesa fast nichts braucht.

## Optionen

1. **heed behalten, ohne reset/renew.** Das ist sicher, aber der Gewinn fehlt.
2. **Ein zweites `unsafe` in `mesa-runtime` neben heed**, das an heed vorbei auf `lmdb-master-sys` zugreift. Damit gäbe es zwei Stellen mit Zeigern auf dieselben Objekte, und heeds Invarianten wären unbekannt.
3. **Eine eigene, schmale Bindung `mesa-lmdb` direkt auf `lmdb-master-sys`.** Sie ist die einzige Crate mit `unsafe` und ersetzt heed ganz.

## Entscheidung

Option 3.

**Abhängigkeit:**
- `lmdb-master-sys` 0.2.6 ohne Features. Das ist genau die Version, die heed 0.23.1 heute zieht, mit denselben Features (keine), also derselbe C-Code von LMDB.
- Die Crate ist gepflegt (meilisearch) und war schon im Graph.
- `heed` fliegt aus allen `Cargo.toml`. Unter Windows entfällt damit auch `url`.

**Sicherheitsregeln:**
- `mesa-lmdb` ist die einzige Crate mit `unsafe`. Das bisherige `env.rs` in `mesa-runtime` mit seinem `unsafe` zieht dorthin um. `mesa-runtime` kehrt zu `unsafe_code = "forbid"` zurück wie alle anderen Crates und das Generat.
- In `mesa-lmdb` gelten `#![deny(unsafe_op_in_unsafe_fn)]` und `clippy::undocumented_unsafe_blocks = "deny"`. Jeder Block hat einen `// SAFETY:`-Kommentar.
- Nach außen gibt es nur sichere Funktionen. Kein Zeiger und kein `unsafe fn` verlässt die Crate.

**Umfang, nur was Mesa braucht:**
- `Env::open` mit den heutigen Flags (keine), Zugriffsrechten `0o600`, Map-Größe und `max_dbs`;
- benannte Datenbanken und die Hauptdatenbank;
- Lese- und Schreibtransaktion;
- verschachtelte Schreibtransaktion (für `_requests`);
- `get`, `put`, `del`;
- ein Cursor für Präfix- und Bereichsscans;
- `reset`/`renew` für Lesetransaktionen.

`put` nimmt beliebige Werte, auch eine ganze Zeile als Wert eines Indexeintrags. So passt ein abdeckender Index (O3) ohne Umbau.

**Lebensdauern:**
- Ein `&[u8]` aus `get` oder dem Cursor leiht die Transaktion. Es kann sie nicht überleben, und bei einer Schreibtransaktion auch keinen weiteren Schreibaufruf (`put` und `del` nehmen `&mut`). LMDB sichert die Daten nur bis zum nächsten Schreiben oder zum Ende der Transaktion zu.
- Eine verschachtelte Transaktion leiht die äußere exklusiv. Commit und Abbruch verbrauchen die Transaktion.
- Compile-fail-Doctests zeigen, dass der Compiler die Verstöße ablehnt.

**Threads (LMDB-Regeln):**
- Kein `MDB_NOTLS`. So war es auch mit heed (`WithTls`). Die Datei und ihre Sperren ändern sich dadurch nicht.
- Eine Lesetransaktion ist an ihren Thread gebunden: `RoTxn` und `ResetTxn` sind nicht `Send`.
- Ein Thread hält höchstens eine aktive Lesetransaktion. Eine zweite lehnt LMDB mit `MDB_BAD_RSLOT` ab; das ist ein Fehler, kein undefiniertes Verhalten.
- Schreibtransaktionen sind ebenfalls nicht `Send`. LMDB lässt nur einen Schreiber zu (Mutex in der Sperrdatei); in Mesa schreibt ohnehin nur der Schreibthread (ADR 0004).
- `Env` ist `Send` und `Sync`, wie es LMDB für eine Umgebung zusagt.

**Eine Umgebung je Prozess:**
- LMDB verbietet, dieselbe Umgebung in einem Prozess zweimal offen zu haben, sonst brechen die Dateisperren.
- `Env::open` führt deshalb wie heed ein Register der offenen, kanonischen Pfade und lehnt ein zweites Öffnen ab.

**Vorbedingung des Mappings (aus ADR 0013):**
- LMDB bildet `data.mdb` in den Speicher ab. Ändert etwas außerhalb von LMDB die Datei, ist das Lesen undefiniert.
- Die Vorbedingung ist betrieblich (`spec/storage.md`, Abschnitt 1): Das Datenverzeichnis gehört dem Mesa-Server allein und liegt nicht auf einem Netzwerk-Dateisystem.
- `Env::open` ist trotzdem eine sichere Funktion, damit `mesa-runtime` ohne `unsafe` bleibt. Die Vorbedingung steht im `SAFETY`-Kommentar und in der Dokumentation von `open`, so wie bisher in `env.rs`.

**Kompatibilität:**
- Die Datei bleibt bytegleich: dieselbe LMDB, dieselben Flags, dieselben Datenbankflags (`MDB_CREATE` beim Anlegen, sonst keine).
- Ein Test öffnet eine mit dem alten Stand (heed) angelegte, eingecheckte kleine Datenbank und vergleicht ihren Inhalt.

**Prüfung:**
- Miri eignet sich für FFI nicht.
- Stattdessen gibt es einen Lasttest mit vielen Lesern (auch mit reset/renew) und einem Schreiber, der Invarianten über Transaktionen prüft.
- Absturz- und Differentialtest laufen unverändert über `mesa-runtime`.
- Wenn vertretbar, läuft in der CI ein Job mit AddressSanitizer (nightly, Linux, nur `mesa-lmdb`, C-Teil über das Feature `asan` von `lmdb-master-sys`).

**Danach B1 (ADR 0018):**
- Jede Verbindung des Servers behält ihre Lesetransaktion zwischen Aufrufen, zurückgesetzt (`reset`), und erneuert sie vor der nächsten Abfrage (`renew`). `renew` sieht immer den letzten übernommenen Stand.
- Bevor die Verbindung blockiert, gibt sie die Transaktion frei. Eine ruhende Verbindung hält so keinen Lesesitz und keinen alten Stand fest.
- Test: Ein Schreiben ist beim nächsten Lesen derselben Verbindung sichtbar.

## Begründung

- Eine schmale eigene Bindung ist kleiner als heed und hat genau eine Stelle mit `unsafe`.
- reset/renew ist der Grund für den Schritt; mit heed geht es nicht.
- Dieselbe `lmdb-master-sys` in derselben Version und dieselben Flags halten die Datei kompatibel.

## Befunde beim Bau

- **B1 – Nachweis der Serverabhängigkeiten:** `tests/diff/tests/evidence.rs` erlaubt dem Server nur bestimmte Mesa-Crates. `mesa-lmdb` steht jetzt mit auf der Liste, als Ersatz für heed. Die verbotenen Compiler-Crates sind unverändert.
- **B2 – `mdb_strerror` unter Windows:** Für Systemfehler gibt die Funktion einen Zeiger in einen Puffer auf ihrem eigenen Stapel zurück („funktioniert, solange niemand mehr als 4 KiB Stapel braucht“). Für Rust ist das ein hängender Zeiger. `mesa-lmdb` nutzt `mdb_strerror` deshalb nur für die eigenen Codes von LMDB (statische Tabelle). Systemfehler zeigt es über `std::io::Error`.
- **B3 – `mdb_dbi_open` nur aus einer Transaktion zur Zeit:** Das verlangt LMDB je Prozess. Die Transaktion, die zuerst eine Datenbank öffnet, hält dafür eine Sperre der Umgebung bis zu ihrem Ende. Eine zweite bekommt `Error::DbiBusy` statt eines Datenwettlaufs. Mesa öffnet Datenbanken nur beim Start.
- **B4 – Ohne aktives Warten gibt eine Verbindung ihre Lesetransaktion vor jedem Lesen frei,** weil dann jedes Lesen blockieren kann. B1 aus ADR 0018 wirkt deshalb nur mit aktivem Warten (Standard). Bei `--spin-us 0` bleibt es bei einer Transaktion je Abfrage.
- **B5 – Messung:** Die Reihen `im_prozess_*` gehen über `Dispatcher::exchange` und nehmen je Aufruf eine eigene Transaktion. Der Gewinn aus B1 zeigt sich dort nicht. Neu sind deshalb `server_*` (eigene Transaktion) und `verbindung_*` (gehaltene Transaktion). `ab.sh` nimmt mit `OLD_FEATURES` eine Feature-Auswahl für den alten Stand.
- **B6 – Hinweis aus der O3-Planung:** `MDB_MAP_FULL` ist ein eigener Fehlerfall (`Error::MapFull`). Der Cursor gibt Schlüssel und Wert ohne Kopie und ohne `Box<dyn Iterator>` heraus. `stat` je Datenbank und `env_copy` mit `MDB_CP_COMPACT` sind nicht gebaut (nichts auf Vorrat). Beides ist klein und kann mit O3 kommen.
- **B7 – Fixture:** Der eingecheckte Speicher (88 KiB) wurde unter Linux in einem Bind-Mount des Windows-Laufwerks erzeugt und wird unter Windows und Linux gelesen. Die Datei ist nicht vom Betriebssystem abhängig (64 Bit, Little Endian, Seiten zu 4 KiB).

## Ergebnis

**Befehle je Aufruf.** Valgrind, kleiner Datensatz, CI-Job im Container `ubuntu:24.04` nachgestellt; maßgeblich ist die CI.

| Reihe | alt 94974cf (heed) | neu | Grundlinie |
| --- | ---: | ---: | ---: |
| `direkt_get_todo` | 3 618 | 3 613 | 3 588 |
| `direkt_open_todos_klein` | 18 298 | 17 724 | 18 270 |
| `direkt_open_todos_gross` | 1 135 895 | 1 110 959 | 1 136 093 |
| `leer_im_prozess` | 1 302 | 1 324 | 1 303 |
| `im_prozess_get_todo` | 5 106 | 5 086 | 5 109 |
| `im_prozess_open_todos_klein` | 23 638 | 23 218 | 23 687 |
| `im_prozess_open_todos_gross` | 1 561 389 | 1 543 794 | 1 564 358 |
| `server_get_todo` | 3 953 | 3 965 | – |
| `verbindung_get_todo` (reset/renew) | – | 3 456 | – |
| `server_open_todos_klein` | 17 750 | 17 211 | – |
| `verbindung_open_todos_klein` | – | 16 695 | – |
| `server_open_todos_gross` | 1 048 659 | 1 019 457 | – |
| `verbindung_open_todos_gross` | – | 1 018 954 | – |

Die gehaltene Lesetransaktion spart etwa 510 Befehle je Abfrage (`get_todo` −13 %). Die Bindung selbst spart bei Scans 2–3 %. Keine Reihe liegt mehr als 3 % über der Grundlinie. `leer_im_prozess` liegt +1,6 % darüber, im Rahmen der Schwankung zwischen zwei Läufen.

**A/B unter Windows:**
- Alt 94974cf gegen neu e9c4bf8, `OLD_FEATURES="--no-default-features --features spin"`, 3 abwechselnde Läufe.
- Rohdaten und `compare.md` liegen in `benches/results/2026-12-18-o2b-windows/`.
- Grundlast meist unter 20 %, Takt 82–91 %.
- SQLite liegt zwischen den Seiten meist bei 0,95–1,10.
- Nur Vergleichswerte.

| Messgröße | alt | neu | neu / alt |
| --- | ---: | ---: | ---: |
| `get_todo` im Prozess (criterion) | 1,15 µs | 0,89 µs | 0,77 |
| `get_todo` Socket (criterion) | 5,95 µs | 5,61 µs | 0,94 |
| `get_todo` Socket, 1 Client, p50 | 6,41 µs | 5,42 µs | 0,85 |
| `get_todo` Socket, Durchsatz 1 / 4 / 8 Clients | | | 1,26 / 1,19 / 1,14 |
| `open_todos_gross` im Prozess (criterion) | 339,6 µs | 245,2 µs | 0,72 |
| `open_todos_gross` Socket (criterion) | 422,3 µs | 356,6 µs | 0,84 |

Kein Socket-Fall ist im Durchsatz langsamer. Nur `get_todo` ohne aktives Warten mit 1 Client liegt bei 0,99.

## Folgen

- `mesa-runtime` hat kein `unsafe` mehr; die Ausnahme aus ADR 0013 liegt jetzt in `mesa-lmdb`.
- Fehler aus LMDB tragen den Text von `mdb_strerror` und den Code.
- Ein Formatwechsel (O3) braucht in `mesa-lmdb` nichts Neues: Werte sind Bytes beliebiger Länge.
