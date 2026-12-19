# Protokoll

Stand: S4, Protokollversion 1, MVP-Konzept 0.3 (Abschnitte 8, 10 und 11), ADR 0011 und 0014; Abschnitt 7 aus O4 (ADR 0022).

Dieses Dokument legt fest, wie Client und Server miteinander sprechen: Rahmen, Methoden-IDs, Abbruch- und Fehlercodes, Nutzlasten, Vorgangs-IDs und `api.json`. Rahmenkopf, Methoden-IDs und die Semantik der Vorgangs-ID gehören zu den Dingen, die schon jetzt richtig sein müssen (Konzept, Abschnitt 11). Eine Änderung daran braucht eine neue Protokollversion.

Umsetzung: `crates/mesa-proto`, Signatur in `crates/mesa-ir/src/lir.rs` (`signature`), Server in `crates/mesa-runtime`, Client in `crates/mesa-client`, gemeinsamer Speicher in `crates/mesa-shm`.

## 1. Verbindung

- **Transport** ist ein Unix-Socket, unter Windows über `AF_UNIX` (ADR 0011). Das Protokoll hängt nicht vom Transport ab.
- Auf Wunsch des Clients laufen die Rahmen einer Verbindung über gemeinsamen Speicher (Abschnitt 7). Rahmen, Methoden-IDs und Nutzlasten bleiben dieselben.
- Über eine Verbindung laufen beliebig viele Aufrufe. Der Client schickt einen Anfragerahmen, der Server antwortet mit genau einem Antwortrahmen. Ein Client darf mehrere Anfragen hintereinander schicken, ohne auf die Antworten zu warten. Die Antworten kommen in der Reihenfolge der Anfragen. Es gibt deshalb keine Aufrufnummer.
- Alle Zahlen im Kopf sind Big-Endian.

## 2. Rahmen

### 2.1 Anfrage

Ein fester Kopf von 40 Bytes, danach die Nutzlast:

| Bytes | Feld | Inhalt |
| --- | --- | --- |
| 0–3 | Magic | `MESA` |
| 4–5 | Protokollversion | 1 |
| 6–9 | Methoden-ID | Abschnitt 3 |
| 10–11 | Flags | reserviert, immer 0 |
| 12–19 | Sitzungs-ID | **reserviert, immer 0**; ab den Rollen benutzt |
| 20–35 | Vorgangs-ID | Pflicht bei `txn`, 0 bei `query` (Abschnitt 5) |
| 36–39 | Länge der Nutzlast | in Bytes |

**Beispiel.** `add_todo` mit der Vorgangs-ID `00 01 … 0f` und 9 Bytes Nutzlast:

```
4D 45 53 41  00 01  C0 94 4B 7E  00 00  00 00 00 00 00 00 00 00
00 01 02 03 04 05 06 07 08 09 0A 0B 0C 0D 0E 0F  00 00 00 09
```

Der Test `request_header_golden_bytes` in `crates/mesa-proto/src/frame/tests.rs` prüft genau diese Bytes.

**Prüfung beim Server**, in dieser Reihenfolge:

1. Magic nicht `MESA`: Der Gegenüber spricht kein Mesa. Der Server schließt die Verbindung ohne Antwort.
2. Version nicht 1, Flags nicht 0 oder Sitzungs-ID nicht 0: `Error(BadHeader)`. Danach schließt der Server die Verbindung, weil er dem übrigen Strom nicht mehr trauen kann.
3. Länge über der Obergrenze des Servers: `Error(LimitExceeded)`. Der Server nimmt die Nutzlast nicht an (er puffert und dekodiert sie nicht) und schließt danach die Verbindung.
4. Unbekannte Methoden-ID: `Error(UnknownMethod)`. Die Nutzlast wird gelesen und verworfen, die Verbindung bleibt offen.
5. `txn` mit Vorgangs-ID 0 oder `query` mit einer Vorgangs-ID ungleich 0: `Error(BadHeader)`. Die Nutzlast wird gelesen und verworfen, die Verbindung bleibt offen.
6. Nutzlast lässt sich nicht dekodieren oder verletzt ihre Typen: `Error(BadPayload)` (Abschnitt 4).

