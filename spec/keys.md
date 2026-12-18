# Schlüsselkodierung und Schlüsselvergabe

Stand: S3, Formatversion 1 und 2 (in Formatversion 2 unverändert, ADR 0020), MVP-Konzept 0.3 (Abschnitte 7 und 11), ADR 0006, 0012 und 0013.

Dieses Dokument legt fest, wie Werte in Schlüsseln stehen und wie `auto` Schlüssel vergibt. Beides steckt in jeder gespeicherten Datei, in jedem Verweis und in der Reihenfolge jedes Indexzugriffs. **Es ist endgültig.** Eine Änderung braucht eine neue Formatversion und eine Migration aller Daten.

Umsetzung: `crates/mesa-codec/src/key.rs`, `ids.rs` und `siphash.rs`. Tests: `crates/mesa-codec/tests/keys.rs` und `ids.rs`. Wo im Speicher welche Schlüssel stehen, beschreibt `spec/storage.md`.

## 1. Kodierung der Werte

| Typ | Kodierung | Länge |
| --- | --- | --- |
| `u64`, `Id<T>` | der Wert als 8 Bytes Big-Endian | 8 |
| `i64`, `timestamp` | der Wert als 8 Bytes Big-Endian im Zweierkomplement, dann das oberste Bit umgedreht | 8 |
| `bool` | `00` für `false`, `01` für `true` | 1 |
| `enum` | ein Byte mit der Variantennummer in Deklarationsreihenfolge, `00` bis `FE`; `FF` ist reserviert | 1 |
| `str[..N]` | die UTF-8-Bytes; jedes Byte `00` wird zu `00 FF`; am Ende `00 00` | 2 bis 2N + 2 |
| zusammengesetzt | die Teile ohne Trennzeichen hintereinander | Summe |

Optionale Werte kommen in Schlüsseln nicht vor (M2303).

### 1.1 Beispiele

Diese Beispiele prüft `examples_from_the_spec` in `tests/keys.rs` Byte für Byte.

| Wert | Bytes |
| --- | --- |
| `u64` 0 | `00 00 00 00 00 00 00 00` |
| `u64` 1 | `00 00 00 00 00 00 00 01` |
| `Id<T>` 2^64 − 1 | `FF FF FF FF FF FF FF FF` |
| `i64` −2^63 | `00 00 00 00 00 00 00 00` |
| `i64` −1 | `7F FF FF FF FF FF FF FF` |
| `i64` 0 | `80 00 00 00 00 00 00 00` |
| `i64` 1 | `80 00 00 00 00 00 00 01` |
| `timestamp` 2^63 − 1 | `FF FF FF FF FF FF FF FF` |
| `false`, `true` | `00`, `01` |
| `Priority.low`, `Priority.high` aus `enum Priority { low, normal, high }` | `00`, `02` |
| Variante Nr. 254, die letzte mögliche | `FE` |
| `""` | `00 00` |
| `"a"` | `61 00 00` |
| `"a\0"` (a, dann ein Nullbyte) | `61 00 FF 00 00` |
| `"ab"` | `61 62 00 00` |
| `"\0\0"` | `00 FF 00 FF 00 00` |
| `"ä"` | `C3 A4 00 00` |
| `(list_id = 7, done = false, created = 1000)` und Zeilenschlüssel 42, wie in `i/todos/by_list` | `00 00 00 00 00 00 00 07` · `00` · `80 00 00 00 00 00 03 E8` · `00 00 00 00 00 00 00 2A` |

### 1.2 Warum das ordnungserhaltend ist

Die Bytes zweier Schlüssel werden lexikographisch verglichen, wie LMDB es tut: Das erste unterschiedliche Byte entscheidet, ein echtes Präfix ist kleiner. Zu zeigen ist, dass dieser Vergleich dieselbe Ordnung ergibt wie die Wertordnung aus `spec/semantics.md`, Abschnitt 1.

- **`u64`, `Id<T>`:** Big-Endian stellt das höchstwertige Byte nach vorn. Gleich lange Byte-Folgen vergleichen sich dann wie die Zahlen.
- **`i64`, `timestamp`:** Im Zweierkomplement haben negative Zahlen das oberste Bit 1, deshalb vergleichen sich die Bytes nicht wie die Zahlen. Das Umdrehen des obersten Bits ist dasselbe wie die Addition von 2^63 modulo 2^64. Es bildet −2^63 … 2^63 − 1 monoton auf 0 … 2^64 − 1 ab. Danach gilt das Argument für `u64`.
- **`bool`:** `false < true` und `00 < 01`.
- **`enum`:** Die Varianten sind in Deklarationsreihenfolge geordnet, die Bytes `00 … FE` ebenso. Nur hinten erweiterbar heißt: Neue Varianten bekommen größere Nummern und sortieren hinten, gespeicherte Schlüssel bleiben gültig.
- **`str`:** Die Zeichenketten werden bytweise verglichen, ein echtes Präfix ist kleiner. Ein Byte `b ≠ 00` steht unverändert da. Ein `00` wird zu `00 FF`, das Ende zu `00 00`. Am ersten Unterschied der beiden Zeichenketten treffen sich daher:
  - zwei verschiedene Bytes ungleich `00`: Sie stehen unverändert da und entscheiden richtig;
  - `00` gegen `b ≠ 00`: kodiert `00 FF` gegen `b`, und `00 < b`;
  - das Ende der kürzeren gegen ein weiteres Byte der längeren: `00 00` gegen `00 FF` oder gegen `b ≠ 00`, in beiden Fällen ist das Ende kleiner. So ist ein echtes Präfix kleiner, wie verlangt.
