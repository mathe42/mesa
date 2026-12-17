# Messbericht S6 – erstes Leistungssignal

**Grobes Signal, kein Go/No-Go** (MVP-Konzept, Abschnitt 1, Punkt 5, und Abschnitt 9). Gemessen am 2026-12-17 nach ADR 0016. Jede Zahl in diesem Bericht stammt aus den erzeugten Dateien unter `benches/results/`: Die Tabellen in den Abschnitten 6 und 7 sind unveränderte Kopien von `summary.md`, abgeleitete Zahlen sind daraus berechnet.

## 1. Kurzfassung

Durchsatz und Latenz von Mesa über den Unix-Socket im Verhältnis zu PostgreSQL mit vorbereiteten Anweisungen über den Unix-Socket, gemessen unter Linux im Container. Werte über 1 bedeuten, dass Mesa schneller ist. Die letzte Spalte vergleicht mit `pgbench -M prepared` (libpq).

| Fall | Latenz 1 Client (criterion) | Durchsatz 1 Client | 4 Clients | 8 Clients | gegen pgbench, 1 / 4 / 8 Clients |
| --- | ---: | ---: | ---: | ---: | ---: |
| get_todo | 1.85 | 1.82 | 1.84 | 2.60 | 1.72 / 1.57 / 2.35 |
| open_todos_klein | 1.27 | 1.49 | 1.45 | 1.85 | 1.04 / 1.03 / 1.34 |
| open_todos_gross | 1.89 | 1.95 | 1.91 | 2.39 | 1.67 / 1.67 / 2.17 |

- Mesa über den Socket liegt in diesen Messungen beim **1.27- bis 2.60-fachen** von PostgreSQL mit dem Rust-Client und beim **1.03- bis 2.35-fachen** von pgbench.
- Die Lesehypothese des Bauplans (mindestens das Dreifache) ist damit **in keinem Fall erreicht**. Sie gilt aber für Phase 2 mit generiertem Code für die Tafel-Abfragen; dieses Signal entscheidet nichts.
- Ein großer Teil der Zeit über den Socket ist Transport: Im selben Prozess liefert Mesa `get_todo` in 0.91 µs, über den Socket in 64.00 µs (Abschnitt 7).
- Die Messung lief im Energieschema „Ausbalanciert“, in einer WSL2-VM auf einem Laptop (Abschnitt 9). Die absoluten Zahlen sind deshalb pessimistisch, die Verhältnisse nur grob.

## 2. Rechner

| | |
| --- | --- |
| Rechner | Laptop, AMD Ryzen 5 7535HS with Radeon Graphics         (6 Kerne, 12 Threads) |
| Arbeitsspeicher | 13 GB nutzbar (Angabe des Nutzers); die VM von Docker Desktop hat davon 6.4 GiB und 12 CPUs |
| Platte | NVMe Samsung MZAL8512HFLU (Angabe des Nutzers) |
| Betriebssystem | Microsoft Windows 11 Business 10.0.26300 |
| Energie | GUID des Energieschemas: 381b4222-f694-41f0-9685-ff5bb260df2e  (Ausbalanciert); 100 %, BatteryStatus 2 (2 = am Netz) |

**Energieschema:** Der Laptop hing am Netz, das Energieschema stand aber auf „Ausbalanciert“, nicht auf „Beste Leistung“ wie geplant. Der Nutzer hat bewusst so gestartet; gemessen wurde nicht in einem anderen Modus. Siehe Einschränkungen.

## 3. Versionen und Einstellungen

Die vollständigen Angaben stehen in `env.txt` der beiden Läufe; hier unverändert.

Linux (maßgeblich, Container):