In den Fällen 2 und 3 schließt der Server zuerst seine Schreibseite und verwirft, was vom Rest der Anfrage noch kommt (höchstens 1 s und 16 MiB lang), bevor er die Verbindung ganz schließt; so geht die Antwort nicht verloren. Der Client betrachtet die Verbindung nach diesen beiden Fehlern als beendet und wartet nicht auf ihr Ende, weil das unter Windows nicht immer ankommt (ADR 0014, B1).

Erst danach läuft die Operation. In den Fällen 2 bis 6 läuft nichts, die Uhr wird nicht gelesen, und `_requests` erhält keinen Eintrag.

**Obergrenze der Nutzlast.** Sie ist eine Einstellung des Servers, nicht Teil des Rahmenformats; das Längenfeld hat immer 4 Bytes. Im MVP ist sie fest 1 MiB. Später wird sie über `[server] max_request` in `mesa.toml` einstellbar, ohne dass sich am Protokoll etwas ändert.

### 2.2 Antwort

Ein fester Kopf von 18 Bytes, danach die Nutzlast:

| Bytes | Feld | Inhalt |
| --- | --- | --- |
| 0–3 | Magic | `MESA` |
| 4–5 | Protokollversion | 1 |
| 6 | Status | `0` Ok, `1` Abort, `2` Error |
| 7 | reserviert | 0 |
| 8–9 | Flags | Bit 0 `truncated`, alle anderen 0 |
| 10–13 | Code | bei `Abort` der Abbruchcode, bei `Error` der Fehlercode, sonst 0 |
| 14–17 | Länge der Nutzlast | in Bytes |

| Status | Nutzlast |
| --- | --- |
| `Ok` | das Ergebnis (Abschnitt 4) |
| `Abort` | leer; der Code nennt den Abbruch |
| `Error` | eine deutsche Meldung in UTF-8, zum Beispiel ``"`title` ist 300 Bytes lang, erlaubt sind 200"`` |

`truncated` ist gesetzt, wenn ein `Seq`-Ergebnis an seinem `limit` abgeschnitten wurde (ADR 0007). Es ist die Nahtstelle für die spätere Paginierung.

Der Client lehnt Antworten mit anderem Magic, anderer Version, unbekanntem Status oder gesetztem reserviertem Byte ab. Er nimmt Nutzlasten bis 16 MiB an; das ist eine Einstellung des Clients, nicht des Formats.

## 3. Methoden-IDs und Codes

### 3.1 Signatur und Methoden-ID

Die **Methoden-ID** sind die ersten 4 Bytes von SHA-256 über die kanonische Signatur der Operation, als `u32` Big-Endian. Die Signatur ist ASCII ohne Leerzeichen:

```
signatur  = "query " name "(" typen ")->" ("Option" | "Seq") "<" record ">"
          | "txn " name "(" typen ")->" (typ | "()")
typen     = [ typ { "," typ } ]
record    = Name "{" feld { "," feld } "}"
feld      = name ":" typ
typ       = "bool" | "i64" | "u64" | "timestamp" | "str[.." N "]"
          | EnumName | "Id<" tabelle ">" | typ "?"
```

- Parameter stehen in ihrer Reihenfolge, ohne Namen.
- Ein **Record** wird ausgeschrieben, mit Feldnamen und Typen in seiner Reihenfolge. postcard kodiert nach Position; ein geänderter Record muss deshalb die ID ändern.
- Ein **Enum** steht nur mit seinem Namen da. Ein Enum ist nur hinten erweiterbar (Konzept, Abschnitt 3.1), und eine neue Variante am Ende ändert keine ID. Ein alter Client, der eine unbekannte Variante erhält, scheitert laut beim Dekodieren.
- **Abbruchnamen** gehören nicht dazu. Ein neuer Abbruch bricht keinen alten Client; er meldet einen unbekannten Abbruchcode als eigenen Fall.
- Das ist eine bewusste Abweichung vom Bauplan, dessen Signatur-Hash die fachlichen Fehler enthält (ADR 0014).

