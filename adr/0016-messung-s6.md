# 0016 – Erstes Leistungssignal aus S6: Messaufbau

**Status:** Entwurf (Plan freigegeben am 2026-12-17, gemessen am 2026-12-17; die Befunde B1–B13 warten auf Bestätigung)  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 1 (Punkt 5), 9 („Erstes Leistungssignal“) und 13 (S6); Bauplan v0.13, Leistungshypothesen und Phase 0 (nur gelesen); ADR 0004, 0011, 0014 und 0015

## Problem

S6 verlangt Benchmarks von `get_todo` und `open_todos` gegen SQLite im selben Prozess und PostgreSQL über einen Unix-Socket, mit criterion. Abgenommen wird ein Messbericht mit Rechner, Versionen und Zahlen. Laut Konzept ist das ein grobes Signal und kein Go/No-Go. Offen waren der Ort, die Plattform für PostgreSQL, Datensatz, Messgrößen, Fairness, Bericht und CI.

## Optionen für PostgreSQL

1. **Nativ unter Windows:** Der Rust-Client `postgres` kann unter Windows keine Unix-Sockets. In `tokio-postgres` 0.7.19 steht der Pfad unter `cfg(unix)`, und `host=/var/run/postgresql` wird unter Windows still zu TCP. Gemessen würde also TCP über Loopback, dazu auf einer Plattform, für die die Hypothese nicht gilt.
2. **PostgreSQL in Docker, Mesa unter Windows:** nur TCP durch die VM. Das bläht die Zeiten von PostgreSQL auf und schönt Mesa.
3. **Alles in einem Linux-Container:** Mesa, SQLite und PostgreSQL in einem Container, alle über Unix-Sockets. Das passt zur Hypothese und zu ADR 0011 („Die maßgebliche Messung läuft unter Linux“). Alle laufen in derselben WSL2-VM, deshalb sind die absoluten Zahlen etwas schlechter als auf nacktem Linux.

## Entscheidung

**Plattform:** Option 3 ist maßgeblich. Dazu kommt ein gesonderter Windows-Lauf mit Mesa (Socket und im selben Prozess) und SQLite, ohne PostgreSQL.

**Ort:** `benches/` in der Repo-Wurzel, wie in der Repo-Struktur des Bauplans. Es ist ein eigenes Crate `mesa-bench` mit eigenem Workspace und `Cargo.lock` und mit dem gemeinsamen Zielverzeichnis, wie `tests/diff` (ADR 0014, U11). Der Haupt-Workspace und der Testtreiber in `mesa-cli` hängen nicht davon ab.

**Systeme:**

| Name | Weg |
| --- | --- |
| `mesa_socket` | `todo-server` aus `mesa build examples/todo --release` als eigener Prozess, über den generierten Client. Maßgeblich. |
| `mesa_inproc` | der Dispatcher des Generats im selben Prozess, über den generierten Client mit Rahmen, aber ohne Socket (wie Ebene 1 von `tests/diff`). Die Differenz zu `mesa_socket` ist der Anteil des Transports. |
| `sqlite` | rusqlite mit gebündeltem SQLite im selben Prozess |
| `postgres` | Crate `postgres` (synchron) über den Unix-Socket, vorbereitete Anweisungen |

Als Gegenprobe läuft `pgbench -M prepared` mit libpq über denselben Socket (siehe unten).

**Gleiche Semantik:**
- Alle Systeme liefern dieselbe Rust-Struktur `Row` mit eigenem `String`.
- `open_todos` liest in SQL eine Zeile mehr als das Limit (`LIMIT 501`), so wie Mesa die 501. Zeile liest, um `truncated` zu setzen.
- SQL-Schema: Tabelle `todos` mit allen Feldern, `id` als Primärschlüssel und dem Index `(list_id, done, created)` wie `by_list`. IDs stehen bitgleich als `i64` darin.

**Datensatz:**
- 1 000 Listen: 990 mit je 100 Aufgaben, 10 mit je 1 000. Das sind 109 000 Aufgaben.
- Genau ein Viertel jeder Liste ist erledigt. `open_todos` liefert daher 75 Zeilen (Fall „klein“) oder 500 mit `truncated` (Fall „groß“).
- `priority` reihum, `due` bei etwa jeder dritten Aufgabe, Titel mit 8 bis 60 Bytes, auch mit Umlauten.
- Die Aufgaben aller Listen werden zufällig verschränkt angelegt (fester Startwert, SplitMix64 von Hand).
- Mesa wird im selben Prozess mit fester Uhr und festen Permutationsschlüsseln geladen. Danach wird jede Zeile mit `get_todo` zurückgelesen und unverändert in SQLite und PostgreSQL geschrieben.
- Das Laden wird nicht gemessen und unter `target/bench/<größe>` mit einem Stempel zwischengespeichert.

**Messgrößen:**
- criterion (`benches/read.rs`): Latenz eines einzelnen Clients für `get_todo`, `open_todos_klein` und `open_todos_gross` auf allen Systemen; 3 s Aufwärmen, 5 s Messen, Median mit Konfidenzintervall.
- `bench-load`: Durchsatz sowie p50 und p99 mit 1, 4 und 8 Clients, je Client eine eigene Verbindung.
- Gemessen wird nur Lesen. Schreiben wird nicht gemessen (§9 nennt nur die zwei Abfragen).