```
Zeit (UTC): 2026-12-17T21:10:39Z
Commit: bffbabf46e90dbf5a139270429d176294dda5f47
Arbeitsbaum: sauber
System: Linux 8a7c98d5789d 6.18.58.1-microsoft-standard-WSL2 #1 SMP PREEMPT_DYNAMIC Tue Oct 27 00:24:11 UTC 2026 x86_64 GNU/Linux
CPU: AMD Ryzen 5 7535HS with Radeon Graphics (12 logische CPUs)
RAM: 6.4 GiB
OS: Debian GNU/Linux 13 (trixie)
rustc 1.98.1 (48a229cea 2026-09-01)
binary: rustc
commit-hash: 48a229ceaefd4985c50990b14116b6d856af0985
commit-date: 2026-09-01
host: x86_64-unknown-linux-gnu
release: 1.98.1
LLVM version: 22.1.8
Crates (Cargo.lock):
  heed 0.23.1
  lmdb-master-sys 0.2.6
  rusqlite 0.44.0
  libsqlite3-sys 0.41.0
  postgres 0.19.15
  tokio-postgres 0.7.19
  criterion 0.8.2
PostgreSQL-Einstellungen:
  server_version = 19.0 (Debian 19.0-2.pgdg13+1)
  fsync = on
  synchronous_commit = on
  shared_buffers = 128MB
  effective_cache_size = 4GB
  work_mem = 4MB
  jit = off
  plan_cache_mode = auto
  max_connections = 100
pgbench (PostgreSQL) 19.0 (Debian 19.0-2.pgdg13+1)
Image: mesa-bench:s6 sha256:5dcc2532954c3b020070341b5e4f2b144ea7d830feaa6de298f1902acc85cc13
Basis: postgres:19-trixie@sha256:ffa9a6909478743bc0d0ad74a0540bba05b2986730665aa4ad8b092ec0422553
Docker: Server 29.8.2, Kernel 6.18.58.1-microsoft-standard-WSL2
VM: 12 CPUs, 6923501568 Bytes RAM, Docker Desktop (containerized)
Host-CPU: AMD Ryzen 5 7535HS with Radeon Graphics         (6 Kerne, 12 Threads)
Host-OS: Microsoft Windows 11 Business 10.0.26300
Host-Energieschema: GUID des Energieschemas: 381b4222-f694-41f0-9685-ff5bb260df2e  (Ausbalanciert)
Host-Akku: 100 %, BatteryStatus 2 (2 = am Netz)
```

Windows (gesondert, ohne PostgreSQL):

```
Zeit (UTC): 2026-12-17T22:02:14Z
Commit: bffbabf46e90dbf5a139270429d176294dda5f47
Arbeitsbaum: NICHT sauber
?? benches/results/
System: MINGW64_NT-10.0-26300 LAPTOP-EEKGSNDP 3.6.9-b4195d69.x86_64 2026-06-06 17:49 UTC x86_64 Msys
CPU: AMD Ryzen 5 7535HS with Radeon Graphics         (6 Kerne, 12 Threads)
OS: Microsoft Windows 11 Business 10.0.26300
RAM: 13.3 GiB
Energieschema: GUID des Energieschemas: 381b4222-f694-41f0-9685-ff5bb260df2e  (Ausbalanciert)
Akku: 100 %, BatteryStatus 2 (2 = am Netz)
rustc 1.98.1 (48a229cea 2026-09-01)
binary: rustc
commit-hash: 48a229ceaefd4985c50990b14116b6d856af0985
commit-date: 2026-09-01
host: x86_64-pc-windows-msvc
release: 1.98.1
LLVM version: 22.1.8
Crates (Cargo.lock):
  heed 0.23.1
  lmdb-master-sys 0.2.6
  rusqlite 0.44.0
  libsqlite3-sys 0.41.0
  postgres 0.19.15
  tokio-postgres 0.7.19
  criterion 0.8.2
```

| System | Einstellungen |
| --- | --- |
| Mesa | `todo-server` aus `mesa build examples/todo --release` als eigener Prozess, LMDB mit synchronem Commit, Map 256 MiB; Client: der generierte `todo-client` |
| Mesa im Prozess | derselbe Dispatcher im Prozess des Benchmarks, auf einer Kopie des Speichers, mit Rahmen, ohne Socket |
| SQLite | rusqlite mit gebündeltem SQLite, im selben Prozess, WAL, `synchronous = FULL`, 64 MiB Cache, eine Verbindung je Client, vorbereitete Anweisungen |
| PostgreSQL | Einstellungen des Images unverändert (siehe `env.txt`), Unix-Socket, Crate `postgres`, vorbereitete Anweisungen, nach dem Laden `VACUUM ANALYZE` |

## 4. Messaufbau

- **Datensatz** (gleich für alle Systeme, deterministisch): 1 000 Listen, 990 davon mit je 100 Aufgaben und 10 mit je 1 000, zusammen 109 000 Aufgaben. Genau ein Viertel ist erledigt.
  - `open_todos_klein` liefert 75 Zeilen.
  - `open_todos_gross` liefert 500 Zeilen mit `truncated`.
  - `get_todo` liefert eine Zeile.
- **Abfragen:**
  - Jedes System liefert dieselbe Rust-Struktur mit eigenem `String`.
  - In SQL: Index `(list_id, done, created)` und `ORDER BY created LIMIT 501`, so wie Mesa für `truncated` eine Zeile mehr liest.
  - Die Schlüssel laufen in fester, gemischter Reihenfolge.
