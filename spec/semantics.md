# Semantik der MVP-Bausteine

Stand: O3, L-IR v2 und P-IR v2, MVP-Konzept 0.3, ADR 0010, 0013, 0014 und 0020.

Dieses Dokument legt fest, was jede Abfrage und jede Transaktion bedeutet. Es beschreibt die Bedeutung über der L-IR, weil sie die feste Grenze zwischen Frontend und allem dahinter ist (Konzept, Abschnitte 5 und 11). Der Referenzinterpreter `mesa-ref` setzt dieses Dokument wörtlich und ohne Optimierung um. Der generierte Server muss in S4 dieselben Ergebnisse liefern (Differentialtest). Widersprechen sich Dokument und Interpreter, ist das ein Fehler in einem von beiden und wird geklärt, nicht still angepasst.

Die Beispiele stammen aus `examples/todo/todo.mesa`. `mesa explain <op>` zeigt die L-IR jeder Operation.

## 1. Werte

| Typ | Werte | Gleichheit und Ordnung |
| --- | --- | --- |
| `bool` | `false`, `true` | `false < true` |
| `i64` | −2^63 bis 2^63 − 1 | numerisch |
| `u64` | 0 bis 2^64 − 1 | numerisch |
| `timestamp` | Mikrosekunden seit 1970 in UTC, als `i64`, auch negativ | numerisch |
| `str[..N]` | UTF-8 mit höchstens N Bytes | bytweise lexikographisch; ein echtes Präfix ist kleiner |
| `enum E` | eine Variante von `E` | nach Deklarationsreihenfolge |
| `Id<T>` | ein 64-Bit-Schlüssel der Tabelle `T` | numerisch nach dem 64-Bit-Wert |
| `T?` | `none` oder `some(v)` mit `v : T` | wird nie verglichen |

- Die Ordnung jedes Typs ist dieselbe wie die seiner Schlüsselkodierung (Konzept, Abschnitt 7, und `spec/keys.md`). Deshalb ist die Reihenfolge eines Indexzugriffs dieselbe, ob ein Interpreter sortiert oder der Server einen Index durchläuft.
- Zwei Werte sind gleich, wenn keiner kleiner ist als der andere.
- **Zeichenketten werden nicht normalisiert** (ADR 0010). Der Bauplan verlangt NFC beim Schreiben, das MVP nicht: `"é"` als ein Zeichen und als `e` mit Akzent sind verschiedene Werte. Die Längengrenze gilt für die Bytes, wie sie übergeben werden.
- Optionale Werte kommen in Schlüsseln, Indizes und Bedingungen nicht vor (M2107, M2303). Gespeichert und zurückgegeben werden sie unverändert.
- Es gibt keine Rechnungen. Alle Ausdrücke sind total: Ihre Auswertung kann nicht scheitern.

## 2. Zustand

Ein Datenbankzustand besteht aus:

- je Tabelle einer endlichen Abbildung von Schlüsseln auf Zeilen; eine Zeile hat für jedes Feld einen Wert seines Typs, das Schlüsselfeld enthält den eigenen Schlüssel;
- je Tabelle einem Zähler für `auto`, anfangs 0;
- der Zeit der letzten übernommenen Transaktion, anfangs keine.

Indizes gehören nicht zum Zustand. Sie sind eine Sicht auf die Zeilen und haben keine eigene Bedeutung.

**Invarianten.** Nach jeder übernommenen Transaktion gilt:

1. Jeder Wert eines Feldes mit `ref T.id` ist ein Schlüssel einer Zeile von `T`.
2. Für jeden eindeutigen Index gibt es keine zwei Zeilen mit gleichen Werten in den Indexfeldern.

Transaktionen erhalten die Invarianten, weil sie bei jeder Verletzung abbrechen (Abschnitt 5). Abfragen ändern nichts.

## 3. L-IR v2

Die L-IR beschreibt, was berechnet wird. Das Frontend erzeugt sie aus einem geprüften Programm (`mesa_check::lower`), alles dahinter liest nur sie (`mesa_ir::lir`).

### 3.1 Modul

```
Module { lir_version: 2, project, sources, schema, ops }
```

