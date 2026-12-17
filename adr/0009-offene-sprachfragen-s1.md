# 0009 – Offene Sprachfragen aus S1

**Status:** Entwurf  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 3 und 3.5

## Problem

Beim Bau von S1 mussten einige Fragen entschieden werden, die weder das Konzept noch `todo.mesa` klären. Der Compiler setzt jeweils die Empfehlung um. Jede davon lässt sich noch ändern, solange niemand darauf baut.

## Fragen, Optionen und Empfehlungen

### 1. Welche Wörter sind reserviert?

- **A:** nur die Wörter, die Anweisungen einleiten (`table`, `let`, …)
- **B:** alle Schlüsselwörter der Sprache, auch `get`, `insert`, `filter`, `map`, `limit`, `key`, `ref` und `ctx`

**Empfehlung B (umgesetzt).** Ein Wort später zu reservieren bricht bestehende Schemata, die es als Namen verwenden. Eine Reservierung später freizugeben bricht nichts. Ein Index darf deshalb zum Beispiel nicht `get` heißen.

### 2. Name, der in `filter` Feld und Parameter zugleich ist

- **A:** Das Feld gewinnt.
- **B:** Der Parameter gewinnt.
- **C:** Fehler M2008.

**Empfehlung C (umgesetzt).** Ein stilles Verdecken in einer Sicherheitssprache überrascht. Die Umbenennung kostet wenig.

### 3. Abbruchnamen gleich einem eingebauten Fehler

`abort Conflict` würde mit dem eingebauten `Conflict` kollidieren.

**Empfehlung: Fehler M2001 (umgesetzt).**

### 4. Kein Literal für „kein Wert“

Optionale Felder lassen sich in `insert` und `update` nur aus einem optionalen Parameter füllen. Ein Literal wie `none` gibt es nicht. Ein Aufrufer kann also nur über einen Parameter ein Fälligkeitsdatum löschen.

- **A:** so lassen (die TODO-App braucht nichts anderes)
- **B:** ein Literal `none` aufnehmen

**Empfehlung A.** Erst aufnehmen, wenn eine Operation es braucht („nichts auf Vorrat“).

### 5. Escapes in Zeichenketten

Es gibt keine. Eine Zeichenkette kann deshalb kein `"` enthalten, und `\` steht für sich selbst.

- **A:** so lassen. Wenn später Escapes dazukommen, wird ein heute gültiges Literal mit `\` anders gelesen. Das wäre ein Bruch.
- **B:** `\` in Zeichenketten schon jetzt verbieten (ein neuer Code M1008). Escapes lassen sich dann später ohne Bruch ergänzen.

**Empfehlung B, noch nicht umgesetzt.** Der Aufwand ist klein, aber es ist eine Regel, die das Konzept nicht nennt.

### 6. Zurückgezogene Diagnosecodes

**Empfehlung (in `spec/diagnostics.md` festgehalten):** Ein Code wird nie umnummeriert oder neu vergeben. Wegfallende Regeln behalten ihren Code als „zurückgezogen“.

### 7. Spaltenangabe im Beispiel aus 3.5

Das Beispiel nennt `todo.mesa:31:5`, die gezeigte Zeile ist aber nur mit zwei Leerzeichen eingerückt (Spalte 3). Der Compiler meldet die tatsächliche Spalte. Das betrifft nur das Konzept-Dokument.

### 8. Kopfkommentar in `todo.mesa`

`todo.mesa` verweist auf „Konzept 0.2“, das Konzept steht bei 0.3. Inhaltlich passt die Datei zu Abschnitt 4.1. Die Datei bleibt unverändert, bis du entscheidest.

## Entscheidung

Offen: Bitte die Empfehlungen bestätigen oder ändern.