- **criterion:** ein Client, 3 s Aufwärmen, 5 s Messen; vorher jeder Schlüssel einmal auf jedem System.
- **bench-load:** 1, 4 und 8 Clients mit je eigener Verbindung, 5 s Aufwärmen, 10 s gezählt, Perzentile auf 1 % genau.
- **pgbench:** `-M prepared`, gleiche Clientzahlen und Zeiten.
  - Die Skripte holen den Schlüssel per Nummer aus `bench_keys_*`.
  - `postgres_keyed` führt dieselben Anweisungen mit dem Rust-Client aus.
- **Ablauf:**
  - 3 volle Läufe je Plattform; berichtet werden der Median und die Spannweite über die Läufe.
  - Linux: `bash benches/docker/linux.sh` (Container aus `benches/docker/Dockerfile`, gemessen wird der eingecheckte Stand).
  - Windows: `RUNS=3 bash benches/run.sh benches/results/2026-12-17-windows` in Git Bash.
- **Wiederholen:** mit denselben Befehlen. Ein neuer Ergebnisname verhindert das Überschreiben.

## 5. Gleichheitsprüfung und Pläne

Vor jeder Messung hat `bench-check` alle 109 000 Aufgaben und alle 1 000 Listen auf allen Systemen verglichen. Dazu kommen die Pläne von PostgreSQL für den ersten Schlüssel: Für die große Liste wählt der Planer einen Bitmap-Scan mit Sortierung, für `get_todo` den Primärschlüssel.

Linux:

```
SQLite 3.55.0
PostgreSQL 19.0 (Debian 19.0-2.pgdg13+1) on x86_64-pc-linux-gnu, compiled by gcc (Debian 14.2.0-19) 14.2.0, 64-bit
SELECT id, title, done, priority, due, created FROM todos WHERE id = $1
  Index Scan using todos_pkey on todos (actual rows=1.00 loops=1)
    Index Cond: (id = '-2171890704427927907'::bigint)
    Index Searches: 1
    Buffers: shared hit=3
  Planning:
    Buffers: shared hit=131
  Planning Time: 0.448 ms
  Execution Time: 0.035 ms
SELECT id, title, done, priority, due, created FROM todos WHERE list_id = $1 AND done = false ORDER BY created LIMIT 501
  Limit (actual rows=501.00 loops=1)
    Buffers: shared hit=581
    ->  Sort (actual rows=501.00 loops=1)
          Sort Key: created
          Sort Method: quicksort  Memory: 112kB
          Buffers: shared hit=581
          ->  Bitmap Heap Scan on todos (actual rows=750.00 loops=1)
                Recheck Cond: ((list_id = '2661236286391848492'::bigint) AND (NOT done))
                Heap Blocks: exact=569
                Buffers: shared hit=578
                ->  Bitmap Index Scan on todos_by_list (actual rows=750.00 loops=1)
                      Index Cond: ((list_id = '2661236286391848492'::bigint) AND (done = false))
                      Index Searches: 1
                      Buffers: shared hit=9
  Planning:
    Buffers: shared hit=15 read=4
  Planning Time: 0.202 ms
  Execution Time: 1.565 ms
ok: 110000 Aufrufe gleich auf Mesa (Socket), Mesa (im Prozess), SQLite, PostgreSQL (mesa-bench data v1 full: 990x100 + 10x1000, seed 0x5eed0016)
```

Windows:

```
SQLite 3.55.0
ok: 110000 Aufrufe gleich auf Mesa (Socket), Mesa (im Prozess), SQLite (mesa-bench data v1 full: 990x100 + 10x1000, seed 0x5eed0016)
```

## 6. Ergebnisse unter Linux (maßgeblich)

Unveränderte Kopie von `benches/results/2026-12-17-linux/summary.md`:

### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median und Spannweite über 3 Läufe, in µs.

| Fall | System | Median | Spannweite |
| --- | --- | ---: | ---: |
| get_todo | mesa_socket | 64.00 | 62.12 – 64.40 |
| get_todo | mesa_inproc | 0.91 | 0.91 – 0.95 |
| get_todo | sqlite | 3.78 | 3.68 – 3.90 |
| get_todo | postgres | 118.14 | 116.08 – 120.67 |
| open_todos_klein | mesa_socket | 175.91 | 171.26 – 177.84 |
| open_todos_klein | mesa_inproc | 52.67 | 50.82 – 54.71 |
| open_todos_klein | sqlite | 74.31 | 73.56 – 74.34 |
| open_todos_klein | postgres | 222.76 | 220.46 – 226.43 |
| open_todos_gross | mesa_socket | 476.58 | 469.84 – 490.94 |
| open_todos_gross | mesa_inproc | 317.33 | 314.29 – 333.73 |
| open_todos_gross | sqlite | 363.78 | 342.29 – 380.45 |
| open_todos_gross | postgres | 901.14 | 836.71 – 1077.41 |

Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):

