# 0019 – Eigene LMDB-Bindung `mesa-lmdb` statt heed (Etappe O2b)

**Status:** Entwurf (Freigabe des Nutzers am 2026-12-18: „unsafe vorsichtig zu nutzen ist ok“)  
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

## Folgen

- `mesa-runtime` hat kein `unsafe` mehr; die Ausnahme aus ADR 0013 liegt jetzt in `mesa-lmdb`.
- Fehler aus LMDB tragen den Text von `mdb_strerror` und den Code.
- Ein Formatwechsel (O3) braucht in `mesa-lmdb` nichts Neues: Werte sind Bytes beliebiger Länge.
