# 0017 – Optimierungsphase, Etappe O1: Messbasis und schlanker Socketpfad

**Status:** Entwurf (Plan freigegeben am 2026-12-18; E2, E3, E6 und E9 entschieden, E1, E4 und E5 offen; O1 gebaut und gemessen, Befunde B1–B5 warten auf Bestätigung)  
**Datum:** 2026-12-18  
**Bezug:** MVP-Konzept 0.3, Abschnitte 10 und 11; Bauplan v0.13, „Was die Schicht kostet“ und „Transporte“ (nur gelesen); ADR 0004, 0011, 0014 und 0016

## Problem

Nach dem MVP beginnt die Optimierungsphase. Das Ziel des Nutzers ist das 25-Fache von PostgreSQL in jeder Messgröße des S6-Benchmarks. Heute liegt Mesa beim 1,3- bis 2,6-Fachen.

Die Vormessung vom 2026-12-18 im Scratchpad (Linux-Container und Windows, nicht eingecheckt) zeigt:

- **`get_todo` über den Socket ist fast nur Aufwecken von Threads.** Im Container dauert ein blockierendes Hin und Zurück über den Unix-Socket im Median rund 98 µs. Mesa selbst braucht im Prozess etwa 1 bis 2 µs.
  - Weniger Systemaufrufe sparen nur etwa 15 %.
  - Ein Ringpuffer mit Futex ist genauso langsam wie der Socket.
  - Aktives Warten am Socket bringt das Hin und Zurück auf rund 5 µs, unter Windows auf rund 6 µs statt 47 bis 51 µs.
- **`get_todo` im Prozess braucht etwa 8 200 Befehle.** Davon entfallen etwa 23 % auf das Kodieren der Parameter und der Antwort und etwa 24 % auf den Client mit einer doppelten Kopie der Nutzlast.
- **`open_todos` mit 500 Zeilen:** Den größten Teil kostet das Holen jeder Zeile über einen zufälligen LMDB-Zugriff. Dazu kommen das Dekodieren und Kodieren. Das Holen ist eine Frage des Speicherlayouts und gehört nicht zu O1.

O1 schafft deshalb die Messbasis und nimmt den Socketpfad und die Kopien heraus, ohne ein Format zu ändern.

## Optionen

1. **Nur Messbasis:** Das bringt keinen Gewinn und verschiebt alles.
2. **Messbasis, schlanker Socketpfad und begrenztes aktives Warten:** Kleine Änderungen in Laufzeit, Client und Generat. Kein Rahmen-, Nutzlast- oder Speicherformat ändert sich.
3. **Gleich ein Transport über gemeinsamen Speicher:** Er braucht `unsafe` (E4, offen) und wäre ohne Messbasis nicht zu bewerten.

## Entscheidung

Option 2. Im Einzelnen:

1. **Messbasis in `benches/`:**
   - `bench-stages` misst die Reihen des Bauplans getrennt: leerer Aufruf (unbekannte Methoden-ID), direkte Ausführung der generierten Funktion, im Prozess mit Rahmen und über den Socket.
   - `bench-load` misst zusätzlich die CPU-Zeit je Aufruf: Client- und Serverprozess zusammen, über die Zeitwerte des Systems. Unter Linux kommen sie aus `/proc/<pid>/stat`, unter Windows aus `Get-Process` (`TotalProcessorTime`). Ohne neue Crate und ohne `unsafe`.
   - `env.txt` hält wie in S6 Energieschema, Netzbetrieb und zusätzlich die Grundlast fest.
   - `bench-compare` vergleicht zwei Ergebnisse.
2. **Maßgeblich für O1 ist Windows**, lokal auf dem Laptop. Verglichen werden der alte Stand (85825c8) und der neue im A/B-Wechsel, in derselben Sitzung, mit 3 Läufen. Gemessen werden Mesa im Prozess, Mesa über den Socket mit und ohne aktives Warten, und SQLite als feste Vergleichsgröße.
   - PostgreSQL wird in O1 nicht gemessen.
   - Gemessen wird im aktuellen Zustand des Rechners, ohne auf ruhige Bedingungen zu warten; Last und Energieschema stehen in `env.txt`.
   - **Die Zahlen von O1 sind nur Vergleichswerte zwischen altem und neuem Stand, keine Aussage im Sinne des 25×-Ziels.** Die exakte, maßgebliche Messung folgt am Ende der Optimierungsphase.
   - Die Container-Skripte aus S6 bleiben unverändert und lauffähig.