| Fall | System | Verhältnis |
| --- | --- | ---: |
| get_todo | mesa_inproc | 0.01 |
| get_todo | sqlite | 0.06 |
| get_todo | postgres | 1.85 |
| open_todos_klein | mesa_inproc | 0.30 |
| open_todos_klein | sqlite | 0.42 |
| open_todos_klein | postgres | 1.27 |
| open_todos_gross | mesa_inproc | 0.67 |
| open_todos_gross | sqlite | 0.76 |
| open_todos_gross | postgres | 1.89 |

### Durchsatz und Perzentile (bench-load, pgbench)

Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. pgbench meldet keine Perzentile.

| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 14875 | 14171 – 16127 | 62.00 | 141.60 |
| get_todo | 1 | mesa_inproc | 895814 | 880891 – 907774 | 1.00 | 2.00 |
| get_todo | 1 | sqlite | 259516 | 256607 – 263769 | 3.64 | 5.36 |
| get_todo | 1 | postgres | 8167 | 7537 – 8234 | 117.21 | 198.61 |
| get_todo | 1 | postgres_keyed | 7617 | 7176 – 7780 | 125.67 | 206.68 |
| get_todo | 1 | pgbench | 8656 | 8593 – 9174 | – | – |
| get_todo | 4 | mesa_socket | 36163 | 34939 – 40592 | 105.06 | 202.60 |
| get_todo | 4 | mesa_inproc | 2676115 | 2598297 – 2730851 | 1.29 | 2.30 |
| get_todo | 4 | sqlite | 794062 | 752394 – 819856 | 2.59 | 81.92 |
| get_todo | 4 | postgres | 19621 | 18402 – 20947 | 202.60 | 262.42 |
| get_todo | 4 | postgres_keyed | 17662 | 16572 – 18495 | 221.58 | 326.64 |
| get_todo | 4 | pgbench | 23094 | 22727 – 23945 | – | – |
| get_todo | 8 | mesa_socket | 109810 | 108266 – 129636 | 54.48 | 198.61 |
| get_todo | 8 | mesa_inproc | 3580978 | 3499450 – 3946890 | 2.15 | 3.29 |
| get_todo | 8 | sqlite | 1506135 | 1424431 – 1563446 | 4.06 | 42.91 |
| get_todo | 8 | postgres | 42245 | 36468 – 46629 | 183.41 | 440.26 |
| get_todo | 8 | postgres_keyed | 41910 | 34618 – 42881 | 188.97 | 390.71 |
| get_todo | 8 | pgbench | 46636 | 46204 – 47424 | – | – |
| open_todos_klein | 1 | mesa_socket | 5610 | 5571 – 5757 | 171.07 | 278.57 |
| open_todos_klein | 1 | mesa_inproc | 19501 | 18362 – 19597 | 49.32 | 77.95 |
| open_todos_klein | 1 | sqlite | 12329 | 12320 – 12363 | 75.65 | 137.44 |
| open_todos_klein | 1 | postgres | 3765 | 3631 – 3886 | 249.69 | 431.59 |
| open_todos_klein | 1 | postgres_keyed | 4243 | 4223 – 4326 | 221.58 | 371.75 |
| open_todos_klein | 1 | pgbench | 5380 | 5149 – 5415 | – | – |
| open_todos_klein | 4 | mesa_socket | 14075 | 13947 – 16103 | 278.57 | 375.47 |
| open_todos_klein | 4 | mesa_inproc | 55178 | 53740 – 55957 | 67.81 | 124.42 |
| open_todos_klein | 4 | sqlite | 25494 | 23620 – 26304 | 137.44 | 333.21 |
| open_todos_klein | 4 | postgres | 9734 | 9069 – 10064 | 398.57 | 617.51 |
| open_todos_klein | 4 | postgres_keyed | 11430 | 11201 – 11716 | 339.91 | 476.74 |
| open_todos_klein | 4 | pgbench | 13629 | 13190 – 13876 | – | – |
| open_todos_klein | 8 | mesa_socket | 27428 | 24792 – 32338 | 289.88 | 611.39 |
| open_todos_klein | 8 | mesa_inproc | 86885 | 83365 – 90976 | 96.06 | 140.20 |
| open_todos_klein | 8 | sqlite | 19736 | 19304 – 20286 | 398.57 | 791.91 |
| open_todos_klein | 8 | postgres | 14793 | 13127 – 16264 | 542.58 | 815.90 |
| open_todos_klein | 8 | postgres_keyed | 17499 | 16250 – 17803 | 453.61 | 866.10 |
| open_todos_klein | 8 | pgbench | 20458 | 19033 – 21372 | – | – |
| open_todos_gross | 1 | mesa_socket | 2138 | 2070 – 2211 | 444.67 | 746.01 |
| open_todos_gross | 1 | mesa_inproc | 3164 | 3154 – 3326 | 298.66 | 449.11 |
| open_todos_gross | 1 | sqlite | 2793 | 2727 – 2804 | 346.74 | 486.33 |
| open_todos_gross | 1 | postgres | 1098 | 980 – 1116 | 824.06 | 1573.44 |
| open_todos_gross | 1 | postgres_keyed | 1150 | 1109 – 1170 | 815.90 | 1438.66 |
| open_todos_gross | 1 | pgbench | 1280 | 1257 – 1324 | – | – |
| open_todos_gross | 4 | mesa_socket | 5829 | 5770 – 6387 | 675.36 | 910.28 |
| open_todos_gross | 4 | mesa_inproc | 9659 | 9239 – 10061 | 390.71 | 564.61 |
| open_todos_gross | 4 | sqlite | 6290 | 6201 – 6501 | 599.34 | 1155.81 |
| open_todos_gross | 4 | postgres | 3056 | 2972 – 3153 | 1264.10 | 2058.39 |
| open_todos_gross | 4 | postgres_keyed | 3001 | 2881 – 3108 | 1251.58 | 2206.87 |
| open_todos_gross | 4 | pgbench | 3482 | 3012 – 3484 | – | – |
| open_todos_gross | 8 | mesa_socket | 8649 | 8167 – 9247 | 910.28 | 1453.04 |
| open_todos_gross | 8 | mesa_inproc | 13422 | 12274 – 13691 | 617.51 | 985.70 |
| open_todos_gross | 8 | sqlite | 7754 | 7710 – 8238 | 1046.34 | 1703.81 |
| open_todos_gross | 8 | postgres | 3624 | 2980 – 3782 | 2251.23 | 2858.46 |
| open_todos_gross | 8 | postgres_keyed | 3805 | 2963 – 3992 | 2141.97 | 2692.80 |
| open_todos_gross | 8 | pgbench | 3985 | 3030 – 4113 | – | – |

Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| get_todo | 1 | mesa_inproc | 0.02 |
| get_todo | 1 | sqlite | 0.06 |
| get_todo | 1 | postgres | 1.82 |
| get_todo | 1 | postgres_keyed | 1.95 |
| get_todo | 1 | pgbench | 1.72 |
| get_todo | 4 | mesa_inproc | 0.01 |
| get_todo | 4 | sqlite | 0.05 |
| get_todo | 4 | postgres | 1.84 |
| get_todo | 4 | postgres_keyed | 2.05 |
| get_todo | 4 | pgbench | 1.57 |
| get_todo | 8 | mesa_inproc | 0.03 |
| get_todo | 8 | sqlite | 0.07 |
| get_todo | 8 | postgres | 2.60 |
| get_todo | 8 | postgres_keyed | 2.62 |
| get_todo | 8 | pgbench | 2.35 |
| open_todos_klein | 1 | mesa_inproc | 0.29 |
| open_todos_klein | 1 | sqlite | 0.46 |
| open_todos_klein | 1 | postgres | 1.49 |
| open_todos_klein | 1 | postgres_keyed | 1.32 |
| open_todos_klein | 1 | pgbench | 1.04 |
| open_todos_klein | 4 | mesa_inproc | 0.26 |
| open_todos_klein | 4 | sqlite | 0.55 |
| open_todos_klein | 4 | postgres | 1.45 |
| open_todos_klein | 4 | postgres_keyed | 1.23 |
| open_todos_klein | 4 | pgbench | 1.03 |
| open_todos_klein | 8 | mesa_inproc | 0.32 |
| open_todos_klein | 8 | sqlite | 1.39 |
| open_todos_klein | 8 | postgres | 1.85 |
| open_todos_klein | 8 | postgres_keyed | 1.57 |
| open_todos_klein | 8 | pgbench | 1.34 |
| open_todos_gross | 1 | mesa_inproc | 0.68 |
| open_todos_gross | 1 | sqlite | 0.77 |
| open_todos_gross | 1 | postgres | 1.95 |
| open_todos_gross | 1 | postgres_keyed | 1.86 |
| open_todos_gross | 1 | pgbench | 1.67 |
| open_todos_gross | 4 | mesa_inproc | 0.60 |
| open_todos_gross | 4 | sqlite | 0.93 |
| open_todos_gross | 4 | postgres | 1.91 |
| open_todos_gross | 4 | postgres_keyed | 1.94 |
| open_todos_gross | 4 | pgbench | 1.67 |
| open_todos_gross | 8 | mesa_inproc | 0.64 |
| open_todos_gross | 8 | sqlite | 1.12 |
| open_todos_gross | 8 | postgres | 2.39 |
| open_todos_gross | 8 | postgres_keyed | 2.27 |
| open_todos_gross | 8 | pgbench | 2.17 |

