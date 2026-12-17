# 0014 – Kette aus S4: Protokoll, Methoden-IDs, Generat und Server

**Status:** angenommen für Vorgaben und U1–U14 (Freigabe am 2026-12-17); die Befunde B1–B6 sind zurückhaltende Lösungen beim Bau und warten auf Bestätigung  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 5, 6, 8, 9, 10, 11 und 13 (S4); ADR 0003, 0004, 0010, 0011 und 0013

## Problem

S4 baut die Kette von der L-IR bis zum laufenden Server: P-IR, Codegenerator, Protokoll, generierter Server und Client, `mesa build` und den Differentialtest. Rahmenkopf, Methoden-IDs und die Semantik der Vorgangs-ID gehören zu den Dingen, die schon jetzt richtig sein müssen (Konzept, Abschnitt 11). Der Nutzer hat einige Punkte vorab entschieden, die übrigen kamen als Empfehlungen aus dem Plan und wurden bestätigt.

## Vorgaben des Nutzers

1. **Methoden-ID:** die ersten 4 Bytes von SHA-256 über eine kanonische Signatur. Ändert sich ein Typ, ändert sich die ID. Eine Kollision bricht den Build mit einer Diagnose ab (M2401), kein stiller Ausweg.
2. **Abbruchcodes:** ein kurzer Hash des Abbruchnamens, nicht die Reihenfolge des Auftretens. `Conflict`, `ReferenceMissing` und `ReferenceInUse` haben feste kleine Nummern.
3. **Antwortkopf:** Status `Ok`, `Abort` oder `Error`, Code, Flags mit `truncated`, Länge. Protokollfehler `UnknownMethod`, `BadPayload`, `LimitExceeded`, `RequestIdReused`, `Internal`.
4. **Obergrenze der Nutzlast:** im MVP fest 1 MiB. Sie ist eine Einstellung des Servers und gehört nicht zum Rahmenformat; das Längenfeld hat 4 Bytes. Später wird sie über `[server] max_request` in `mesa.toml` einstellbar, ohne dass etwas bricht.
5. **Abbrüche in `_requests`:** Auch ein fachlicher Abbruch wird gespeichert, eine Wiederholung liefert denselben Abbruch. Die Wirkungen verwirft eine verschachtelte LMDB-Transaktion.
6. **Einbindung:** `mesa build <pfad>` erzeugt ein Cargo-Projekt unter `target/mesa/<name>/` mit Server-Binary, Client-Bibliothek und `api.json` und übersetzt es. Anwendungen binden den Client per Pfadabhängigkeit ein. Kein `build.rs`.
7. Die generierten Crates nutzen dasselbe Zielverzeichnis wie der Workspace.
8. **Differentialtest auf zwei Ebenen:** viele zufällige Folgen direkt gegen die Verteilfunktion im selben Prozess, weniger über den echten Socket mit dem Server als eigenem Prozess; beides gegen `mesa-ref` mit gleicher Uhr und gleicher Permutation.
9. **Systeme:** Abnahme lokal unter Windows. Der `cfg(unix)`-Pfad mit dem Socket aus `std` wird in der CI unter Linux übersetzt und getestet.
10. **Statische C-Laufzeit unter Windows:** Der generierte Server wird mit `+crt-static` gelinkt und läuft ohne `vcruntime140.dll`.
11. **Transport nach ADR 0011:** nur Unix-Sockets, unter Windows über `uds_windows`. Nahtstelle ist ein `Transport`-Trait mit einer Beschreibung des Gegenübers, die im MVP niemand auswertet. Der Server prüft die Länge des Socketpfads beim Start.
12. **Codegenerierung nach ADR 0003:** `quote` und `prettyplease`, dünnes Generat, jede Funktion mit einem Kommentar zu ihrer Quellstelle.
13. Offene Punkte aus S2 und S3: `ManualClock` ist `Send`, Schreibthread mit Kanal und synchronem Commit, Lesetransaktion je Thread, Filter und `exists` als Laufzeitbausteine, Meldung ungültiger Argumente.

## Entscheidungen aus dem Plan

Die genaue Form steht in `spec/protocol.md`.