- `schema` enthält Enums (Varianten in Deklarationsreihenfolge), Tabellen (Schlüsselfeld, Felder mit Typ und Verweisziel, Indizes mit Feldern, `unique` und `include`) und Records. `include` nennt die Felder, die jeder Indexeintrag zusätzlich enthält, in Deklarationsreihenfolge, sonst ist es leer. Es ändert keine Bedeutung, nur den Speicher (`spec/storage.md`, ADR 0020); der Referenzinterpreter übergeht es.
- `ops` enthält die Abfragen und Transaktionen in Quellreihenfolge. Jede Operation trägt `origin` mit Datei (wie in `mesa.toml`), Zeile und Spalte.
- Alle Verweise gehen über Namen: Tabellen, Felder, Indizes, Enums, Records, Parameter und Variablen.

### 3.2 Ausdrücke

| Knoten | Wert |
| --- | --- |
| `Param(p)` | das Argument für den Parameter `p` |
| `Var(x)` | der neue Schlüssel, den `let x = T.insert` gebunden hat |
| `VarField { var: x, field: f }` | das Feld `f` der Zeile, die `let x = T.get(…)` gelesen hat, so wie sie beim Lesen war |
| `Col(f)` | das Feld `f` der aktuellen Zeile (in `Filter`, `Project`, `Guard`) |
| `Const(v)` | der Wert `v` |
| `Now` | die Zeit der Transaktion (Abschnitt 5.1) |
| `Some(e)` | `some(Wert von e)` |

Die Absenkung ist kanonisch: Ein Literal trägt den Typ seines Gegenübers (`priority == "high"` wird zu `Col(priority) == Const(Priority.high)`). Ein Pflichtwert an einem optionalen Ziel wird ausdrücklich mit `Some` umhüllt.

### 3.3 Bedingungen

| Knoten | Wahr, wenn |
| --- | --- |
| `Cmp { op, lhs, rhs }` | die Werte in der Ordnung aus Abschnitt 1 die Beziehung `op` (`== != < <= > >=`) erfüllen |
| `And(a, b)`, `Or(a, b)`, `Not(a)` | wie in der Aussagenlogik; weil Ausdrücke total sind, spielt die Auswertungsreihenfolge keine Rolle |
| `Exists(r)` | die Zeilenquelle `r` mindestens eine Zeile liefert |

### 3.4 Zeilenquellen

Jede Zeilenquelle liefert eine **geordnete Folge**, dazu den Merker `truncated`.

| Knoten | Bedeutung |
| --- | --- |
| `Get { table, key }` | die Zeile mit diesem Schlüssel, falls es sie gibt; sonst die leere Folge |
| `IndexScan { table, index, prefix }` | alle Zeilen, deren erste Indexfelder gleich den Werten in `prefix` sind; `prefix` ist ein Präfix der Indexfelder, auch leer. Ordnung: nach den Indexfeldern in Indexreihenfolge, bei Gleichheit nach dem Schlüssel |
| `Filter { input, cond }` | die Zeilen von `input`, für die `cond` gilt, in derselben Reihenfolge |
| `Project { input, record, fields }` | je Zeile ein Record `record`; jedes Feld hat den Wert seines Ausdrucks, die Felder stehen in Record-Reihenfolge |
| `Limit { input, n }` | die ersten `n` Elemente; `truncated` ist gesetzt, wenn `input` mehr als `n` Elemente hatte |
| `Guard { input, policy, cond }` | wie `Filter`. Ein Guard ist eine Zugriffsregel: Keine Umformung darf ihn verschieben, mit anderen Filtern verschmelzen oder entfernen. Im MVP wird er nie erzeugt (Konzept, Abschnitt 10) |

`truncated` zählt nach dem Filter. `urgent_todos` ist nur dann abgeschnitten, wenn es mehr als 100 offene Aufgaben mit hoher Priorität gibt, egal wie viele andere Zeilen der Index liefert.

Bei gleichen Indexwerten entscheidet der Schlüssel über die Reihenfolge. Weil Schlüssel undurchsichtige Permutationen sind (ADR 0006), hängt diese Reihenfolge von der Permutation ab und nicht von der Reihenfolge des Einfügens.

### 3.5 Anweisungen

| Knoten | Quelle |
| --- | --- |
| `Read { bind, access, else_abort }` | `let x = T.get(k) else abort Name`; `bind` fehlt bei `let _` |
| `AbortIf { cond, abort }` | `if <Bedingung> { abort Name }` |
| `Insert { bind, table, values }` | `let x = T.insert { … }`; `values` nennt jedes Feld außer dem Schlüssel, in Tabellenreihenfolge |
| `Update { table, key, set }` | `T.update(k) { … }`; `set` in Tabellenreihenfolge |
| `Delete { table, key }` | `T.delete(k)` |