## 7. Ergebnisse unter Windows (gesondert, ohne PostgreSQL)

Unveränderte Kopie von `benches/results/2026-12-17-windows/summary.md`. Alle drei Läufe sind vollständig durchgelaufen. Nur der letzte Schritt von `run.sh`, `bench-summary`, scheiterte unter Git Bash an den Pfaden: Git Bash wandelt in der kommagetrennten Liste nur den ersten Pfad um. Die Datei wurde danach mit demselben `bench-summary` aus den unveränderten Rohdaten der drei Läufe erzeugt; der Fehler ist in `run.sh` behoben.

### Latenz eines Clients (criterion)

Median von criterion je Lauf, darüber Median und Spannweite über 3 Läufe, in µs.

| Fall | System | Median | Spannweite |
| --- | --- | ---: | ---: |
| get_todo | mesa_socket | 22.50 | 19.67 – 23.98 |
| get_todo | mesa_inproc | 1.33 | 1.27 – 1.46 |
| get_todo | sqlite | 12.13 | 10.92 – 19.24 |
| open_todos_klein | mesa_socket | 101.39 | 93.06 – 101.39 |
| open_todos_klein | mesa_inproc | 62.27 | 58.78 – 75.98 |
| open_todos_klein | sqlite | 97.58 | 92.60 – 112.07 |
| open_todos_gross | mesa_socket | 375.49 | 372.10 – 392.81 |
| open_todos_gross | mesa_inproc | 312.66 | 311.06 – 316.89 |
| open_todos_gross | sqlite | 386.64 | 376.72 – 398.78 |

