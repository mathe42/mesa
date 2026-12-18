# Speicherlayout

Stand: S4, Formatversion 1, MVP-Konzept 0.3 (Abschnitte 7, 8 und 11), ADR 0002, 0005, 0006 und 0013.

Dieses Dokument legt fest, wie eine Mesa-Datenbank in LMDB liegt: die benannten Datenbanken, der Katalog, das Format der Zeilen, die Schema-Prüfsumme und der Wiederholungsschutz. Wie einzelne Werte in Schlüsseln stehen und wie `auto` Schlüssel vergibt, steht in `spec/keys.md`. Alles hier gehört zu **Formatversion 1**. Eine Änderung braucht eine neue Formatversion.

Umsetzung: `crates/mesa-runtime`, Zeilen in `crates/mesa-codec/src/row.rs`, Prüfsumme in `crates/mesa-ir/src/digest.rs`.

## 1. Umgebung

Eine Datenbank ist eine LMDB-Umgebung im Verzeichnis `data_dir` aus `mesa.toml`, mit den Dateien `data.mdb` und `lock.mdb`. Ihre Größe ist `map_size`. Das Verzeichnis gehört allein dem Mesa-Server: Niemand sonst verändert die Dateien, und es liegt nicht auf einem Netzwerk-Dateisystem (ADR 0013, Bedingung für das Öffnen).

Schreibtransaktionen werden synchron übernommen. Mesa setzt keine LMDB-Flags, die die Dauerhaftigkeit abschwächen.

## 2. Benannte Datenbanken

| Name | Schlüssel | Wert |
| --- | --- | --- |
| `t/<tabelle>` | Zeilenschlüssel (`Id<T>`, 8 Bytes) | Zeile (Abschnitt 4) |
| `i/<tabelle>/<index>` | Indexfelder, danach der Zeilenschlüssel | leer |
| `iu/<tabelle>/<index>` | Indexfelder | Zeilenschlüssel, 8 Bytes |
| `_catalog` | ASCII-Name | Abschnitt 5 |
| `_requests` | Vorgangs-ID, 16 Bytes | Abschnitt 6 |

- Alle Schlüssel sind nach `spec/keys.md` kodiert. Ein nicht eindeutiger Index (`i/`) hängt den Zeilenschlüssel an. So ist jeder Eintrag eindeutig, und bei gleichen Indexwerten ordnet der Schlüssel. Ein eindeutiger Index (`iu/`) hat je Wertkombination genau einen Eintrag. Sein Wert nennt die Zeile.
- Ein Indexzugriff mit einem Präfix der Indexfelder durchläuft alle Einträge, deren Schlüssel mit der Kodierung des Präfixes beginnen (`spec/keys.md`, Abschnitt 1.3), in Byte-Reihenfolge. Das ist die Reihenfolge aus `spec/semantics.md`, Abschnitt 3.4.
- Nach jeder übernommenen Transaktion gilt: Jede Zeile hat in jedem Index ihrer Tabelle genau einen Eintrag mit ihren aktuellen Werten, und es gibt keine weiteren Einträge.
- Beispiel aus der TODO-App: `t/lists`, `t/todos`, `iu/lists/by_title`, `i/todos/by_list`, `_catalog` und `_requests`.

## 3. Schema-Prüfsumme

Der Katalog speichert SHA-256 über die **kanonische JSON-Form** des Schemas, mit dem die Datenbank angelegt wurde. Ein Server mit anderer Prüfsumme verweigert den Start (Abschnitt 7). Die kanonische Form enthält genau das, was die gespeicherten Daten prägt:

- ein Objekt `{"enums": […], "tables": […]}`;
- je Enum `{"name", "variants"}`. Die Enums sind nach Namen sortiert, die Varianten stehen in Deklarationsreihenfolge, weil ihre Nummer gespeichert wird;
- je Tabelle `{"name", "key", "fields", "indexes"}`, nach Namen sortiert;
- je Feld `{"name", "ty", "ref"}` in Deklarationsreihenfolge, weil die Zeilen die Felder in dieser Reihenfolge speichern. `ty` steht in Mesa-Schreibweise, etwa `"str[..200]"`, `"Id<lists>"`, `"Priority"` oder `"timestamp?"`; das Schlüsselfeld hat `"Id<tabelle>"`. `ref` ist die Zieltabelle oder `null`;
- je Index `{"name", "fields", "unique"}`, nach Namen sortiert. Hat der Index `include`-Felder (ab Formatversion 2, ADR 0020), folgt nach `"unique"` noch `"include"` mit ihren Namen in Deklarationsreihenfolge. Ohne `include` fehlt der Schlüssel ganz; ein Schema ohne `include` behält so die Prüfsumme, die es in Formatversion 1 hatte;
- Records gehören nicht dazu.

