# 0021 – Etappe O2c: varints überspringen, Client und Prozesspfad ohne Kopien

**Status:** Entwurf (Freigabe des Nutzers für die Punkte 2, 8, 9 und 10 der Liste aus O2b; gebaut auf main 598f85e, gemessen, Befunde B1–B3 warten auf Bestätigung)  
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

## Befunde beim Bau

- **B1 – Rebase auf O3:** O3 brachte `Reader::skip_str` mit. Die Zeilenprüfung des Generators überspringt jetzt varints mit `skip_varint` und Zeichenketten mit `skip_str`. Der Schnappschuss ist nach dem Rebase neu geschrieben (`MESA_BLESS`).
- **B2 – `ab.sh` und das neue `Exchange`:** Das Messgeschirr von HEAD übersetzt gegen den alten Client nicht mehr. Mit `OLD_HARNESS=old` misst `ab.sh` den alten Stand mit dessen eigenem `benches/`. Beide Seiten messen dieselben Systeme mit demselben Verfahren.
- **B3 – Mein Prüfskript:** Bei den bisherigen Prüfläufen meldete es Fehler aus tests/diff, examples/todo und benches nicht als Fehlschlag (Subshell). Die Fehlermeldungen standen trotzdem in der Ausgabe, und keiner der früheren Läufe zeigte welche. Behoben.

## Ergebnis

**Befehle je Aufruf** (Valgrind, kleiner Datensatz, im Container `ubuntu:24.04` nachgestellt). main 598f85e stimmt dort auf 0,3 % mit der CI überein (`im_prozess_get_todo` 4 849, CI 4 849).

| Reihe | main 598f85e | o2c | Änderung |
| --- | ---: | ---: | ---: |
| `im_prozess_get_todo` | 4 849 | 4 412 | −437 |
| `im_prozess_open_todos_klein` | 14 970 | 13 771 | −8,0 % |
| `im_prozess_open_todos_gross` | 917 777 | 882 053 | −3,9 % |
| `server_get_todo` | 3 698 | 3 544 | −4,2 % |
| `server_open_todos_gross` | 402 769 | 389 026 | −3,4 % |
| `verbindung_get_todo` | 3 180 | 3 026 | −4,8 % |
| `verbindung_open_todos_klein` | 8 563 | 8 410 | −1,8 % |
| `verbindung_open_todos_gross` | 402 266 | 388 561 | −3,4 % |
| `direkt_get_todo` | 3 578 | 3 544 | −1,0 % |
| `direkt_open_todos_gross` | 494 624 | 492 927 | −0,3 % |
| `leer_im_prozess` | 1 324 | 1 328 | +0,3 % |
| `schreiben_*` (4 Reihen) | 43 808–51 446 | 43 457–51 032 | −0,8 bis −2,0 % |

Abnahme der Befehlszahlen:

| Kriterium | Ergebnis |
| --- | --- |
| `im_prozess_get_todo` mindestens 300 weniger | **erfüllt:** −437 |
| `verbindung_open_todos_gross` mindestens 3 % weniger | **erfüllt:** −3,4 % |
| keine Reihe mehr als 3 % über main | **erfüllt** |

**A/B unter Windows:**
- Alt 598f85e gegen neu o2c, `OLD_SPIN=1 OLD_HARNESS=old benches/ab.sh`, 3 abwechselnde Läufe.
- Rohdaten in `benches/results/2026-12-18-o2c-windows/`.
- **Nicht aussagekräftig.** Die Drift der Sitzung überdeckt die Änderung. SQLite, unverändert, liegt zwischen den Seiten in den Medianen bei 0,55–0,77 (criterion) und 0,84–1,74 (Durchsatz). Zwischen den Läufen schwankt die Leistung um das Drei- bis Fünffache (Takt 57–107 %, Grundlast bis 45 %). Auch das Schreiben, das O2c nicht berührt, erscheint 7–56 % schneller.
- Im ruhigsten Lauf (Lauf 1, SQLite 1,00 im Durchsatz):

  | Fall | Durchsatz neu / alt |
  | --- | ---: |
  | `get_todo` im Prozess | 1,09 |
  | `open_todos_gross` im Prozess | 1,05 |
  | Socket, 1 Client | 1,01–1,03 |
  | `get_todo` Socket, 8 Clients | 0,93 |

  Die 0,93 liegen im Rauschen.
- Das Kriterium „kein Fall langsamer“ lässt sich mit dieser Messung weder bestätigen noch widerlegen. Belastbar sind die Befehlszahlen. Eine Wiederholung unter ruhigeren Bedingungen ist möglich.

## Folgen

- `Exchange` ist eine öffentliche Schnittstelle von `mesa-client`. Wer einen eigenen Transport schreibt, passt ihn an. Im Repo sind das nur Tests und Messgeschirr.
- Der Generator schreibt in den Zeilenprüfungen `skip_varint`; der Schnappschuss ändert sich über `MESA_BLESS`.
