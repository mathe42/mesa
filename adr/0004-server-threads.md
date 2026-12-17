# 0004 – Server mit Threads, ohne asynchrone Laufzeit

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (Server), Abschnitt 6 (Laufzeitmodell)

## Problem

Der generierte Server nimmt Verbindungen über einen Unix-Socket an und führt Abfragen und Transaktionen aus.

## Optionen

1. **Asynchron (tokio):** skaliert auf viele Verbindungen. LMDB-Lesetransaktionen sind aber an ihren Thread gebunden, was mit Task-Wechseln zwischen Threads kollidiert.
2. **Threads:** ein Thread nimmt Verbindungen an, je Verbindung ein Thread, ein einziger Schreibthread. Das ist einfach und passt zu LMDB.

## Entscheidung

Der Server arbeitet mit Threads und ohne asynchrone Laufzeit. Abfragen laufen im Verbindungsthread in einer eigenen Lesetransaktion. Transaktionen gehen über einen Kanal an den einzigen Schreibthread, der sie nacheinander mit synchronem Commit ausführt.

## Begründung

LMDB-Lesetransaktionen sind an ihren Thread gebunden. Das MVP braucht keine große Zahl gleichzeitiger Verbindungen.

## Folgen

- Die Verteilung an die generierten Funktionen hängt nicht vom Transport ab. Später kann davor ein asynchrones Gateway sitzen.
- Gruppencommit und Änderungsstrom entstehen später an genau einer Stelle, im Schreibthread.