**Fairness:**

| System | Einstellungen |
| --- | --- |
| Mesa | Release-Build, LMDB-Standard mit synchronem Commit |
| SQLite | WAL, `synchronous = FULL`, 64 MiB Seitencache |
| PostgreSQL | Einstellungen des Images unverändert (`fsync`, `synchronous_commit` an), nach dem Laden `VACUUM ANALYZE`; die Pläne stehen im Bericht |

- Vor dem Messen wird jeder Schlüssel einmal auf jedem System abgefragt.
- Die Schlüssel laufen in einer festen, gemischten Reihenfolge.

**Gleichheitsprüfung:**
- `cargo test` in `benches/` prüft immer Mesa auf beiden Wegen und SQLite auf dem kleinen Datensatz. Es gibt kein bedingtes Überspringen.
- PostgreSQL vergleicht `bench-check --pg <conninfo>`. CI und `run.sh` rufen es ausdrücklich auf. Es endet mit Fehler bei einer Abweichung oder ohne Verbindung.
- `bench-check` vergleicht alle Schlüssel des Datensatzes; die criterion-Benches prüfen vorab eine Stichprobe.

**Ablauf:**
- `benches/docker/Dockerfile` und `benches/run.sh` bilden den Messaufbau.
- 3 volle Läufe; berichtet werden Median und Spannweite.

**Bericht:** `benches/REPORT.md` mit Rohzahlen unter `benches/results/`.

**CI:** In `benches/` laufen `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` und `cargo test`, dazu `bench-prepare` und `bench-check --pg` auf dem kleinen Datensatz gegen das vorinstallierte PostgreSQL des Runners. Gemessen wird in der CI nichts.

## Begründung

- Die Hypothese des Bauplans nennt PostgreSQL über einen Unix-Socket. Das geht unter Windows mit dem Rust-Client nicht, und ADR 0011 legt die maßgebliche Messung ohnehin nach Linux.
- Ein Container ändert nichts an der Installation des Nutzers außer Images und einem Volume. Er lässt sich mit einem Befehl wiederholen.
- Die zwei Größen von `open_todos` trennen die Kosten je Aufruf von denen je Zeile.
- Mesa im selben Prozess zeigt, wie viel der Socket kostet; das ist im Bauplan das Risiko „Prozesswechsel bestimmt die Latenz“.

## Neue Abhängigkeiten (nur im Workspace `benches/`)

- **`criterion` 0.8** ohne Standard-Features außer `cargo_bench_support`, also ohne Plots und HTML. In CLAUDE.md vorgesehen und im Konzept genannt.
- **`rusqlite` 0.44 mit `bundled`** (SQLite 3.55.0 eingebaut). Damit ist auf jeder Plattform dieselbe SQLite-Version im Spiel, ohne System-SQLite. Der Bauplan nennt rusqlite als Referenzdatenbank. Gepflegt.
- **`postgres` 0.19** (zieht `tokio-postgres` 0.7 und `tokio` nach): der verbreitete Rust-Client, synchron, mit vorbereiteten Anweisungen. Gepflegt. Sein synchroner Wrapper kostet je Aufruf ein `block_on`; die Gegenprobe mit `pgbench` beziffert den Aufschlag.
- **`serde_json` 1** (für `bench-summary`) und **`tempfile` 3** (Tests): ohnehin im Graph.

## Befunde beim Bau

Zurückhaltende Lösungen, die auf Bestätigung warten:

- **B1 – `ORDER BY created` ohne `id`:** Bei gleichem `created` entschiede in Mesa der Zeilenschlüssel. `created` ist aber streng monoton (Konzept 3.4), Gleichstände kommen also nie vor. Mit `id` im `ORDER BY` müssten SQLite und PostgreSQL nachsortieren, weil `id` nicht im Index steht. Das wäre eine unfaire Mehrarbeit für dasselbe Ergebnis.
- **B2 – Nur die Tabelle `todos` in SQL:** Die gemessenen Abfragen berühren `lists` nicht, und `lists.created` lässt sich über die API nicht zurücklesen (`all_lists` liefert es nicht und hat `limit 100`).
- **B3 – Map-Größe 256 MiB** für alle Mesa-Speicher des Benchmarks statt 1 GiB, weil LMDB die Datei unter Windows gleich in voller Größe anlegt. Der volle Datensatz braucht weit weniger.
- **B4 – Mesa im selben Prozess auf einer Kopie:** Das Datenverzeichnis des Servers gehört dem Server allein (`spec/storage.md`, Abschnitt 1). Mesa im selben Prozess öffnet deshalb eine Kopie von `data.mdb`, nicht dieselbe Umgebung.
- **B5 – Feste Vorgangs-IDs beim Laden:** Sie werden aus einem Zähler gebildet statt zufällig. Damit ist auch `_requests` reproduzierbar. Die Einträge in `_requests` (rund 137 000) gehören zum Datensatz von Mesa; die SQL-Systeme haben nichts Entsprechendes.
- **B6 – Schlüsseltabellen für `pgbench`:** `pgbench` kann die 64-Bit-IDs nicht selbst erzeugen. In PostgreSQL nummerieren die Tabellen `bench_keys_todo`, `bench_keys_small` und `bench_keys_large` die Schlüssel. Die Skripte holen den Schlüssel per Unterabfrage. Dieselben Anweisungen laufen in `bench-load` auch mit dem Rust-Client (`postgres_keyed`). So vergleicht die Gegenprobe libpq und den Rust-Client mit genau derselben SQL.
- **B7 – Server im Rauchtest:** `cargo test` in `benches/` nimmt `todo-server` aus dem Profil des Tests (`target/debug` nach `cargo test` in der Wurzel). Die Messung nimmt `target/release`.

