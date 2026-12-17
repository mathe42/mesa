# 0001 – Parser von Hand mit rekursivem Abstieg

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (Parser), Abschnitt 3.5

## Problem

Für die Sprache braucht es einen Parser mit Quellstellen und guten Diagnosen. Zur Wahl standen Parsergeneratoren, Kombinatorbibliotheken und ein handgeschriebener Parser.

## Optionen

1. **Parsergenerator** (etwa LALRPOP): Die Grammatik ist deklarativ. Die Fehlermeldungen lassen sich aber nur schwer steuern, und es kommt ein zusätzlicher Build-Schritt dazu.
2. **Kombinatorbibliothek** (etwa chumsky, nom): Das ist kompakt, aber Fehlerbehandlung und Quellstellen richten sich nach der Bibliothek, und es entsteht eine weitere Abhängigkeit.
3. **Von Hand, rekursiver Abstieg:** Das ist etwas mehr Code. Dafür liegen jede Diagnose und jede Quellstelle in eigener Hand, und es gibt keine Abhängigkeit.

## Entscheidung

Der Parser wird von Hand mit rekursivem Abstieg geschrieben. Die Diagnosen gibt `codespan-reporting` aus.

## Begründung

Die Grammatik ist klein, und Diagnosen sind ein Kernstück von Mesa. `codespan-reporting` erzeugt genau das Format aus Abschnitt 3.5 (`error[M2104]`, `-->`, `= hinweis`). Von den beiden genannten Bibliotheken passt es deshalb besser als `ariadne`.

## Folgen

- `spec/grammar.ebnf` und der Parser in `mesa-syntax` werden von Hand synchron gehalten. Jede Regel der Grammatik entspricht einer Funktion des Parsers.
- Diagnosen werden als eigener Typ `mesa_syntax::Diagnostic` gebildet und erst im CLI an `codespan-reporting` übergeben. Die Darstellung bleibt damit austauschbar.
