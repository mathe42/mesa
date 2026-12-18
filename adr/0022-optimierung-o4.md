# 0022 – Etappe O4: Transport über gemeinsamen Speicher (`mesa-shm`)

**Status:** Entwurf (Plan mit den Empfehlungen E1–E11 freigegeben am 2026-12-18; im Bau)  
**Datum:** 2026-12-18  
**Bezug:** MVP-Konzept 0.3, Abschnitte 6, 10 und 11; ADR 0004, 0011, 0013, 0017, 0019 und 0021; `spec/protocol.md`, Abschnitt 7

## Problem

Nach O2c dauert `get_todo` über den Socket mit aktivem Warten unter Windows etwa 5,2 µs (p50, 1 Client) bei 10,9 µs CPU je Aufruf. Im Prozess sind es 1,4 µs. Der Transport ist damit der größte Posten.

Vormessung mit einer Wegwerf-Sonde (Scratchpad, zwei Prozesse, 3 abwechselnde Läufe, p50):

| Antwort | Socket, aktives Warten | gemeinsamer Speicher, atomare Kopien |
| --- | ---: | ---: |
| 78 B, Windows | 3,6–6,1 µs, CPU 8–13 µs | 0,2 µs, CPU 0,4–0,7 µs |
| 6 000 B, Windows | 4,2–5,6 µs | 1,1 µs |
| 40 000 B, Windows | 6,5–6,7 µs | 4,7–4,8 µs |
| 78 B, Linux-Container | 4,6–5,9 µs | 0,13–0,20 µs |

Wecken über ein Byte auf dem Socket, wenn die Gegenseite schläft: unter Windows 7–9 µs, im Linux-Container 43–47 µs. Unter Windows kam beim Schließen eines `AF_UNIX`-Sockets in etwa 70 Läufen dreimal kein Ende der Verbindung an (vgl. ADR 0014, B1).

## Optionen

1. **iceoryx2:** fertige IPC über gemeinsamen Speicher mit Request-Response. Gebaut für kooperierende Prozesse: Der Empfänger liest direkt im gemeinsamen Speicher, gegen TOCTOU müssten wir trotzdem kopieren. Windows nur Tier 2 mit eingeschränkten Sicherheitsfunktionen, großer eigener Abhängigkeitsbaum, eigene Dienstsuche und Aufräumlogik.
2. **Eigene schmale Crate `mesa-shm`** als zweite gekapselte Stelle mit `unsafe`, nach dem Muster von `mesa-lmdb` (ADR 0019).

## Entscheidung

Option 2, mit den freigegebenen Empfehlungen:

- **E1 – `mesa-shm`** ist neben `mesa-lmdb` die einzige Crate mit `unsafe`. `unsafe` steht nur beim Abbilden und Freigeben des Segments und in den Aufrufen der Windows-API. Lints: `unsafe_op_in_unsafe_fn`, `clippy::undocumented_unsafe_blocks` und `clippy::multiple_unsafe_ops_per_block` auf `deny`. Nach außen nur sichere Funktionen. Die ganze Logik des Postfachs ist sicherer Code über `&[AtomicU64]`.
- **E2 – Abhängigkeiten:**
  - `rustix` 1.1 direkt, nur unter Linux, Features `fs`, `mm`, `net`: `memfd_create`, Siegel, `mmap`, `SCM_RIGHTS`.
  - `windows-sys` 0.61 direkt, nur unter Windows: Sektion, Abbildung, Zugriffsliste.
  - Beide stehen schon im `Cargo.lock` (über `tempfile` und `uds_windows`); keine neue Crate im Graph.
  - `loom` 0.7 nur als dev-dependency unter `cfg(loom)`, für den Weckablauf.
  - Kein `memmap2`: Es deckt eine Sektion der Auslagerungsdatei unter Windows nicht ab, und `unsafe` bliebe trotzdem.
