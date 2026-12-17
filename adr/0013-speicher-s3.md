# 0013 – Speicherfragen aus S3

**Status:** angenommen (Rückfrage am 2026-12-17)  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 6, 7, 9, 11 und 13 (S3); ADR 0002, 0005, 0006, 0010 und 0012

## Problem

S3 legt Schlüsselkodierung, Permutation für `auto`, Speicherlayout, Katalog und Wertformat fest. Fast alles davon landet in gespeicherten Daten und muss deshalb schon jetzt richtig sein (Abschnitt 11). Einige Fragen klären weder das Konzept noch die bisherigen ADRs. Die Vorgaben des Nutzers für S3 und die Empfehlungen aus dem Plan wurden bestätigt.

## Vorgaben

1. `auto` permutiert mit einem Feistel-Netz über 64 Bit, die Rundenfunktion ist SipHash.
2. Der Permutationsschlüssel ist ein Zufallswert, beim Anlegen der Datenbank erzeugt und im Katalog gespeichert. Tests setzen ihn fest.
3. Die Schema-Prüfsumme ist SHA-256 über eine kanonische JSON-Form des Schemas aus der L-IR.
4. Der Zähler für `auto` beginnt bei 1, der Zählerstand 0 wird nie vergeben.
5. Der `Clock`-Trait wandert in ein gemeinsames Crate.
6. Von Hand gegen die Laufzeit geschrieben werden `set_done` und `open_todos`.
7. Das Layout von `_requests` wird in S3 festgelegt und ab S4 benutzt.
8. Enums im Schlüssel nach ADR 0012, mit eigenem Diagnosecode für mehr als 255 Varianten.

## Fragen, Optionen und Entscheidungen

### 1. `unsafe` für LMDB

`heed` ab 0.20 macht `EnvOpenOptions::open` zu einer `unsafe fn`: Ändert ein anderer Prozess die abgebildete Datei außerhalb von LMDB, ist das Verhalten undefiniert. Der Workspace verbietet `unsafe` mit `forbid`, das sich im Code nicht aufheben lässt.

- **A:** `mesa-runtime` führt eigene Lints mit `unsafe_code = "deny"` und `clippy::undocumented_unsafe_blocks = "deny"`. Genau eine Funktion, `open_env`, trägt `#[allow(unsafe_code)]` und einen `// SAFETY:`-Kommentar.
- **B:** `heed` 0.11/0.12, wo `open` noch sicher war. Veraltet.
- **C:** `lmdb-rkv` oder `lmdb`. Nicht mehr gepflegt.

**Entscheidung A.** Alle anderen Crates bleiben bei `forbid`, auch die später generierten. Die Bedingung im `SAFETY`-Kommentar: Das Datenverzeichnis gehört allein dem Mesa-Server, liegt nicht auf einem Netzwerk-Dateisystem, und niemand verändert `data.mdb` oder `lock.mdb` außerhalb von LMDB. Das zweifache Öffnen derselben Umgebung im selben Prozess fängt `heed` selbst ab.

### 2. Ein Permutationsschlüssel oder einer je Tabelle

- **A:** ein Schlüssel je Datenbank, der Tabellenname als Tweak. IDs hängen dann vom Namen ab, eine spätere Umbenennung wird heikel.
- **B:** ein Schlüssel je Datenbank ohne Tweak. Liste Nr. 1 und Aufgabe Nr. 1 haben dieselbe ID.
- **C:** je Tabelle ein eigener Zufallsschlüssel mit 128 Bit, beim Anlegen erzeugt.

**Entscheidung C**, gespeichert unter `idkey/<tabelle>`. Das ist nicht aufwendiger als A, die IDs verschiedener Tabellen haben nichts miteinander zu tun, und nichts hängt am Namen. Es passt zur Nahtstelle `IdScheme(table, counter)` aus ADR 0010.

### 3. Konstruktion der Permutation

**Entscheidung:** balanciertes Feistel-Netz über 64 Bit mit 8 Runden, Rundenfunktion SipHash-2-4 mit dem 128-Bit-Schlüssel der Tabelle, selbst geschrieben nach der Referenz und mit deren Testvektoren geprüft. Genaue Form in `spec/keys.md`.

**Begründung der Rundenzahl:** Luby–Rackoff mit 3 oder 4 Runden trägt bei 32-Bit-Hälften nur bis etwa 2^16 Werte; weitere Runden heben die Grenze nach Patarin deutlich an. Acht SipHash-Aufrufe über 5 Bytes kosten pro ID weit unter einer Mikrosekunde, neben einem synchronen Commit nichts. Die Rundenzahl lässt sich nie mehr ändern, deshalb mit Reserve. Ziel ist „undurchsichtig“, nicht Geheimhaltung (ADR 0006).

