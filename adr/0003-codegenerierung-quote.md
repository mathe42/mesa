# 0003 – Codegenerierung mit quote und prettyplease, dünner Generat-Code

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (Codegenerierung), Abschnitt 6

## Problem

Aus der P-IR soll Rust-Code für Server und Client entstehen. Er muss durchkompiliert sein, darf zur Laufzeit also nichts interpretieren, und soll trotzdem überschaubar bleiben.

## Optionen

1. **Textvorlagen:** einfach, aber fehleranfällig bei Syntax und Hygiene.
2. **`quote` mit `prettyplease`:** Die Token werden typsicher erzeugt, und die Ausgabe ist lesbar formatiert.
3. **Viel Logik im Generat:** Jede Operation bekäme den gesamten Zugriffscode ausgeschrieben. Das ergibt große Generate und einen großen Generator.

## Entscheidung

Der Code wird mit `quote` erzeugt und mit `prettyplease` formatiert. Das Generat bleibt dünn: Es verdrahtet nur generische Bausteine der Laufzeit mit konkreten Typen und Konstanten. Jede generierte Funktion trägt einen Kommentar mit ihrer Quellstelle.

## Begründung

Der Rust-Compiler spezialisiert die generischen Bausteine vollständig, der Code bleibt also durchkompiliert. Der Generator bleibt klein, und die Bausteine lassen sich einzeln testen.

## Folgen

- Generierter Code liegt unter `target/mesa/<name>/` und wird nie von Hand bearbeitet.
- Die Laufzeit (`mesa-runtime`) bekommt die generischen Bausteine, zum Beispiel einen Präfix-Scan mit fester Projektion.