3. **Befehlszahlen** gibt es unter Windows nicht. Sie kommen aus der CI unter Linux (Valgrind/cachegrind, nur im Runner installiert) und werden mit einer Grundlinie unter `benches/baseline/` verglichen.
   - Die Grundlinie wird nur in eigenen, begründeten Commits und nur mit Freigabe des Nutzers geändert (E9).
4. **Antworten werden direkt in einen Rahmenpuffer kodiert:** Kopf reservieren, Nutzlast mit postcard anhängen, Länge nachtragen. `Service::run_query` schreibt den ganzen Antwortrahmen in einen Puffer des Aufrufers. Der Verbindungsthread benutzt den Puffer für jeden Aufruf wieder.
5. **Der Server liest gepuffert.** Ein Lesepuffer je Verbindung nimmt auf, was der Socket liefert. Kopf und Nutzlast kosten so im Normalfall einen Systemaufruf statt zwei. Mehrere Rahmen in einem Lesevorgang (Pipelining) bleiben erlaubt. Jede Antwort geht mit einem Schreibaufruf hinaus.
6. **Der Client kopiert die Nutzlast nicht mehr.** Er baut die Anfrage in einem Puffer und liest die Antwort in einem Lesevorgang. Er dekodiert aus dem Antwortrahmen, ohne die Nutzlast vorher zu kopieren.
7. **Das Generat verschiebt in der Projektion** ein Feld aus der gelesenen Zeile, statt es zu klonen, wenn die Projektion es genau einmal nimmt.
8. **Begrenztes aktives Warten (E3):**
   - Server und Client lesen und schreiben im nicht blockierenden Modus. Kommt nichts, fragen sie bis zu einem Budget erneut nach und blockieren erst danach.
   - Standard 50 µs, einstellbar; 0 schaltet es ab. Server: `--spin-us`. Client: `SocketExchange::with_spin`.
   - Schadet es bei 8 Clients (Durchsatz unter dem alten Stand oder p99 über dem Doppelten), bleibt es standardmäßig aus.
   - Die CPU-Zeit je Aufruf steht immer im Bericht.

Keine neuen Crates (E6).

## Begründung

- Die Gewinne in O1 hängen an keinem endgültigen Format (Konzept, Abschnitt 11). Rahmenkopf, Nutzlast in postcard 1.x, Methoden-IDs, Vorgangs-ID und Speicherlayout bleiben bytegleich. Das prüfen bestehende Golden-Tests und neue Eigenschaftstests.
- Das aktive Warten trifft genau die gemessene Ursache, das Aufwecken. Das Budget begrenzt den CPU-Verbrauch auf höchstens 50 µs je Wartevorgang. Danach schläft der Thread wie bisher.
- Windows als Maßstab für O1 ist eine Vorgabe des Nutzers. Für Aussagen gegen PostgreSQL bleibt Linux maßgeblich (ADR 0016); E1 entscheidet vor O6, wo.

## Befunde beim Bau

- **B1 – Lesepuffer und `LimitExceeded`:** Der Server liest, was der Socket liefert, in seinen Lesepuffer fester Größe. Dabei kann ein Teil einer zu großen Nutzlast schon im Puffer liegen, wenn der Kopf geprüft wird. Der Puffer wächst dafür nie, und nichts davon wird dekodiert. Danach gilt der bisherige Ablauf: antworten, Schreibseite schließen, den Rest begrenzt ablesen (ADR 0014, B1).
- **B2 – Ort der Warte-Hilfe:** Lesen und Schreiben mit begrenztem Warten braucht der Server wie der Client. Die Hilfe liegt in `mesa-proto` (Modul `stream`), weil beide davon abhängen. Sie kennt nur `Read`/`Write` und einen Schalter für den nicht blockierenden Modus, keinen Socket.
- **B3 – Einstellung des Budgets:** Im MVP gibt es das Budget nur auf der Kommandozeile des Servers (`--spin-us`) und im Client-Konstruktor. Ein Schlüssel `[server] spin_us` in `mesa.toml` folgt mit `max_request` (ADR 0014, Nr. 4).

