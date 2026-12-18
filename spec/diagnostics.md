# Diagnosen und Prüfregeln

Stand: O3, MVP-Konzept 0.3, Abschnitt 3.5, und ADR 0010, 0012, 0013, 0014 und 0020.

## Codes sind stabil

Diagnosecodes gehören zu den Dingen, die schon jetzt richtig sein müssen (Konzept, Abschnitt 11). Tests und später Agenten verlassen sich auf sie. Deshalb gilt:

- Ein vergebener Code wird nie umnummeriert und nie für eine andere Regel wiederverwendet.
- Eine Regel, die wegfällt, behält ihren Code als „zurückgezogen“ in dieser Liste.
- Neue Codes kommen ans Ende ihres Bereichs.
- Die Quelle der Wahrheit ist `mesa_syntax::diag::codes`. Der Test `every_code_has_a_fail_case` verlangt zu jedem Fehlercode einen Fehlfall `tests/fail/<code>-<name>.mesa` und zu jeder Warnung einen Warnfall `tests/warn/<code>-<name>.mesa`.

| Bereich | Inhalt |
| --- | --- |
| `M1xxx` | Lexer und Syntax |
| `M20xx` | Namen und Typen |
| `M21xx` | Abfragen |
| `M22xx` | Transaktionen |
| `M23xx` | Schema |
| `M24xx` | Protokoll (Methoden-IDs, Abbruchcodes) |
| `M25xx` | Warnungen |

## Fehler und Warnungen

Ein **Fehler** (`error[…]`) bricht `mesa check`, `explain` und `build` mit Exit-Code 1 ab. Eine **Warnung** (`warning[…]`) wird gemeldet, aber der Befehl läuft weiter und endet erfolgreich (ADR 0020). Warnungen gibt es nur für ein fehlerfreies Programm: Solange ein Fehler gemeldet wird, erscheinen keine Warnungen. Nach den Warnungen folgt auf stderr die Zeile `mesa check: <n> Warnung(en) in <projekt>`.

Ein Warnfall unter `tests/warn/` endet mit Exit-Code 0, seine Ausgabe auf stderr steht in `<fall>.expected` und enthält nur Warnungen seines Codes oder nichts. Je Warnung gibt es mindestens einen Fall mit und einen ohne sie.

## Form einer Diagnose

Jede Diagnose hat einen Code, eine Meldung, eine Hauptstelle mit Beschriftung, optional weitere Stellen und immer einen Hinweis:

```
error[M2104]: Indexzugriff nennt kein Präfix von todos.by_list(list_id, done, created)
   --> m2104-praefix.mesa:28:3
   |
28 |   todos.by_list(done = false)
   |   ^^^^^^^^^^^^^^^^^^^^^^^^^^^ `done` steht an zweiter Stelle, `list_id` fehlt
   |
   = hinweis: gib zuerst `list_id = …` an oder lege einen Index an, der mit `done` beginnt
```

Der Parser bricht beim ersten Syntaxfehler ab. Die Typprüfung meldet alle Verstöße, sortiert nach Stelle.

## Liste