Latenz des Systems geteilt durch die von mesa_socket (> 1: Mesa schneller):

| Fall | System | Verhältnis |
| --- | --- | ---: |
| get_todo | mesa_inproc | 0.06 |
| get_todo | sqlite | 0.54 |
| open_todos_klein | mesa_inproc | 0.61 |
| open_todos_klein | sqlite | 0.96 |
| open_todos_gross | mesa_inproc | 0.83 |
| open_todos_gross | sqlite | 1.03 |

### Durchsatz und Perzentile (bench-load, pgbench)

Aufrufe/s: Median und Spannweite über die Läufe; p50 und p99 in µs: Median über die Läufe. pgbench meldet keine Perzentile.

| Fall | Clients | System | Aufrufe/s | Spannweite | p50 | p99 |
| --- | ---: | --- | ---: | ---: | ---: | ---: |
| get_todo | 1 | mesa_socket | 50346 | 40699 – 52372 | 18.42 | 40.02 |
| get_todo | 1 | mesa_inproc | 707086 | 702544 – 712435 | 1.31 | 2.21 |
| get_todo | 1 | sqlite | 52284 | 52229 – 87568 | 18.23 | 31.52 |
| get_todo | 4 | mesa_socket | 112230 | 111980 – 133362 | 34.13 | 50.81 |
| get_todo | 4 | mesa_inproc | 1686829 | 1607587 – 1917831 | 2.30 | 3.23 |
| get_todo | 4 | sqlite | 138937 | 136718 – 168428 | 26.61 | 60.78 |
| get_todo | 8 | mesa_socket | 178314 | 176342 – 180743 | 43.33 | 63.88 |
| get_todo | 8 | mesa_inproc | 2650106 | 2010986 – 2854870 | 2.92 | 4.14 |
| get_todo | 8 | sqlite | 260524 | 248841 – 265529 | 28.25 | 85.25 |
| open_todos_klein | 1 | mesa_socket | 9045 | 7156 – 10059 | 99.96 | 235.22 |
| open_todos_klein | 1 | mesa_inproc | 15966 | 13157 – 16415 | 58.99 | 129.47 |
| open_todos_klein | 1 | sqlite | 8747 | 8616 – 10148 | 111.52 | 178.02 |
| open_todos_klein | 4 | mesa_socket | 29077 | 28010 – 30639 | 134.73 | 219.39 |
| open_todos_klein | 4 | mesa_inproc | 45749 | 30897 – 54801 | 87.83 | 119.57 |
| open_todos_klein | 4 | sqlite | 20084 | 19438 – 22146 | 196.64 | 313.90 |
| open_todos_klein | 8 | mesa_socket | 41749 | 40525 – 44375 | 190.86 | 254.71 |
| open_todos_klein | 8 | mesa_inproc | 69085 | 46435 – 73997 | 116.05 | 161.16 |
| open_todos_klein | 8 | sqlite | 22091 | 21594 – 22245 | 353.71 | 629.92 |
| open_todos_gross | 1 | mesa_socket | 2578 | 2464 – 2705 | 360.82 | 702.78 |
| open_todos_gross | 1 | mesa_inproc | 3172 | 2788 – 3216 | 304.67 | 462.72 |
| open_todos_gross | 1 | sqlite | 2503 | 2346 – 2551 | 390.71 | 617.51 |
| open_todos_gross | 4 | mesa_socket | 6517 | 5980 – 7736 | 593.41 | 956.71 |
| open_todos_gross | 4 | mesa_inproc | 7503 | 7041 – 9080 | 526.62 | 768.62 |
| open_todos_gross | 4 | sqlite | 5390 | 5354 – 6206 | 799.83 | 975.94 |
| open_todos_gross | 8 | mesa_socket | 9944 | 9282 – 10232 | 784.07 | 1202.74 |
| open_todos_gross | 8 | mesa_inproc | 11315 | 10850 – 12794 | 702.78 | 1088.83 |
| open_todos_gross | 8 | sqlite | 7332 | 7205 – 7361 | 1144.37 | 1368.83 |