Eine Transaktion hat außerdem `aborts` (die Abbruchnamen in der Reihenfolge des ersten Auftretens), `returns` (der Rückgabetyp, falls vorhanden) und `ret` (der zurückgegebene Ausdruck).

### 3.6 JSON-Form und Versionierung

- Die JSON-Form entsteht mit `serde`: Strukturen als Objekte, Varianten extern getaggt, etwa `{"IndexScan": {"table": "todos", …}}`. Unbekannte Felder werden abgelehnt.
- Das Feld `lir_version` steht ganz oben. Beim Laden wird es zuerst gelesen. Ein Leser akzeptiert genau seine Version und lehnt jede andere mit einer eigenen Meldung ab.
- Jede Änderung, die ein Leser kennen muss, erhöht die Version, auch ein neuer Knoten. Die Knotentypen sind in Rust keine `#[non_exhaustive]`-Aufzählungen: Ein neuer Knoten soll jeden Verbraucher am Übersetzen hindern, statt still übergangen zu werden (ADR 0010).
- Die L-IR der TODO-App liegt als `tests/lir/todo.lir.json` im Repo. Jede Änderung der Absenkung zeigt sich dort.
- v2 (O3, ADR 0020): Indizes haben das Feld `include`.

### 3.7 P-IR v2

Die P-IR beschreibt, wie eine Operation berechnet wird. `mesa_ir::pir::lower` leitet sie aus der L-IR ab, eins zu eins, weil es im MVP genau einen Plan gibt. Der Codegenerator liest nur die P-IR und schreibt ihre Schritte der Reihe nach aus. Alle Entscheidungen über die Bedeutung fallen in der Absenkung, nicht im Generator. `mesa explain` zeigt beide Formen.

**Abfragen** sind eine Pipeline: eine Quelle, optional `Filter`, dann `Project` und `Take n` (bei `Seq`) oder `One` (bei `Option`).

| Quelle | Aus | Bedeutung |
| --- | --- | --- |
| `Fetch table key` | `Get` | die Zeile mit diesem Schlüssel aus `t/<tabelle>` |
| `PrefixScan index key=[…]` | `IndexScan` | alle Einträge von `i/…` oder `iu/…` (`unique`), deren Schlüssel mit der Kodierung der Präfixwerte beginnt, danach `FetchRow` |
| `IndexOnly index key=[…]`, `Entry [...]` | `IndexScan` | dieselben Einträge in derselben Reihenfolge, aber jeder Record kommt aus dem Eintrag allein, ohne `FetchRow` (ADR 0020). `Entry` nennt je Spalte der Projektion ihren Ort: `rowkey`, `key(n, kodierung)` (Feld n des Indexschlüssels) oder `include(n)` (Feld n der `include`-Felder im Wert) |

**Wann `IndexOnly`.** Die Absenkung wählt `IndexOnly` statt `PrefixScan` mit `FetchRow`, wenn die Abfrage keinen `filter` hat und jede Spalte ihrer Projektion der Zeilenschlüssel, ein Feld des Indexschlüssels fester Breite (also kein `str`) oder ein `include`-Feld des Index ist. Das Ergebnis ist dasselbe; nur der Weg ist kürzer. Abfragen mit Filter lesen in P-IR v2 immer die Zeile.

Jeder Präfixwert trägt seine Schlüsselkodierung (`id`, `bool`, `str`, …). `Filter` verwirft Zeilen, bevor `Take` zählt. `exists(…)` wird zu einer Quelle ohne Filter und ohne Dekodieren der Zeile: Ein Schlüssel oder ein Indexeintrag genügt.

**Transaktionen** sind Schritte in einer Schreibtransaktion. `Insert`, `Update` und `Delete` nennen ihre eingebauten Prüfungen ausdrücklich, in der Reihenfolge aus Abschnitt 5.2:

| Schritt | Prüfungen |
| --- | --- |
| `Insert` | `NextId`, Zeile bilden, `CheckRef` für jedes `ref`-Feld, `CheckUnique` für jeden eindeutigen Index, `PutRow` mit allen Indizes |
| `Update` | `CheckRef` für jedes geänderte `ref`-Feld, `CheckUnique` für jeden eindeutigen Index mit einem geänderten Feld (die eigene Zeile zählt nicht), `PutRow` mit `reindex` = den Indizes mit einem geänderten Feld im Schlüssel (ihr Eintrag wandert und wird samt Wert neu geschrieben) und `rewrite` = den übrigen Indizes mit einem geänderten `include`-Feld (ihr Eintrag bleibt, nur der Wert wird neu geschrieben; ab P-IR v2) |
| `Delete` | `CheckNoRefs` für jedes `ref`-Feld irgendeiner Tabelle auf diese Tabelle, über den Index, der mit dem Feld beginnt (M2304), dann `DeleteRow` mit allen Indizes |

Ein `Guard` hat in P-IR v2 keinen Plan. Die Absenkung lehnt ihn ab, statt ihn still zu übergehen.

## 4. Abfragen

Eine Abfrage wertet ihre Zeilenquelle über dem zuletzt übernommenen Zustand aus. Sie ändert nichts und liest keine Uhr.

- `Option<R>` (aus `get`): der eine Record oder keiner. Ein Filter auf `get` ergibt keinen Record, wenn die Zeile ihn nicht erfüllt.
- `Seq<R>` (aus einem Indexzugriff): die Records in Indexreihenfolge, höchstens `limit` viele, dazu `truncated`.

Beispiel `open_todos(list)`: alle Zeilen von `todos` mit `list_id = list` und `done = false`, geordnet nach `created` und dann nach dem Schlüssel, als `TodoRow`, höchstens 500.

## 5. Transaktionen

### 5.1 Ablauf

1. **Zeit.** Die Uhr wird genau einmal gelesen, auch wenn `now()` nicht vorkommt. Die Zeit der Transaktion ist `max(Uhr, letzte Zeit + 1)`, bei der ersten Transaktion die Uhr selbst. Innerhalb der Transaktion liefert `now()` überall diesen Wert. Über alle übernommenen Transaktionen ist die Zeit streng monoton, auch wenn die Uhr zurückspringt.
2. **Anweisungen.** Sie laufen der Reihe nach auf einem Arbeitszustand. Jede Anweisung sieht die Wirkung der vorherigen: Ein `exists` nach einem `insert` findet die neue Zeile, ein `get` nach einem `delete` findet sie nicht mehr.
3. **Abbruch.** Bricht eine Anweisung ab, wird der Arbeitszustand verworfen. Der Zustand bleibt genau wie vorher, mit Zählern und letzter Zeit. Das Ergebnis ist der Abbruchgrund.
4. **Übernahme.** Läuft die Transaktion durch, wird der Arbeitszustand zum neuen Zustand, und die Zeit der Transaktion wird zur letzten Zeit. Das Ergebnis ist der Wert von `ret`, ohne `ret` ist es `()`.

Es gibt keine halben Transaktionen und keine Nebenläufigkeit: Transaktionen laufen nacheinander, Abfragen sehen nur übernommene Zustände.

### 5.2 Anweisungen

**`Read`.** Wertet `access` aus. Ist die Folge leer, bricht die Transaktion mit `else_abort` ab. Sonst wird die Zeile an `bind` gebunden. Die Bindung ist eine Kopie: Ein späteres `update` derselben Zeile ändert sie nicht.

**`AbortIf`.** Gilt `cond`, bricht die Transaktion mit `abort` ab.

**`Insert`.**
1. Der Zähler der Tabelle wird um 1 erhöht, der neue Schlüssel ist `IdScheme(Tabelle, Zähler)` (Abschnitt 5.4).
2. Die Zeile besteht aus dem neuen Schlüssel und den Werten aus `values`.
3. Zeigt ein `ref`-Feld auf eine Zeile, die es nicht gibt: Abbruch mit `ReferenceMissing`.
4. Hat eine andere Zeile in einem eindeutigen Index dieselben Werte: Abbruch mit `Conflict`.
5. Die Zeile wird eingefügt, `bind` erhält den neuen Schlüssel.

**`Update`.**
1. Die Zeile mit dem Schlüssel `key` wird gelesen. Dass es sie gibt, stellt die Prüfregel M2207 schon beim Übersetzen sicher (ADR 0010).
2. Die Felder aus `set` erhalten ihre neuen Werte. Der Schlüssel ändert sich nie (M2202).
3. Zeigt eines der geänderten `ref`-Felder auf eine fehlende Zeile: `ReferenceMissing`.
4. Hat eine **andere** Zeile in einem eindeutigen Index dieselben Werte: `Conflict`. Die eigene Zeile zählt nicht; ein `update` auf die alten Werte ist also kein Konflikt.
5. Die Zeile wird ersetzt. Indizes folgen von selbst, etwa wenn `set_done` das Feld `done` aus `by_list` ändert.