| Code | Bedeutung | Regel | Fehlfall |
| --- | --- | --- | --- |
| M1001 | unerwartetes Zeichen | Lexik | `m1001-zeichen` |
| M1002 | Zeichenkette nicht abgeschlossen | Lexik | `m1002-zeichenkette` |
| M1003 | Zahl zu groß (über 2^64 − 1) | Lexik | `m1003-zahl` |
| M1004 | unerwartetes Symbol | Grammatik | `m1004-symbol` |
| M1005 | Schlüsselwort oder reserviertes Wort (`ctx`) als Name | Grammatik, Konzept 10 | `m1005-reserviert` |
| M1006 | Teil der Abfrage doppelt oder in falscher Reihenfolge | 3.3 | `m1006-reihenfolge` |
| M1007 | `return` ist nicht die letzte Anweisung | 3.4 | `m1007-return` |
| M1008 | `\` in einer Zeichenkette (reserviert für Escapes) | ADR 0009 | `m1008-backslash` |
| M2001 | Name doppelt vergeben (auch eingebaute Typen und Fehler) | 3.5 Namen | `m2001-doppelt` |
| M2002 | unbekannter Typ | 3.5 Namen | `m2002-typ` |
| M2003 | unbekannte Tabelle | 3.5 Namen | `m2003-tabelle` |
| M2004 | unbekanntes Feld | 3.5 Namen | `m2004-feld` |
| M2005 | unbekannter Name (Parameter, Variable) | 3.5 Namen | `m2005-name` |
| M2006 | unbekannter Index | 3.5 Namen | `m2006-index` |
| M2007 | unbekannte Enum-Variante | 3.5 Typen | `m2007-variante` |
| M2008 | Name in `filter` ist zugleich Feld und Parameter | 3.5 Namen | `m2008-mehrdeutig` |
| M2009 | `now()` außerhalb einer Transaktion | 3.4 | `m2009-now` |
| M2010 | Typen passen nicht | 3.5 Typen | `m2010-typen` |
| M2011 | Literal passt nicht in den Typ (Länge, Zahlenbereich) | 3.5 Längengrenzen von Literalen | `m2011-literal` |
| M2012 | `str[..M]` in `str[..N]` mit M > N | 3.5 Typen | `m2012-grenze` |
| M2013 | ID-Typen nicht austauschbar (auch mit `u64` und Zahlen) | 3.5 getrennte ID-Typen | `m2013-id` |
| M2014 | Typ an dieser Stelle nicht erlaubt | 3.1 | `m2014-typ` |
| M2101 | `get`, `update`, `delete` nicht mit genau einem Schlüssel | 3.5 `get` nur auf dem Schlüssel | `m2101-get` |
| M2102 | Indexzugriff mit unbenanntem Argument | 3.3 | `m2102-unbenannt` |
| M2103 | Rückgabetyp passt nicht zum Zugriff | 3.3 | `m2103-rueckgabe` |
| M2104 | Indexzugriff nennt kein Präfix des Index | 3.5 echtes Präfix | `m2104-praefix` |
| M2105 | `Seq`-Ergebnis ohne `limit` | 3.5 `limit` bei `Seq` | `m2105-limit` |
| M2106 | Schreibzugriff in Abfrage oder `exists` | 3.5 ohne Schreibzugriff | `m2106-schreiben` |
| M2107 | optionaler Wert in einer Bedingung | 3.5 kein Filterfeld optional | `m2107-optional` |
| M2108 | `map` fehlt oder passt nicht zum Record | 3.3 | `m2108-map` |
| M2109 | `limit` bei `get` oder `limit 0` | 3.3 | `m2109-limit` |
| M2110 | Bedingung in `filter` hat keine erlaubte Form | 3.3 | `m2110-filter` |
| M2201 | `insert` setzt nicht alle Felder | 3.5 `insert` vollständig | `m2201-insert` |
| M2202 | `update` ändert den Schlüssel | 3.5 `update` ohne Schlüssel | `m2202-update` |
| M2203 | `abort` ohne Namen | 3.5 `abort` mit Namen | `m2203-abort` |
| M2204 | `auto` fehlt am Schlüssel oder steht anderswo | 3.4 | `m2204-auto` |
| M2205 | Anweisung hat keine erlaubte Form | 3.4 | `m2205-anweisung` |
| M2206 | Rückgabe fehlt oder ist nicht deklariert | 3.4 | `m2206-rueckgabe` |
| M2207 | `update` oder `delete` ohne vorher gelesene Zeile | ADR 0010 | `m2207-ohne-get` |
| M2301 | Tabelle ohne oder mit mehreren Schlüsselfeldern | 3.2 | `m2301-schluessel` |
| M2302 | Schlüsselfeld ist nicht `u64` | 3.2 | `m2302-u64` |
| M2303 | optionales Feld als Schlüssel oder im Index | 3.5 kein Schlüsselfeld optional | `m2303-optional` |
| M2304 | `ref` ohne Index, der mit dem Feld beginnt | 3.5 `ref` mit Index | `m2304-ref-index` |
| M2305 | `ref` zeigt nicht auf den Schlüssel, oder das Feld ist nicht `Id<Ziel>` | 3.2 | `m2305-ref-ziel` |
| M2306 | Enum mit mehr als 255 Varianten | ADR 0012 | `m2306-enum-varianten` |
| M2307 | Schlüssel eines Index kann länger als 511 Bytes werden | ADR 0013 | `m2307-schluessellaenge` |
| M2308 | `include` nennt ein Indexfeld oder den Zeilenschlüssel | ADR 0020 | `m2308-include-schluessel` |
| M2401 | zwei Operationen haben dieselbe Methoden-ID | ADR 0014 | `m2401-methoden-id` |
| M2402 | zwei Abbrüche einer Transaktion haben denselben Code | ADR 0014 | `m2402-abbruchcode` |
| M2501 | **Warnung:** eine Abfrage liest jede Zeile aus der Tabelle, obwohl `include` sie aus dem Index liefern könnte | ADR 0020 | `tests/warn/m2501-abdeckend`, `m2501-abdeckend-behoben` |

## Typregeln

Diese Regeln setzt `mesa-check` um. Wo das Konzept sie nicht ausdrücklich nennt, sind sie aus `todo.mesa` abgeleitet und als offene Punkte im Bericht zu S1 vermerkt.

**Werttypen** sind `bool`, `i64`, `u64`, `timestamp`, `str[..N]` mit N ≥ 1, Enums und `Id<T>` mit einer Tabelle `T`, jeweils auch optional mit `?`. Sie sind erlaubt für Felder, Record-Felder, Parameter und die Rückgabe einer Transaktion. `Seq<R>` und `Option<R>` mit einem Record `R` gibt es nur als Rückgabe einer Abfrage.

**Schlüssel.** Das Schlüsselfeld wird als `u64 key` deklariert. Als Wert hat es den Typ `Id<T>` der eigenen Tabelle. `get`, `update` und `delete` erwarten genau ein unbenanntes Argument vom Typ `Id<T>`. `T.insert` liefert `Id<T>`.

**Zuweisung** von einem Wert des Typs S an ein Ziel des Typs Z ist erlaubt, wenn
- S = Z gilt,
- S = `str[..M]` und Z = `str[..N]` mit M ≤ N (sonst M2012),
- Z = `X?` und S an `X` oder S = `Y?` an `X?` zuweisbar ist.

Ein optionaler Wert passt nie in ein Pflichtziel (M2010). `Id<A>`, `Id<B>` und `u64` sind gegenseitig nicht zuweisbar (M2013).

**Literale.** Zahlen passen in `u64` (0 bis 2^64 − 1), `i64` und `timestamp` (−2^63 bis 2^63 − 1), aber nie in `Id<T>` (M2013). Eine Zeichenkette passt in `str[..N]`, wenn sie höchstens N Bytes lang ist (M2011), und in ein Enum, wenn sie eine Variante nennt (M2007). `true` und `false` passen in `bool`.

**Vergleiche** sind nur zwischen gleichen Typen erlaubt, wobei `str` mit beliebigen Grenzen verglichen werden kann. Optionale Werte und ganze Zeilen sind in Bedingungen nicht erlaubt (M2107, M2010). Zwei Literale zu vergleichen ist ein Fehler (M2010).

**`filter`.** Jeder Vergleich hat genau ein Feld der Zeile auf einer Seite und einen Parameter oder ein Literal auf der anderen (M2110). Ein Name, der zugleich Feld und Parameter ist, ist mehrdeutig (M2008).

**`map`** wählt genau die Felder des Rückgabe-Records aus, in beliebiger Reihenfolge. Jedes Feld muss an das gleichnamige Record-Feld zuweisbar sein.

**Bedingungen in Transaktionen** verwenden Parameter, Variablen, Felder gelesener Zeilen (`x.feld`), `now()`, Literale und `exists(<Zugriff>)`. Ein Zugriff in `exists` ist `get` oder ein Indexzugriff und braucht kein `limit`.

**`update` und `delete`** brauchen eine Zeile, deren Existenz feststeht: Vorher steht in derselben Transaktion `let x = T.get(k) else abort …` oder `let k = T.insert { … }` derselben Tabelle, und der Schlüssel wird genauso geschrieben (`k`, bei einer gelesenen Zeile auch `x.<schlüssel>`). Ein `delete` auf der Tabelle macht alle bis dahin bekannten Zeilen dieser Tabelle wieder unsicher (M2207, ADR 0010). Zur Laufzeit kann `update` oder `delete` deshalb keine fehlende Zeile treffen.

**Enums** haben höchstens 255 Varianten. Im Schlüssel steht eine Variante als ein Byte `00` bis `FE`, das Byte `FF` ist reserviert (ADR 0012, `spec/keys.md`) (M2306).

**Länge von Indexschlüsseln.** LMDB nimmt Schlüssel bis 511 Bytes. Die größte kodierte Länge eines Indexschlüssels ist die Summe seiner Felder nach `spec/keys.md`: `bool` und Enums 1 Byte, `i64`, `u64`, `timestamp` und `Id<T>` 8 Bytes, `str[..N]` bis zu 2N + 2 Bytes (jedes Nullbyte wird verdoppelt, dazu die Endmarke). Ein nicht eindeutiger Index hängt den Zeilenschlüssel mit 8 Bytes an, ein eindeutiger nicht (`spec/storage.md`). Überschreitet die Summe 511, meldet der Compiler M2307. Ein einzelnes `str` darf deshalb in einem eindeutigen Index höchstens `str[..254]` sein, in einem nicht eindeutigen höchstens `str[..250]`.

**`include`.** `index name(f1, …) include(g1, …)` legt die Felder `g1, …` zusätzlich in jeden Indexeintrag (ADR 0020, `spec/storage.md`). `include` ist nur an dieser Stelle ein Wort, sonst ein gewöhnlicher Name. Jedes Feld muss es geben (M2004) und darf nur einmal vorkommen (M2001). Ein Feld des Indexschlüssels oder das Schlüsselfeld der Tabelle steht schon im Eintrag und ist in `include` ein Fehler (M2308). Optionale Felder sind erlaubt, weil `include` nicht zum Schlüssel gehört.

**Abdeckender Index (Warnung M2501).** Die Regel ist bewusst einfach. Gewarnt wird für eine Abfrage, wenn
- sie über einen Index liest (`T.<index>(…)`) und keinen `filter` hat; nur solche Abfragen beantwortet die P-IR aus dem Index allein;
- kein Feld ihres Records ein `str`-Feld des Indexschlüssels ist, weil die Schlüsselkodierung einer Zeichenkette nicht zurückgelesen wird;
- mindestens ein Feld ihres Records weder der Zeilenschlüssel noch ein Feld des Indexschlüssels noch in `include` ist.

Der Hinweis nennt den ganzen Index mit `include`: die vorhandenen `include`-Felder, danach die fehlenden in Tabellenreihenfolge. Jede betroffene Abfrage bekommt eine eigene Warnung. Ob sich das lohnt, entscheidet der Mensch: `include` kostet Platz und macht Schreiben etwas teurer.

**Methoden-IDs und Abbruchcodes** sind Hashes (`spec/protocol.md`, Abschnitt 3): die Methoden-ID über die kanonische Signatur der Operation, der Abbruchcode über den Namen. Zwei Operationen mit derselben Methoden-ID (M2401) oder zwei Abbrüche einer Transaktion mit demselben Code (M2402) brechen den Build ab. Es gibt keinen stillen Ausweg; eine der beiden muss umbenannt werden. Diese Prüfung läuft erst, wenn alle anderen Regeln erfüllt sind, weil die Signatur ein geprüftes Programm voraussetzt.

**Abbruchnamen** dürfen nicht `Conflict`, `ReferenceMissing` oder `ReferenceInUse` heißen. Diese drei Fehler gibt es immer (M2001).

**Namensräume.** Enums, Tabellen, Records, Abfragen und Transaktionen teilen sich einen Namensraum. Felder, Indizes, Parameter und Variablen haben je Tabelle bzw. Operation einen eigenen Namensraum. `_` bindet nichts.