### 4. Kanonische Form für die Schema-Prüfsumme

- **A:** genau die L-IR-JSON-Form von `enums` und `tables`, unsortiert. Ein harmloses Umsortieren im Quelltext oder eine neue L-IR-Version verweigert dann den Start.
- **B:** eine eigene, ausdrücklich festgelegte Form: Enums, Tabellen und Indizes nach Namen sortiert, Felder und Varianten in Deklarationsreihenfolge, Typen in Mesa-Schreibweise, ohne Records.

**Entscheidung B.** Genau beschrieben in `spec/storage.md`. Die Berechnung liegt in `mesa-ir` (`digest`); die Laufzeit vergleicht nur die 32 Bytes.

### 5. Länge von Indexschlüsseln

LMDB erlaubt höchstens 511 Bytes je Schlüssel. Ein `str[..N]` braucht kodiert bis zu `2N + 2` Bytes.

**Entscheidung:** neue Prüfregel **M2307**. Die größte kodierte Länge eines Indexschlüssels darf 511 Bytes nicht überschreiten. Bei `i/` zählt der angehängte Zeilenschlüssel (8 Bytes) mit, bei `iu/` nicht.

### 6. Schlüsselfeld im Zeilenwert

**Entscheidung:** Der Zeilenwert enthält nur die übrigen Felder in Tabellenreihenfolge. Der Schlüssel steht schon im LMDB-Schlüssel; so kann nichts auseinanderlaufen.

### 7. Ort der Spezifikation

**Entscheidung:** `spec/keys.md` für Kodierung und Permutation, `spec/storage.md` für Datenbanken, Katalog, Werte, Prüfsumme und `_requests`.

### 8. Füllen der Datenbank im Abnahmetest

Der Referenzinterpreter lässt sich nur über Transaktionen füllen.

**Entscheidung:** `create_list` und `add_todo` werden als Testcode mit vollständiger Semantik ebenfalls von Hand geschrieben. Die S3-Operation bleibt `set_done` mit `open_todos`. `mesa-ref` erhält keine API zum Einspielen von Zuständen.

### 9. Kleinere Punkte

- **`ManualClock`** zieht unverändert um. `Send` und `Arc` kommen in S4 mit dem Schreibthread.
- **Zählerstand zu einer ID anzeigen:** In S3 gibt es `IdPermutation::counter`. Der CLI-Befehl folgt, wenn die CLI ohnehin die Laufzeit braucht.
- **`_requests`** wird in S3 schon angelegt und bleibt leer. So ist Formatversion 1 vollständig.
- **Formatbyte `00`** ist ungültig, Zeilenwerte beginnen mit `01`.
- **Abbrüche in `_requests`:** Die Spezifikation hält fest, dass auch ein fachlicher Abbruch gespeichert wird (Bauplan). Wie, entscheidet S4.

## Neue Abhängigkeiten

- **`heed` 0.23** (vorgesehen): gepflegte, typisierte Bindung an LMDB (mdb.master). Baut unter Windows mit MSVC und unter Linux mit `gcc`. Unter Windows zieht sie `url` für Pfade herein.
- **`postcard` 1.x** (vorgesehen, ADR 0002): bewusst die stabile 1.x, nicht 2.0.0-rc. Nur mit `alloc`.
- **`proptest`** (vorgesehen): Eigenschaftstests.
- **`sha2` 0.11:** SHA-256 für die Schema-Prüfsumme, in S4 auch für den Fingerabdruck der Parameter. RustCrypto, gepflegt, kleine Abhängigkeiten.
- **`getrandom` 0.4:** Zufallsschlüssel beim Anlegen, aus der Zufallsquelle des Betriebssystems. Von rust-random gepflegt, ohnehin über `proptest` im Graph. Ohne ihn bliebe nur ein Kniff über `RandomState`, dessen Güte `std` nicht zusichert.
- **`tempfile` 3** (nur Tests): frische Datenbankverzeichnisse mit Aufräumen. Gepflegt, ohnehin über `proptest` im Graph.

SipHash wird selbst geschrieben, `siphasher` ist nicht nötig.

## Folgen

- Neue Crates `mesa-clock`, `mesa-codec` und `mesa-runtime`.
- Neue Diagnosecodes M2306 (Enum mit mehr als 255 Varianten) und M2307 (Indexschlüssel zu lang).
- Schlüsselkodierung, Permutation, Speicherlayout und Katalog sind ab hier Formatversion 1. Jede Änderung daran braucht eine neue Formatversion und eine Migration.
