# 0006 – Undurchsichtige IDs als umkehrbare Permutation eines Zählers

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (IDs), Abschnitte 7 und 11

## Problem

`auto` vergibt Schlüssel. Sie landen in jedem gespeicherten Schlüssel und jedem Verweis, und das Verfahren lässt sich später nicht mehr ändern.

## Optionen

1. **Fortlaufende IDs:** einfach, aber leicht zu erraten und zu zählen. Eine spätere Umstellung auf permutierte IDs wäre riskant: Ein permutierter Zählerstand könnte eine schon vergebene fortlaufende ID treffen, und dann müssten alle Schlüssel und Verweise migriert werden.
2. **Zufällige IDs:** brauchen eine Kollisionsprüfung und sind nicht umkehrbar.
3. **Umkehrbare Permutation eines Zählers je Tabelle auf 64 Bit.**

## Entscheidung

`auto` zählt je Tabelle einen Zähler im Katalog hoch und bildet ihn mit einer umkehrbaren Permutation auf 64 Bit ab. Das gilt von Anfang an.

## Begründung

Die IDs sind undurchsichtig, aber nicht geheim, und ohne Kollisionsprüfung kollisionsfrei. Wegen der Umkehrbarkeit kann `mesa` zum Debuggen den Zählerstand zu einer ID anzeigen.

## Folgen

- Der Permutationsschlüssel steht im Katalog.
- Ein Eigenschaftstest prüft, dass die Permutation umkehrbar ist und keine zwei Zählerstände dieselbe ID ergeben.
- IDs nutzen alle 64 Bit. In JSON stehen sie deshalb als Zeichenkette (Abschnitt 4.4).
- In der Sprache sind IDs vom Typ `Id<T>` und lassen sich nicht aus Zahlenliteralen bilden (M2013).