Zwei Operationen mit derselben Methoden-ID brechen den Build ab (M2401). Es gibt keinen stillen Ausweg; eine muss umbenannt werden.

**Die TODO-App:**

| Operation | Signatur | Methoden-ID |
| --- | --- | --- |
| `all_lists` | `query all_lists()->Seq<ListRow{id:Id<lists>,title:str[..80]}>` | `8b3c8517` |
| `open_todos` | `query open_todos(Id<lists>)->Seq<TodoRow{…}>` | `6b66db27` |
| `done_todos` | `query done_todos(Id<lists>)->Seq<TodoRow{…}>` | `cd50f029` |
| `urgent_todos` | `query urgent_todos(Id<lists>)->Seq<TodoRow{…}>` | `c443df38` |
| `get_todo` | `query get_todo(Id<todos>)->Option<TodoRow{…}>` | `5b34980d` |
| `create_list` | `txn create_list(str[..80])->Id<lists>` | `f1522acd` |
| `add_todo` | `txn add_todo(Id<lists>,str[..200],Priority,timestamp?)->Id<todos>` | `c0944b7e` |
| `set_done` | `txn set_done(Id<todos>,bool)->()` | `16234a48` |
| `rename_todo` | `txn rename_todo(Id<todos>,str[..200])->()` | `97099630` |
| `delete_todo` | `txn delete_todo(Id<todos>)->()` | `9b8c402d` |
| `delete_list` | `txn delete_list(Id<lists>)->()` | `f7dd4feb` |

`TodoRow{…}` steht für `TodoRow{id:Id<todos>,title:str[..200],done:bool,priority:Priority,due:timestamp?,created:timestamp}`. Die Signaturen prüft `todo_signatures` in `crates/mesa-ir/src/lir/tests.rs`, die IDs der Schnappschuss `tests/gen/todo/api.json`.

### 3.2 Abbruchcodes

| Abbruch | Code |
| --- | --- |
| `Conflict` | 1 |
| `ReferenceMissing` | 2 |
| `ReferenceInUse` | 3 |
| `abort Name` | die ersten 4 Bytes von SHA-256 über `abort Name`, Bit 31 gesetzt |

Der Code hängt nur am Namen, nicht an der Transaktion und nicht an der Reihenfolge der Abbrüche. Die eingebauten Codes liegen unter 256, die Codes der Abbruchnamen haben Bit 31 gesetzt; beide können sich deshalb nie treffen. Zwei Abbrüche derselben Transaktion mit gleichem Code brechen den Build ab (M2402).

In der TODO-App: `EmptyTitle` = `94b0545a`, `ListNotFound` = `bbb0645b`, `NotFound` = `a2d3879d`, `NotEmpty` = `b9267614`.

### 3.3 Fehlercodes

| Code | Name | Bedeutung |
| --- | --- | --- |
| 1 | `UnknownMethod` | keine Methode mit dieser ID |
| 2 | `BadPayload` | die Nutzlast lässt sich nicht dekodieren oder verletzt ihre Typen; nichts ist gelaufen |
| 3 | `LimitExceeded` | die Nutzlast ist länger als die Obergrenze des Servers; danach schließt der Server die Verbindung |
| 4 | `RequestIdReused` | die Vorgangs-ID wurde schon mit anderer Methode oder anderen Parametern benutzt |
| 5 | `Internal` | Fehler im Server (Speicher, beschädigte Daten); nichts wurde geschrieben |
| 6 | `BadHeader` | Version, Flags oder Sitzungs-ID nicht annehmbar; `txn` ohne oder `query` mit Vorgangs-ID |

## 4. Nutzlasten

Nutzlasten sind postcard 1.x, dasselbe Datenformat wie gespeicherte Zeilen (`spec/storage.md`, Abschnitt 4). Ein Wert vom Typ `Id<T>` ist ein `u64`, ein `timestamp` ein `i64`, ein Enum die Variantennummer.