- **E3 – Postfach statt Ring:** je Verbindung ein Segment mit einem Anfrage- (64 KiB) und einem Antwortplatz (256 KiB). Der Client schickt ohnehin einen Aufruf zur Zeit. Größere Rahmen gehen angekündigt über den Socket.
- **E4 – Wecken über den Socket:** aktiv warten mit dem bisherigen Budget, dann Merker „schläft“ und am Socket blockieren, mit Zeitlimit; die Gegenseite schickt ein Byte `00`. Kein Futex und kein Event; `WaitOnAddress` wirkt nur in einem Prozess. Futex oder Event erst, wenn O6 auf nacktem Linux es rechtfertigt.
- **E5 – Aufbau:** Handshake `MSHM` als Ergänzung in `spec/protocol.md`, Abschnitt 7. Die Protokollversion bleibt 1; Rahmen, Methoden-IDs und Nutzlasten ändern sich nicht. Der Client wählt den Weg ausdrücklich mit `ShmExchange`; es gibt keinen Rückfall auf den reinen Socket.
- **E6 – Kopien:** beide Seiten kopieren wortweise über atomare Zugriffe. Eine gewöhnliche Kopie im Client (ein `unsafe`, bei 40 KB etwa 0,9 µs schneller) nur, wenn die Abnahme sonst verfehlt wird. Kein Leihen direkt aus dem Segment.
- **E7 – Benennung unter Windows:** zufälliger Name im Namensraum `Local\`, Zugriffsliste nur für den Benutzer des Servers, Abbruch bei einem schon vorhandenen Namen. Unter Linux ein namenloses, versiegeltes `memfd` über `SCM_RIGHTS`.
- **E8 – Kein iceoryx2.**
- **E9 – Aktives Warten** wie bisher je Verbindung mit dem Budget aus `--spin-us` bzw. `with_spin`. Begrenzung und anpassendes Budget folgen in O5.
- **E10 – Feindlicher Schreiber** als Test mit proptest und einem Thread, der zufällige Wörter in das Segment schreibt, auf dem stabilen Kanal; Miri für die Logik des Postfachs, Loom für den Weckablauf, AddressSanitizer in der CI.
- **E11 – CPU von PostgreSQL:** `bench-load` zählt die CPU-Zeit der Backends über `pg_backend_pid()` und `/proc` mit.

**Sicherheit gegen einen feindlichen oder abgestürzten Client:**
- Der Server legt das Segment an und bestimmt seine Größe; der Client kann es nicht verkleinern (versiegeltes `memfd`, Sektion fester Größe).
- Der Server sieht das Segment nur als `&[AtomicU64]`. Er liest nur `req_seq`, `req_len` und die Merker, prüft `req_len` gegen den Platz und kopiert den Rahmen in eigenen Speicher, bevor er ihn prüft. Seine eigenen Felder liest er nie zurück.
- Er wartet auf den Client nur im Leerlauf, mit Zeitlimit. Weckbytes schreibt er nicht blockierend. Rahmen über den Socket haben ein Zeitlimit für Lesen und Schreiben.
- Jede Verbindung hat ihr eigenes Segment.

## Begründung

- Die Sonde zeigt eine Größenordnung weniger Latenz und CPU als der Socket bei kleinen Antworten, ohne dass sich ein Format ändert.
- Wecken über den Socket braucht keine weitere Systemschnittstelle und meldet zugleich das Ende des Gegenübers. Im Container war ein Futex schon in O1 nicht schneller als der Socket.
- Atomare Zugriffe machen das Lesen fremden Speichers auch dann wohldefiniert, wenn der Client gleichzeitig schreibt. Der Preis ist bei 40 KB etwa 0,9 µs.

## Abnahme (vorab festgelegt)

Befehle (CI-Job `instructions`):
- neu `kanal_get_todo` ≤ `im_prozess_get_todo` + 400, `kanal_leer` ≤ `leer_im_prozess` + 300;
- alle bisherigen Reihen ≤ Grundlinie + 3 %.

A/B unter Windows (`ab.sh`, 3 Läufe; `mesa_shm` neu gegen `mesa_socket` alt):
- `get_todo`, 1 Client: p50 ≤ 0,35 ×, Durchsatz ≥ 2,5 ×, CPU je Aufruf ≤ 0,5 × Socket;
- `open_todos_klein` p50 ≤ 0,85 ×, `open_todos_gross` p50 ≤ 0,95 × Socket;
- 4 und 8 Clients: Durchsatz ≥ Socket, p99 ≤ 2 × Socket;
- `mesa_socket` und `mesa_socket_nospin` neu ≥ 0,95 × alt.

Linux-Container: `get_todo` über den gemeinsamen Speicher ≤ 0,35 × Socket, als Vergleichswert.

Robustheit: Absturz-, Feind- und Differentialtests grün, Miri und Loom grün, kein Hänger in 100 Auf- und Abbauten unter Windows.

## Folgen

- Neue Crate `crates/mesa-shm`. `mesa-runtime` und `mesa-client` hängen von ihr ab und bleiben ohne `unsafe`.
- Der Nachweistest der Serverabhängigkeiten erlaubt `mesa-shm`.
- Der generierte Client exportiert zusätzlich `ShmExchange`; der Schnappschuss ändert sich über `MESA_BLESS`.
- macOS und die BSDs bleiben beim Socket (kein `memfd`).
- Rollen unter Windows bleiben offen wie in ADR 0011: Prozesse desselben Benutzers könnten die Sektion öffnen, können aber auch den Server selbst lesen.