- **Zusammengesetzt:** Jeder Teil ist **präfixfrei**. Feste Längen sind es von selbst. In einer kodierten Zeichenkette bildet jedes `00`, von vorn gelesen, mit dem nächsten Byte entweder ein Escape (`00 FF`) oder das Ende (`00 00`); das Ende ist also ohne Blick auf die folgenden Teile erkennbar. Keine Kodierung eines Teils ist deshalb echtes Präfix einer anderen Kodierung desselben Typs. Der erste Teil, in dem sich zwei Schlüssel unterscheiden, entscheidet also den Bytevergleich, bevor die folgenden Teile beginnen. Das ist genau die lexikographische Ordnung der Tupel.

Aus der Ordnungstreue folgt die **Injektivität**: Verschiedene Werte vergleichen sich ungleich, also auch ihre Kodierungen.

### 1.3 Präfixe

Ein Indexzugriff wie `todos.by_list(list_id = l, done = false)` sucht alle Schlüssel, deren erste Teile gleich den angegebenen Werten sind. Weil die Kodierung eine einfache Aneinanderreihung ist, gilt: Ein Tupel beginnt genau dann mit den Werten `p`, wenn seine Kodierung mit der Kodierung von `p` beginnt. Steht eine Zeichenkette am Ende von `p`, gehört ihre Endmarke dazu: `"ab"` passt nicht auf `"abc"`.

### 1.4 Dekodieren

Wer die Typen der Teile kennt, liest einen Schlüssel von vorn nach hinten zurück. Angenommen wird nur genau die Form, die der Kodierer schreibt. Jede Abweichung ist ein Fehler:

- `bool` ist nicht `00` oder `01`;
- das Enum-Byte ist `FF` oder größer als die letzte Variante;
- in einer Zeichenkette folgt auf `00` weder `00` noch `FF`;
- die Bytes einer Zeichenkette sind kein gültiges UTF-8;
- der Schlüssel endet mitten in einem Teil, oder nach dem letzten Teil bleiben Bytes übrig.

Damit gilt `dekodiere(kodiere(w)) = w`, und jede Byte-Folge, die sich dekodieren lässt, ist die Kodierung genau eines Wertes. Es gibt also keine zweite Schreibweise desselben Schlüssels.

### 1.5 Das reservierte Byte `FF` bei Enums

Kein Enum hat mehr als 255 Varianten (M2306), die Nummern 0 bis 254 passen in `00` bis `FE`. Das Byte `FF` erzeugt heute nichts. Es leitet später eine erweiterte Form ein, deren Aufbau eine spätere Formatversion festlegt (ADR 0012). Jede solche Form sortiert hinter allen heutigen Varianten.

### 1.6 Länge

LMDB nimmt Schlüssel bis 511 Bytes. Die größte Länge eines Indexschlüssels ergibt sich aus der Tabelle in Abschnitt 1. Der Compiler lehnt Indizes ab, deren Schlüssel länger werden können (M2307, `spec/diagnostics.md`).

## 2. Schlüsselvergabe mit `auto`

### 2.1 Zähler

Jede Tabelle hat im Katalog einen Zähler, anfangs 0. `insert` erhöht ihn um 1 und vergibt den Schlüssel `P_K(Zähler)`. Der erste Schlüssel gehört also zum Zählerstand 1. Der Zählerstand 0 wird nie vergeben, `P_K(0)` ist nie ein Schlüssel. Bricht die Transaktion ab, bleibt auch der Zähler stehen. Erreicht der Zähler 2^64 − 1, schlägt jedes weitere `insert` mit einem Fehler fehl. Das ist praktisch unerreichbar.

### 2.2 Permutationsschlüssel

Jede Tabelle hat einen eigenen Schlüssel `K` mit 128 Bit. Er wird beim Anlegen der Datenbank aus der Zufallsquelle des Betriebssystems erzeugt und steht im Katalog (ADR 0013). Tests setzen ihn fest. Die IDs sind dadurch undurchsichtig, aber nicht geheim (ADR 0006).

### 2.3 Die Permutation `P_K`

`P_K` ist ein balanciertes Feistel-Netz über 64 Bit:

1. Teile die Eingabe `x` in `L` (die oberen 32 Bit) und `R` (die unteren 32 Bit).
2. Für die Runden `i = 0, 1, …, 7`: `(L, R) ← (R, L xor F_i(R))`.
3. Das Ergebnis ist `L · 2^32 + R`, ohne abschließenden Tausch.

Die Rundenfunktion ist `F_i(h)` = die unteren 32 Bit von `SipHash-2-4_K(m)` mit der Nachricht `m` aus 5 Bytes: zuerst das Byte `i`, dann `h` als 4 Bytes Big-Endian.

**SipHash-2-4** ist die Funktion aus Aumasson und Bernstein, „SipHash: a fast short-input PRF“ (2012), mit 64 Bit Ausgabe. Wie in der Referenzimplementierung werden die 16 Schlüsselbytes als zwei Little-Endian-Wörter gelesen, `k0` aus den Bytes 0–7 und `k1` aus den Bytes 8–15. Die Umsetzung in `siphash.rs` ist gegen die 64 Referenzvektoren geprüft.

**Umkehrung.** Jede Runde lässt sich zurückrechnen: Aus `(L', R') = (R, L xor F_i(R))` folgt `R = L'` und `L = R' xor F_i(L')`. Die Runden rückwärts von 7 bis 0 ergeben den Zählerstand zu einer ID. Daher ist `P_K` eine Bijektion auf den 64-Bit-Zahlen: Keine zwei Zählerstände ergeben dieselbe ID (später Satz N10). `mesa` kann zum Debuggen den Zählerstand einer ID anzeigen.

**Rundenzahl.** 8 Runden (ADR 0013). Mit 3 oder 4 Runden ist ein Feistel-Netz mit 32-Bit-Hälften nur bis etwa 2^16 Werte von einer Zufallspermutation ununterscheidbar. Mehr Runden verschieben die Grenze deutlich nach oben. Acht SipHash-Aufrufe kosten pro ID weit unter einer Mikrosekunde.

### 2.4 Feste Vektoren

`permutation_is_pinned` in `tests/ids.rs` prüft diese Werte. Sie sind mit einer unabhängigen Umsetzung über das Crate `siphasher` gegengeprüft.

| Schlüssel `K` | Zählerstand | ID |
| --- | --- | --- |
| `00 01 02 … 0F` | 0 (wird nie vergeben) | `D1999201C673BF28` |
| `00 01 02 … 0F` | 1 | `988781B140ADB39B` |
| `00 01 02 … 0F` | 2 | `78B44F4E06682C8C` |
| `00 01 02 … 0F` | 3 | `A8D9350B657B1993` |
| `00 01 02 … 0F` | 4 | `8E03AA8C964C7B48` |
| `00 01 02 … 0F` | 5 | `BD12D541390C6648` |
| `00 01 02 … 0F` | 2^64 − 1 | `C7E04522F0BE0A9B` |
| 16 × `00` | 1 | `2331BB39A83E3F98` |
| 16 × `00` | 2 | `98944BC2D69F41C5` |
| 16 × `00` | 3 | `BCB8EABA3DAB270C` |

### 2.5 Folgen für die Reihenfolge

Bei gleichen Indexwerten entscheidet der Schlüssel über die Reihenfolge (`spec/semantics.md`, Abschnitt 3.4). Weil Schlüssel permutiert sind, hängt diese Reihenfolge vom Permutationsschlüssel ab und nicht von der Reihenfolge des Einfügens. Für eine Reihenfolge nach Anlagezeit gibt es Felder wie `created`.

## 3. Prüfung

| Eigenschaft | Test |
| --- | --- |
| Beispiele aus Abschnitt 1.1 | `examples_from_the_spec`, `ordering_examples_from_the_spec` |
| ordnungserhaltend gegen `mesa_ref::compare` | `encoding_preserves_order` |
| injektiv | `encoding_is_injective` |
| umkehrbar | `decoding_reverses_encoding` |
| kanonisch | `only_canonical_bytes_decode`, `random_bytes_decode_only_canonically`, `decoding_rejects_everything_the_encoder_never_writes` |
| Präfix | `prefixes_match_exactly_on_equal_leading_values` |
| SipHash | `siphash_matches_the_reference_vectors`, `siphash_paper_example` |
| Permutation fest | `permutation_is_pinned` |
| umkehrbar und kollisionsfrei | `counter_reverses_id`, `id_reverses_counter`, `no_two_counters_share_a_key`, `a_million_counters_give_a_million_keys` |

Die Eigenschaftstests laufen mit `proptest`, je 4096 Fälle. Die Schlüsseltests erzeugen zusammengesetzte Schlüssel aus einem bis vier Teilen aller Schlüsseltypen, Enums mit 1 bis 255 Varianten eingeschlossen. Die Werte liegen gehäuft an den Rändern: kleinste und größte Zahlen, die leere Zeichenkette, Nullbytes, Präfixe. Das zweite Tupel eines Paares übernimmt jeden Teil mit Wahrscheinlichkeit 1/2 vom ersten, damit oft erst ein späterer Teil entscheidet.