- **Anfrage:** die Parameter als Tupel in ihrer Reihenfolge. Der Server prüft beim Dekodieren, vor jedem Zugriff auf die Datenbank: Form, UTF-8, Enum-Variante, Längengrenze jedes `str[..N]` in Bytes und dass nach dem letzten Wert keine Bytes übrig sind. Jeder Verstoß ist `Error(BadPayload)` mit einer Meldung, die den Parameter nennt.
- **Antwort `Ok`:** bei `Option<R>` eine postcard-Option des Records, bei `Seq<R>` eine postcard-Folge der Records (Länge, dann die Records), bei einer `txn` der zurückgegebene Wert, ohne Rückgabe die leere Nutzlast. Records sind ihre Felder in Record-Reihenfolge.

**Beispiel.** Die Parameter von `add_todo(list = 300, title = "Milch", priority = high, due = keiner)` sind `AC 02 · 05 4D 69 6C 63 68 · 02 · 00`.

## 5. Vorgangs-ID

Die Vorgangs-ID sichert, dass eine wiederholte Transaktion höchstens einmal wirkt und immer dieselbe Antwort bekommt (Konzept, Abschnitt 8).

1. **Erzeugung.** Der Client erzeugt sie: 16 Bytes, im Rust-Client als UUIDv7 (Zeit und Zufall). Das SDK setzt sie nie selbst ein; jede `txn`-Methode verlangt sie als ersten Parameter. Der Server behandelt sie als undurchsichtige Bytes.
2. **Pflicht.** Jede `txn` trägt eine Vorgangs-ID ungleich 0, jede `query` die 0. Sonst `Error(BadHeader)`, bevor die Nutzlast dekodiert wird.
3. **Geltungsbereich.** Eine Vorgangs-ID gilt für die ganze Datenbank und alle Methoden. Im MVP gibt es nur einen Aufrufer. Mit Sitzungen und Rollen wird der Schlüssel um die Identität des Aufrufers erweitert; das braucht eine neue Formatversion von `_requests`.
4. **Fingerabdruck.** SHA-256 über die kanonische Kodierung der Parameter: die postcard-Kodierung der dekodierten Werte, nicht die empfangenen Bytes.
5. **Erste Ausführung.** Endet die Transaktion mit `Ok` oder `Abort`, wird die Antwort in derselben Schreibtransaktion wie die Wirkung in `_requests` gespeichert, zusammen mit Methoden-ID, Fingerabdruck und Zeit (`spec/storage.md`, Abschnitt 6). Bei einem Abbruch werden die Wirkungen verworfen, der Eintrag bleibt.
6. **Wiederholung.** Gibt es zur Vorgangs-ID schon einen Eintrag mit derselben Methode und demselben Fingerabdruck, liefert der Server die gespeicherte Antwort Byte für Byte, auch nach einem Neustart und auch dann, wenn sich die Daten inzwischen geändert haben. Er führt nichts aus, liest die Uhr nicht und schreibt nichts.
7. **Wiederverwendung.** Gibt es einen Eintrag mit anderer Methode oder anderem Fingerabdruck: `Error(RequestIdReused)`. Nichts wird ausgeführt oder geschrieben.
8. **Fehler** (`Error(…)`) werden nie gespeichert. Ein Aufruf mit ungültigen Argumenten oder ein Aufruf, der an `Internal` scheiterte, darf mit derselben Vorgangs-ID wiederholt werden.
9. **Aufbewahrung.** Im MVP bleiben Einträge für immer. Das Zeitfeld erlaubt später eine Frist.

## 6. `api.json`

`mesa build` schreibt `api.json` neben die generierten Crates. Die Datei beschreibt alles, was ein Client braucht, und ist die einzige Quelle des Rust-Clients, später auch des TypeScript-SDK. Die Form ist `mesa_proto::api::Api`:

| Feld | Inhalt |
| --- | --- |
| `api_version` | 1; ein Leser akzeptiert genau seine Version |
| `protocol_version` | 1 |
| `project`, `schema_digest` | Projektname und Schema-Prüfsumme (hex) |
| `tables` | Tabellennamen, für die ID-Typen `Id<T>` |
| `enums` | Name und Varianten in Deklarationsreihenfolge |
| `records` | Name und Felder mit Typ in Reihenfolge |
| `methods` | je Methode Name, Art (`Query`, `Txn`), ID, Signatur, Parameter, Rückgabe und Abbrüche mit Codes (eigene in der Reihenfolge des ersten Auftretens, dann die eingebauten) |
| `errors` | die Fehlercodes aus Abschnitt 3.3 |

Typen stehen in derselben JSON-Form wie in der L-IR, etwa `{"Str": 200}`, `{"Id": "lists"}` oder `{"Opt": "Timestamp"}`. Methoden-IDs stehen als Zahl; sie passen in jede JSON-Zahl. Der Schnappschuss der TODO-App liegt in `tests/gen/todo/api.json`.

## 7. Gemeinsamer Speicher

Ein Client auf demselben Rechner kann die Rahmen einer Verbindung über gemeinsamen Speicher schicken statt über den Socket (ADR 0022). Er wählt das ausdrücklich; es gibt keinen stillen Wechsel und keinen Rückfall (ADR 0011). Der Socket bleibt bestehen: für den Aufbau, zum Wecken, für Rahmen, die nicht in den Speicher passen, und als Zeichen, dass das Gegenüber noch lebt. Unterstützt sind Linux und Windows.

### 7.1 Aufbau

Statt des ersten Anfragerahmens schickt der Client 40 Bytes, so viele wie ein Anfragekopf:

| Bytes | Feld | Inhalt |
| --- | --- | --- |
| 0–3 | Magic | `MSHM` |
| 4–5 | Version | 1 (Big-Endian) |
| 6–7 | Flags | 0 |
| 8–39 | reserviert | 0 |

Ein Server ohne gemeinsamen Speicher liest einen ganzen Kopf, sieht ein fremdes Magic und schließt ohne Antwort (Abschnitt 2.1, Fall 1). Kommt innerhalb von 2 s weder eine Antwort noch das Ende der Verbindung, wertet der Client das ebenso; unter Windows kommt das Ende einer `AF_UNIX`-Verbindung nicht immer an (ADR 0014, B1; ADR 0022, B2). Ein Server mit gemeinsamem Speicher legt ein Segment an und antwortet mit 24 Bytes, danach dem Namen des Segments:

| Bytes | Feld | Inhalt |
| --- | --- | --- |
| 0–3 | Magic | `MSHM` |
| 4–5 | Version | 1 |
| 6 | Status | `0` angelegt, `1` nicht möglich (Version, Flags oder System); danach schließt der Server |
| 7 | reserviert | 0 |
| 8–11 | Größe | Bytes des Segments |
| 12–15 | Anfrageplatz | Bytes |
| 16–19 | Antwortplatz | Bytes |
| 20–21 | Namenslänge | N |
| 22–23 | reserviert | 0 |
| 24– | Name | N Bytes UTF-8 |

Alle Zahlen sind Big-Endian.

- **Linux:** Das Segment ist ein `memfd` mit den Siegeln `SHRINK`, `GROW` und `SEAL`. Es hat keinen Namen (N = 0); der Dateideskriptor kommt als `SCM_RIGHTS` mit dieser Antwort.
- **Windows:** Das Segment ist eine Sektion der Auslagerungsdatei mit dem Namen `Local\mesa-shm-` und 32 zufälligen Hexziffern. Ihre Zugriffsliste erlaubt nur dem Benutzer des Servers den Zugriff. Gibt es den Namen schon, legt der Server kein Segment an (Status 1).

Das Segment gehört dem Server und hat eine feste Größe; der Client kann es nicht verkleinern. Es verschwindet, wenn beide Seiten es freigeben, auch nach einem Absturz.

### 7.2 Segment

Alle Felder sind 8 Bytes groß, an 8 Bytes ausgerichtet und werden nur atomar gelesen und geschrieben, in der Bytereihenfolge des Rechners (beide Seiten laufen auf demselben).

