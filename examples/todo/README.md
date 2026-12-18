# TODO-App

Die Beispielanwendung des MVP (Konzept, Abschnitt 4): `todo.mesa` mit `mesa.toml`, daraus erzeugt `mesa build` den Server `todo-server` und den Client `todo-client`. Darauf bauen zwei Anwendungen auf:

- `todo-cli/` – die Kommandozeile `todo` (Konzept 4.3),
- `todo-web/` – die HTTP-Brücke `todo-web` mit `index.html` (Konzept 4.4).

Die Anwendungen bilden einen eigenen Cargo-Workspace, weil sie vom Generat unter `target/mesa/todo` abhängen (ADR 0015). Cargo läuft deshalb in diesem Verzeichnis, nicht in der Repo-Wurzel.

## Bauen

In der Repo-Wurzel:

```
cargo run -p mesa-cli -- build examples/todo
cd examples/todo
cargo build
```

Danach liegen `todo-server`, `todo` und `todo-web` in `target/debug/` der Repo-Wurzel (unter Windows mit `.exe`).

## Ausprobieren

Alle Befehle in `examples/todo`. Der Server legt seine Daten in `./data` und seinen Socket in `./run/todo.sock` an (aus `mesa.toml`, relativ zum Arbeitsverzeichnis). Unter Windows legt LMDB die Datei gleich in voller Größe an, deshalb hier `--map-size 64MiB`.

Terminal 1, der Server:

```
../../target/debug/todo-server --map-size 64MiB
```

**Daten aus der Zeit vor O3.** Seit O3 speichert Mesa in Formatversion 2 (`include` an `todos.by_list`, ADR 0020). Ein älteres `./data` weist der Server mit Formatversion 1 ab. Bei gestopptem Server stellt es dieser Befehl um, nach einer Kopie des Verzeichnisses:

```
../../target/debug/todo-server --map-size 64MiB --migrate
```

Terminal 2, die Kommandozeile:

```
../../target/debug/todo new-list Einkauf
../../target/debug/todo add Einkauf Milch --prio high --due 2026-12-24
../../target/debug/todo ls Einkauf
../../target/debug/todo done <id>
../../target/debug/todo ls Einkauf --done
../../target/debug/todo --help
```

`<liste>` ist die ID oder der genaue Titel einer Liste. `--request-id <uuid>` wiederholt einen Schreibbefehl ohne zweite Wirkung.

Terminal 3, die Web-Oberfläche:

```
../../target/debug/todo-web
```

Dann <http://127.0.0.1:8080/> im Browser öffnen. `todo-web` lauscht nur auf 127.0.0.1; `--port` wählt einen anderen Port. Öffnet man `todo-web/index.html` direkt als Datei, läuft sie im Demo-Modus ohne Server.

## Absturztest von Hand

Der Test beendet den Server während Schreiblast hart und prüft danach den Speicher. Dasselbe läuft automatisch in `tests/diff/tests/crash.rs`. Alle Befehle in der **Repo-Wurzel**, die Daten liegen unter `target/crash/hand` (wird nicht eingecheckt).

1. Einmal bauen (zusätzlich zu oben):

   ```
   cd tests/diff
   cargo build --bins
   cd ../..
   ```

2. Terminal A, frischer Server:

   ```
   target/debug/todo-server --socket target/crash/hand/t.sock --data-dir target/crash/hand/data --map-size 64MiB
   ```

3. Terminal B, Schreiblast (vier Threads, endet, sobald der Server weg ist):

   ```
   target/debug/crash-load --socket target/crash/hand/t.sock --journal target/crash/hand/journal.txt
   ```

4. Nach ein paar Sekunden, Terminal C, den Server **hart** beenden:

   - Windows (PowerShell oder cmd): `taskkill /F /IM todo-server.exe`
   - Linux: `pkill -KILL todo-server`

   Terminal B meldet dann etwa „Runde 0: 3711 Vorgänge bestätigt, 4 offen“.

5. Prüfen, während der Server **nicht** läuft:

   ```
   target/debug/crash-check --data-dir target/crash/hand/data --journal target/crash/hand/journal.txt
   ```

   Erwartet: `ok: … Indizes passen zu den Tabellen, keine halben Transaktionen, Zähler und Zeit passen zu _requests.`

6. Server neu starten (Befehl aus Schritt 2), dann die Wiederholung prüfen:

   ```
   target/debug/crash-check --replay --socket target/crash/hand/t.sock --journal target/crash/hand/journal.txt
   ```

   Erwartet: `ok: N bestätigte Vorgänge liefern dieselbe Antwort Byte für Byte, …`

7. Anschauen: `target/debug/todo --socket target/crash/hand/t.sock lists`

Schritte 3 bis 6 lassen sich beliebig oft wiederholen; das Journal wächst um eine Runde. Zwischen den Runden nur lesen: Ein Schreibbefehl mit `todo` steht nicht im Journal, und die nächste Prüfung meldet ihn als fremden Eintrag. Neu anfangen: `target/crash/hand` löschen.

Meldet `crash-check` „VERLETZT“, bitte `target/crash/hand` unverändert aufheben: Daten und Journal sind der Befund.
