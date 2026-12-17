# Mesa – Arbeitsregeln für Claude Code

Mesa ist eine kompilierte Datenbank mit sicherer Zugriffssprache. Aus `.mesa`-Dateien (Schema, feste Abfragen, Transaktionen) erzeugt der Build einen spezialisierten Rust-Server und einen typisierten Client. Zur Laufzeit wird nichts geparst, geplant oder interpretiert.

**Aktuell wird das MVP gebaut.** Es geht die ganze Kette einmal durch, mit einer kleinen TODO-App als Beweis.

## Dokumente

- `docs/Mesa-MVP-Konzept.md`: **maßgeblich für alles, was jetzt gebaut wird.** Sprache, Kette, Speicher, Protokoll, Prüfung, Schritte S1 bis S6.
- `docs/Mesa-Bauplan-v0.13.md`: das Zielbild. Nur lesen, um eine Nahtstelle richtig zu schneiden. Nichts daraus bauen, was das MVP-Konzept nicht verlangt.
- `docs/Tafel-Projektkonzept.md`: das erste echte Projekt nach dem MVP. Für das MVP nicht relevant.

Widersprechen sich MVP-Konzept und Bauplan, gilt das MVP-Konzept.

## Grundregeln

1. **Jede Schicht existiert, keine ist vollständig.** Baue jede Schicht nur so weit, wie die TODO-App sie braucht, aber so geschnitten, dass sie wachsen kann (Abschnitt 10 des MVP-Konzepts).
2. **Was schon jetzt richtig sein muss** (Abschnitt 11): Schlüsselkodierung, Speicherlayout, Rahmenkopf, Vorgangs-ID, L-IR als Grenze, Diagnosecodes, Methoden-IDs. Hier sorgfältig sein und in `spec/` dokumentieren. Alles andere darf einfach sein.
3. **Nichts auf Vorrat.** Keine Crate, kein Sprachbaustein und kein Operator, den der aktuelle Schritt nicht braucht.
4. **Ein Schritt nach dem anderen.** Nach jedem Schritt anhalten und berichten.

## Wann du anhältst und fragst

- Die TODO-App braucht etwas, das das MVP-Konzept nicht vorsieht, oder das Konzept ist unklar: nicht raten und nicht einfach erweitern. Schreib einen Entwurf nach `adr/NNNN-titel.md` mit Problem, Optionen und Empfehlung, und frag nach.
- Die Entscheidungen in Abschnitt 15 sind getroffen. Davon abweichen nur nach Rückfrage.
- `docs/` änderst du nur auf ausdrücklichen Wunsch.
- Tests abschalten, als ignoriert markieren oder Prüfungen lockern: nie.

## Technik

- Rust, stabiler Kanal, ein Cargo-Workspace mit den Crates aus Abschnitt 12, jeweils erst angelegt, wenn ein Schritt sie braucht.
- Neue Abhängigkeiten nur, wenn sie gepflegt sind, und mit kurzer Begründung im ADR oder Commit. Vorgesehen sind `heed` (LMDB), `proptest`, `criterion`, `quote`, `prettyplease`, `serde` und `postcard`.
- Generierter Code landet unter `target/mesa/<name>/` und wird nie von Hand bearbeitet.
- Code, Bezeichner und Code-Kommentare auf Englisch. Dokumente, ADRs, Diagnosetexte und Berichte auf Deutsch.

## Tests

- Jede Prüfregel des Compilers hat mindestens einen Fehlfall unter `tests/fail/` mit erwarteter Diagnose.
- Die Schlüsselkodierung hat Eigenschaftstests: injektiv, ordnungserhaltend, umkehrbar.
- Ab S4: Differentialtest mit zufälligen Folgen von Transaktionen und Abfragen, Referenzinterpreter gegen generierten Server.
- Vor jedem Abschluss: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.

## Abschluss eines Schritts

Kurzer Bericht auf Deutsch: was gebaut wurde, welche Tests laufen, was offen ist, welche ADR-Entwürfe auf Entscheidung warten. Commits klein und thematisch. Pushen nur auf Wunsch.
