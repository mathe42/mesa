# Mesa MVP – Konzept

**Konzept 0.3 · 17. Dezember 2026**  
Das MVP ist der erste Bauabschnitt von Mesa. Der [Bauplan](Mesa-Bauplan-v0.13.md) bleibt das Zielbild, [Tafel](Tafel-Projektkonzept.md) das erste echte Projekt danach. Wo dieses Konzept und der Bauplan sich unterscheiden, gilt für das MVP dieses Konzept.

## Inhalt

- [1. Ziel und Abgrenzung](#1-ziel-und-abgrenzung)
- [2. Die Kette im Überblick](#2-die-kette-im-überblick)
- [3. Die Sprache im MVP](#3-die-sprache-im-mvp)
- [4. Die TODO-App](#4-die-todo-app)
- [5. Zwischenformate](#5-zwischenformate)
- [6. Codegenerierung und Laufzeit](#6-codegenerierung-und-laufzeit)
- [7. Speicher](#7-speicher)
- [8. Protokoll](#8-protokoll)
- [9. Prüfung](#9-prüfung)
- [10. Nahtstellen für später](#10-nahtstellen-für-später)
- [11. Was schon jetzt richtig sein muss](#11-was-schon-jetzt-richtig-sein-muss)
- [12. Repo und Crates](#12-repo-und-crates)
- [13. Schritte](#13-schritte)
- [14. Nach dem MVP](#14-nach-dem-mvp)
- [15. Entscheidungen](#15-entscheidungen)
- [Versionsverlauf](#versionsverlauf)

## 1. Ziel und Abgrenzung

**Jede Schicht existiert, keine ist vollständig.** Das MVP baut die ganze Kette von der `.mesa`-Datei bis zum laufenden Server einmal durch: Parser, Typprüfung, L-IR, P-IR, Codegenerator, Laufzeit, Speicher, Protokoll und typisierter Client. Jede Schicht kann nur das, was eine kleine TODO-App braucht. Sie ist aber so geschnitten, dass sie später wachsen kann, ohne neu gebaut zu werden.

**Was das MVP zeigen soll:**

1. Die Kette funktioniert. Aus einer `.mesa`-Datei entsteht ohne Handarbeit ein Server, der keine Abfragen zur Laufzeit interpretiert.
2. Die Sprache fühlt sich für eine echte, wenn auch kleine Anwendung richtig an.
3. Die Fundamente tragen: Schlüsselkodierung, Speicherlayout, Protokoll und Wiederholungsschutz.
4. Der generierte Code liefert dasselbe wie ein unabhängiger Referenzinterpreter.
5. Es gibt ein erstes, grobes Leistungssignal.

**Was das MVP bewusst nicht kann:**

- keine Rollen, Zugriffsregeln, Gateways und Sitzungen (das ist das erste Inkrement danach)
- keine Joins, Aggregate, Sortierung außerhalb der Indexreihenfolge und keine Bereichsabfragen
- kein Optimierer und keine Kostenmodelle: Jede Abfrage hat genau einen Plan, den der Compiler aus dem Index ableitet
- keine Live-Sichten, kein TypeScript-SDK, keine Migrationen, kein Backup
- keine Module, Vorlagen, Namespaces und Plugins
- keine Lean-Beweise; die Schlüsselkodierung wird aber so festgelegt, dass Satz N4 später passt

## 2. Die Kette im Überblick

```
todo.mesa ──► Parser ──► AST ──► Typprüfung ──► L-IR ──► Absenkung ──► P-IR ──► Codegenerator
                                                  │                                  │
                                                  ▼                                  ▼
                                      Referenzinterpreter                generierter Rust-Code
                                      (im Speicher, für Tests)           ├─ todo-server (Binary)
                                                                         └─ todo-client (Bibliothek)
                                                                                     │
                                                    Anwendung ──► todo-client ──► Unix-Socket ──► todo-server ──► LMDB
```

- **`mesa check`** läuft bis zur L-IR und meldet Fehler mit Ort und Code.
- **`mesa explain <op>`** zeigt L-IR und P-IR einer Operation.
- **`mesa build`** erzeugt ein Cargo-Projekt unter `target/mesa/<name>/` und übersetzt es.

## 3. Die Sprache im MVP

Die Schreibweise folgt dem Bauplan. Das MVP erlaubt nur eine feste, kleine Form. Später wird die Grammatik gelockert, nicht ersetzt.

### 3.1 Typen

| Typ | Bedeutung | Im Schlüssel erlaubt |
| --- | --- | --- |
| `bool` | wahr oder falsch | ja |
| `i64`, `u64` | ganze Zahlen mit Überlaufprüfung | ja |
| `str[..N]` | UTF-8, höchstens N Bytes, Pflichtgrenze | ja |
| `timestamp` | Mikrosekunden seit 1970, UTC | ja |
| `enum E { … }` | feste Varianten, nur hinten erweiterbar | ja |
| `Id<T>` | Schlüssel der Tabelle `T`, nicht austauschbar mit anderen IDs | ja |
| `T?` | optionaler Wert | **nein** |
| `record R { … }` | benannter Ergebnistyp | – |

Es gibt kein `NULL`. Optionale Felder dürfen gespeichert und zurückgegeben werden, im MVP aber weder in Schlüsseln noch in Filtern vorkommen.

### 3.2 Schema

```mesa
table todos {
  id:       u64          key
  list_id:  Id<lists>    ref lists.id
  title:    str[..200]
  done:     bool
  created:  timestamp
  index by_list(list_id, done, created)
}
```

- Jede Tabelle hat genau ein Schlüsselfeld vom Typ `u64`. Seine Werte vergibt der Server mit `auto` als undurchsichtige IDs, siehe [Schlüsselvergabe](#7-speicher).
- `ref` prüft beim Schreiben, dass das Ziel existiert, und verhindert das Löschen eines Ziels, auf das noch verwiesen wird. Dafür verlangt der Compiler einen Index, der mit dem Verweisfeld beginnt.
- `index name(f1, f2, …)` legt einen Sekundärindex an. Mit `unique` danach ist der Index eindeutig.

### 3.3 Abfragen in fester Form

Eine Abfrage hat immer diese Gestalt, jeder Teil höchstens einmal und in dieser Reihenfolge:

```
<Zugriff> |> filter <Bedingung> |> map { <Felder> } |> limit <Zahl>
```

| Teil | Im MVP erlaubt |
| --- | --- |
| **Zugriff** | `T.get(id)` für einen Schlüssel, oder `T.<index>(f1 = a, f2 = b)` mit Gleichheit auf einem **Präfix** der Indexfelder, auch leer |
| **filter** | Vergleiche `== != < <= > >=` zwischen einem Feld und einem Parameter oder Literal, verbunden mit `and`, `or`, `not`. Keine Rechnungen, keine optionalen Felder. |
| **map** | Auswahl von Feldern der Zeile, ohne Umbenennung und ohne Ausdrücke |
| **limit** | Pflicht bei `Seq`, feste Zahl. Längere Ergebnisse werden abgeschnitten und tragen dann den Merker `truncated`. |

Die Ergebnisreihenfolge ist immer die Reihenfolge des Index. Ein `get` liefert `Option<R>`, ein Indexzugriff `Seq<R>`.

### 3.4 Transaktionen

Eine `txn` ist eine Folge dieser Anweisungen, ohne Schleifen und ohne Aufrufe:

| Anweisung | Bedeutung |
| --- | --- |
| `let x = T.get(id) else abort Name` | Zeile lesen oder mit `Name` abbrechen |
| `if <Bedingung> { abort Name }` | Abbruch, wenn die Bedingung gilt. Die Bedingung darf Parameter, gelesene Zeilen und `exists(<Zugriff>)` verwenden. |
| `let id = T.insert { … }` | Zeile anlegen, alle Felder angegeben, `id: auto` |
| `T.update(id) { f: wert, … }` | Felder einer Zeile ändern, nie den Schlüssel |
| `T.delete(id)` | Zeile löschen |
| `return <Ausdruck>` | Rückgabe am Ende, sonst `()` |

`now()` liefert die Zeit des Transaktionsbeginns und ist innerhalb einer `txn` überall gleich. Über alle Transaktionen ist sie streng monoton: Der Schreibthread nimmt das Maximum aus der aktuellen Zeit und dem letzten Wert plus einer Mikrosekunde. So springt `created` nie zurück, auch wenn die Systemuhr verstellt wird. Jede `txn` läuft vollständig oder gar nicht. Jede `abort`-Marke wird zu einer Variante des generierten Fehlertyps. Dazu kommen immer drei eingebaute Fehler: `Conflict` (eindeutiger Index verletzt), `ReferenceMissing` und `ReferenceInUse`.

### 3.5 Was der Compiler prüft

- Namen, Typen, Längengrenzen von Literalen, getrennte ID-Typen
- dass ein Indexzugriff ein echtes Präfix des Index nennt und `get` nur auf dem Schlüssel steht
- dass jedes `Seq`-Ergebnis ein `limit` hat und jede Abfrage ohne Schreibzugriff auskommt
- dass `insert` alle Felder setzt, `update` keinen Schlüssel ändert und jede `abort`-Marke einen Namen hat
- dass jedes `ref` einen passenden Index hat und kein Schlüssel- oder Filterfeld optional ist

Jede Diagnose hat einen festen Code, eine Stelle in der Quelle und einen Hinweis:

```
error[M2104]: Indexzugriff nennt kein Präfix von todos.by_list(list_id, done, created)
  --> todo.mesa:31:5
   |
31 |   todos.by_list(done = false)
   |   ^^^^^^^^^^^^^^^^^^^^^^^^^^^ `done` steht an zweiter Stelle, `list_id` fehlt
   = hinweis: gib zuerst `list_id = …` an oder lege einen Index an, der mit `done` beginnt
```

## 4. Die TODO-App

### 4.1 `todo.mesa`

```mesa
enum Priority { low, normal, high }

table lists {
  id:      u64          key
  title:   str[..80]
  created: timestamp
  index by_title(title) unique
}

table todos {
  id:       u64          key
  list_id:  Id<lists>    ref lists.id
  title:    str[..200]
  done:     bool
  priority: Priority
  due:      timestamp?
  created:  timestamp
  index by_list(list_id, done, created)
}

record ListRow {
  id:    Id<lists>
  title: str[..80]
}

record TodoRow {
  id:       Id<todos>
  title:    str[..200]
  done:     bool
  priority: Priority
  due:      timestamp?
  created:  timestamp
}

query all_lists() -> Seq<ListRow> {
  lists.by_title()
    |> map { id, title }
    |> limit 100
}

query open_todos(list: Id<lists>) -> Seq<TodoRow> {
  todos.by_list(list_id = list, done = false)
    |> map { id, title, done, priority, due, created }
    |> limit 500
}

query done_todos(list: Id<lists>) -> Seq<TodoRow> {
  todos.by_list(list_id = list, done = true)
    |> map { id, title, done, priority, due, created }
    |> limit 100
}

query urgent_todos(list: Id<lists>) -> Seq<TodoRow> {
  todos.by_list(list_id = list, done = false)
    |> filter priority == "high"
    |> map { id, title, done, priority, due, created }
    |> limit 100
}

query get_todo(todo: Id<todos>) -> Option<TodoRow> {
  todos.get(todo)
    |> map { id, title, done, priority, due, created }
}

txn create_list(title: str[..80]) -> Id<lists> {
  if title == "" { abort EmptyTitle }
  let id = lists.insert { id: auto, title, created: now() }
  return id
}

txn add_todo(list: Id<lists>, title: str[..200], priority: Priority,
             due: timestamp?) -> Id<todos> {
  if title == "" { abort EmptyTitle }
  let _ = lists.get(list) else abort ListNotFound
  let id = todos.insert { id: auto, list_id: list, title, done: false,
                          priority, due, created: now() }
  return id
}

txn set_done(todo: Id<todos>, done: bool) {
  let _ = todos.get(todo) else abort NotFound
  todos.update(todo) { done }
}

txn rename_todo(todo: Id<todos>, title: str[..200]) {
  if title == "" { abort EmptyTitle }
  let _ = todos.get(todo) else abort NotFound
  todos.update(todo) { title }
}

txn delete_todo(todo: Id<todos>) {
  let _ = todos.get(todo) else abort NotFound
  todos.delete(todo)
}

txn delete_list(list: Id<lists>) {
  let _ = lists.get(list) else abort NotFound
  if exists(todos.by_list(list_id = list)) { abort NotEmpty }
  lists.delete(list)
}
```

Die App berührt jede Schicht mindestens einmal:
- Punkt- und Präfixzugriff, Filter, Grenze
- Einfügen, Ändern, Löschen
- eindeutiger Index (`Conflict` bei doppeltem Listennamen)
- ein Verweis mit Prüfung in beide Richtungen
- Indexpflege beim Umschalten von `done`, weil `done` im Schlüssel von `by_list` steht
- ein optionales Feld und ein `enum`

### 4.2 `mesa.toml`

```toml
[project]
name    = "todo"
sources = ["todo.mesa"]

[server]
socket   = "./run/todo.sock"
data_dir = "./data"
map_size = "1GiB"

[sdk]
rust = true
```

### 4.3 Die Anwendung

Ein kleines Kommandozeilenwerkzeug `todo` benutzt nur den generierten Client:

```rust
let db = todo_client::Client::connect("./run/todo.sock")?;

let list = db.create_list(RequestId::new(), "Einkauf")?;
let milk = db.add_todo(RequestId::new(), list, "Milch", Priority::Normal, None)?;
db.set_done(RequestId::new(), milk, true)?;

let rows = db.open_todos(list)?;
for t in &rows {
    println!("{} {}", t.id, t.title);
}
if rows.truncated() {
    println!("… weitere Einträge");
}

match db.delete_list(RequestId::new(), list) {
    Err(Error::Abort(DeleteListError::NotEmpty)) => println!("Liste ist nicht leer"),
    other => other?,
}
```

```
todo lists
todo new-list "Einkauf"
todo add <liste> "Milch" [--prio high] [--due 2026-12-24]
todo ls <liste> [--done | --urgent]
todo done <todo>   |   todo undo <todo>
todo rename <todo> "Hafermilch"
todo rm <todo>     |   todo rm-list <liste>
```

### 4.4 Web-Oberfläche

Für den Alltag gibt es eine einfache Web-Oberfläche. Sie ist ein zweiter Nutzer des generierten Clients und gehört nicht zu Mesa selbst.

```
Browser (index.html) ──HTTP/JSON──► todo-web ──todo-client──► Unix-Socket ──► todo-server
```

- **`todo-web`** ist ein kleines Rust-Programm mit einem einfachen synchronen HTTP-Server, etwa `tiny_http`, und `serde_json`. Es bildet jede Route eins zu eins auf eine Operation ab und liefert `index.html` aus. Es lauscht nur auf `127.0.0.1` und hat keine Anmeldung.
- **`index.html`** ist eine einzelne Datei mit reinem JavaScript, ohne Build-Schritt. Ohne erreichbare API läuft sie im Demo-Modus mit denselben Regeln im Browser.

| Methode und Pfad | Operation | Antwort |
| --- | --- | --- |
| `GET /api/lists` | `all_lists` | `{ "rows": [ListRow], "truncated": bool }` |
| `POST /api/lists` `{ "title" }` | `create_list` | `201 { "id" }` |
| `DELETE /api/lists/{id}` | `delete_list` | `204` |
| `GET /api/lists/{id}/todos?filter=open\|done\|urgent` | `open_todos`, `done_todos`, `urgent_todos` | `{ "rows": [TodoRow], "truncated": bool }` |
| `POST /api/lists/{id}/todos` `{ "title", "priority", "due" }` | `add_todo` | `201 { "id" }` |
| `GET /api/todos/{id}` | `get_todo` | `TodoRow` oder `404` |
| `PATCH /api/todos/{id}` `{ "done" }` | `set_done` | `204` |
| `PATCH /api/todos/{id}` `{ "title" }` | `rename_todo` | `204` |
| `DELETE /api/todos/{id}` | `delete_todo` | `204` |

- **IDs als Zeichenketten.** Die undurchsichtigen IDs nutzen alle 64 Bit. JavaScript-Zahlen sind ab 2^53 ungenau, deshalb stehen IDs in JSON immer als Zeichenkette.
- **Zeitstempel** als ISO 8601 in UTC, etwa `"2026-12-24T00:00:00Z"`. `priority` als `"low"`, `"normal"` oder `"high"`.
- **Vorgangs-ID.** Jeder schreibende Aufruf trägt den Kopf `Idempotency-Key` mit einer UUID, die der Browser pro Aktion erzeugt. `todo-web` reicht sie als Vorgangs-ID durch. Bei einem Netzwerkfehler wiederholt der Browser genau einmal mit derselben UUID. Fehlt der Kopf, antwortet `todo-web` mit `400`.
- **Fehler** als `{ "error": "<Code>" }`. `NotFound` und `ListNotFound` ergeben `404`, `EmptyTitle` und `ReferenceMissing` ergeben `422`, `NotEmpty`, `Conflict`, `ReferenceInUse` und `RequestIdReused` ergeben `409`, alles andere `500`.

## 5. Zwischenformate

**L-IR** beschreibt, was berechnet wird. Sie ist versioniert, als JSON lesbar und die feste Grenze zwischen Frontend und allem dahinter. Der Knotentyp `Guard` ist schon definiert, wird im MVP aber nie erzeugt.

```
Query open_todos(list: Id<lists>) -> Seq<TodoRow>      // L-IR v1
  Limit 500
    Project {id, title, done, priority, due, created}
      IndexScan todos.by_list prefix(list_id = $list, done = false)
```

**P-IR** beschreibt, wie berechnet wird. Im MVP ist die Absenkung eins zu eins, weil es genau einen Weg gibt. Die Trennung besteht trotzdem, damit später ein Optimierer dazwischen passt.

```
Plan open_todos                                           // P-IR v1
  PrefixScan  index=todos.by_list  key=[u64($list), bool(false)]
  FetchRow    table=todos
  Project     [id, title, done, priority, due, created]
  Take        500
```

```
Txn set_done(todo: Id<todos>, done: bool)                 // L-IR v1
  Get      todos $todo  else Abort(NotFound)
  Update   todos $todo  {done = $done}
```

## 6. Codegenerierung und Laufzeit

**Durchkompiliert heißt:** Für jede Operation erzeugt der Codegenerator eine eigene Rust-Funktion mit fest eingebauten Typen, Schlüsseln, Feldern und Grenzen. Zur Laufzeit wird nichts geparst, geplant oder interpretiert.

**Dünner Generat-Code.** Die Laufzeit stellt generische Bausteine bereit, etwa einen Präfix-Scan über einen Index mit fester Projektion. Der Generator erzeugt nur die Verdrahtung mit konkreten Typen und Konstanten. Der Rust-Compiler spezialisiert die Bausteine vollständig, es bleibt also durchkompiliert. Dafür ist der Generator klein, und die Bausteine lassen sich einzeln testen. Jede generierte Funktion trägt einen Kommentar mit ihrer Quellstelle.

```rust
// generiert aus todo.mesa:31 (open_todos), P-IR v1 – nicht von Hand ändern
pub fn open_todos(tx: &RoTxn, db: &Dbs, list: ListsId) -> Result<Rows<TodoRow>, RtError> {
    let prefix = key![u64(list.0), bool(false)];
    rt::prefix_scan(tx, &db.todos_by_list, &db.todos, &prefix, 500, |row: &TodosRow| TodoRow {
        id: row.id, title: row.title.clone(), done: row.done,
        priority: row.priority, due: row.due, created: row.created,
    })
}
```

**Aufteilung zwischen Generat und Laufzeit:**

| Generierter Code (`todo-server`, `todo-client`) | Laufzeitbibliothek (`mesa-runtime`, `mesa-client`) |
| --- | --- |
| Zeilen- und Ergebnistypen, Fehler-Enums je `txn` | LMDB-Umgebung, Tabellen- und Indexzugriff |
| Eine Funktion je Operation | Schlüssel- und Wertkodierung |
| Indexpflege je Tabelle bei Einfügen, Ändern, Löschen | Socket, Rahmen lesen und schreiben, Verteilung an Funktionen |
| Methodentabelle und API-Manifest | Schreibthread, Lesethreads, Wiederholungsschutz |
| Typisierte Client-Methoden | Katalog, Schema-Prüfsumme, Fehlercodes |

**Laufzeitmodell:** Ein Thread nimmt Verbindungen an. Jede Verbindung hat ihren eigenen Thread. Abfragen laufen dort in einer eigenen LMDB-Lesetransaktion. Transaktionen gehen über einen Kanal an den einzigen Schreibthread. Er führt sie nacheinander aus, schreibt sie mit einem synchronen Commit fest und antwortet. Gruppencommit kommt später, aber an genau dieser Stelle. Die Verteilung an die generierten Funktionen hängt nicht vom Transport ab, damit später ein asynchrones Gateway davorsitzen kann. Die Uhr ist austauschbar, damit Tests feste Zeiten setzen können.

## 7. Speicher

Eine LMDB-Umgebung mit benannten Datenbanken:

| Datenbank | Schlüssel | Wert |
| --- | --- | --- |
| `t/<tabelle>` | Schlüssel der Zeile | kodierte Zeile |
| `i/<tabelle>/<index>` | Indexfelder, danach der Zeilenschlüssel | leer |
| `iu/<tabelle>/<index>` | Indexfelder (eindeutiger Index) | Zeilenschlüssel |
| `_catalog` | feste Namen | Formatversion, Schema-Prüfsumme, Zähler und Permutationsschlüssel für `auto`, letzter Zeitstempel |
| `_requests` | Vorgangs-ID | Methode, Prüfsumme der Parameter, gespeicherte Antwort, Zeit |

**Schlüsselkodierung (ordnungserhaltend, endgültig):**

| Typ | Kodierung |
| --- | --- |
| `u64`, `Id<T>` | 8 Bytes Big-Endian |
| `i64`, `timestamp` | 8 Bytes Big-Endian mit umgedrehtem Vorzeichenbit |
| `bool` | ein Byte `00` oder `01` |
| `enum` | ein Byte mit der Variantennummer in Deklarationsreihenfolge |
| `str` | Bytes, `00` wird zu `00 FF`, Ende mit `00 00` |
| zusammengesetzt | Aneinanderreihung der Teile |

**Schlüsselvergabe.** `auto` zählt je Tabelle einen Zähler im Katalog hoch und bildet ihn mit einer umkehrbaren Permutation auf 64 Bit ab. Die Permutation ist schon im MVP fest. IDs sind dadurch undurchsichtig, aber nicht geheim. Eine spätere Umstellung von fortlaufenden IDs wäre riskant: Ein permutierter Zählerstand könnte eine schon vergebene fortlaufende ID treffen, und dann müssten alle Schlüssel und Verweise migriert werden. Der Permutationsschlüssel steht im Katalog. `mesa` zeigt zum Debuggen den Zählerstand zu einer ID an.

**Werte** werden mit einem führenden Formatbyte und danach mit `postcard` gespeichert. Das Formatbyte erlaubt später ein eigenes Format, das einzelne Felder ohne Dekodieren der ganzen Zeile liest. Alte Zeilen werden dann beim nächsten Schreiben umgestellt. Startet der Server mit einer anderen Schema-Prüfsumme als der im Katalog, verweigert er den Start mit einer klaren Meldung. Migrationen kommen später.

## 8. Protokoll

Ein Rahmen besteht aus einem festen Kopf und den kodierten Parametern:

| Feld | Größe | Im MVP |
| --- | --- | --- |
| Magic und Protokollversion | 4 + 2 Bytes | `MESA`, Version 1 |
| Methoden-ID | 4 Bytes | aus Name und Signatur abgeleitet, stabil |
| Flags | 2 Bytes | 0 |
| Sitzungs-ID | 8 Bytes | **reserviert, immer 0**, ab den Rollen benutzt |
| Vorgangs-ID | 16 Bytes | Pflicht bei `txn`, 0 bei `query` |
| Länge der Nutzlast | 4 Bytes | mit Obergrenze |

- **Antworten** tragen einen Status: `Ok`, `Abort(code)` oder `Error(code)`, dazu Flags, danach die Nutzlast. Das Flag `truncated` zeigt an, dass ein `Seq`-Ergebnis an seinem `limit` abgeschnitten wurde. Es ist die Nahtstelle für die spätere Paginierung.
- **Wiederholungsschutz:** Eine Vorgangs-ID wird mit dem Ergebnis in derselben Schreibtransaktion gespeichert. Eine Wiederholung liefert die gespeicherte Antwort. Dieselbe ID mit anderer Methode oder anderen Parametern ergibt `Error(RequestIdReused)`. Der Client erzeugt die ID, das SDK setzt sie nie selbst ein.
- **Grenzen** wie Zeichenkettenlängen prüft der Server beim Dekodieren, vor jedem Zugriff auf die Datenbank.
- **`api.json`** beschreibt alle Methoden, Typen und Fehler. Daraus entsteht heute der Rust-Client, später das TypeScript-SDK.

## 9. Prüfung

| Prüfung | Wie | Was sie sichert |
| --- | --- | --- |
| Diagnosen | Fehlerhafte Dateien unter `tests/fail/` mit erwarteter Ausgabe | Jede Regel aus 3.5 hat mindestens einen Fehlfall |
| Schlüsselkodierung | `proptest`: Kodierung ist injektiv, ordnungserhaltend und umkehrbar | Die spätere Aussage von Satz N4 |
| Schlüsselvergabe | `proptest`: Permutation ist umkehrbar, keine zwei Zählerstände ergeben dieselbe ID | Keine Kollisionen |
| Uhr | Systemuhr im Test zurückstellen | `created` bleibt streng monoton |
| Abschneiden | Liste mit mehr Einträgen als `limit` | `truncated` ist gesetzt, sonst nicht |
| Referenzinterpreter | Führt die L-IR im Speicher aus, bewusst naiv | Die Bedeutung jeder Operation |
| **Differentialtest** | Zufällige Folgen von Transaktionen und Abfragen laufen gegen den Referenzinterpreter und gegen den generierten Server. Die Ergebnisse müssen gleich sein. | Der generierte Code tut, was die Sprache sagt. |
| Wiederholung | Dieselbe Vorgangs-ID zweimal, auch nach einem Neustart | Genau eine Wirkung |
| Absturz | Server während Schreiblast beenden, neu starten, Invarianten prüfen | Keine halben Transaktionen, Indizes passen zu den Tabellen |
| Erstes Leistungssignal | `criterion`: `get_todo` und `open_todos` gegen SQLite im selben Prozess und PostgreSQL über einen Unix-Socket | Grobe Größenordnung, kein Go/No-Go |

## 10. Nahtstellen für später

| Aus dem Bauplan | Im MVP | Nahtstelle |
| --- | --- | --- |
| Rollen, Policies, Guards | fehlen | `Guard` als L-IR-Knoten definiert, Sitzungs-ID im Rahmen reserviert, `ctx` als Schlüsselwort reserviert |
| Gateways und Unter-Sitzungen | fehlen | Sitzungs-ID im Rahmen, Verteilung über eine Funktion pro Verbindung |
| Joins, Aggregate, Bereiche | fehlen | Feste Pipeline-Form wird gelockert; L-IR-Knoten sind als offene Aufzählung angelegt |
| Optimierer | fehlt | Eigene P-IR mit Absenkung als austauschbarem Schritt |
| TypeScript-SDK | fehlt | `api.json` ist schon die Quelle des Rust-Clients |
| Live-Sichten | fehlen | Schreibthread als einziger Ort für Commits; dort entsteht später der Änderungsstrom |
| Migrationen | fehlen | Schema-Prüfsumme und Formatversion im Katalog |
| Gruppencommit | fehlt | Schreibthread mit Kanal |
| Bericht je Operation | nur `mesa explain` | Jede Operation hat schon L-IR und P-IR mit Zugriffsart |
| Lean-Nachweise | fehlen | Schlüsselkodierung nach N4 festgelegt, L-IR versioniert |
| Paginierung | Merker `truncated` | Flag im Antwortkopf |
| Wertformat mit Feldzugriff | `postcard` | Formatbyte je Zeile |
| Asynchrone Gateways | Threads | Verteilung unabhängig vom Transport |
| Module und Namespaces | eine Datei | `sources` in `mesa.toml` ist schon eine Liste |

## 11. Was schon jetzt richtig sein muss

Das meiste im MVP darf einfach sein und später ersetzt werden. Diese Dinge nicht, weil sie in gespeicherten Daten, im Protokoll oder in fremdem Code landen:

1. **Schlüsselkodierung.** Sie steckt in jeder gespeicherten Datei.
2. **Speicherlayout und Katalog** mit Formatversion.
3. **Rahmenkopf** einschließlich der reservierten Sitzungs-ID.
4. **Semantik der Vorgangs-ID.**
5. **L-IR als Grenze.** Frontend und Rückseite reden nur über sie.
6. **Diagnosecodes.** Sie werden von Tests und später von Agenten benutzt.
7. **Stabile Methoden-IDs**, damit ein Client einen neueren Server erkennt.
8. **Schlüsselvergabe.** Die Permutation für `auto` steckt in jedem gespeicherten Schlüssel und jedem Verweis.

## 12. Repo und Crates

```
mesa/
  CLAUDE.md
  docs/                   MVP-Konzept, Bauplan, Tafel
  adr/                    Entscheidungsprotokolle
  spec/                   grammar.ebnf, semantics.md, keys.md
  crates/
    mesa-syntax/          Lexer, Parser, AST mit Quellstellen
    mesa-check/           Namensauflösung, Typprüfung, Diagnosen
    mesa-ir/              L-IR und P-IR mit Absenkung, JSON-Form
    mesa-codec/           Schlüssel- und Wertkodierung
    mesa-proto/           Rahmenformat, Methoden-IDs, api.json
    mesa-codegen/         Erzeugt Server- und Client-Crate
    mesa-runtime/         LMDB, Schreib- und Lesethreads, Socket-Server
    mesa-client/          Gemeinsamer Teil aller generierten Rust-Clients
    mesa-ref/             Referenzinterpreter
    mesa-cli/             mesa check, explain, build
  examples/todo/
    todo.mesa
    mesa.toml
    todo-cli/             die Anwendung auf der Kommandozeile
    todo-web/             HTTP-Brücke und index.html
  tests/
    fail/                 Diagnosen
    diff/                 Differentialtests für die TODO-App
```

## 13. Schritte

Jeder Schritt endet mit grünen Tests in der CI.

| Schritt | Ergebnis | Abnahme |
| --- | --- | --- |
| **S1 Sprache** | `mesa check` und `mesa explain` für `todo.mesa`, Grammatik in `spec/grammar.ebnf` | `todo.mesa` ist fehlerfrei, jede Regel aus 3.5 hat einen Fehlfall |
| **S2 Bedeutung** | L-IR, Referenzinterpreter, `spec/semantics.md` für die MVP-Bausteine | Handgeschriebene Szenarien laufen im Interpreter mit erwarteten Ergebnissen |
| **S3 Speicher** | `mesa-codec`, `mesa-runtime` mit LMDB, eine Operation von Hand gegen die Laufzeit geschrieben | Eigenschaftstests der Kodierung grün, Handfunktion liefert dasselbe wie der Interpreter |
| **S4 Kette** | P-IR, Codegenerator, Protokoll, generierter Server und Client für alle Operationen | `mesa build` erzeugt beides ohne Handarbeit, Differentialtest grün |
| **S5 App** | `todo`-Kommandozeile, `todo-web` mit `index.html`, Wiederholungs- und Absturztests | Alle Befehle und die Web-Oberfläche funktionieren, Wiederholung erzeugt keine zweite Aufgabe, Absturz hinterlässt keine halben Zustände |
| **S6 Signal** | Benchmarks gegen SQLite und PostgreSQL | Messbericht mit Rechner, Versionen und Zahlen |

**Das MVP ist fertig, wenn** eine frische Kopie des Repos mit `mesa build examples/todo` einen Server und einen Client erzeugt, die `todo`-Kommandozeile und die Web-Oberfläche damit arbeiten und alle Tests grün sind.

## 14. Nach dem MVP

Jedes Inkrement ist wieder ein dünner Durchstich und erweitert die TODO-App, bis sie zu Tafel wird:

1. **Mehrere Nutzer und Rollen:** `ctx`, `role`, `policy`, `Guard` und der Guard-Prüfer. Jeder Nutzer sieht nur seine eigenen Listen. Danach die Lean-Sätze N1 bis N3.
2. **Gateway und Web:** Unter-Sitzungen, Identitätsdatei, TypeScript-SDK aus `api.json`, ein kleines Web-Frontend.
3. **Geteilte Listen:** Mitgliedschaften und Bindungsbedingungen (A1 aus Tafel), erste Joins.
4. **Live:** `@watch` auf Aufgaben einer Liste.
5. **Betrieb:** Backup, Migrationen, Paginierung.

Danach ist die TODO-App ein kleines Tafel, und das [Projektkonzept Tafel](Tafel-Projektkonzept.md) übernimmt.

## 15. Entscheidungen

Alle Punkte sind entschieden und werden in S1 als ADRs mit Status „angenommen“ festgehalten.

- [x] **Parser:** von Hand geschrieben, mit rekursivem Abstieg. Die Grammatik ist klein, und die Diagnosen sind ein Kernstück von Mesa. Die Darstellung übernimmt `ariadne` oder `codespan-reporting`.
- [x] **Wertkodierung:** `postcard` mit führendem Formatbyte je Zeile. Das Datenformat von `postcard` ist seit 1.0 stabil, die Schema-Prüfsumme fängt Fehlbedienungen ab.
- [x] **Codegenerierung:** `quote` mit `prettyplease`. Dünner Generat-Code über generischen Bausteinen der Laufzeit, mit Kommentar zur Quellstelle in jeder Funktion.
- [x] **Server:** Threads, keine asynchrone Laufzeit. LMDB-Lesetransaktionen sind an ihren Thread gebunden. Die Verteilung hängt nicht vom Transport ab.
- [x] **Uhr:** austauschbar für Tests und streng monoton im Schreibthread.
- [x] **IDs:** undurchsichtige, umkehrbare Permutation eines Zählers, von Anfang an. Gehört zu den Dingen, die schon jetzt richtig sein müssen.
- [x] **Abgeschnittene Ergebnisse:** Merker `truncated` im Antwortkopf und am Ergebnistyp des Clients.

## Versionsverlauf

**0.3** · Web-Oberfläche für die TODO-App: `todo-web` als HTTP-Brücke über den generierten Client und `index.html` ohne Build-Schritt, mit Demo-Modus. JSON-API mit IDs als Zeichenketten und Vorgangs-ID im Kopf `Idempotency-Key`.

**0.2** · Alle offenen Entscheidungen getroffen. Undurchsichtige IDs von Anfang an statt fortlaufend, deshalb neu in Abschnitt 11. Streng monotone Uhr. Dünner Generat-Code über generischen Laufzeitbausteinen. Merker `truncated` für abgeschnittene Ergebnisse. Passende Tests und Nahtstellen ergänzt.

**0.1** · Erste Fassung.