**`Delete`.**
1. Die Zeile mit dem Schlüssel `key` wird gelesen. Dass es sie gibt, stellt M2207 sicher.
2. Verweist irgendeine andere Zeile über ein `ref`-Feld auf sie: Abbruch mit `ReferenceInUse`.
3. Die Zeile wird entfernt.

**Reihenfolge der eingebauten Fehler.** Sie werden sofort bei der Anweisung geprüft, nicht erst am Ende der Transaktion. Innerhalb einer Anweisung kommt `ReferenceMissing` vor `Conflict`. Welches Feld oder welcher Index den Fehler auslöst, gehört nicht zum Ergebnis.

### 5.3 Abbruchgründe

Eine Transaktion bricht mit genau einem Grund ab:

- einer ihrer Abbruchmarken (`abort NotFound`), aufgelistet in `aborts`;
- einem der drei eingebauten Fehler `Conflict`, `ReferenceMissing` und `ReferenceInUse`, die jede Transaktion hat.

Ihre Codes im Protokoll stehen in `spec/protocol.md`, Abschnitt 3.2: feste Nummern für die eingebauten Fehler, ein Hash des Namens für die Abbruchmarken.

### 5.4 Schlüsselvergabe

`auto` bildet den Zählerstand über eine umkehrbare Permutation auf einen 64-Bit-Schlüssel ab (ADR 0006). Der Zähler beginnt bei 0, der erste Schlüssel einer Tabelle gehört zum Zählerstand 1. Ein Abbruch setzt den Zähler mit zurück. Die Permutation legt `spec/keys.md` fest, Abschnitt 2: ein Feistel-Netz über SipHash-2-4 mit einem Schlüssel je Tabelle. Der Referenzinterpreter nimmt die Abbildung über die Nahtstelle `IdScheme` entgegen. Seine eigenen Tests nutzen eine absichtlich nicht monotone Testabbildung, damit kein Test von der Einfügereihenfolge der Schlüssel abhängt. Der Vergleich mit der Laufzeit setzt dieselbe Permutation ein wie die Datenbank.

## 6. Aufrufe

Bevor eine Operation läuft, werden ihre Argumente geprüft: Anzahl, Typ, Enum-Variante und Längengrenze von Zeichenketten in Bytes. Ein ungültiges Argument ist ein Fehler des Aufrufs, kein Abbruch der Transaktion. Die Operation läuft dann gar nicht, auch die Uhr wird nicht gelesen. Der Server meldet sie als `Error(BadPayload)` mit einer Meldung, die den Parameter nennt, und hinterlässt keinen Eintrag in `_requests` (`spec/protocol.md`, Abschnitt 4).

## 7. Beispiele aus der TODO-App

| Operation | Bedeutung |
| --- | --- |
| `create_list("")` | bricht mit `EmptyTitle` ab, bevor etwas geschrieben wird |
| `create_list(t)` mit vorhandenem `t` | `Conflict` aus `lists.by_title`; der Zähler von `lists` bleibt stehen |
| `add_todo(l, …)` mit unbekanntem `l` | `ListNotFound` aus dem `get`; `ReferenceMissing` ist dahinter nicht mehr erreichbar |
| `set_done(t, true)` | die Aufgabe verschwindet aus `open_todos` und erscheint in `done_todos`, dort weiter nach `created` geordnet |
| `delete_list(l)` | `NotEmpty`, solange irgendeine Aufgabe (offen oder erledigt) auf `l` verweist |

Die Szenarien in `crates/mesa-ref/tests/` führen diese und weitere Fälle mit erwarteten Ergebnissen aus.

## 8. Was später festgelegt wird

Schlüsselkodierung und Permutation stehen seit S3 in `spec/keys.md`, Speicherlayout, Katalog und Zeilenformat in `spec/storage.md`.

| Thema | Schritt |
| --- | --- |
| Nummern der Abbruchcodes, Fehler bei ungültigen Argumenten, Wiederholungsschutz | S4, `spec/protocol.md` |