- **B8 – Umgebung im Container:** Das Image baut auf `postgres:19-trixie` auf (PostgreSQL 19.0) mit Rust 1.98.1 über rustup, wie unter Windows. Der Container bekommt `--shm-size=1g`, weil PostgreSQL gemeinsamen Speicher nutzt und Dockers Vorgabe 64 MiB ist. Gemessen wird der eingecheckte Stand (`HEAD`), geklont in das Volume `mesa-bench`.
- **B9 – Beobachtungen aus den Probeläufen** (kleiner Datensatz, Zeiten unter 1 s, keine Messung): Ein Aufruf über einen Unix-Socket dauert in der WSL2-VM mehrfach so lange wie über AF_UNIX unter Windows. Das trifft Mesa über den Socket und PostgreSQL gleichermaßen und verschiebt das Verhältnis zugunsten der Systeme im selben Prozess; der Bericht muss es als Einschränkung nennen. SQLite braucht unter Windows für jede Anweisung eine Lesetransaktion mit Dateisperren; das kostet dort einige Mikrosekunden mehr als unter Linux (mit `journal_mode = DELETE` noch mehr). Die Einstellungen bleiben wie freigegeben.
- **B10 – Plan von PostgreSQL auf dem kleinen Datensatz:** Auf 712 Zeilen wählt PostgreSQL für `open_todos` einen sequenziellen Scan mit Sortierung statt des Index. Das ist für die Gleichheitsprüfung in der CI belanglos; für die Messung auf dem vollen Datensatz steht der Plan im Bericht (`check.txt`).
- **B11 – Plan von PostgreSQL auf dem vollen Datensatz:** Für `open_todos` wählt der Planer einen Bitmap-Scan über `todos_by_list` mit anschließender Sortierung nach `created`, nicht einen geordneten Index-Scan; für `get_todo` den Primärschlüssel. Die Messung lässt den Planer unverändert (keine Hinweise, keine geänderten Kosten), weil „PostgreSQL mit Standardeinstellungen“ verglichen wird.
- **B12 – Gemessen mit Energieschema „Ausbalanciert“:** Der Laptop hing am Netz (Akku 100 %), das Energieschema stand aber auf „Ausbalanciert“ statt „Beste Leistung“. Der Nutzer hat bewusst so gestartet; es wurde nicht in einem anderen Modus gemessen. `env.txt` beider Läufe hält Schema und Netzbetrieb fest, der Bericht nennt es als Einschränkung.
- **B13 – Pfade unter Git Bash:** Im Windows-Lauf scheiterte nur der letzte Schritt von `run.sh` (`bench-summary`), weil Git Bash in einer kommagetrennten Liste nur den ersten Pfad umwandelt. Die drei Läufe waren vollständig; `summary.md` wurde mit demselben Programm aus den unveränderten Rohdaten erzeugt, `run.sh` ist korrigiert.

## Ergebnis

Bericht in `benches/REPORT.md`, Rohzahlen unter `benches/results/2026-12-17-linux/` und `benches/results/2026-12-17-windows/`.

- Die Gleichheitsprüfung über den ganzen Datensatz war auf allen vier Systemen grün.
- Unter Linux ist Mesa über den Socket in allen Fällen schneller als PostgreSQL, bleibt aber in jedem Fall unter dem Dreifachen der Lesehypothese. Die Verhältnisse stehen in der Kurzfassung des Berichts.
- Ein großer Teil der Zeit über den Socket ist Transport. Das deckt sich mit dem Risiko „Prozesswechsel bestimmt die Latenz“ aus dem Bauplan und ist in der WSL2-VM besonders ausgeprägt (B9).
- Das ist ein grobes Signal, kein Go/No-Go.

## Folgen

- Die Zahlen gelten für diesen Laptop, diesen kleinen Datensatz im Arbeitsspeicher und eine VM. Sie sagen nichts über die Hypothese des Bauplans für Phase 2 mit Tafel-Abfragen; der Bericht hält das fest.
- Die Benchmarks verrotten nicht: Die CI baut sie und prüft die Gleichheit auf allen vier Systemen.
- Offen für später: Schreibmessung (Schreibhypothese), größere und schiefe Datensätze, Messung auf nacktem Linux.