- **U1 Antwortkopf** mit `MESA` und Version wie der Anfragekopf, 18 Bytes. Keine Korrelations-ID: Antworten kommen in der Reihenfolge der Aufrufe.
- **U2 `BadHeader`** als sechster Protokollfehler: unbekannte Version, Flags ungleich 0, Sitzungs-ID ungleich 0, `txn` ohne Vorgangs-ID, `query` mit Vorgangs-ID. Ein falsches Magic schließt die Verbindung ohne Antwort.
- **U3 Signatur:** Records werden strukturell ausgeschrieben, weil postcard nach Position kodiert. Enums stehen nur mit ihrem Namen da, Abbruchnamen gar nicht (siehe unten).
- **U4 Abbruchcodes:** `u32` mit gesetztem Bit 31, darunter 31 Bit aus SHA-256 über `abort <Name>`. Die eingebauten Fehler haben 1, 2 und 3. Neuer Diagnosebereich `M24xx` „Protokoll“ mit M2401 (Methoden-ID doppelt) und M2402 (Abbruchcode doppelt).
- **U5 Vorgangs-ID:** 16 Bytes, vom Client erzeugt (UUIDv7), vom Server als undurchsichtig behandelt; gilt für die ganze Datenbank und alle Methoden; gespeichert werden `Ok` und `Abort`, nie `Error`; eine Wiederholung liest keine Uhr und schreibt nichts; der Fingerabdruck ist SHA-256 über die neu kodierten Argumente.
- **U6 Ungültige Argumente** ergeben `Error(BadPayload)` mit einer deutschen Meldung als Nutzlast und hinterlassen keinen Eintrag.
- **U7 `_requests`** speichert Status, Flags, Code und Nutzlast.
- **U8 `LimitExceeded`:** Der Server antwortet und schließt die Verbindung, ohne die Übergröße zu lesen.
- **U9 Uhr im Socket-Test:** eine kleine Test-Binary in `tests/diff` ruft den generierten Server mit einer festen Uhr auf; nur `main` unterscheidet sich. Der echte `todo-server` wird zusätzlich ohne Zeitvergleich über den Socket getestet.
- **U10 `mesa build`:** Ausgabe relativ zum Arbeitsverzeichnis, Pfad zu den Mesa-Crates aus dem Übersetzen von `mesa`, `Cargo.lock` des Repos als Startpunkt.
- **U11 Tests:** `tests/diff` ist ein eigenes Crate außerhalb des Workspace, getrieben von einem Test in `mesa-cli`. Ein Schnappschuss des Generats liegt unter `tests/gen/todo/`.
- **U12 Client:** `&self`, `RequestId` als erster Parameter jeder `txn`, IDs als eigene Typen.
- **U13, U14:** kein Schutz gegen einen zweiten Server außer der Socketprobe; keine Obergrenze für Verbindungen.

## Abweichung vom Bauplan: Signatur ohne Varianten und ohne Abbrüche

Der Bauplan bildet den Signatur-Hash aus Methoden-ID, Parametern, Ergebnistyp und fachlichen Fehlern. Mesa nimmt im MVP weniger hinein:

- **Enums nur mit Namen.** Ein Enum ist laut Konzept, Abschnitt 3.1, nur hinten erweiterbar. Eine neue Variante am Ende soll keine Methoden-ID ändern. Ein alter Client, der eine unbekannte Variante erhält, scheitert laut beim Dekodieren (`BadResponse`), nicht still.
- **Keine Abbruchnamen.** Ein neuer Abbruch bricht alte Clients nicht. Sie melden einen unbekannten Abbruchcode als eigenen Fehlerfall (`Error::UnknownAbort(code)`).
- **Records strukturell.** postcard kodiert Felder nach Position. Ein geänderter Record muss deshalb die ID ändern, sonst dekodiert ein alter Client still falsch.

Beispiele:

```
txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>
query open_todos(Id<lists>)->Seq<TodoRow{id:Id<todos>,title:str[..200],done:bool,priority:Priority,due:timestamp?,created:timestamp}>
```

## Neue Abhängigkeiten

- **`quote` 1, `proc-macro2` 1, `syn` 3 (`full`), `prettyplease` 0.3:** nur in `mesa-codegen` (ADR 0003).
- **`uds_windows` 1.2:** nur unter Windows, in `mesa-runtime` und `mesa-client` (ADR 0011).
- **`object` 0.41:** nur als Testabhängigkeit unter Windows, für den Nachweis, dass `todo-server.exe` keine dynamische C-Laufzeit importiert.

## Befunde beim Bau

