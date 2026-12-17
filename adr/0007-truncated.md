# 0007 – Merker `truncated` für abgeschnittene Ergebnisse

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (Abgeschnittene Ergebnisse), Abschnitte 3.3 und 8

## Problem

Jedes `Seq`-Ergebnis hat ein festes `limit`. Ein Aufrufer muss erkennen können, dass es weitere Zeilen gäbe.

## Optionen

1. **Stillschweigend abschneiden:** Der Aufrufer kann ein vollständiges nicht von einem gekürzten Ergebnis unterscheiden.
2. **Fehler bei Überschreitung:** Das wäre für Listen in Oberflächen zu streng.
3. **Abschneiden und markieren.**

## Entscheidung

Längere Ergebnisse werden am `limit` abgeschnitten. Sie tragen dann den Merker `truncated` im Antwortkopf und am Ergebnistyp des Clients (`rows.truncated()`).

## Begründung

Der Merker ist billig und ehrlich. Er ist die Nahtstelle für die spätere Paginierung.

## Folgen

- Das Protokoll hat ein Flag `truncated` in den Antwort-Flags.
- Ein Test füllt eine Liste mit mehr Einträgen als `limit` und prüft, dass `truncated` gesetzt ist, und sonst nicht.
- `limit` ist für jedes `Seq` Pflicht (M2105).
