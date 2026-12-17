# 0012 – Enums im Schlüssel: ein Byte, `FF` reserviert

**Status:** angenommen (Rückfrage am 2026-12-17), umzusetzen in S3  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 3.1 („nur hinten erweiterbar“), 7 (Schlüsselkodierung) und 11

## Problem

Die Schlüsselkodierung schreibt eine Enum-Variante als ein Byte mit der Nummer in Deklarationsreihenfolge. Die Typprüfung lehnt Enums mit mehr Varianten, als in ein Byte passen, bisher nicht ab. Die Kodierung ist endgültig, eine spätere Änderung müsste deshalb alle gespeicherten Schlüssel weiter lesen können.

## Optionen

1. **Ein Byte, alle 256 Werte als Varianten:** Eine Erweiterung wäre später nur mit Migration möglich.
2. **Immer zwei Byte:** Das kostet in jedem Indexeintrag mit Enum ein Byte, für einen Fall, den es praktisch nicht gibt.
3. **Ein größerer reservierter Block, etwa `F0`–`FF`:** Er bringt keine zusätzliche Möglichkeit. Jede Erweiterung im Wertebereich eines Enums sind neue Varianten, und die sortieren hinter den bestehenden, also oben.
4. **Ein Byte für die Varianten 0–254, `FF` als allgemeiner Escape.**

## Entscheidung

- Die Varianten 0–254 werden als ein Byte `00`–`FE` kodiert.
- Das Byte `FF` ist reserviert. Es leitet eine erweiterte Form ein, deren Aufbau eine spätere Version festlegt, etwa `FF 00 xx xx` für Varianten ab 255 und `FF 01 …` für andere Erweiterungen. Heute erzeugt nichts `FF`.
- Die Typprüfung lehnt Enums mit mehr als 255 Varianten mit einem eigenen Diagnosecode ab, mit Fehlfall unter `tests/fail/`.
- `spec/keys.md` hält `FF` als reserviert fest.

## Begründung

Gespeicherte Schlüssel bleiben für immer gültig. Jede spätere Form, die mit `FF` beginnt, sortiert hinter allen bestehenden Varianten. Die Kodierung bleibt präfixfrei und ordnungserhaltend und passt zu „nur hinten erweiterbar“. Ein Enum mit Hunderten Varianten gehört ohnehin eher in eine Tabelle mit `Id<T>`.

## Folgen

- **Andere Erweiterungen liegen nicht im Byte des Enums:** Optionale Werte in Schlüsseln bekämen ein eigenes Präfix vor dem Wert, für alle Typen gleich. Eine Nutzlast an einer Variante folgt hinter dem Varianten-Byte.
- **Umsetzung in S3:** Diagnosecode, Fehlfall und `spec/keys.md`. Der Eigenschaftstest der Kodierung erzeugt Enums mit bis zu 255 Varianten.