| Byte | Feld | schreibt |
| --- | --- | --- |
| 0 | Magic `MESA-SHM` | Server, beim Anlegen |
| 8 | Layout-Version 1 | Server, beim Anlegen |
| 16 | Größe des Anfrageplatzes | Server, beim Anlegen |
| 24 | Größe des Antwortplatzes | Server, beim Anlegen |
| 128 | `req_seq`: Nummer der letzten Anfrage | Client |
| 136 | `req_len`: Länge des Anfragerahmens | Client |
| 144 | Client schläft (0/1) | Client |
| 152 | Client hat beendet (0/1) | Client |
| 256 | `resp_seq`: Nummer der beantworteten Anfrage | Server |
| 264 | `resp_len`: Länge des Antwortrahmens | Server |
| 272 | Server schläft (0/1) | Server |
| 280 | Server hat beendet (0/1) | Server |
| 4096 | Anfrageplatz | Client |
| 4096 + Anfrageplatz | Antwortplatz | Server |

Im MVP hat der Anfrageplatz 64 KiB, der Antwortplatz 256 KiB. Die Bytes eines Rahmens liegen in ihrer Reihenfolge im Platz.

### 7.3 Ein Aufruf

Über eine Verbindung mit gemeinsamem Speicher läuft ein Aufruf zur Zeit; ein Client schickt die nächste Anfrage erst nach der Antwort.

1. Der Client schreibt den Anfragerahmen in den Anfrageplatz und `req_len`, danach erhöht er `req_seq` um 1. Passt der Rahmen nicht in den Platz, schreibt er `req_len` = 2⁶⁴−1 und schickt den Rahmen nach dem Erhöhen über den Socket.
2. Der Server sieht eine neue `req_seq`. Ist `req_len` größer als der Platz (und nicht 2⁶⁴−1), schließt er ohne Antwort. Sonst **kopiert er den Rahmen in eigenen Speicher, bevor er irgendetwas prüft.** Danach gelten die Prüfungen aus Abschnitt 2.1 unverändert. Ist der kopierte Rahmen nicht genau Kopf und Nutzlast der angegebenen Länge, schließt er ohne Antwort.
3. Der Server schreibt den Antwortrahmen in den Antwortplatz und `resp_len`, danach `resp_seq` = die beantwortete `req_seq`. Passt die Antwort nicht, schreibt er `resp_len` = 2⁶⁴−1 und schickt sie danach über den Socket.
4. Der Client sieht die neue `resp_seq` und liest die Antwort wie in Abschnitt 2.2.

Nach `BadHeader` oder `LimitExceeded` (Abschnitt 2.1, Fälle 2 und 3) schließt der Server wie bisher.

### 7.4 Warten und Wecken

Wer wartet, fragt die Nummer der Gegenseite eine Zeit lang aktiv ab (ADR 0017). Danach setzt er seinen Merker „schläft“, prüft die Nummer noch einmal und blockiert erst dann am Socket, mit einem Zeitlimit. Wer eine Nummer erhöht, prüft danach den Merker der Gegenseite; ist er gesetzt, schickt er ein Byte `00` über den Socket. Weckbytes können vor einem Rahmen auf dem Socket liegen und werden übersprungen; ein Rahmen beginnt immer mit `M`. Ein anderes Byte als `00` an Stelle eines Weckbytes ist ein Protokollfehler.

Wer die Verbindung beendet, setzt seinen Merker „beendet“, weckt die Gegenseite, falls sie schläft, und schließt den Socket. Der Server beendet die Verbindung auch, wenn der Socket endet oder ein Fehler meldet.

### 7.5 Was der Server dem Segment glaubt

Nichts außer `req_seq`, `req_len` und den Merkern des Clients, und nur nach den Prüfungen oben. Er liest seine eigenen Felder nie zurück. Was der Client sonst in das Segment schreibt, trifft nur ihn selbst: Der Server hängt nicht davon ab, liest dadurch nicht außerhalb des Segments und gibt keine fremden Antworten heraus, weil jede Verbindung ihr eigenes Segment hat.
