# 0010 – Semantikfragen aus S2

**Status:** angenommen (Rückfrage am 2026-12-17)  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 3.4, 5, 7, 9, 10 und 13 (S2)

## Problem

S2 legt die Bedeutung der MVP-Bausteine fest: L-IR, Referenzinterpreter und `spec/semantics.md`. Dabei waren Fragen zu entscheiden, die weder das Konzept noch `todo.mesa` klären. Alle Empfehlungen wurden bestätigt.

## Fragen, Optionen und Entscheidungen

### 1. `update` und `delete` auf eine Zeile, die es nicht gibt

- **A:** nichts tun, wie `UPDATE … WHERE id = …` in SQL.
- **B:** ein vierter eingebauter Fehler. Das ändert die feste Liste aus Abschnitt 3.4 und den Fehlertyp im Protokoll.
- **C:** neue Prüfregel: `update` und `delete` brauchen vorher in derselben `txn` ein `get` oder `insert` derselben Tabelle mit demselben Schlüsselausdruck, ohne ein `delete` auf dieser Tabelle dazwischen.

**Entscheidung C, Code M2207.** Lockern bricht später nichts, Verschärfen schon (dasselbe Argument wie in ADR 0009, Nr. 1). Zur Laufzeit gibt es den Fall nicht mehr. Die TODO-App erfüllt die Regel schon. Als gleicher Schlüsselausdruck gelten derselbe Name (`todo`) oder dasselbe Feld einer Zeile (`r.id`). Eine mit `let r = T.get(k)` gelesene Zeile macht auch `r.<schlüssel>` bekannt.

### 2. NFC-Normalisierung von Zeichenketten

Der Bauplan verlangt NFC beim Schreiben, das MVP-Konzept nicht.

**Entscheidung:** keine Normalisierung im MVP. Vergleich, Ordnung und Längengrenze gelten auf den Bytes, wie sie übergeben werden. Die Abweichung vom Bauplan steht in `spec/semantics.md`.

### 3. Uhr

**Entscheidung:** Jede `txn` liest die Uhr genau einmal zu Beginn, auch wenn `now()` nicht vorkommt. `now = max(uhr, letzter + 1)`, beim ersten Mal die Uhr selbst. Der letzte Wert wird nur beim Commit fortgeschrieben, ein Abbruch rollt ihn zurück. Zeitstempel dürfen negativ sein.

### 4. `auto` im Referenzinterpreter

**Entscheidung:** Der Interpreter bildet Zählerstände über die Nahtstelle `IdScheme` auf IDs ab. In S2 gibt es dafür eine absichtlich nicht monotone Testabbildung. Die echte Permutation kommt in S3 aus `mesa-codec` und wird im Differentialtest eingesetzt. Der Zähler je Tabelle beginnt bei 1 und wird nur beim Commit fortgeschrieben. Den endgültigen Startwert legt `spec/keys.md` in S3 fest.

### 5. Reihenfolge und Zeitpunkt der eingebauten Fehler

**Entscheidung:** sofort je Anweisung, nicht erst beim Commit. Bei `insert` und `update` kommt `ReferenceMissing` vor `Conflict`. Bei `update` zählt die eigene Zeile nicht als Konflikt. Bei `delete` ergibt jeder Verweis aus einer anderen Zeile `ReferenceInUse`.

### 6. `Guard` im MVP

**Entscheidung:** Form `Guard { policy, cond, input }` nach Bauplan, nur als Zeilenquelle. Er bedeutet dasselbe wie ein Filter, darf aber von keiner Umformung verändert werden. Die Absenkung erzeugt ihn nie. Der Interpreter wertet ihn wie einen Filter aus.

### 7. Offene Aufzählung der Knoten

**Entscheidung:** kein `#[non_exhaustive]`. Ein neuer Knoten soll Interpreter und Codegen am Übersetzen hindern, statt still übergangen zu werden. Offenheit heißt: neue Version der L-IR, keine geschlossene Form im Entwurf.

### 8. Was beschreibt `spec/semantics.md`?

**Entscheidung:** jeden Baustein der Sprache. Die TODO-Operationen dienen als Beispiele.

### 9. Ort der L-IR-Beschreibung

**Entscheidung:** in `spec/semantics.md`, keine eigene Datei.

### 10. Aufruf von `mesa explain`

**Entscheidung:** `mesa explain <op> [<pfad>] [--json]`. Der Pfad ist standardmäßig `.`.

### 11. Nummern der Abbruchcodes

**Entscheidung:** Die L-IR führt die Abbruchnamen einer `txn` in der Reihenfolge des ersten Auftretens. Die Nummerierung im Protokoll entscheidet S4.

### 12. Herkunft in der L-IR

**Entscheidung:** Jede Operation trägt schon in v1 Datei, Zeile und Spalte. Der Dateiname steht so, wie er in `mesa.toml` unter `sources` steht.

### 13. Ort des `Clock`-Traits

**Entscheidung:** in S2 in `mesa-ref`. Ob er in S3 in ein gemeinsames Crate wandert oder doppelt geführt wird, entscheidet S3.

## Nachtrag beim Bau

Beim Bauen kamen drei kleine Fragen dazu. Jeweils gilt die zurückhaltendste Lösung, beschrieben in `spec/semantics.md`:

- **Verweis einer Zeile auf sich selbst.** `delete` meldet `ReferenceInUse` nur für Verweise aus *anderen* Zeilen. Im MVP verweist keine Tabelle auf sich selbst, die Frage ist also nur theoretisch.
- **Gelesene Zeilen sind Kopien.** `let x = T.get(k)` bindet die Zeile, wie sie beim Lesen war. Ein späteres `update` derselben Zeile ändert `x.feld` nicht.
- **Ungültige Argumente.** Sie werden vor allem anderen abgelehnt. Die Operation läuft nicht, die Uhr wird nicht gelesen. Wie der Server das meldet, entscheidet S4.

## Neue Abhängigkeit

`serde_json` (1.x): Abschnitt 5 verlangt, dass die L-IR als JSON lesbar ist. `serde_json` ist der gepflegte Standard für `serde` und bringt nur `itoa`, `ryu` und `memchr` mit. `serde` selbst ist in CLAUDE.md vorgesehen.

## Folgen

- Neue Prüfregel M2207 mit Fehlfall `tests/fail/m2207-ohne-get.mesa`.
- Die Absenkung liegt in `mesa-check`. `mesa-ir` hängt nicht vom Frontend ab, `mesa-ref` nur von `mesa-ir`.
- Der Differentialtest in S4 muss dieselbe ID-Abbildung einsetzen wie der Server, weil bei gleichen Indexwerten der Schlüssel die Reihenfolge bestimmt.