Sortiert wird bytweise nach dem Namen. Die Schlüssel der Objekte stehen genau in der angegebenen Reihenfolge, ohne Leerzeichen und ohne Zeilenumbruch. Namen sind ASCII-Bezeichner, Escapes kommen nicht vor. Die Prüfsumme hängt nicht an der JSON-Form der L-IR: Eine neue L-IR-Version ändert sie nur, wenn sich das Gespeicherte ändert.

**Beispiel.** Das Schema

```mesa
enum Color { red, green }
table items {
  id:    u64 key
  name:  str[..20]
  color: Color?
  index by_name(name) unique
}
```

hat die kanonische Form

```json
{"enums":[{"name":"Color","variants":["red","green"]}],"tables":[{"name":"items","key":"id","fields":[{"name":"id","ty":"Id<items>","ref":null},{"name":"name","ty":"str[..20]","ref":null},{"name":"color","ty":"Color?","ref":null}],"indexes":[{"name":"by_name","fields":["name"],"unique":true}]}]}
```

und die Prüfsumme `313934a6efb49fae9d6f42ea4ec1911d189e18d27c25186d752ead11eff30824`. Die TODO-App hat `b33f718aa2ef1801e44f608e678cdfb09fb967fc5150a99b14d9eadc8d8b5c82`. Beide Werte prüfen die Tests in `crates/mesa-ir/src/digest/tests.rs`.

## 4. Zeilen

Der Wert in `t/<tabelle>` ist ein **Formatbyte**, danach die Felder:

| Formatbyte | Bedeutung |
| --- | --- |
| `00` | ungültig; so fallen genullte oder leere Werte auf |
| `01` | postcard 1.x über die Felder **ohne das Schlüsselfeld**, in Tabellenreihenfolge |
| `02`–`FF` | frei für spätere Formate, etwa eines mit Feldzugriff (ADR 0002) |

Der Schlüssel steht nur im LMDB-Schlüssel und wird im Wert nicht wiederholt (ADR 0013).

Format `01` kodiert die Felder nach dem Datenformat von postcard 1.x:

| Typ | Kodierung |
| --- | --- |
| `bool` | ein Byte `00` oder `01` |
| `u64`, `Id<T>` | varint (LEB128, 7 Bit je Byte, niedrigste zuerst) |
| `i64`, `timestamp` | zigzag (`0, -1, 1, -2, …` → `0, 1, 2, 3, …`), dann varint |
| `str[..N]` | Länge in Bytes als varint, dann die UTF-8-Bytes |
| `enum` | Variantennummer als varint |
| `T?` | `00` für keinen Wert, `01` und der Wert für einen |

Nach dem letzten Feld folgt nichts. Ein Leser lehnt unbekannte Formatbytes und übrige Bytes ab.

**Beispiel.** Die Zeile von `todos` mit `list_id` = 300, `title` = `"Milch"`, `done` = `false`, `priority` = `high`, `due` = keiner, `created` = −2 ist

```
01 · AC 02 · 05 4D 69 6C 63 68 · 00 · 02 · 00 · 03
```

Mit `due` = 1 steht statt `00` dort `01 02`. Beides prüft `crates/mesa-codec/tests/rows.rs`.

## 5. Katalog `_catalog`

Die Schlüssel sind ASCII-Zeichenketten ohne Endmarke. Zahlen stehen in Schlüsselkodierung (`spec/keys.md`).

| Schlüssel | Wert | Länge |
| --- | --- | --- |
| `format` | Formatversion als `u32` Big-Endian, heute `00 00 00 01` | 4 |
| `schema` | Schema-Prüfsumme (Abschnitt 3) | 32 |
| `last_time` | Zeit der letzten übernommenen Transaktion, `i64` in Schlüsselkodierung; fehlt bis zur ersten | 8 |
| `auto/<tabelle>` | Zähler für `auto`, `u64` Big-Endian, anfangs 0 | 8 |
| `idkey/<tabelle>` | Permutationsschlüssel der Tabelle (`spec/keys.md`, Abschnitt 2.2) | 16 |

