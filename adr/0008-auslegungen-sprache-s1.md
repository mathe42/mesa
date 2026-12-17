# 0008 – Auslegungen der Sprache aus S1

**Status:** angenommen (Rückfrage am 2026-12-17)  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 3 und 4.1

## Problem

`todo.mesa` verwendet einige Schreibweisen, die Abschnitt 3 nicht ausdrücklich beschreibt. Der Compiler muss sie festlegen.

## Entscheidung

1. **Kommentare:** `//` bis zum Zeilenende.
2. **Enum-Literale:** Eine Zeichenkette ist eine Enum-Variante, wenn auf der Gegenseite ein Enum steht (`priority == "high"`). Eine unbekannte Variante ergibt M2007.
3. **Typ des Schlüssels:** Das Schlüsselfeld wird als `u64 key` deklariert, hat als Wert aber den Typ `Id<T>` der eigenen Tabelle. `u64` beschreibt nur die Darstellung.
4. **Kurzschreibweise:** In `insert` und `update` steht `{ title }` für `{ title: title }`.
5. **`map` gegen Record:** `map` wählt genau die Felder des Records aus, in beliebiger Reihenfolge, mit zuweisbaren Typen. Ein `str[..M]` passt in ein `str[..N]` mit M ≤ N.
6. **Gelesene Zeilen:** In Bedingungen einer `txn` sind Felder gelesener Zeilen erlaubt (`x.feld`), wie Abschnitt 3.4 es vorsieht.
7. **`mesa explain`** kommt mit der L-IR in S2 und wird in S4 um die P-IR ergänzt, nicht schon in S1.

## Folgen

Alle Punkte sind in `spec/grammar.ebnf` und `spec/diagnostics.md` (Typregeln) beschrieben.