- **B4 – Byteweises Anhängen in postcard:** `postcard::to_extend` hängt jedes Byte einzeln an. Im nachgestellten CI-Job war der leere Aufruf im Prozess damit teurer als vorher (1 780 statt 1 285 Befehle). Eine eigene, eingebettete Flavor hängt Bytefolgen am Stück an; `Dispatcher::exchange` belegt den Antwortpuffer vor. Danach: 1 294 Befehle.
- **B5 – Aktives Warten kostet bei langen Aufrufen CPU:** Bei `open_todos` wartet der Client während der Arbeit des Servers bis zu 50 µs aktiv, bevor er blockiert. Die CPU-Zeit je Aufruf steigt dadurch bei `open_todos_klein` mit 1 Client von etwa 151 auf etwa 252 µs. Bei `get_todo` sinkt sie dagegen, weil das teure Aufwecken entfällt. Ein Budget, das sich an der gemessenen Dauer der Aufrufe ausrichtet, wäre ein Thema für O4/O5.

## Ergebnis

A/B-Vergleich unter Windows am 2026-12-18:
- Alter Stand 85825c8 gegen neu ac93afb.
- Mit `benches/ab.sh`, 3 abwechselnde Läufe in einer Sitzung, criterion mit 2 s/4 s, `bench-load` mit 3 s/6 s.
- Energieschema „Ausbalanciert“, am Netz, Grundlast 0–44 %.
- Rohdaten und Tabellen liegen in `benches/results/2026-12-18-o1-windows/`, der Vergleich in `compare.md`.
- **Nur Vergleichswerte, keine Aussage zum 25×-Ziel.** Die unveränderte Vergleichsgröße SQLite schwankte zwischen den Seiten zwischen 0,64 und 1,79. So groß ist die Drift der Sitzung.

| Messgröße | alt | neu |
| --- | ---: | ---: |
| `get_todo` Socket, Latenz criterion | 48,7 µs | 9,6 µs (aktives Warten) |
| `get_todo` im Prozess, Latenz criterion | 3,0 µs | 1,5 µs |
| `get_todo` Socket, 1 / 4 / 8 Clients, Aufrufe/s | 20 660 / 69 188 / 119 294 | 81 369 / 365 599 / 479 804 |
| `get_todo` Socket, CPU je Aufruf (1 Client) | 51 µs | 22 µs |
| `get_todo` Socket ohne aktives Warten, p50 1 Client | 46,5 µs | 41,2 µs |
| `open_todos_gross` Socket, Latenz criterion | 747 µs | 604 µs |

Abnahme:

| Kriterium | Ergebnis |
| --- | --- |
| Socket-p50 mit aktivem Warten ≤ 20 % der blockierenden Variante | **verfehlt:** 24,8 % (10,2 gegen 41,2 µs) |
| ohne aktives Warten ≥ 10 % besser | **erfüllt:** 0,89 |
| 8 Clients: Durchsatz ≥ alt, p99 ≤ 2× alt | **erfüllt** in allen drei Fällen; das aktive Warten bleibt standardmäßig an (E3) |
| `open_todos_gross` Socket ≥ 5 % besser | **erfüllt:** 1,31; die Drift von SQLite liegt in derselben Größe |

Befehle je Aufruf: Valgrind, kleiner Datensatz, CI-Job lokal in `ubuntu:24.04` nachgestellt. Maßgeblich ist der CI-Lauf nach dem Push.

| Reihe | alt | neu |
| --- | ---: | ---: |
| `im_prozess_get_todo` | 8 243 | 5 705 (−31 %) |
| `im_prozess_open_todos_klein` | 32 359 | 27 575 (−15 %) |
| `im_prozess_open_todos_gross` | 2 148 444 | 2 004 103 (−6,7 %, verlangt −8 %: **verfehlt**) |
| `leer_im_prozess` | 1 285 | 1 294 |

Die Zahl der Systemaufrufe je Aufruf (verlangt: 2 statt 3 auf jeder Seite) folgt aus dem Code und ist nicht gemessen; unter Windows gibt es dafür kein Werkzeug im Repo.

## Folgen

- `Service::run_query` und die Bausteine `service::query_one` und `query_seq` bekommen einen Ausgabepuffer. Generat und handgeschriebene Tests passen sich an; der Schnappschuss `tests/gen/todo` ändert sich über `MESA_BLESS`.
- `serve` und `serve_connection` nehmen das Budget des aktiven Wartens. `ServerConfig` erhält das Feld `spin`.
- Der Differentialtest über den Socket läuft mit und ohne aktives Warten auf beiden Seiten.
- Offen für spätere Etappen: Zeilen- und Kodierpfad ohne serde (O2), abdeckender Index mit Formatversion 2 (O3, E5), Transport über gemeinsamen Speicher (O4, E4), mehrere Clients (O5), maßgebliche Messung auf nacktem Linux (O6, E1).