Durchsatz von mesa_socket geteilt durch den des Systems (> 1: Mesa schneller):

| Fall | Clients | System | Verhältnis |
| --- | ---: | --- | ---: |
| get_todo | 1 | mesa_inproc | 0.07 |
| get_todo | 1 | sqlite | 0.96 |
| get_todo | 4 | mesa_inproc | 0.07 |
| get_todo | 4 | sqlite | 0.81 |
| get_todo | 8 | mesa_inproc | 0.07 |
| get_todo | 8 | sqlite | 0.68 |
| open_todos_klein | 1 | mesa_inproc | 0.57 |
| open_todos_klein | 1 | sqlite | 1.03 |
| open_todos_klein | 4 | mesa_inproc | 0.64 |
| open_todos_klein | 4 | sqlite | 1.45 |
| open_todos_klein | 8 | mesa_inproc | 0.60 |
| open_todos_klein | 8 | sqlite | 1.89 |
| open_todos_gross | 1 | mesa_inproc | 0.81 |
| open_todos_gross | 1 | sqlite | 1.03 |
| open_todos_gross | 4 | mesa_inproc | 0.87 |
| open_todos_gross | 4 | sqlite | 1.21 |
| open_todos_gross | 8 | mesa_inproc | 0.88 |
| open_todos_gross | 8 | sqlite | 1.36 |

### Anteil des Sockets

Latenz eines Clients (Median, criterion), Mesa über den Socket und im selben Prozess:

| Plattform | Fall | mesa_socket (µs) | mesa_inproc (µs) | Differenz (µs) |
| --- | --- | ---: | ---: | ---: |
| Linux (Container) | get_todo | 64.00 | 0.91 | 63.09 |
| Linux (Container) | open_todos_klein | 175.91 | 52.67 | 123.24 |
| Linux (Container) | open_todos_gross | 476.58 | 317.33 | 159.25 |
| Windows | get_todo | 22.50 | 1.33 | 21.17 |
| Windows | open_todos_klein | 101.39 | 62.27 | 39.12 |
| Windows | open_todos_gross | 375.49 | 312.66 | 62.83 |

## 8. Gegenprobe mit pgbench

Dieselben Anweisungen (Schlüssel per Nummer) mit dem Rust-Client (`postgres_keyed`) und mit libpq (`pgbench -M prepared`), Durchsatz in Aufrufen/s, Median über 3 Läufe:

| Fall | Clients | postgres_keyed (Rust) | pgbench (libpq) | Rust / libpq |
| --- | ---: | ---: | ---: | ---: |
| get_todo | 1 | 7617 | 8656 | 0.88 |
| get_todo | 4 | 17662 | 23094 | 0.76 |
| get_todo | 8 | 41910 | 46636 | 0.90 |
| open_todos_klein | 1 | 4243 | 5380 | 0.79 |
| open_todos_klein | 4 | 11430 | 13629 | 0.84 |
| open_todos_klein | 8 | 17499 | 20458 | 0.86 |
| open_todos_gross | 1 | 1150 | 1280 | 0.90 |
| open_todos_gross | 4 | 3001 | 3482 | 0.86 |
| open_todos_gross | 8 | 3805 | 3985 | 0.95 |