- **Zähler und Zeit** werden in derselben Schreibtransaktion fortgeschrieben wie die Daten. Ein Abbruch verwirft sie mit, so wie `spec/semantics.md`, Abschnitt 5.1, es verlangt.
- **Zeit einer Transaktion.** Die Uhr wird zu Beginn genau einmal gelesen. `now = max(Uhr, last_time + 1)`, ohne `last_time` ist es die Uhr selbst. Beim Übernehmen wird `now` zu `last_time`. Weil `last_time` gespeichert ist, bleibt die Zeit auch über einen Neustart streng monoton (ADR 0005).

## 6. Wiederholungsschutz `_requests`

Festgelegt in S3, benutzt ab S4 mit dem Protokoll (Konzept, Abschnitt 8; `spec/protocol.md`, Abschnitt 5).

**Schlüssel:** die Vorgangs-ID, 16 Bytes, so wie sie im Rahmen steht. Die Vorgangs-ID 0 steht für Abfragen und ist nie ein Eintrag.

**Wert:**

| Teil | Länge |
| --- | --- |
| Formatbyte `01` | 1 |
| Methoden-ID, `u32` Big-Endian | 4 |
| Fingerabdruck der Parameter: SHA-256 über ihre kanonische Kodierung | 32 |
| Zeit der Transaktion, `i64` in Schlüsselkodierung | 8 |
| gespeicherte Antwort: Status (1 Byte), ein reserviertes Byte `00`, Flags (2 Bytes), Code (4 Bytes), danach die Nutzlast; alles wie im Antwortrahmen, ohne Magic, Version und Länge | Rest |

- Der Eintrag wird in derselben Schreibtransaktion geschrieben wie die Wirkung der Transaktion.
- Gespeichert wird das Endergebnis, `Ok` oder `Abort` (Bauplan, Kommunikationsschicht). Der Rumpf der Transaktion läuft in einer verschachtelten LMDB-Transaktion. Bei einem Abbruch wird nur sie verworfen: Zeilen, Indizes und Zähler bleiben wie vorher, `last_time` wird nicht fortgeschrieben, aber der Eintrag in `_requests` wird in der äußeren Transaktion geschrieben und übernommen. Die Zeit im Eintrag ist dann die Zeit, die die Transaktion gehabt hätte.
- Eine Wiederholung mit derselben Methode und demselben Fingerabdruck liefert die gespeicherte Antwort. Eine andere Methode oder ein anderer Fingerabdruck ergibt `RequestIdReused`. Beides liest die Uhr nicht und schreibt nichts.
- Ein Aufruf mit ungültigen Argumenten läuft nie (`spec/semantics.md`, Abschnitt 6) und hinterlässt keinen Eintrag, ebenso jeder andere Fehler (`Error(…)`).
- Der Fingerabdruck ist SHA-256 über die postcard-Kodierung der dekodierten Parameter (`spec/protocol.md`, Abschnitte 4 und 5). Aufbewahrungsfristen kommen später; das Zeitfeld macht sie möglich.

## 7. Anlegen und Öffnen

Beim Start öffnet der Server die Umgebung mit einer Beschreibung seines Schemas: Prüfsumme, Tabellen, Indizes.

| Zustand | Verhalten |
| --- | --- |
| Die Umgebung enthält keine benannte Datenbank. | **Anlegen**, in einer einzigen Schreibtransaktion: alle Datenbanken aus Abschnitt 2, `format` = 1, `schema`, je Tabelle `auto/<tabelle>` = 0 und `idkey/<tabelle>` aus der Zufallsquelle des Betriebssystems (Tests geben feste Schlüssel vor). `last_time` fehlt. |
| Es gibt benannte Datenbanken, aber keinen `_catalog`. | Abweisung: keine Mesa-Datenbank. |
| `format` fehlt oder ist nicht 1. | Abweisung mit beiden Versionen. Geprüft wird das vor allem anderen. |
| `schema` weicht ab. | Abweisung mit beiden Prüfsummen. Migrationen gibt es noch nicht. |
| Eine erwartete Datenbank oder ein Katalogeintrag fehlt oder hat die falsche Länge. | Abweisung: Datenbank beschädigt. |

Abweisen heißt: Der Server startet nicht und ändert nichts.
