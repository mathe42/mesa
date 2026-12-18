# 0021 – Etappe O2c: varints überspringen, Client und Prozesspfad ohne Kopien

**Status:** Entwurf (Freigabe des Nutzers für die Punkte 2, 8, 9 und 10 der Liste aus O2b)  
**Datum:** 2026-12-18  
**Bezug:** ADR 0017, 0018 und 0019; Liste „weitere direkte Optimierungen“ im Bericht zu O2b

## Problem

Das Profil nach O2b (callgrind) zeigt vier Stellen, die Arbeit ohne Nutzen tun:

- **Punkt 2:** Die generierte Prüfung einer gespeicherten Zeile setzt jede varint zusammen, obwohl sie nur ihre Länge braucht (`Reader::u64` ≈ 166 Befehle je Zeile).
- **Punkt 8:** Der Client kopiert jede Antwort aus dem Puffer der Verbindung in ein neues `Vec`, weil der Trait `Exchange` ein `Vec` zurückgibt.
- **Punkt 9:** Der Client baut jeden Anfragerahmen in einem neuen `Vec`.
- **Punkt 10:** `Dispatcher::exchange` (der Pfad im selben Prozess) legt für jede Antwort ein neues `Vec` an.

Dazu kommt ein Fehler der Messbasis: Die CI meldet die Reihen `verbindung_*` nicht als Annotation. GitHub zeigt je Schritt höchstens zehn Annotationen einer Art, und die drei Reihen sind die elfte bis dreizehnte.

## Entscheidung (Empfehlung, freigegeben)

1. **`Reader::skip_varint`:** Es findet das Ende einer varint über ein Wort von acht Bytes, ohne den Wert zusammenzusetzen. Es gelten genau die Regeln von postcard für `u64`: höchstens 10 Bytes, im zehnten höchstens ein Bit. Die generierten Prüfungen von Zeilen überspringen `u64`, Schlüssel und `i64` damit. Ein Proptest vergleicht Annahme und Länge mit postcard. Die heißen Leser sind eingebettet.
2. **`Exchange` leiht Puffer statt `Vec`:** `exchange(request, response)` gibt der Anfrage den Puffer der Verbindung zum Schreiben. Der Antwort leiht es den gelesenen Rahmen und gibt deren Ergebnis zurück. Ohne Kopie und ohne Allokation je Aufruf; der Anfragerahmen wird je Verbindung wiederverwendet (Punkt 9). Alle Implementierungen ziehen mit: `SocketExchange`, `InProcess` (benches, tests/diff), `Recording` (Absturztest) und `Scripted` (Tests des Clients).
3. **`Dispatcher::exchange_into`** schreibt die Antwort in einen Puffer des Aufrufers. `InProcess` hält ihn je Thread und benutzt ihn wieder. `Dispatcher::exchange` bleibt für Tests.
4. **`instructions.sh`** meldet alle Reihen in einer einzigen Annotation und schreibt sie als Tabelle in die Zusammenfassung des Laufs.

Kein Format ändert sich. Keine neue Crate, kein neues `unsafe`. `store.rs`, Indexpflege, Cursor und Schreibpfad bleiben unberührt, weil O3 sie umbaut.

## Abnahme (vorab)

Befehle je Aufruf (Valgrind, kleiner Datensatz, nachgestellt im Container; maßgeblich die CI):

- `im_prozess_get_todo` mindestens 300 Befehle weniger als auf `main`, aus Antwortkopie, Anfragerahmen und Antwortpuffer;
- `verbindung_open_todos_gross` mindestens 3 % weniger (Überspringen der varints);
- keine Reihe mehr als 3 % über der Grundlinie.

A/B unter Windows gegen `main` nach dem Rebase, nur als Vergleichswerte: kein Fall langsamer.

## Folgen

- `Exchange` ist eine öffentliche Schnittstelle von `mesa-client`. Wer einen eigenen Transport schreibt, passt ihn an. Im Repo sind das nur Tests und Messgeschirr.
- Der Generator schreibt in den Zeilenprüfungen `skip_varint`; der Schnappschuss ändert sich über `MESA_BLESS`.
