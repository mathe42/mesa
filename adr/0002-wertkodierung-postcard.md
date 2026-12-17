# 0002 – Wertkodierung mit postcard und Formatbyte

**Status:** angenommen  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitt 15 (Wertkodierung), Abschnitt 7

## Problem

Zeilen müssen als Werte in LMDB gespeichert werden. Das Format landet in jeder gespeicherten Datei.

## Optionen

1. **postcard:** kompakt, mit `serde` verbunden. Das Datenformat ist seit 1.0 stabil.
2. **Eigenes Format mit Feldzugriff:** Einzelne Felder lassen sich lesen, ohne die ganze Zeile zu dekodieren. Das ist für das MVP zu viel Aufwand.
3. **bincode, CBOR o. Ä.:** Gegenüber postcard bringen sie keinen Vorteil für das MVP.

## Entscheidung

Werte werden mit `postcard` kodiert. Davor steht je Zeile ein Formatbyte.

## Begründung

Das Datenformat von postcard ist stabil, und die Schema-Prüfsumme im Katalog fängt Fehlbedienungen ab. Über das Formatbyte lässt sich später ein eigenes Format mit Feldzugriff einführen. Alte Zeilen werden dann beim nächsten Schreiben umgestellt.

## Folgen

- Die Schlüsselkodierung ist davon getrennt und ordnungserhaltend. Sie ist endgültig, siehe `spec/keys.md` ab S3.
- Ein Formatwechsel braucht keine Migration aller Daten auf einmal.