- **B1 – Verbindungsende unter Windows (AF_UNIX):** Schließt eine Seite die Verbindung ordentlich, erfährt ein blockierter Leser auf der anderen Seite das nicht immer (im Versuch etwa 1 von 1000 bis 3000 Verbindungen; ein Abbruch mit ungelesenen Daten kommt dagegen immer an, verwirft dann aber auch die schon gesendete Antwort). Zurückhaltende Lösung: Nach `BadHeader` und `LimitExceeded` schreibt der Server die Antwort, schließt die Schreibseite und liest den Rest der Anfrage noch höchstens 1 s und 16 MiB lang, bevor er schließt. So kommt die Antwort an. Ein Client darf sich nicht auf das Verbindungsende verlassen: Nach diesen beiden Fehlern gilt die Verbindung als beendet (spec/protocol.md, 2.1). Folge für den Server: ein Verbindungsthread, dessen Gegenstelle verschwunden ist, kann unter Windows selten hängen bleiben. Das verfeinert U8: Die Übergröße wird nicht gepuffert und nicht dekodiert, aber begrenzt abgelesen und verworfen. Eine Leerlaufzeit je Verbindung wäre die Abhilfe für hängende Threads; sie ist nicht gebaut, weil das MVP-Konzept sie nicht verlangt.

- **B2 – Pfade aus `[server]`:** `socket` und `data_dir` aus `mesa.toml` werden unverändert in den Server übernommen und gelten relativ zu dessen Arbeitsverzeichnis, nicht zum Projektverzeichnis. Ein absoluter Pfad im Binary wäre nicht übertragbar, und die Länge des Socketpfads hinge vom Ablageort des Repos ab. Wer den Server aus einem anderen Verzeichnis startet, setzt `--socket` und `--data-dir`.
- **B3 – `exists` in einem Abfragefilter:** Die P-IR erlaubt es, die TODO-App braucht es nicht. Der Generator lehnt es mit einer Meldung ab, statt den Filterbaustein jetzt fehlbar zu machen. Kommt es vor, wird `prefix_scan` um einen fehlbaren Filter erweitert.
- **B4 – Arbeitsverzeichnis für Cargo:** Cargo liest `.cargo/config.toml` aus dem Arbeitsverzeichnis, nicht aus `--manifest-path`. `mesa build` startet Cargo deshalb im generierten Verzeichnis, der Test in `mesa-cli` startet `tests/diff` in dessen Verzeichnis, und die CI nutzt `working-directory`.
- **B5 – Schlüssel im Client:** Die ID-Typen (`ListsId`, `TodosId`) zeigen sich als Text mit 16 Hexziffern und lesen genau diese Form. Das legt nur die Textform im Client fest, nicht Protokoll oder Speicher.
- **B6 – `mesa build --release`:** Ohne Schalter übersetzt `mesa build` im Profil `debug`, damit Tests und `mesa build` dieselben Artefakte teilen; `--release` übersetzt optimiert. Beide linken unter MSVC mit `+crt-static`.

## Folgen

- Der Server hängt nur von `mesa-runtime`, `mesa-codec`, `mesa-clock` und `mesa-proto` ab (geprüft in `tests/diff/tests/evidence.rs`); Prüfung, Absenkung und Interpretation bleiben im Compiler. `mesa-proto` liefert das Modell von `api.json` nur mit dem Feature `api`, damit der Server kein `serde_json` braucht.
- `todo-server.exe` importiert weder `vcruntime140.dll` noch die UCRT-DLLs; geprüft über die Importtabelle mit `object`.
- Die Sitzungs-ID ist im Rahmen reserviert: Der Encoder schreibt immer 0 (Eigenschaftstest), jeder andere Wert ergibt `BadHeader` ohne Wirkung (Tests in `mesa-runtime` und gegen den echten Server).
- Methoden-IDs und Abbruchcodes hängen nur an Signatur und Namen. Ein neuer Parameter oder ein geänderter Typ ergibt eine neue ID; eine angehängte Enum-Variante nicht. Alte Clients erhalten dann `UnknownMethod` statt falscher Daten.
- Der Client wird nur aus `api.json` erzeugt. Ein SDK für eine andere Sprache braucht nichts außer dieser Datei.
- Das Generat liegt unter `target/mesa/<name>/` und als Schnappschuss unter `tests/gen/todo/`; jede Änderung am Generator zeigt sich dort im Diff und wird mit `MESA_BLESS=1` übernommen.
- Der Differentialtest prüft beide Ebenen gegen `mesa-ref`: im selben Prozess mit vielen Folgen und Uhrsprüngen, über den Socket mit einem Serverprozess mit fester Uhr. Unter Linux läuft dieselbe Kette in der CI mit dem Socket aus `std`.
- Offen für spätere Schritte: Leerlaufzeit je Verbindung (B1), Obergrenze der Verbindungen (U14), `max_request` in `mesa.toml`, Gruppen-Commit im Schreibthread.