Der Rust-Client erreicht 0.76 bis 0.95 des Durchsatzes von libpq. Die Spalte „gegen pgbench“ der Kurzfassung ist deshalb die vorsichtigere Lesart des Verhältnisses zu PostgreSQL. pgbench enthält aber eine zusätzliche Schlüsselsuche je Aufruf.

## 9. Einschränkungen

- **WSL2-VM (ADR 0016, B9):** Alle drei Systeme laufen in derselben virtuellen Maschine von Docker Desktop.
  - Ein Aufruf über einen Unix-Socket kostet dort viel. Mesa braucht für `get_todo` über den Socket mit einem Client im Median 62.00 µs (p50 aus bench-load), mit acht Clients 54.48 µs.
  - Dass die Latenz mit mehr Last sinkt, deutet auf Aufwachzeiten schlafender Kerne in der VM hin, nicht auf Arbeit in Mesa.
  - Das trifft Mesa und PostgreSQL gleichermaßen, drückt aber das Verhältnis zwischen beiden in Richtung 1.
  - Auf nacktem Linux sind deutlich andere absolute Zahlen zu erwarten.
- **Energieschema „Ausbalanciert“:** Am Netz, aber nicht „Beste Leistung“. Taktabsenkung und tiefe Schlafzustände verstärken den vorigen Punkt. Die absoluten Zahlen sind eher zu schlecht; wie stark die Verhältnisse betroffen sind, ist nicht gemessen.
- **Laptop:** 6 Kerne mit 12 Threads. Client und Server teilen sich die CPU; mit 8 Clients über den Socket laufen 16 aktive Threads. Temperatur und Turbo schwanken. Die Spannweiten über 3 Läufe zeigen die Streuung, mehr nicht.
- **Kleiner Datensatz im Arbeitsspeicher:** Gemessen wird der CPU- und IPC-Pfad, keine Ein- und Ausgabe, keine schiefe Verteilung und keine großen Datenmengen.
- **Clients von PostgreSQL:** Der synchrone Rust-Client kostet gegenüber libpq etwas (Abschnitt 8).
- **Pläne von PostgreSQL:** Der Planer wählt sie selbst, ohne Hinweise; für `open_todos` einen Bitmap-Scan mit Sortierung (Abschnitt 5).
- **SQLite unter Windows:** SQLite zahlt dort je Anweisung Dateisperren (ADR 0016, B9). Die Windows-Zahlen von SQLite sind nicht auf Linux übertragbar.
- **Nur Lesen:** Schreiben (die Schreibhypothese des Bauplans) ist nicht gemessen.
- **Kein Go/No-Go:** Die Hypothesen des Bauplans gelten für Phase 2 mit den Abfragen von Tafel.

## 10. Bewertung

- **Mesa gegen PostgreSQL:** Über den Socket ist Mesa in allen gemessenen Fällen schneller als PostgreSQL, um den Faktor 1.27 bis 2.60, gegen libpq 1.03 bis 2.35. Das Dreifache der Lesehypothese wird nicht erreicht.
- **Woran es liegt:** Bei `get_todo` liegt der Großteil der Zeit im Transport, nicht in der Abfrage. Im selben Prozess braucht Mesa unter Linux 0.91 µs, über den Socket 64.00 µs. Das ist das Risiko „Prozesswechsel bestimmt die Latenz“ aus dem Bauplan, hier durch die VM noch verstärkt.
- **Bei vielen Zeilen** (`open_todos_gross`) dominiert die Arbeit je Zeile. Mesa liest dabei jede Zeile über den Index aus der Tabelle und dekodiert sie ganz. Im selben Prozess braucht Mesa unter Linux 317.33 µs, SQLite 363.78 µs; der Socket kommt bei Mesa mit 159.25 µs hinzu.
- **Folgerung für später:** Messungen auf nacktem Linux mit Energieschema „Höchstleistung“; Kosten je Zeile (Dekodieren, Indexzugriff) und je Aufruf (Transport) getrennt verfolgen.

## 11. Rohdaten

`benches/results/2026-12-17-linux/` und `benches/results/2026-12-17-windows/` enthalten:

- `env.txt` und `check.txt`;
- je Lauf `runN/`:
  - `criterion.txt` (Konsole von criterion);
  - `criterion/<fall>/<system>/new/estimates.json`;
  - `load.tsv` (bench-load);
  - unter Linux zusätzlich `pgbench.tsv` und `pgbench.txt`;
- `summary.md`, erzeugt mit `bench-summary`.
