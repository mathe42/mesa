# Mesa – Bauplan für eine kompilierte Datenbank mit sicherer Zugriffssprache

**Entwurfsstand 0.13 · 16. Dezember 2026**  
Aufbauend auf dem Bauplan von @Sebastian und Version 0.12. Die Versionsnummer kennzeichnet den Entwurf. Die beschriebenen Befehle, Sprachformen und Garantien sind Vorschläge für die Implementierung.

Der Bauplan ist in sieben Teile gegliedert. Teil I klärt Ziel, Grenzen und Architektur. Teil II beschreibt Sprache, Rollen und Projektaufbau, Teil III den Compiler, Teil IV Laufzeit und Clients. Teil V behandelt Speicherung, Sicherung, Datenschutz und Replikation, Teil VI die Erweiterbarkeit. Teil VII enthält Umsetzung, Phasen und Risiken. Wer nur den Kern verstehen will, liest Teil I, Kapitel 4 und 5 und die Bauphasen. Was sich gegenüber früheren Fassungen geändert hat, steht im [Versionsverlauf](#c-versionsverlauf).

## Inhalt

- **[Teil I · Ziel und Rahmen](#teil-i--ziel-und-rahmen)**
  - [1. Was die Anwendung davon hat](#1-was-die-anwendung-davon-hat)
  - [2. Ziel, Abgrenzung und Leitprinzipien](#2-ziel-abgrenzung-und-leitprinzipien)
  - [3. Architektur im Überblick](#3-architektur-im-überblick)
- **[Teil II · Sprache und Projekt](#teil-ii--sprache-und-projekt)**
  - [4. Die Zugriffssprache](#4-die-zugriffssprache)
  - [5. Identität, Gateways und Betreiber](#5-identität-gateways-und-betreiber)
  - [6. Projektkonfiguration und Namespaces](#6-projektkonfiguration-und-namespaces)
  - [7. Generische Dateien und statische Typisierung](#7-generische-dateien-und-statische-typisierung)
  - [8. Aufgelöste Gesamtdatei](#8-aufgelöste-gesamtdatei)
- **[Teil III · Compiler](#teil-iii--compiler)**
  - [9. Compiler-Pipeline](#9-compiler-pipeline)
  - [10. Schlanker Server-Build](#10-schlanker-server-build)
  - [11. Profil aus der Produktion](#11-profil-aus-der-produktion)
  - [12. Verifikation und Optimalitätsbericht](#12-verifikation-und-optimalitätsbericht)
  - [13. Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise)
- **[Teil IV · Laufzeit und Clients](#teil-iv--laufzeit-und-clients)**
  - [14. Kommunikationsschicht](#14-kommunikationsschicht)
  - [15. Automatisch generierte SDKs](#15-automatisch-generierte-sdks)
  - [16. Live-Sichten](#16-live-sichten)
  - [17. Tabellenbrowser und interaktives SQL](#17-tabellenbrowser-und-interaktives-sql)
- **[Teil V · Daten und Betrieb](#teil-v--daten-und-betrieb)**
  - [18. Storage-Engine](#18-storage-engine)
  - [19. Schemaänderungen und Migrationen](#19-schemaänderungen-und-migrationen)
  - [20. Backup und Wiederherstellung](#20-backup-und-wiederherstellung)
  - [21. Datenschutz](#21-datenschutz)
  - [22. Replikation pro Namespace](#22-replikation-pro-namespace)
- **[Teil VI · Erweiterbarkeit und Werkzeuge](#teil-vi--erweiterbarkeit-und-werkzeuge)**
  - [23. Plugin-Schnittstelle](#23-plugin-schnittstelle)
  - [24. Erweiterungspunkte](#24-erweiterungspunkte)
  - [25. KI-Integration](#25-ki-integration)
- **[Teil VII · Umsetzung](#teil-vii--umsetzung)**
  - [26. Repo-Struktur, Tooling und Abhängigkeiten](#26-repo-struktur-tooling-und-abhängigkeiten)
  - [27. Bauphasen](#27-bauphasen)
  - [28. Risiken und offene Entscheidungen](#28-risiken-und-offene-entscheidungen)
- **[Anhang](#anhang)**
  - [A. Quellen und Entscheidungen](#a-quellen-und-entscheidungen)
  - [B. Ausführbares Modell für eine einzelne Bestell-ID](#b-ausführbares-modell-für-eine-einzelne-bestell-id)
  - [C. Versionsverlauf](#c-versionsverlauf)

# Teil I · Ziel und Rahmen

## 1. Was die Anwendung davon hat

Eine Bestellanzeige fragt einmal nach den offenen Bestellungen des angemeldeten Kunden. Wenn der Versand eine Bestellung abschließt, verschwindet sie aus der Anzeige. Eine interne Notiz löst keine Nachricht aus. Bricht die Verbindung ab, kennzeichnet die Client-Bibliothek den Stand als veraltet und lädt die erlaubte Sicht neu. Die Anwendung braucht dafür weder einen eigenen Änderungsvergleich noch regelmäßige Abfragen.

Der erste Meilenstein liefert die typisierte Abfrage und die Zugriffsprüfung. Das Abonnement folgt als eigener, messbarer Schritt. So lässt sich früh prüfen, wie teuer der lokale Server tatsächlich ist.

| Entscheidung | Vorbild | Umsetzung in Mesa |
| --- | --- | --- |
| Im Kern | SpacetimeDB, private Tabellen und typisierte Funktionsaufrufe | Nur freigegebene Operationen sind über den Anwendungssocket erreichbar. Eine `txn` entspricht einem Commit oder einem Abbruch. |
| Im Kern | SurrealDB, Datensatz-IDs, Referenzen, Feldregeln und Berechtigungen | Tabellenspezifische IDs, geprüfte Verweise, deklarative Bedingungen und explizite Rückgabefelder |
| Nach dem Leistungstest | SpacetimeDB, abonnierbare Sichten und atomare Cache-Aktualisierung | `watch` auf einfachen, eindeutig indizierbaren Ergebnissen mit vollständigem Anfangsstand |
| Spätere Option | SurrealDB, Änderungsprotokoll und asynchrone Ereignisse | Wiederaufnahme mit begrenzter Historie und getrennte, dauerhaft gespeicherte Aufträge |
| Bei konkretem Bedarf | SurrealDB, Beziehungen mit eigenen Eigenschaften | Beziehungstabellen mit zwei Fremdschlüsseln, Indizes und gewöhnlichen Joins |

**Eigener Beitrag von Mesa.** Der Build kennt alle freigegebenen Anwendungsmethoden. Für die optionale Inspektion kennt er die zugelassenen Tabellen, Rollen und Grenzen. Er kann deshalb für eine Änderung an einer Spalte zeigen, welche Sichten betroffen sind, welche Clients die Änderung erhalten dürfen und wo zusätzliche Schreibarbeit entsteht. Je Abfrage werden statische Aussagen, Schätzungen und Messungen getrennt ausgewiesen.

## 2. Ziel, Abgrenzung und Leitprinzipien

Die Anwendung definiert Schema, Sichtbarkeit und eine feste Menge von Abfragen und Transaktionen in `.mesa`-Dateien. Der Build erzeugt spezialisierten Rust-Code für einen eigenen lokalen Server, die konfigurierten typisierten Client-Bibliotheken für Rust und TypeScript und einen Bericht je Operation. **Mesa** ist der Arbeitsname für das System und die Sprache.

### Endziel

**Mesa ist die lokale Datenbank für Anwendungen mit fester Abfragemenge, bei der Zugriffs- und Typfehler beim Build statt im Betrieb auffallen. Beim Lesen ist sie messbar schneller als ein Client-Server-System, beim Schreiben ohne spürbaren Rückschritt.**

Die Reihenfolge ist Absicht. Der Hauptnutzen sind Sicherheit, Typsicherheit und Nachweisbarkeit. Eine Abfrage auf ein gesperrtes Feld kompiliert nicht. Das SDK braucht keine von Hand gepflegten Typen. Gesamtdatei, Bericht und Lean-Sätze machen jede Änderung prüfbar. Diese Vorteile hängen an keiner Messung.

Geschwindigkeit ist ein starker Zusatz, aber nicht die einzige Begründung. Wer auf demselben Rechner nur Tempo braucht, kann SQLite oder LMDB direkt in den Prozess einbinden. Das ist schneller als jeder Weg über einen Socket, bietet aber weder getrennte Prozesse noch durchgesetzte Rollen. Die Messungen weisen deshalb neben PostgreSQL auch SQLite im selben Prozess aus.

**Umfang von Version 1.** Phase 0 bis 2 für die erste Zielanwendung Tafel, ein Ticketboard nach dem Vorbild von Trello ([Projektkonzept Tafel](Tafel-Projektkonzept.md)), dazu das TypeScript-SDK aus Phase 2a, bei Personendaten Phase 2e und die Lean-Sätze N1 bis N4. Optimierer, worst-case-optimale Joins, inkrementelle Sichten, Replikation und Plugins bilden einen Forschungsstrang. Sie folgen nur, wenn die Zielanwendung sie braucht.

### Für wen es gedacht ist

- Die Menge der Anwendungsabfragen ist fest und zur Build-Zeit bekannt.
- Anwendung und Datenbank laufen auf demselben Rechner in getrennten Prozessen und sprechen über eine generierte Kommunikationsschicht.
- Schema, Abfragen, Server und Client-Bibliothek werden gemeinsam gebaut und ausgeliefert. Mehrere Anwendungen können denselben Server nutzen, wenn sie zum selben Projekt gehören. Jede erhält eigene Rollen und ein eigenes SDK. Endnutzer erreichen den Server über ein [Gateway](#gateway-für-endnutzer).

### Was Version 1 bewusst nicht kann

- Freie Abfragen über den Anwendungssocket. Der optionale [Tabellenbrowser](#17-tabellenbrowser-und-interaktives-sql) hat einen getrennten lokalen Zugang mit eigener Freigabe und denselben Datenregeln.
- Der erste Kern arbeitet ausschließlich lokal. Die optionale Replikation zwischen Servern ist ein späterer Ausbau. Die Anwendung kann weiterhin über ihren lokalen Socket zugreifen.
- Transaktionen, die über mehrere Aufrufe offen bleiben. Jede `txn` ist genau ein Aufruf.
- Volles SQL. Unterstützt wird eine definierte Teilmenge, siehe Zugriffssprache.
- Mehrere gleichzeitig aktive Schreiber. Es gibt einen Schreiber und einen begrenzten Vorrat an Lesern.
- Frei programmierbare Serverfunktionen, rekursive Trigger und offene Graphtraversierungen. Ein Client erhält keinen direkten Zugriff auf die Datenbankdatei.
- Garantierte Zustellung externer Aktionen über einen Live-Kanal. Fachlich notwendige Aufträge werden separat gespeichert.
- Zur Laufzeit nachgeladene Plugins. Plugins laufen beim Build. Laufzeiterweiterungen werden statisch in den Server übersetzt, siehe [Plugin-Schnittstelle](#23-plugin-schnittstelle).
- Updates ohne Ausfallzeit. Jede Änderung an Schema oder Schnittstelle erfordert einen neuen Build und einen kurzen Serverwechsel. Clients, deren Methoden unverändert bleiben, verbinden sich danach ohne neues SDK.
- Auslagerung auf Platte. Sortierungen, Hash-Joins und Gruppierungen arbeiten im Arbeitsspeicher innerhalb eines festen Budgets pro Aufruf.
- Unbegrenzte Ergebnismengen über den Anwendungssocket. Jedes freigegebene Ergebnis hat eine Zeilengrenze oder wird seitenweise geliefert.

### Leitprinzipien

Jede spätere Entwurfsentscheidung wird an diesen sieben Regeln gemessen.

1. **Bedeutung und Ausführung sind getrennt.** Was eine Abfrage liefert, steht fest. Wie sie es liefert, darf sich ändern, ohne das Ergebnis zu berühren.
2. **Die Sprache bleibt klein.** Jeder Abfragebaustein hat eine exakte mathematische Bedeutung und eine SQL-Entsprechung. Steuerungsbausteine wie `abort`, `proc` und `@watch` haben eine eigene, schriftlich festgelegte Semantik. Was sich nicht prüfen lässt, kommt nicht hinein.
3. **Regeln brauchen Belege.** Der Bericht enthält die benutzten Regeln, ihre Voraussetzungen und den jeweiligen Prüfstatus. Freigaberegeln für Zugriffe sind bindend.
4. **Jeder kompilierte Pfad hat einen interpretierten Zwilling.** Die ausführbare Lean-Semantik legt die Bedeutung fest, der L-IR-Interpreter ist ihre schnelle Fassung für Tests. Der P-IR-Interpreter dient dem Vergleich mit dem Codegenerator.
5. **Schichten reden über stabile, versionierte Schnittstellen.** Jede Schicht ist austauschbar, solange sie ihre Konformitätstests besteht.
6. **Beweis für Korrektheit, Messung für Geschwindigkeit.** Was sich beweisen lässt, wird in Lean bewiesen. Ein Beweis gilt für das Modell. Mit dem ausgelieferten Code verbinden ihn Differentialtests, ein bewiesener Prüfer oder ein Zertifikat, siehe [Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise). Was von Hardware abhängt, wird gemessen und im Bericht als Messung gekennzeichnet.
7. **Builds sind reproduzierbar.** Gleiche Eingaben ergeben auf jedem Rechner denselben Plan und denselben Code. Budgets zählen Arbeit, nicht Zeit.

### Leistungshypothesen

Die zu prüfende **Lesehypothese** lautet, dass der Client bei Punkt- und Bereichsabfragen mindestens den dreifachen Durchsatz von PostgreSQL mit vorbereiteten Anweisungen über einen Unix-Socket erreicht.

Die **Schreibhypothese** lautet, dass der einzelne Schreiber bei synchronem Commit mindestens 80 % des Durchsatzes von PostgreSQL mit `synchronous_commit = on` erreicht, gemessen mit 1, 8 und 32 gleichzeitigen Schreibaufrufen. Die 80 % sind eine Untergrenze, kein Ziel. Mesa muss beim Schreiben nicht schneller sein. Der einzelne Schreiber darf aber keinen spürbaren Rückschritt erzwingen. Bei einem Schreiber dominiert in beiden Systemen das Warten auf die Platte. Bei vielen gleichzeitigen Schreibern verteilt PostgreSQL einen WAL-Sync per Group Commit auf mehrere Transaktionen, während der erste Stand von Mesa jede Transaktion einzeln festschreibt. Dort ist ein Abstand zu erwarten. Gruppencommit ist dafür das erste Experiment.

Geprüft wird in zwei Stufen. **Phase 0** misst einen handgeschriebenen LMDB-Zugriff hinter dem Unix-Socket. Das ist der beste Pfad, den generierter Code erreichen kann. Liegt er bei Punkt- und Bereichsabfragen unter dem Doppelten von PostgreSQL, wird der kompilierte Kern in dieser Form nicht gebaut. Mesa verfolgt dann das [Endziel](#endziel) ohne Leistungsversprechen weiter, mit Sicherheit, Typsicherheit und Nachweisen, etwa mit dem P-IR-Interpreter statt generiertem Code. **Phase 2** prüft beide Hypothesen mit generiertem Code und ohne Live-Erweiterung. Verfehlt der Kern ein Ziel, entscheiden die Messungen zu Speicher, Kommunikationskosten, Commit-Zeit und Codegenerierung über den weiteren Zuschnitt. Seit 0.13 läuft die Messung mit den Abfragen des Beispielprojekts Tafel, siehe [Bauphasen](#27-bauphasen).

## 3. Architektur im Überblick

Das System besteht aus acht Schichten, die nur über versionierte Zwischenformate miteinander reden. Zwei Formate tragen die ganze Architektur: die logische Zwischendarstellung **L-IR** (was berechnet wird) und die physische **P-IR** (wie es berechnet wird).

Die L-IR enthält die Bedeutung einschließlich Sichtbarkeitsregeln. Der Optimierer erzeugt daraus die P-IR für die physische Ausführung. Ein Abonnement baut auf einer geprüften Leseoperation auf. Der Compiler ermittelt zusätzlich, wie Änderungen auf deren Ergebnis wirken. Identität, Freigabe und Ausgabeformat bleiben über alle Pläne hinweg gleich.

| Schicht | Aufgabe | Eingabe | Ausgabe | Stabile Schnittstelle |
| --- | --- | --- | --- | --- |
| Frontends | Module und Importe auflösen, Verträge prüfen, Vorlagen spezialisieren | `mesa.toml`, `.sql`, `.mesa` | Aufgelöste Gesamtdatei, L-IR, API-Manifest | Format der Gesamtdatei, L-IR- und Manifestformat |
| Analyse | Schlüssel, Schranken, Zugriffsrechte, Lese- und Schreibabhängigkeiten bestimmen | L-IR, Statistiken | L-IR mit Fakten | Fakten-Schema |
| Optimierer | Äquivalente Varianten erzeugen, billigste wählen | L-IR mit Fakten | P-IR, Zertifikat | Regelformat, `CostModel` |
| Codegenerator | P-IR in Rust-Quelltext übersetzen, benötigte Laufzeitbausteine wählen und Clients aus dem API-Vertrag erzeugen | P-IR, Funktionsumfang und API-Manifest | Server-Crate mit genau den benötigten Bausteinen und konfigurierte SDKs | P-IR-Format, Bausteinliste und API-Manifest |
| Interpreter | Logische Referenz, physischer Vergleich und optionaler Tabellenbrowser | L-IR, P-IR oder geprüfte interaktive Leseanfrage | Ergebnis | IR-Formate und getrenntes Inspektionsprotokoll |
| Kommunikation | Aufrufe zwischen Anwendungs- und Datenbankprozess übertragen | typisierte Aufrufe des Clients | Rahmen im Binärprotokoll | Protokollformat, `Transport`-Trait |
| Laufzeit | Aufrufer prüfen, Transaktionen ausführen und bestätigte Änderungen verteilen | Rahmen, lokaler Kontext | Ergebnisse, optionale Änderungsblöcke | generierte Funktionen |
| Storage | Sortierte Schlüsselräume, Snapshots, Dauerhaftigkeit | Lese- und Schreiboperationen | Bytes | `Store`-Trait |

Quer dazu liegen zwei Komponenten, die jede Schicht prüfen: die **Verifikation** (Lean-Spezifikation mit Beweisen, Regelprüfer, Äquivalenzprüfung, Differentialtests) und der **Bericht**, der pro Abfrage festhält, was bewiesen, was zertifiziert und was gemessen ist. Der **Plugin-Host** bindet externe Prüfungen und Generatoren an festgelegten Stellen des Builds an. Er gibt ihnen nur die Zwischenformate, die sie angefordert haben.

### Was beim Build passiert

1. `mesa build` liest `mesa.toml`, löst die ausgewählten Dateien und Importaliase auf und prüft die Verträge der generischen Vorlagen. Konfigurierte Quellerweiterungen aus [Plugins](#23-plugin-schnittstelle) liefern danach auf Grundlage eines Deklarationskatalogs zusätzlichen Mesa-Quelltext. Ein zweiter Durchgang löst alle Quellen gemeinsam auf. Der Katalog ordnet jede Anwendung ihrer konkreten Tabelle und ihren Zugriffsregeln zu.
2. Die Typprüfung spezialisiert die gültigen Vorlagen, kontrolliert die konkreten Ergebnistypen und bindet Identitätsfelder an den Serverkontext. Der Build schreibt die [aufgelöste Gesamtdatei](#8-aufgelöste-gesamtdatei) und lässt die konfigurierten Analyse-Plugins darüber laufen. Die Berechtigungen werden in die L-IR übersetzt. Fehlende Freigaben sperren den Zugriff.
3. Aus der Gesamtdatei und der Projektkonfiguration ermittelt der Build den [Funktionsumfang](#10-schlanker-server-build) des Servers. Ohne freigegebene `@watch`-Sicht entfällt etwa die gesamte Abo-Verteilung.
4. Analyse und Optimierer erzeugen pro Operation ein bis drei Pläne. Bei `watch` kommen die betroffenen Spalten, der Ergebnisschlüssel und die Zuordnung zu berechtigten Abonnements hinzu.
5. Der Build erzeugt den Server mit genau den benötigten Bausteinen und ein geprüftes Manifest mit den stabilen IDs der freigegebenen Methoden. Daraus entstehen automatisch die konfigurierten SDKs, eingebaut oder über Generator-Plugins. Die freigegebenen Methoden folgen den konfigurierten Namespaces. Nur ausdrücklich gewählte Methoden mit Rollenfreigabe sind öffentlich erreichbar.
6. Die Verifikation prüft die Varianten. Bei einem Fehler in der Optimierung verwirft der Build den Plan. Nur ein separat geprüfter Basisplan darf ihn ersetzen. Bei fehlender Zugriffsprüfung oder ohne gültigen Plan scheitert der Build.
7. Der Build legt eine Liste der aufgelösten Module mit den Prüfsummen ihrer Quellen, die Gesamtdatei, den Funktionsumfang, die Plugin-Prüfsummen, den Bericht, den Schema-Hash, den API-Hash und die Version der Zugriffsregeln ab. `mesa report diff` zeigt Änderungen an Datensichtbarkeit, Schreibkosten und Funktionsumfang.

### Was zur Laufzeit passiert

Die Anwendung ruft eine generierte Funktion wie `db.my_open_orders()` auf. Der Server prüft die Methoden-ID gegen den lokalen Aufrufer und bindet seinen Kontext. Im Aufrufpfad gibt es keinen Parser und keinen Planer. Bei mehreren Varianten wählt ein generierter Wächter einen zulässigen Plan. Die Kosten für Transport, Zugriffskontrolle, Ausführung und Übertragung werden getrennt erfasst.

# Teil II · Sprache und Projekt

## 4. Die Zugriffssprache

Dieses Kapitel verwendet ein Einzelprojekt mit leerem Basis-Namespace. Die passende `mesa.toml` steht im Kapitel [Projektkonfiguration](#6-projektkonfiguration-und-namespaces) unter „Einfacher Einstieg“. Mesa ist eine kleine, typisierte Sprache. Sie trennt reine Leseausdrücke von atomaren Zustandsänderungen. Eine `view` ist eine benannte, wiederverwendbare Leseoperation. `@watch` erlaubt dem Client zusätzlich, ihren Zustand zu abonnieren.

### Schema

```mesa
enum OrderStatus { open, closed }

table customers {
  id:      u64    key
  country: str[2] profile_values
  name:    str    pii
  index by_country(country)
}

table orders {
  id:          u64            key
  customer_id: Id<customers>  ref customers.id on_delete restrict
  created:     timestamp      readonly
  total:       decimal(12,2)  check(value >= 0)
  status:      OrderStatus
  note:        str?           pii
  index by_customer_created(customer_id, created) include(total, status)
}
```

Ein Primärschlüssel mit Speicherformat `u64` wird im Typsystem zu `Id<customers>` oder `Id<orders>`. Rust erhält verschiedene Typen, etwa `CustomerId` und `OrderId`. Die Zuordnung zur Tabelle steht im Typ und im API-Manifest. Die Datendatei kann acht Bytes pro Schlüssel beibehalten. Ein gültiger Typ belegt weder die Existenz des Datensatzes noch die Berechtigung, ihn zu lesen.

`enum` beschreibt einen geschlossenen Wertebereich. Ein Literal wie `"open"` wird gegen den Typ des Vergleichs geprüft, ein Tippfehler wie `"opne"` scheitert beim Build. Gespeichert wird ein Byte pro Wert. Das TypeScript-SDK erhält `"open" | "closed"`. Ein neuer Wert ändert den Signatur-Hash aller Methoden, die den Typ liefern.

`ref` prüft im Schreibvorgang die Existenz des Ziels. `on_delete restrict` verhindert das Löschen eines Kunden, solange eine Bestellung auf ihn verweist. Dafür kann der Compiler das Präfix von `by_customer_created` nutzen. Fehlt ein geeigneter Rückwärtsindex, meldet der Build die fehlende Zugriffsmöglichkeit. `check` wird auf der endgültigen Zeile ausgewertet. `readonly` erlaubt das Setzen beim Einfügen und untersagt spätere Änderungen. Pflichtregeln gelten auch auf dem SQL- und Interpreterpfad.

### Identität und Rechte

Jeder lokale Dienst hat ein eigenes Betriebssystemkonto. Unter Linux erkennt der Server es über die Peer-Credentials des Unix-Sockets. Ein Konto ist entweder direkt an genau eine Rolle gebunden, etwa der Versanddienst an `dispatch`, oder es ist ein [Gateway](#gateway-für-endnutzer), das Sitzungen für Endnutzer öffnen darf. Die Zuordnung steht nicht im Projekt, sondern in der [Identitätsdatei](#betreiber-und-identitätsdatei) des Betriebs.

```mesa
role shop(customer: Id<customers>)
role dispatch
role reporting

gateway web may_bind shop

policy shop on customers {
  read   where id == ctx.customer fields(id)
}
policy shop on orders {
  read   where customer_id == ctx.customer
         fields(id, customer_id, created, status, total)
  insert fields(id, customer_id, created, total, status)
         check customer_id == ctx.customer and status == "open"
}
policy dispatch on orders {
  read   where true fields(id, status)
  update where status == "open" fields(status) check status == "closed"
}
policy reporting on customers {
  read   where true fields(id, country)
}
policy reporting on orders {
  read   where true fields(id, customer_id, created, total)
}
```

Die syntaktischen Formen sind Vorschläge. Der erste Regelsatz erlaubt Vergleiche auf der aktuellen Zeile und dem serverseitigen Kontext sowie [Mitgliedschaftsprüfungen](#mitgliedschaften-in-regeln). Ein Vergleich mit einem fehlenden Wert muss ausdrücklich behandelt werden. Nur eine eindeutig erfüllte Bedingung gibt den Zugriff frei. Ein Tabellenzugriff erfordert eine passende Regel und einen dafür freigegebenen Einstiegspunkt. Unbenannte Rechte bleiben gesperrt. `where` beschränkt die bisher sichtbaren Zeilen, `check` den neuen Zustand. Ein Update darf nur benannte Felder verändern. Ein Insert darf nur benannte Felder setzen. Nicht genannte Felder erhalten ihren Vorgabewert, im Beispiel `note = none`. Ein fehlendes Feld ohne Vorgabewert ist ein Buildfehler. Ein Rollenwechsel erfordert eine neue Sitzung.

Die Leserechte gelten auch für Filter, Sortierung, Gruppierung und Join-Bedingungen. Der Compiler lehnt etwa einen Filter auf `note` in einer Shop-Abfrage ab. Der Server darf intern zusätzliche Felder für Indexpflege und Integrität verwenden. Fehlermeldungen an eine Rolle dürfen keine fremden Zeilen oder Schlüssel offenlegen. Fehlende und unsichtbare Datensätze liefern bei einem Einzelzugriff denselben fachlichen Fehler. Diese Regel garantiert keine vollständige Abschirmung von Zeit- oder Lastunterschieden. Dass Lesevorgänge nur von den sichtbaren Zeilen und Feldern abhängen, ist der Lean-Satz N2 (Nichtinterferenz).

**Integritätsfehler.** Verletzt ein Schreibvorgang eine Eindeutigkeits- oder Verweisbedingung, nennt der Fehler den genauen Grund nur dann, wenn alle beteiligten Felder der betroffenen Zeilen für die Rolle lesbar sind. Sonst lautet er allgemein `Conflict`. Ohne diese Regel würde etwa ein abgelehntes `unique` auf `email` verraten, dass eine fremde Adresse existiert. Der Bericht weist je Operation aus, welche Fehler sie unterscheidbar meldet. Satz N2 beweist in seiner schwächeren Form für Schreibvorgänge, dass unsichtbare Daten eine Antwort nur über diese ausgewiesenen Kanäle beeinflussen, siehe [Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise).

**Automatische Schlüssel.** `auto` vergibt standardmäßig undurchsichtige Schlüssel: Ein interner Zähler läuft durch eine geheime 64-Bit-Permutation. Fortlaufende Bestellnummern würden sonst jedem Kunden das Gesamtvolumen zwischen zwei eigenen Bestellungen zeigen. Gespeichert wird bereits der permutierte Wert. Die Reihenfolge nach `id` sagt deshalb nichts über die Anlagezeit, dafür gibt es Felder wie `created`. `auto sequential` schaltet die Permutation für eine Tabelle ausdrücklich ab und erscheint in `mesa check --access`. Der Permutationsschlüssel gehört zum Datenbestand und wird mitgesichert und repliziert. Dass die Permutation keine zwei Zählerstände auf denselben Schlüssel abbildet, ist Satz N10.

### Mitgliedschaften in Regeln

Viele Anwendungen brauchen Regeln wie „Nutzer gehört zum Team der Zeile“. Dafür erlaubt eine Regel neben Vergleichen ein `exists` auf eine Tabelle derselben Speichergruppe:

```mesa
policy member on projects {
  read where exists(memberships.by_user_team(user_id = ctx.user, team_id = team_id))
       fields(id, team_id, name)
}
```

- Der Compiler verlangt einen Index, dessen Präfix alle Gleichheitsbedingungen abdeckt. Die Prüfung kostet damit O(log n) pro Zeile.
- Die Regel liest `memberships` mit den Rechten des Servers. Die Rolle braucht dafür kein eigenes Leserecht auf die Mitgliedschaftstabelle und erhält auch keines.
- Verschachtelte Mitgliedschaften, Hierarchien und Pfade beliebiger Länge bleiben ausgeschlossen.
- Sichten mit solchen Regeln sind in Phase 2b nicht abonnierbar. Eine geänderte Mitgliedschaft kann die Sichtbarkeit vieler Zeilen zugleich ändern. Das folgt erst mit der inkrementellen Pflege aus Phase 6.

### Abfragen und Transaktionen

```mesa
@export(shop)
@watch(key = id, partition = customer_id)
view my_open_orders() -> Set<OrderSummary> {
  orders.by_customer_created(customer_id = ctx.customer)
    |> filter status == "open"
    |> map { id, total }
}

@export(shop)
txn place_order(total: decimal(12,2)) -> Id<orders> {
  let cust = customers.get(ctx.customer) else abort NotFound
  orders.insert { id: auto, customer_id: cust.id, created: now(),
                  total, status: "open", note: none }
}

@export(dispatch)
txn close_order(id: Id<orders>) {
  let order = orders.get(id) else abort NotFound
  if order.status != "open" { abort AlreadyClosed }
  orders.update(id) { status: "closed" }
}

@export(reporting)
query recent_german_orders(since: timestamp) -> Bag<OrderSummary> {
  customers.by_country("DE")
    |> join o in orders.by_customer_created(customer_id = id, created >= since)
    |> map { id: o.id, total: o.total }
}
```

`OrderSummary` enthält ausschließlich `id: Id<orders>` und `total: decimal(12,2)`. Die Kunden-ID für `place_order` kommt aus `ctx`. Der Betrag ist ein Testparameter eines lokalen Dienstes. In einer Verkaufsanwendung müsste eine vertrauenswürdige Preisberechnung den Betrag bestimmen. `orders.insert` liefert den zugewiesenen Schlüssel. Die Anwendung legt vor dem ersten Schreibversuch eine Vorgangs-ID fest und verwendet sie bei allen Wiederholungen desselben Vorgangs.

`@watch` ist ab der optionalen Phase 2b verfügbar. Ohne die Annotation bleibt genau dieselbe Sicht als einmalige Abfrage aufrufbar. Die Partition wird aus der Quellzeile ermittelt und nur auf dem Server für die Zustellung verwendet. Der Client erhält weder die interne Kunden-ID noch die Notiz.

### Abfragen in Abfragen und Transaktionen

**Ja.** Eine `query` kann eine andere `query` oder eine `view` als normalen typisierten Ausdruck verwenden. Auch innerhalb einer `txn` kann dieselbe Abfrage laufen. Der Aufrufer übergibt seinen bereits geöffneten Datenbankkontext. Ein interner Aufruf benötigt weder eine zweite Verbindung noch eine neue Transaktion.

Das folgende Beispiel nutzt die Rolle `dispatch` und die Tabelle `orders` des Einzelprojekts. Jede Definition darf in einer eigenen `.mesa`-Datei desselben Namespace liegen. Der zusätzliche Einstiegspunkt `close_if_open` ist eine mögliche Alternative zu `close_order`. Wer ihn extern anbieten will, nimmt ihn auch in `project.expose` auf.

```mesa
query order_status(id: Id<orders>) -> Option<OrderStatus> {
  orders.get(id) |> map status
}

query is_open(id: Id<orders>) -> bool {
  order_status(id) == some("open")
}

proc mark_closed(id: Id<orders>) {
  orders.update(id) { status: "closed" }
}

@export(dispatch)
txn close_if_open(id: Id<orders>) {
  if !is_open(id) { abort NotOpen }
  mark_closed(id)
}
```

Die Projektion über `Option` erhält das Fehlen eines Wertes. `some("open")` ist der vorhandene Wert. Ein unsichtbarer oder fehlender Datensatz ergibt `none`. Die Bedingung ist dann ebenso falsch wie bei einer bereits geschlossenen Bestellung. Für den gewählten Anwendungsfall werden alle drei Fälle bewusst als `NotOpen` behandelt. Das ursprüngliche `close_order` unterscheidet weiterhin `NotFound` und `AlreadyClosed`.

| Aufrufer | Darf aufrufen | Ausführung |
| --- | --- | --- |
| `query` oder `view` | `query`, `view` | Derselbe Lesezustand, keine Schreibeffekte |
| `txn` | `query`, `view`, `proc` | Ein gemeinsamer Schreibkontext mit genau einer äußeren Commit-Entscheidung |
| `proc` | `query`, `view`, `proc` | Nur innerhalb einer laufenden Transaktion, kein eigener Commit |
| Generierter Client | Für die Rolle und in `project.expose` freigegebene `query`, `view`, `txn` | Ein Serveraufruf pro Einstiegspunkt |

Eine `view` liefert bei einem internen Aufruf ihren aktuellen Wert. Sie öffnet dabei kein Abonnement. `proc` bezeichnet einen wiederverwendbaren Schreibbaustein. Eine `txn` kann keine zweite `txn` starten. Haben zwei Transaktionen denselben Schreibschritt, rufen beide dieselbe `proc` auf. Ein `abort` läuft bis zur äußersten Transaktion und verwirft alle bisherigen Änderungen einschließlich vorbereiteter Benachrichtigungen und Aufträge. Bestehen bleibt nur der Wiederholungseintrag mit dem Abbruchgrund.

**Lesen nach eigenem Schreiben.** Im Beispiel liefert `is_open(id)` unmittelbar nach `mark_closed(id)` innerhalb derselben Transaktion bereits `false`. Andere Leser sehen die Änderung erst nach dem Commit. Auch im Replikationsbetrieb werden solche Aufrufe niemals auf eine womöglich zurückliegende Lesekopie verteilt.

**Dateien, Module und Vorlagen.** Innerhalb desselben Namespace genügt der Funktionsname. Eine andere Datei muss nicht ausdrücklich eingebunden werden, wenn sie in der Dateiauswahl enthalten ist. Über eine Modulgrenze hinweg erfordert der Aufruf eine öffentliche Definition wie `pub query order_status(...)` und einen Importalias. Bei `imports = { sales = "sales" }` im aufrufenden Modul und relativem Namespace `orders` lautet der Aufruf `sales.orders.order_status(id)`. `pub` stellt keine Client-Freigabe dar. Die Regeln gelten im Kontext des ursprünglichen Aufrufers. Ein Helfer kann dessen Rechte nicht erweitern. Ein durch `apply` erzeugtes `owns(id)` ist nach Spezialisierung genauso aufrufbar wie eine handgeschriebene Abfrage.

**Compilerregeln**

1. Nach der Auflösung der Module und Typbindungen baut der Compiler den Aufrufgraphen auf. Er meldet direkte und indirekte Rekursion mit dem vollständigen Zyklus.
2. Er prüft Argumente, Rückgabetyp, Nullbarkeit, Leserechte, Schreibrechte und Effekte entlang jedes erreichbaren Pfads. Ein versteckter Schreibzugriff in einer Leseabfrage scheitert bereits beim Build.
3. Der Optimierer kann die Körper einbetten oder interne Rust-Funktionen erzeugen. Das Ergebnis muss gleich bleiben. Ein Aufruf in einem Join kann pro Eingabezeile Arbeit verursachen. Der Bericht weist diese Anzahl aus. Eine Wiederverwendung desselben Leseergebnisses über ein veränderndes Schreiben hinweg erfordert einen Unabhängigkeitsnachweis.
4. Zugriffsregeln, Kostenbudgets, Abonnements und Replikationsgruppen berücksichtigen sämtliche indirekt gelesenen oder geschriebenen Tabellen. Eine Helferfunktion kann keine dieser Prüfungen umgehen.

**Abnahmetest.** Zwei konkurrierende Aufrufe von `close_if_open` mit verschiedenen Vorgangs-IDs dürfen dieselbe offene Bestellung nur einmal erfolgreich schließen. Ein absichtlich eingefügtes `abort` nach `mark_closed` lässt sie offen. Ein Aufruf mit einer Rechnungs-ID, eine `proc` in einer `query` und ein zyklischer Aufruf müssen schon bei der Übersetzung scheitern.

### Beziehungen mit eigenen Daten

Ein Verweis von der Bestellung zum Kunden braucht keine eigene Kante. Wenn die Beziehung selbst Daten trägt, etwa Menge und Kaufpreis zwischen Bestellung und Produkt, wird sie eine Tabelle. Das folgende Schemafragment setzt eine Tabelle `products` voraus.

```mesa
table order_items {
  id:         u64          key
  order_id:   Id<orders>   ref orders.id on_delete restrict
  product_id: Id<products> ref products.id on_delete restrict
  quantity:   u32          check(value > 0)
  unit_price: decimal(12,2) check(value >= 0)
  index by_order(order_id, product_id) include(quantity, unit_price)
  index by_product(product_id, order_id)
}
```

Der Compiler kennt beide Richtungen. Der Weg vom Kunden über Bestellungen zu Positionen bleibt eine endliche Folge von Joins. Für jede beteiligte Tabelle sind eigene Rechte nötig. Die Kosten hängen von der Zahl der Bestellungen und Positionen ab. Unbegrenzte Pfadsuche und eine zusätzliche Graph-Engine sind dafür entbehrlich.

### Bausteine der Version 1

| Gruppe | Baustein | Bedeutung in SQL | Kosten, die der Compiler zusichert |
| --- | --- | --- | --- |
| Zugriff | `t.get(key)` | `WHERE pk = ?` | O(log n) |
| Zugriff | `t.by_idx(prefix, bereich)` | `WHERE` auf Indexspalten | O(log n + k) |
| Zugriff | `t.scan()` | Tabelle ohne Filter | O(n), nur mit `limit` oder `unbounded` |
| Zeilenweise | `filter`, `map` | `WHERE`, `SELECT` | O(1) pro Zeile |
| Verbinden | `join x in …` | `JOIN` | laut Analyse, steht im Bericht |
| Verbinden | `exists`, `not exists` | Semi- und Anti-Join | wie Zugriff, bricht beim ersten Treffer ab |
| Zusammenfassen | `group … agg count, sum, min, max` | `GROUP BY` | O(Eingabe) |
| Ordnen | `sort`, `top k`, `limit`, `distinct` | `ORDER BY`, `LIMIT`, `DISTINCT` | `top k`: O(n log k) |
| Schreiben | `insert`, `update`, `delete`, `upsert` | gleichnamig | O(log n) pro Index |
| Schreiben | `insert_all` in `@admin`-Operationen | `INSERT … SELECT` | O(log n) pro Index und Eingabezeile |
| Ausgabe | `@max_rows(n)`, `@paged` | `LIMIT`, Fortsetzung nach Schlüssel | höchstens n Zeilen oder eine Seite pro Aufruf |
| Steuerung | `let … else abort`, `if` | – | – |
| Wiederverwendung | Aufrufe von `query`, `view`, `proc` | Leseausdrücke oder Schritte der äußeren Transaktion | Arbeit aller eingebundenen Schritte einschließlich Aufrufhäufigkeit |
| Sicht | `view` mit `@export` | benannte, eingeschränkte Abfrage | Kosten des expandierten Plans einschließlich Zugriffsregeln |
| Integrität | `ref`, `check`, `readonly` | Fremdschlüssel, Bedingung, Änderungsverbot | Prüfausdrücke und nötige Indexzugriffe |
| Optional ab 2b | `@watch` | Zustandsabonnement über einer Sicht | Anfangsstand, Änderung und Verteilung getrennt |

Schleifen, Rekursion, externe Nebenwirkungen, Zeiger und roher Byte-Zugriff bleiben ausgeschlossen. Eine `proc` darf ausschließlich die deklarierten Datenoperationen im umgebenden Transaktionskontext verwenden.

### Was die Sprache sicher macht

- **Typen tragen Mengeneigenschaften.** `One<T>`, `Option<T>`, `Set<T>`, `Bag<T>` und `Seq<T>` unterscheiden Kardinalität, Wiederholungen und Ordnung. Ein eindeutiger Schlüssel und eine Sortierung sind unabhängige Fakten. Eine Projektion kann Eindeutigkeit verlieren. Für `watch` muss ein stabiler eindeutiger Ergebnisschlüssel nach der Projektion erhalten bleiben.
- **Kein NULL.** Fehlende Werte sind `T?` und müssen ausdrücklich behandelt werden. Die dreiwertige Logik von SQL gibt es nur im SQL-Frontend, das sie in ausdrückliche Fallunterscheidungen übersetzt.
- **Effekte stehen im Kopf.** Eine direkt aufgerufene `query` oder `view` liest einen Snapshot. Eingebettete Aufrufe teilen den Sichtbarkeitsstand ihres Aufrufers. `txn` ist genau eine serialisierbare Transaktion. `proc` verwendet dieselbe Transaktion. `watch` verwaltet eine Folge bestätigter Zustände außerhalb der Sprache. Kein Lesevorgang bleibt für die Dauer des Abonnements offen.
- **Jede Abfrage terminiert.** Ohne Schleifen und Rekursion ist die Laufzeit durch die Datengröße beschränkt.
- **Indizes müssen existieren.** `customers.by_country` ohne passenden Index im Schema ist ein Compile-Fehler mit dem Vorschlag, ihn anzulegen.
- **Kostenbudgets sind prüfbar.** Ein hartes `@budget(log n + k)` verlangt eine herleitbare Schranke. Wenn der Compiler sie nicht nachweisen kann, liefert er eine Diagnose. `limit` begrenzt die Ausgabe, ein Filter davor kann mehr Arbeit erfordern. Für Abonnements sind Anfangskosten, Arbeit pro Änderung und maximal zugelassene Empfänger getrennte Größen.
- **Ergebnisse sind begrenzt.** Jedes freigegebene Ergebnis vom Typ `Set`, `Bag` oder `Seq` hat eine Zeilengrenze. Ohne Angabe gilt die Projektgrenze `[limits] max_result_rows` (Vorschlag 10 000), und der Build warnt. `@max_rows(n)` setzt eine eigene Grenze. Wird sie überschritten, erhält der Client den typisierten Fehler `TooManyRows` statt eines abgebrochenen Ergebnisses. Für größere Mengen gibt es [`@paged`](#seitenweise-ergebnisse). `mesa build --deny-warnings` lehnt Ergebnisse ohne eigene Grenze ab.
- **Speicher ist begrenzt.** `Sort`, `HashBuild` und `HashAgg` erhalten ein Speicherbudget pro Aufruf (`[limits] query_memory`). Wo der Compiler eine Schranke herleiten kann, steht sie im Bericht. Sonst prüft die Laufzeit und bricht mit `ResourceExhausted` ab. Version 1 lagert nicht auf Platte aus.

### Seitenweise Ergebnisse

```mesa
@export(shop)
@paged(by = created desc, size = 50)
query my_orders() -> Seq<OrderSummary> {
  orders.by_customer_created(customer_id = ctx.customer) |> map { id, total }
}
```

- `by` nennt einen Sortierschlüssel, der zusammen mit dem Primärschlüssel eindeutig ist. Der Compiler verlangt einen Index, der diese Reihenfolge liefert.
- Der Client ruft `db.my_orders()` für die erste Seite und `db.my_orders({ after: next })` für jede weitere auf. Jede Antwort enthält die Zeilen und, falls es weitere gibt, einen Fortsetzungsschlüssel.
- Der Fortsetzungsschlüssel ist undurchsichtig und an Sitzung, Operation, Parameter, Rechteversion und Datenbankgeneration gebunden. Jede Seite liest einen neuen Snapshot und setzt nach dem letzten ausgegebenen Schlüssel fort. Änderungen zwischen zwei Seiten können sichtbar werden, eine Zeile erscheint aber nie doppelt. Das ist Satz N8.
- `@paged` und `@watch` schließen sich in der ersten Version aus.

### Zwei Betriebsarten pro Abfrage

Jeder Zugriffsbaustein hat eine logische Bedeutung und legt zusätzlich einen Weg fest. `customers.by_country("DE")` bedeutet dasselbe wie ein Filter auf `country = "DE"` und sagt außerdem: über diesen Index.

- `auto` (Standard): Der Compiler darf den Weg frei umschreiben. Der geschriebene Weg ist die Ausgangsvariante.
- `pinned`: Der Compiler hält den geschriebenen Weg ein und optimiert nur darunter. Das dient der Fehlersuche und Fällen, in denen ein Mensch es besser weiß.

In beiden Fällen bleibt die Bedeutung dieselbe. Das ist die Trennung, die Halide für Bildverarbeitung eingeführt hat, auf Abfragen übertragen.

### Semantik

Die Bedeutung jedes Bausteins wird vierfach festgehalten, und alle vier Fassungen müssen übereinstimmen:

1. **Schriftlich** in `spec/semantics.md`. Der positive relationale Kern nutzt K-Relationen. Reihenfolge, Differenz, Abbruch, Zugriffsregeln und Zustandsübergänge haben eigene Definitionen.
2. **In Lean** unter `spec/lean/` als verbindliche, maschinell geprüfte Fassung (Satz N1). Widersprechen sich schriftliche und Lean-Fassung, gilt Lean, und der Text wird korrigiert. Lean übersetzt die Definition in das ausführbare Programm `mesa-spec`.
3. **Ausführbar** als Referenzinterpreter in Rust, der die Definition wörtlich und ohne jede Optimierung umsetzt. Er ist schneller als `mesa-spec` und wird in jedem Build mit ihm verglichen.
4. **Als SQL-Übersetzung** für das gemeinsame Fragment mit SQLite. Datum, automatische IDs und Dezimalwerte werden für Vergleichstests kontrolliert abgebildet. Für `watch` ist die vollständige Neuberechnung der erlaubten Sicht nach jedem Commit die Referenz.

Welche Eigenschaften über diese Semantik bewiesen werden, steht im Kapitel [Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise).

### Werte und Arithmetik

`spec/values.md` legt die Wertsemantik fest. Alle Ausführungswege, auch SQLite in den Differentialtests, müssen ihr folgen. Die Regeln für `decimal`, Rundung und Überlauf stehen zusätzlich in Lean (Satz N9) und dienen den Differentialtests als exaktes Orakel.

| Bereich | Regel |
| --- | --- |
| Ganzzahlen | Jede Operation ist geprüft. Ein Überlauf bricht eine `txn` mit `Overflow` ab und beendet eine Abfrage mit demselben typisierten Fehler. Es gibt kein stilles Abschneiden. |
| `decimal(p,s)` | Addition und Subtraktion sind exakt, die Skala ist die größere der beiden. Multiplikation addiert die Skalen. Division gibt es nur mit ausdrücklicher Zielskala und Rundung, Standard `half_even`. Überschreitet ein Ergebnis die Präzision der Zielspalte, ist das ein `Overflow`. |
| Aggregate | `count` liefert `u64`. `sum` über `decimal(p,s)` liefert `decimal(38,s)`, über Ganzzahlen den 64-Bit-Typ mit Überlaufprüfung. `min` und `max` behalten den Eingabetyp. Bei leerer Eingabe liefert `sum` null, `min` und `max` liefern `none`. |
| Zeichenketten | UTF-8, beim Schreiben in die Normalform NFC gebracht. Vergleich und Sortierung nach Bytes. Vergleiche ohne Unterschied von Groß- und Kleinschreibung und sprachabhängige Sortierung gibt es in Version 1 nicht. SQLite läuft in den Tests mit der Kollation `BINARY`. |
| Zeitstempel | Mikrosekunden seit 1970 in UTC, ohne Zeitzone. `now()` liefert innerhalb einer `txn` überall denselben Wert. |
| Längen | `str[n]` hat genau n Bytes, `str[..n]` höchstens n Bytes. Ein zu langer Wert ist ein Fehler beim Schreiben, kein Abschneiden. |

### SQL-Teilmenge des Frontends

Diese Liste gilt für SQL-Quelldateien beim Build. Die interaktive [SQL-Ansicht im Tabellenbrowser](#17-tabellenbrowser-und-interaktives-sql) verwendet zur Laufzeit eine kleinere, rein lesende Teilmenge.

`SELECT` mit `WHERE`, `JOIN` (inner, left), `GROUP BY` mit `count`, `sum`, `min`, `max`, `ORDER BY`, `LIMIT`, `DISTINCT`, `EXISTS`, sowie `INSERT`, `UPDATE`, `DELETE` mit Parametern. Nicht in Version 1: Fensterfunktionen, rekursive CTEs, korrelierte Unterabfragen außerhalb von `EXISTS`, `OUTER JOIN` in voller Allgemeinheit.

## 5. Identität, Gateways und Betreiber

Dieses Kapitel beschreibt, wie ein Aufrufer zu seiner Rolle kommt. Dienste werden über ihr Betriebssystemkonto erkannt, Endnutzer über ein Gateway, Betreiber über die Identitätsdatei. Betreiber bringen über Admin-Operationen Daten in den Server. Die Rollen und Zugriffsregeln selbst stehen im Kapitel [Die Zugriffssprache](#4-die-zugriffssprache).

### Gateway für Endnutzer

Ein Webdienst bedient viele Kunden über ein einziges Betriebssystemkonto. Damit der Server trotzdem jedem Aufruf genau einen Kunden zuordnet, darf ein Gateway Unter-Sitzungen öffnen. Die Deklaration `gateway web may_bind shop` legt fest, welche Rollen es binden darf. Welches Konto das Gateway `web` ist, steht in der [Identitätsdatei](#betreiber-und-identitätsdatei).

1. Das Gateway authentisiert den Endnutzer selbst, etwa über Anmeldung und Token. Mesa prüft diese Anmeldung nicht.
2. Es öffnet auf seiner bestehenden Verbindung eine Unter-Sitzung mit Rolle und Kontextwerten, etwa `shop` und Kunde 17.
3. Der Server prüft, ob das Gateway diese Rolle binden darf und ob der Kunde existiert. Danach ist `ctx` für die Lebensdauer der Unter-Sitzung fest. Ein anderer Kunde braucht eine neue Unter-Sitzung.
4. Jeder Aufruf trägt die Nummer seiner Unter-Sitzung. Zugriffsregeln, Abonnements, Grenzen und Rechteentzug gelten je Unter-Sitzung. Das Gateway beendet sie etwa bei der Abmeldung.

Der Schlüssel für Wiederholungen besteht aus Gateway, gebundenem Subjekt, Operation und Vorgangs-ID. Zwei Kunden können deshalb dieselbe Vorgangs-ID verwenden, ohne sich zu stören.

**Vertrauen.** Das Gateway gehört für die Rollen, die es binden darf, zur vertrauenswürdigen Basis. Ein kompromittiertes Gateway kann jeden Kunden dieser Rollen annehmen. Es kann aber keine andere Rolle binden, keine nicht freigegebene Operation aufrufen und keine Felder lesen, die die Rolle nicht lesen darf. Wer Gateways unterschiedlich stark vertraut, gibt ihnen getrennte Konten und getrennte Rollen. Ein Konto direkt an einen festen Kunden zu binden, bleibt für Tests und kleine lokale Dienste möglich.

### Betreiber und Identitätsdatei

Welche Konten welche Rollen haben, gehört dem Betrieb und nicht dem Projekt. Der Server liest dafür eine eigene Datei, die nur Administratoren ändern können.

```toml
# /etc/mesa/handel/identities.toml
[accounts.svc-dispatch]
role = "dispatch"

[accounts.svc-reporting]
role = "reporting"

[accounts.svc-web]
gateway = "web"

[operators.alice]
may = ["backup", "restore", "inspect", "load", "migrate"]

[operators.svc-backup]
may = ["backup"]
```

- Der Server prüft beim Start Eigentümer und Rechte der Datei. Ist sie für ein Dienstkonto schreibbar, startet er nicht.
- `mesa identities check` prüft die Datei gegen den Katalog: Jede genannte Rolle und jedes Gateway muss im Build existieren. `mesa identities reload` übernimmt Änderungen. Betroffene Sitzungen erhalten eine neue Generation, ihre Abonnements werden beendet.
- Betreiberrechte sind von Anwendungsrollen getrennt. Ein Betreiber erhält dadurch keinen Anwendungszugriff. Für den Tabellenbrowser braucht er zusätzlich eine in `[inspect]` freigegebene Rolle.
- Jede Betreiberaktion landet im Betriebsprotokoll mit Konto, Zeitpunkt, Aktion und Ergebnis.
- Für Tests kann ein Konto direkt an einen festen Kunden gebunden werden, etwa `role = "shop"` mit `customer = 17`. Endnutzer laufen im Betrieb über ein Gateway.

Die Datenbankdatei selbst ist im Ruhezustand nicht verschlüsselt. Der Betrieb verschlüsselt den Datenträger, etwa mit LUKS. Personenbezogene Felder schützt ab Phase 2e zusätzlich die [Verschlüsselung pro Subjekt](#personenbezogene-daten-löschen).

### Admin-Operationen und Datenimport

Daten kommen nicht nur über Anwendungsaufrufe in den Server. Für Erstbefüllung, Importe und Korrekturen gibt es Operationen, die nur Betreiber aufrufen können.

```mesa
record OrderImport {
  customer_id: Id<customers>
  created:     timestamp
  total:       decimal(12,2)
  status:      OrderStatus
}

@admin(load)
txn import_orders(rows: Seq<OrderImport>) {
  orders.insert_all(rows |> map { id: auto, customer_id, created, total, status, note: none })
}
```

- `insert_all` schreibt eine endliche Folge von Zeilen in einer Transaktion. Jede Zeile durchläuft dieselben Prüfungen wie `insert`. Die Arbeit ist durch die Länge der Eingabe begrenzt.
- `@admin(load)` macht die Operation nur für Betreiber mit dem Recht `load` erreichbar, über einen getrennten Admin-Socket. Sie erscheint in keinem Anwendungs-SDK und nicht in `project.expose`.
- Zugriffsregeln der Anwendungsrollen gelten hier nicht. Integritätsregeln (`ref`, `check`, `readonly`, `unique`) gelten vollständig.
- `mesa load --op import_orders --file orders.jsonl --batch 10000` liest typisierte JSONL- oder CSV-Dateien und teilt sie in Transaktionen. Jeder Abschnitt erhält eine Vorgangs-ID aus Dateiprüfsumme und Abschnittsnummer. Ein abgebrochener Import lässt sich deshalb ohne doppelte Zeilen fortsetzen.
- Eine `@admin`-Operation löst den Baustein `write` aus. Ein reiner Lese-Server ohne `txn` und ohne `@admin` wird bei gestopptem Server über `mesa load --offline` befüllt. Dafür und für `mesa migrate` erzeugt der Build ein eigenes Wartungsprogramm `mesa-maint` mit Schreibpfad. Der Server selbst bleibt dann ohne Schreiber.
- Statistiken schreibt der laufende Server nicht in die Datenbank. Er hält sie im Arbeitsspeicher und gibt sie über `mesa profile export` aus.

## 6. Projektkonfiguration und Namespaces

**Ein Modul kann Dateien, Ordner und Dateimuster frei kombinieren.** In `mesa.toml` legt die Anwendung die Quellen und deren gemeinsame Namen fest. Die Dateien können an unterschiedlichen Orten liegen. Dafür ist kein bestimmtes Versionsverwaltungssystem erforderlich. Mehrere Projekte können dieselben Quellen verwenden, ohne sie zu kopieren. Jedes Projekt baut dabei seinen eigenen Server und Katalog.

Das folgende Beispiel definiert den Kundenschlüssel einmal. Shop und Buchhaltung teilen sich zusätzlich eine generische Datei mit zwei Abfragen. Aus einer Definition entstehen vier vollständig gebundene Operationen.

### Vollständige Beispielkonfiguration

Die Projektdatei liegt unter `projekt/mesa.toml`. Daneben gibt es den Ordner `gemeinsam/`. Relative Pfade beginnen immer im Verzeichnis der Konfiguration. Der Aufrufort des Compilers spielt keine Rolle.

```toml
# Alle Pfade gelten relativ zu dieser Datei.
format = 1

[project]
name = "handel"
expose = [
    "shop.orders.mine", "shop.orders.owns",
    "finance.invoices.mine", "finance.invoices.owns",
]

# Zwei einzelne Dateien außerhalb des Projektordners.
[modules.identity]
namespace = "core"
files = ["../gemeinsam/kunden.mesa", "../gemeinsam/rollen.mesa"]

# Ein Ordner mit wiederverwendbaren Typanforderungen und Abfragen.
[modules.queries]
namespace = "shared"
files = ["../gemeinsam/vorlagen/"]
imports = { owner = "identity" }

# Ein rekursives Dateimuster mit Ausnahmen.
[modules.sales]
namespace = "shop"
files = ["bestellungen/**/*.mesa"]
exclude = ["bestellungen/tests/**/*.mesa"]
imports = { people = "identity", lib = "queries" }

# Eine einzelne Datei im Projekt.
[modules.billing]
namespace = "finance"
files = ["buchhaltung/rechnungen.mesa"]
imports = { crm = "identity", lib = "queries" }
```

| Angabe | Bedeutung |
| --- | --- |
| `[modules.identity]` | `identity` ist die stabile Modul-ID innerhalb dieses Projekts. Sie ist das Ziel eines Imports. |
| `namespace` | Sichtbarer Basispfad im Projekt, etwa `shop` oder auch `erp.shop`. Ein leerer Basisname ist für ein flaches Projekt zulässig. |
| `files` | Beliebig kombinierbare Liste einzelner Dateien, Ordner und Muster. Ein Ordner nimmt rekursiv alle `.mesa`-Dateien auf. `**` erfasst null oder mehr Verzeichnisebenen. |
| `exclude` | Optionale Ausnahmen nach der Dateiauswahl. Im Beispiel wird `projekt/bestellungen/tests/fixture.mesa` ignoriert. |
| `imports` | Ordnet den im Quelltext benutzten Alias einer Modul-ID zu. `people`, `owner` und `crm` bezeichnen im Beispiel dieselbe Definition aus `identity`. |
| `project.expose` | Liste der tatsächlich angebotenen Client-Methoden. Ein Eintrag braucht zusätzlich eine passende Rollenfreigabe. Ohne Einträge bleiben die Methoden intern. |

Die optionale Zeile `namespace orders` am Anfang einer Datei ergänzt das konfigurierte Präfix `shop` zu `shop.orders`. Mehrere Dateien können denselben relativen Namespace verwenden. So kann eine Datei die Tabelle und eine zweite deren Abfragen enthalten. Weder der Dateiname noch ein Unterordner werden automatisch Teil des Namens.

**Einfacher Einstieg.** Ein einzelnes Projekt kann alle seine Quellen unter `db/` ablegen. Die folgende Konfiguration passt zum Bestellbeispiel aus dem Kapitel [Die Zugriffssprache](#4-die-zugriffssprache).

```toml
format = 1

[project]
name = "orders_app"
expose = ["my_open_orders", "place_order", "close_order", "recent_german_orders"]

[modules.app]
namespace = ""
files = ["db/"]
exclude = ["db/tests/", "db/migrations/"]
```

### Dateiauswahl und gemeinsame Identität

- Die Anwendung kann in derselben Liste verschiedene Wurzeln kombinieren, etwa `files = ["../basis/typen.mesa", "eigene/", "../erweiterungen/**/*.mesa"]`. Dafür ist keine zusätzliche Paketverwaltung nötig.
- Der Compiler lädt eine mehrfach getroffene Datei innerhalb eines Moduls einmal. Dieselbe Datei in mehreren Modulen des Projekts ist ein Fehler. Wer dieselbe Bibliothek mehrfach verwenden will, importiert ihr Modul und bindet ihre Vorlagen an verschiedene Tabellen.
- Zuerst werden alle Definitionen gesammelt und dann die Bezüge gebunden. Die Reihenfolge der Dateien ist unerheblich. Bei identischen vollständigen Namen zeigt der Compiler beide Fundstellen. Unbekannte Importe, zyklische Modulimporte, ein nicht gefundenes Dateimuster oder leere Module liefern eine Diagnose.
- Modul-ID und relativer Objektname werden dauerhaften Katalog-IDs zugeordnet. Ein Dateiumzug innerhalb der Auswahl lässt das Schema unverändert. Ein neues Namespace-Präfix kann die Client-API ändern, erzeugt allein aber keine neue Tabelle. Umbenannte Modul-IDs erfordern eine explizite Zuordnung im Migrationsplan.
- Alle Tabellen gehören zu einem gemeinsamen Migrationsplan. Wenn eine Quelldatei fehlt, wird die Auflösung abgebrochen. Das Entfernen ausgewählter Tabellen muss im Migrationsplan sichtbar sein und darf niemals stillschweigend beim Build erfolgen.

## 7. Generische Dateien und statische Typisierung

**Eine abstrakte Datei beschreibt Abfragen für einen Tabellentyp.** Ein Vertrag beschreibt die benötigten Felder, Schlüssel und Indizes. Eine Vorlage definiert die Abfragen einmal. Mit `apply` wendet ein Modul die Vorlage auf eine konkrete Tabelle an. Der Compiler ersetzt jeden abstrakten Tabellentyp durch dessen konkrete Identität und überprüft das Ergebnis vor der Codegenerierung. Dieses Verfahren heißt Monomorphisierung.

Der folgende Abschnitt ist ein vollständiges, eigenständiges Beispiel mit sieben Quelldateien. Alle Abfragekörper stehen in einer gemeinsamen Datei. Zusätzliche Tabellen können die Abfragen mit einer einzigen weiteren Anwendung übernehmen, sofern Vertrag, Kontext und Rechte erfüllt sind.

### 1 · Gemeinsame Definitionen

**`gemeinsam/kunden.mesa`**

```mesa
table customers {
  id:   u64 key
  name: str pii
}

// Nur der Schlüssel ist über die Modulgrenze referenzierbar.
pub key customers.id
```

**`gemeinsam/rollen.mesa`**

```mesa
// Nur der Server bindet den Kunden an die lokale Sitzung.
pub role customer(customer: Id<customers>)
```

`pub key` erlaubt anderen Modulen, den Schlüssel als Typ und Ziel eines Fremdschlüssels zu benutzen. Daraus entsteht kein Leserecht auf `name`. `pub role` stellt die Rollenbeschreibung bereit. Der Server bindet die Kunden-ID an eine geprüfte Sitzung. Alle drei Aliase ergeben für den Kundenschlüssel dieselbe kanonische Identität `identity::customers.id`.

### 2 · Abstrakten Tabellentyp definieren

**`gemeinsam/vorlagen/typ.mesa`**

```mesa
pub contract CustomerOwned {
  id: u64 key
  customer_id: Id<owner.customers>
  index by_customer(customer_id)
}
```

`CustomerOwned` ist ein struktureller Vertrag. Eine passende Tabelle besitzt einen Primärschlüssel mit Speicherformat `u64`, einen nicht optionalen Kundenschlüssel mit der richtigen Zielidentität und einen Index mit führendem Feld `customer_id`. Eine explizite Vererbung ist überflüssig. Zusätzliche Felder, angehängte Indexspalten und gespeicherte Nutzdaten sind möglich. Eine Vorlage darf nur die im Vertrag zugesagten Eigenschaften voraussetzen.

Der Vertrag selbst erzeugt weder Daten noch Speicher. Das Schlüsselwort `key` bleibt an die tatsächlich gebundene Tabelle gekoppelt. Deshalb sind bei gleicher physischer Darstellung `Id<orders>` und `Id<invoices>` verschiedene Typen.

### 3 · Eine Abfragedatei für alle geeigneten Tabellen

**`gemeinsam/vorlagen/kundenabfragen.mesa`**

```mesa
pub template CustomerQueries<T: CustomerOwned> {
  requires ctx.customer: Id<owner.customers>

  query mine() -> Set<Id<T>> {
    T.by_customer(customer_id = ctx.customer) |> map id
  }

  query owns(key: Id<T>) -> bool {
    exists(T.get(key) |> filter customer_id == ctx.customer)
  }
}
```

- `T: CustomerOwned` beschränkt den Typ, auf den die Datei angewendet werden darf.
- `requires` benennt den benötigten serverseitigen Kontext. Der Compiler prüft bei jeder Anwendung, ob die Rolle einen Kundenschlüssel der verlangten Identität mitbringt.
- `mine()` liefert die eindeutigen IDs der eigenen Zeilen. Die Eindeutigkeit folgt aus dem Primärschlüssel. `owns(key)` prüft, ob der angegebene Schlüssel zur sichtbaren Kundenmenge gehört. Bei fehlender oder unsichtbarer Zeile ist das Ergebnis `false`.
- Die Vorlage darf weder einen konkreten Tabellennamen als Laufzeitparameter annehmen noch per Zeichenketten Felder nachschlagen. Ein Zugriff etwa auf `T.note` scheitert bereits bei der Prüfung der Vorlage. Das gilt auch dann, wenn zufällig alle aktuellen Tabellen ein solches Feld besitzen.

### 4 · Auf Bestellungen anwenden

**`projekt/bestellungen/tabelle.mesa`**

```mesa
namespace orders

table orders {
  id:          u64 key
  customer_id: Id<people.customers> ref people.customers.id on_delete restrict
  total:       decimal(12,2) check(value >= 0)
  note:        str? pii
  index by_customer(customer_id) include(total)
}
```

**`projekt/bestellungen/abfragen.mesa`**

```mesa
namespace orders

policy people.customer on orders {
  read where customer_id == ctx.customer fields(id, customer_id)
}

@export(people.customer)
apply lib.CustomerQueries<orders>
```

`apply` übernimmt alle Abfragen der Vorlage in den aktuellen Namespace. In diesem Beispiel benennt `@export` an der Anwendung die Rolle, für die diese Abfragen zulässig sind. Der Autor einer generischen Datei kann damit keine Zugriffsrechte der Zieltabelle erweitern.

### 5 · Dieselbe Datei auf Rechnungen anwenden

**`projekt/buchhaltung/rechnungen.mesa`**

```mesa
namespace invoices

table invoices {
  id:          u64 key
  customer_id: Id<crm.customers> ref crm.customers.id on_delete restrict
  amount:      decimal(12,2) check(value >= 0)
  index by_customer(customer_id) include(amount)
}

policy crm.customer on invoices {
  read where customer_id == ctx.customer fields(id, customer_id)
}

@export(crm.customer)
apply lib.CustomerQueries<invoices>
```

Auch wenn der Shop sein Betragsfeld `total` und die Buchhaltung es `amount` nennt, ist die Vorlage für beide gültig. Für Betragsabfragen wäre ein eigener Vertrag mit einer typisierten Feldzuordnung nötig. Solche Zuordnungen sind eine spätere Erweiterung. Die erste Version lehnt unpassende Namen ab, anstatt sie zu erraten.

### 6 · Konkrete Ausgabe nach dem Binden

| Generierte Methode | Parameter | Ergebnis | Gebundene Tabelle |
| --- | --- | --- | --- |
| `db.shop.orders.mine()` | keine | `Set<Id<orders>>` | Bestellungen |
| `db.shop.orders.owns(key)` | `Id<orders>` | `bool` | Bestellungen |
| `db.finance.invoices.mine()` | keine | `Set<Id<invoices>>` | Rechnungen |
| `db.finance.invoices.owns(key)` | `Id<invoices>` | `bool` | Rechnungen |

Die folgenden Abfragekörper sind getrennte Auszüge aus den beiden Ziel-Namespaces vor der physischen Optimierung. Die jeweiligen Rollen und Richtlinien bleiben wirksam.

```mesa
// finance.invoices.mine
@export(crm.customer)
query mine() -> Set<Id<invoices>> {
  invoices.by_customer(customer_id = ctx.customer) |> map id
}

// finance.invoices.owns
@export(crm.customer)
query owns(key: Id<invoices>) -> bool {
  exists(invoices.get(key) |> filter customer_id == ctx.customer)
}

// shop.orders.mine
@export(people.customer)
query mine() -> Set<Id<orders>> {
  orders.by_customer(customer_id = ctx.customer) |> map id
}

// shop.orders.owns
@export(people.customer)
query owns(key: Id<orders>) -> bool {
  exists(orders.get(key) |> filter customer_id == ctx.customer)
}
```

Im generierten Rust-Client muss bereits der Aufruf mit dem falschen Schlüsseltyp scheitern. Die folgende Skizze verwendet getrennte Typen für die beiden IDs.

```rust
let order: OrderId = selected_order();
let invoice: InvoiceId = selected_invoice();

db.shop.orders.owns(order)?;           // gültig
db.finance.invoices.owns(invoice)?;    // gültig
db.shop.orders.owns(invoice)?;         // Typfehler beim Kompilieren
```

### 7 · Was vor der Auslieferung geprüft wird

| Zeitpunkt | Prüfung | Beispiel einer Diagnose |
| --- | --- | --- |
| Vorlage einlesen | Alle benutzten Spalten und Operatoren sind durch den Vertrag gedeckt. | `T.note` fehlt im Vertrag `CustomerOwned`. |
| Tabellentyp binden | Speicherformat, Schlüssel, Nullbarkeit und nominale ID-Typen stimmen überein. | `invoices.customer_id` erwartet `Id<customers>`, erhalten wurde `u64`. |
| Index binden | Der benannte Index hat das zugesagte Präfix. | `by_customer(created, customer_id)` erfüllt das Präfix `customer_id` nicht. |
| Rolle binden | Kontexttyp und lesbare Felder reichen für jede erzeugte Abfrage aus. | Der Rolle fehlt das Leserecht für `customer_id`. |
| Namen zusammenführen | Generierte und von Hand definierte Abfragen sind eindeutig. | `shop.orders.mine` ist bereits definiert. Beide Quellen werden angezeigt. |
| Client kompilieren | Nur der vorgesehene ID-Typ passt zur Signatur. | `OrderId` erwartet, `InvoiceId` übergeben. |

Eine Diagnose soll die Stelle im Vertrag, die verwendende Abfrage, die `apply`-Zeile und die betroffene Tabellendeklaration verbinden. Bei einem Fehler erhält das Projekt keine teilweise generierte Release-API. Ein dynamischer Ausweichpfad für unerfüllte Typanforderungen ist ausgeschlossen.

**Statisch und dynamisch.** Für die generierte Anwendung stehen zur Build-Zeit sämtliche Typen, Zugriffswege, Ergebnisschlüssel und die anzuwendenden Regeln fest. Wer gerade angemeldet ist, welche Zeilen existieren und welches Ergebnis die Regel für diese Zeile hat, entscheidet der Server zur Laufzeit. Dazu braucht er keine generische Typauflösung.

### 8 · Regeln für Wiederverwendung und Erweiterungen

- **Gültigkeitsbereich.** Namen aus der Vorlage werden in ihrem Ursprungsmodul aufgelöst. Die konkrete Tabelle, Rolle und der Ziel-Namespace stammen von der Anwendung. Ein gleichnamiges lokales Objekt kann einen Import der Vorlage nicht überschreiben.
- **Sichtbarkeit.** `pub` betrifft die Nutzung beim Build. Die Rollenregel auf der Zieltabelle, `@export` und die explizite Freigabeliste in `mesa.toml` begrenzen den Client-Zugriff. Ein später zur Vorlage hinzugefügter Methodenname wird nicht automatisch veröffentlicht.
- **Eindeutigkeit.** Eine konkrete Tabelle wird einmal angelegt. `apply` erzeugt ausschließlich Operationen. Die ursprüngliche Tabelle bleibt unverändert. Erneute Anwendung mit identischen Ausgaben erzeugt eine Namenskollision und keine stillschweigende Überschreibung.
- **Abhängigkeiten.** Eine Änderung am Vertrag oder an der Vorlage prüft alle Anwendungen erneut. Eine Änderung am Rechnungsindex betrifft nur die damit verbundenen Pläne. Ein geänderter Quellpfad ändert allein keine Methodennummer. Die Abhängigkeitsliste und der Bericht ordnen jede erzeugte Operation ihrer Vorlage und Tabelle zu.
- **Leistung.** Der Optimierer erstellt für jede Bindung einen eigenen physischen Plan und prüft Budgets pro konkreter Tabelle. Das Hinzufügen einer weiteren Tabelle vervielfacht keine Laufzeitabfragen, kann aber Build-Zeit und Binärgröße erhöhen. Der Bericht weist Anzahl, Build-Zeit und Codegröße je Vorlage aus.
- **Erster Umfang.** Zuerst reine Abfragen mit einem Tabellenparameter. Später folgen typisierte Feldzuordnungen, mehrere Typparameter, generische Ergebnistypen, abonnierbare Sichten und explizit geprüfte Schreiboperationen. Rekursive Instanziierungen, unbeschränkte Codegenerierung und automatische Schreibfreigaben bleiben ausgeschlossen.

### Lokale Demonstration

Das Zusatzarchiv enthält alle sieben eingebundenen Dateien, eine ausgeschlossene Testdatei, die gezeigte Konfiguration und ein kleines ausführbares Modell. Die folgenden Befehle laufen mit Python ab 3.11 im entpackten Ordner `Mesa-Beispiel`.

```bash
python3 pruefen.py
python3 pruefen.py --json
python3 test_projekt.py -v
```

Alle 25 Modelltests waren beim Erstellen dieser Fassung erfolgreich. Geprüft wurden unter anderem die vier konkreten Signaturen, unterschiedliche Schlüsseltypen trotz identischer Speicherbreite, fehlende Felder, falsche Indexpräfixe, Rechte, Namenskonflikte und die Auswirkung einer Vorlagenänderung auf beide Tabellen.

Der Prüfer löst lokale Namen und Dateiauswahlen auf, prüft die beiden gezeigten Abfrageformen gegen den Vertrag und gibt vier spezialisierte Abfragen aus. Er ist auf dieses Sprachfragment beschränkt. Der vollständige Mesa-Compiler, Rust-Codegenerierung, SQL-Optimierung und Serverausführung bleiben Entwurfsziele. Für das Verständnis der Regeln und Beispiele wird das Archiv nicht benötigt.

## 8. Aufgelöste Gesamtdatei

**Nach Auflösung und Spezialisierung schreibt der Build das ganze Projekt als eine einzige Mesa-Datei.** Die JSON-Form des aufgelösten Syntaxbaums entsteht ab Phase 1, die Textform mit Wiedereinlesen ab Phase 2a. Darin stehen keine Importe, Aliase, Verträge, Vorlagen und `apply`-Zeilen mehr. Jedes Objekt trägt seinen vollständigen Namen. Eine generische Abfrage erscheint einmal pro Bindung, mit eingesetzter Tabelle. Wer wissen will, was der Compiler tatsächlich prüft und übersetzt, liest eine Datei statt sieben Quellen und einer Projektkonfiguration.

`mesa resolve` erzeugt die Datei gezielt. `mesa build` legt sie bei jedem Lauf unter `build/<projekt>.resolved.mesa` ab. Daneben liegt eine JSON-Fassung desselben Syntaxbaums für Werkzeuge, Agenten und [Plugins](#23-plugin-schnittstelle).

### Beispiel: das Projekt `handel` in einer Datei

Grundlage sind die sieben Dateien aus dem Kapitel [Generische Dateien](#7-generische-dateien-und-statische-typisierung) und die Abfrage `summaries` aus dem [SDK-Kapitel](#15-automatisch-generierte-sdks). Für `summaries` und den Ergebnistyp `OrderSummary` nimmt das Beispiel eine eigene Datei `bestellungen/uebersicht.mesa` an.

```mesa
// Erzeugt von mesa resolve · Format 1 · Projekt handel
// Quellen      8 Dateien, 1 ausgeschlossen, sha256:3f9c…e1
// Compiler     0.8.0-dev
// Funktionen   core, backup, profile, decimal · weggelassen: write, watch, inspect, replication, gateway, privacy
// Nicht bearbeiten. Änderungen gehören in die Quelldateien.

// ── Rollen ─────────────────────────────────────────────

@origin(module = "identity", name = "customer", at = "../gemeinsam/rollen.mesa:2")
role core.customer(customer: Id<core.customers>)

// ── Typen ──────────────────────────────────────────────

@origin(module = "sales", name = "orders.OrderSummary", at = "bestellungen/uebersicht.mesa:3")
record shop.orders.OrderSummary {
  id:    Id<shop.orders.orders>
  total: decimal(12,2)
}

// ── Tabellen ───────────────────────────────────────────

@origin(module = "identity", name = "customers", at = "../gemeinsam/kunden.mesa:1")
table core.customers {
  id:   u64 key
  name: str pii
}

@origin(module = "billing", name = "invoices.invoices", at = "buchhaltung/rechnungen.mesa:3")
table finance.invoices.invoices {
  id:          u64 key
  customer_id: Id<core.customers> ref core.customers.id on_delete restrict
  amount:      decimal(12,2) check(value >= 0)
  index by_customer(customer_id) include(amount)
}

@origin(module = "sales", name = "orders.orders", at = "bestellungen/tabelle.mesa:3")
table shop.orders.orders {
  id:          u64 key
  customer_id: Id<core.customers> ref core.customers.id on_delete restrict
  total:       decimal(12,2) check(value >= 0)
  note:        str? pii
  index by_customer(customer_id) include(total)
}

// ── Zugriffsregeln ─────────────────────────────────────

@origin(module = "billing", at = "buchhaltung/rechnungen.mesa:10")
policy core.customer on finance.invoices.invoices {
  read where customer_id == ctx.customer fields(id, customer_id)
}

@origin(module = "sales", at = "bestellungen/abfragen.mesa:3")
policy core.customer on shop.orders.orders {
  read where customer_id == ctx.customer fields(id, customer_id, total)
}

// ── Operationen ────────────────────────────────────────

@origin(module = "billing", name = "invoices.mine", at = "buchhaltung/rechnungen.mesa:15")
@instance(shared.CustomerQueries, T = finance.invoices.invoices,
          at = "../gemeinsam/vorlagen/kundenabfragen.mesa:4")
@export(core.customer)
query finance.invoices.mine() -> Set<Id<finance.invoices.invoices>> {
  finance.invoices.invoices.by_customer(customer_id = ctx.customer) |> map id
}

@origin(module = "billing", name = "invoices.owns", at = "buchhaltung/rechnungen.mesa:15")
@instance(shared.CustomerQueries, T = finance.invoices.invoices,
          at = "../gemeinsam/vorlagen/kundenabfragen.mesa:8")
@export(core.customer)
query finance.invoices.owns(key: Id<finance.invoices.invoices>) -> bool {
  exists(finance.invoices.invoices.get(key) |> filter customer_id == ctx.customer)
}

@origin(module = "sales", name = "orders.mine", at = "bestellungen/abfragen.mesa:8")
@instance(shared.CustomerQueries, T = shop.orders.orders,
          at = "../gemeinsam/vorlagen/kundenabfragen.mesa:4")
@export(core.customer)
query shop.orders.mine() -> Set<Id<shop.orders.orders>> {
  shop.orders.orders.by_customer(customer_id = ctx.customer) |> map id
}

@origin(module = "sales", name = "orders.owns", at = "bestellungen/abfragen.mesa:8")
@instance(shared.CustomerQueries, T = shop.orders.orders,
          at = "../gemeinsam/vorlagen/kundenabfragen.mesa:8")
@export(core.customer)
query shop.orders.owns(key: Id<shop.orders.orders>) -> bool {
  exists(shop.orders.orders.get(key) |> filter customer_id == ctx.customer)
}

@origin(module = "sales", name = "orders.summaries", at = "bestellungen/uebersicht.mesa:8")
@export(core.customer)
query shop.orders.summaries() -> Set<shop.orders.OrderSummary> {
  shop.orders.orders.by_customer(customer_id = ctx.customer) |> map { id, total }
}
```

Die gemeinsame Vorlage hat zwei Bindungen mit je zwei Abfragen. Daraus entstehen vier konkrete Operationen. Die handgeschriebene Abfrage `summaries` ist die fünfte. Die drei Aliase `people`, `crm` und `owner` sind überall zu `core.customers` aufgelöst. Ein Leser sieht sofort, dass Bestellungen und Rechnungen auf denselben Kundenschlüssel verweisen und dass nur die Bestellregel `total` freigibt. `record` ist die vorgeschlagene Schreibweise für benannte Ergebnistypen. Die bisherigen Kapitel beschreiben `OrderSummary` nur in Worten.

### Was die Auflösung festschreibt

| In den Quellen | In der Gesamtdatei |
| --- | --- |
| `namespace orders` in der Datei und `namespace = "shop"` im Modul | Vollständiger Name `shop.orders.orders` an der Deklaration und an jedem Bezug |
| Importaliase wie `people.customers` oder `crm.customer` | Kanonischer Name, im Beispiel `core.customers` und `core.customer` |
| `contract` | Entfällt nach erfolgreicher Prüfung. `@instance` verweist auf die angewandte Vorlage. |
| `template` und `apply` | Eine konkrete Operation pro Bindung, Typparameter eingesetzt |
| `requires ctx.customer` | Geprüft. Die gebundene Rolle steht in `@export`. |
| `@export` und `project.expose` | Nur die wirksame Freigabe. Eine Operation ohne vollständige Freigabe trägt keine `@export`-Zeile und den Vermerk `// intern`. |
| `pub` | Entfällt. Die Sichtbarkeit zwischen Modulen ist beim Build geprüft. |
| Abgeleitete `pii`-Markierung eines Parameters | Ausdrücklich am Parameter |
| Gruppenzuordnung aus `[replication]` | `@group("business")` an jeder Tabelle, nur bei aktiver Replikation |
| Quellort | `@origin` mit Modul-ID, relativem Objektnamen und Datei samt Zeile |
| Kommentare | Nur Dokumentationskommentare mit `///` bleiben erhalten |
| `gateway`-Deklarationen | Bei den Rollen, mit vollständigem Rollennamen |
| `@admin`-Operationen | Bei den Operationen, mit dem verlangten Betreiberrecht |

Zugriffsregeln stehen weiterhin als eigene `policy`-Blöcke in der Datei. Erst die L-IR setzt sie als Zeilenfilter in jede einzelne Abfrage ein. `mesa explain <methode> --lir` zeigt diesen nächsten Schritt.

### Regeln für die Datei

- **Deterministisch.** Gleiche Quellen, gleiche Konfiguration und dieselbe Compilerversion ergeben byteweise dieselbe Datei. Die Reihenfolge ist fest: Rollen, Typen, Tabellen, Zugriffsregeln, Operationen, jeweils nach vollständigem Namen sortiert. Der Mesa-Formatierer legt die Schreibweise fest. Damit eignet sich die Datei für `git diff` und als Beleg in einem Pull Request.
- **Vollständig.** Die Datei hängt von keiner anderen Mesa-Datei ab. Sie enthält Schema, Rollen, Regeln und alle Operationen. Betriebswerte aus `mesa.toml` wie Socketpfade, Grenzen von `[inspect]` oder Sicherungsziele stehen nicht darin. Der Kopf nennt nur die daraus abgeleiteten Funktionen.
- **Wieder einlesbar.** `mesa check --resolved build/handel.resolved.mesa` liest die Datei als Projekt mit einem Modul und leerem Basis-Namespace. Über `@origin` erhält jedes Objekt seine ursprüngliche Katalogidentität zurück. Es müssen dieselbe L-IR, derselbe Schema-Hash und derselbe API-Hash entstehen wie aus den Quellen.
- **Gebaut wird, was in der Datei steht.** Der Release-Build schreibt die Datei, liest sie wieder ein und vergleicht die L-IR mit dem direkten Weg. Eine Abweichung ist ein Fehler im Compiler und bricht den Build ab.
- **Keine Quelle.** Die Datei liegt im Build-Verzeichnis und wird nicht von Hand gepflegt. Ihr Kopf trägt die Prüfsumme der Quellen. Wer sie bearbeitet und danach baut, erhält eine Diagnose. Für Experimente lässt sich eine Kopie als eigenständiges Projekt bauen.
- **Auszüge.** `mesa resolve --only shop.orders.owns` gibt das gewählte Objekt mit allem aus, was es transitiv benötigt: Tabellen, Rollen, Regeln, aufgerufene Abfragen und `proc`. Auch ein Auszug ist für sich prüfbar.
- **Schutzbedarf.** Die Datei enthält keine Tabelleninhalte, aber private Abfragekörper und alle Zugriffsregeln. Sie hat denselben Schutzbedarf wie die Quellen und gehört nicht in ein ausgeliefertes SDK. Das öffentliche API-Manifest bleibt davon getrennt.

### Wofür die Datei gedacht ist

- **Review.** Eine Änderung an einer Vorlage zeigt sich im Diff an jeder Bindung. Ein umbenannter Namespace verändert erkennbar alle Namen, eine verschobene Datei nur die `@origin`-Zeilen.
- **Fehlersuche.** Diagnosen nennen den Ort in der Gesamtdatei und den ursprünglichen Quellort.
- **Analyse.** Agenten und Analyse-Plugins erhalten eine einzige Eingabe ohne Modulauflösung. Sie müssen weder `mesa.toml` noch Dateimuster verstehen.
- **Funktionsumfang.** Aus der Gesamtdatei leitet der Build ab, welche Laufzeitbausteine der Server braucht. Siehe [Schlanker Server-Build](#10-schlanker-server-build).
- **Konformität des Frontends.** Der Bau aus den Quellen und der Bau aus der Gesamtdatei sind zwei unabhängige Wege zum selben Katalog. Jede Abweichung zeigt einen Fehler in Auflösung, Formatierer oder Parser.

# Teil III · Compiler

## 9. Compiler-Pipeline

Fünf Schritte übersetzen die Quelle in Code. Zugriff und Semantik werden vor der Optimierung festgelegt. Die Planwahl kann die Art der Ausführung verändern. Jede Variante muss dieselbe erlaubte Ausgabe erzeugen.

### Schritt 1: Frontends nach L-IR

Vor der Typprüfung bindet das Frontend importierte Schlüssel, Rollen und Typen einmalig an ihre Katalogobjekte. Bei `apply` werden die geprüften Typparameter im typisierten Syntaxbaum an konkrete Katalogobjekte gebunden. Das Frontend erzeugt eine gewöhnliche L-IR je gebundener Abfrage. Offene Typvariablen dürfen nicht in die physische Planung gelangen. Querverweise verbinden die generierten Knoten mit Vorlage, Vertrag und Anwendungsstelle. Der Typvergleich arbeitet mit diesen Identitäten. Jede Definition behält für Diagnosen ihre Modul-ID, den relativen Quellpfad und den Ort in der Datei. Gleichnamige Tabellen aus zwei verschiedenen Modulen bleiben unterscheidbar. Projektkonfiguration und Namensauflösung liegen vollständig im Build.

Das Frontend arbeitet in zwei Stufen mit einer festen Grenze dazwischen. Die erste Stufe löst Module, Aliase und Vorlagen auf und liefert den **aufgelösten Syntaxbaum**. Seine Textform ist die [Gesamtdatei](#8-aufgelöste-gesamtdatei), seine JSON-Form ist in `spec/resolved.md` versioniert. Die zweite Stufe prüft Typen, Effekte und Rechte auf diesem Baum und erzeugt die L-IR. Sie kennt weder `mesa.toml` noch Dateipfade. Deshalb kann sie die Gesamtdatei genauso verarbeiten wie die ursprünglichen Quellen.

Der relationale Kern besteht aus `Rel`, `Select`, `Project`, `Join`, `Agg`, `Union`, `TopK` und `Write`. Jeder dieser Knoten hat seine Lean-Semantik in `spec/lean/` (Satz N1). Eine benannte Sicht wird als Ausdruck expandiert. Für jeden Tabellenzugriff fügt der Compiler den rollenabhängigen Zeilenfilter als geschützten Knoten `Guard` ein, siehe [Geschützte Zugriffsfilter](#geschützte-zugriffsfilter). Er dokumentiert erlaubte Felder, erforderliche Integritätsprüfungen und serverseitige Kontextwerte. Ein Indexhinweis hat keinen Einfluss auf die Sichtbarkeit. Für weitergehende Operationen wie Anti-Join und Transaktionsfolgen müssen eigene Absenkungsregeln oder Knoten vor ihrer Freigabe definiert sein.

Der freigegebene Ergebnisdatentyp bildet die Grenze des Protokolls. Alle Frontends nutzen dieselbe Regelprüfung. Der Optimierer darf einen Schutzfilter nur dann durch einen indexgebundenen Zugriff ersetzen, wenn dessen entsprechend eingeschränkter Bereich nachgewiesen ist. Der Guard-Prüfer kontrolliert das für jeden Plan. Eine Vereinfachung anhand beobachteter Produktionswerte reicht dafür nie aus.

Jeder Knoten trägt abgeleitete Eigenschaften: Schlüssel, funktionale Abhängigkeiten, Sortierung, Eindeutigkeit, ob er `Set` oder `Bag` liefert. Das Format wird als Rust-Typen definiert und ist als JSON serialisierbar, damit Werkzeuge und Agenten es lesen können.

Ein typisierter Aufrufgraph umfasst auch durch `apply` erzeugte Operationen. Die logische Darstellung bindet reine Teilabfragen mit ihren Parametern ein. Schreibschritte einer `proc` erhalten eine feste Reihenfolge im umgebenden `txn`-Block. Der Bericht hält die ursprünglichen Aufrufpfade für Diagnosen vor. In Verbindung mit Replikation werden alle transitiv berührten Katalogobjekte vor der physischen Optimierung auf dieselbe Gruppe geprüft.

### Schritt 2: Analyse

Die Analyse fügt der L-IR Fakten hinzu, ohne sie zu verändern:

- **Struktur** · Ist der Join-Hypergraph azyklisch (GYO-Reduktion), free-connex, q-hierarchisch? Daraus folgt, welche Laufzeitklasse erreichbar ist.
- **Größenschranken.** AGM-Schranke per linearem Programm, verfeinert durch Schlüssel und nachweislich gültige Gradgrenzen. Periodische Statistiken sind Schätzungen.
- **Wertebereiche.** Abstrakte Interpretation über Intervalle und Nullbarkeit, um Filter zu vereinfachen und leere Ergebnisse zu erkennen.
- **Änderungen.** Für jede Sicht getrennte Mengen für Schlüssel, Partition, Zugriffsregel, Filter und Ausgabe. Für jede Transaktion werden geschriebene Tabellen und Felder ermittelt. Daraus entsteht eine Liste betroffener Sichten einschließlich der möglichen Empfängergruppen. Unbekannte Abhängigkeiten erzwingen eine konservative Neuberechnung oder eine Diagnose.
- **Zulassung für `watch`.** Phase 2b unterstützt genau eine Quelltabelle, eine Gleichheitsbindung an eine indizierte Partition, zeilenlokale deterministische Filter und Projektionen sowie einen sichtbaren Primärschlüssel. Joins, Aggregate, freie Uhren, variable Rangfolgen und `limit` werden mit Begründung abgelehnt. Die einmalige Abfrage bleibt separat möglich.

Die Fakten zu Schlüsseln, funktionalen Abhängigkeiten und Eindeutigkeit steuern Umformungen wie das Entfernen von `distinct`. Ab Phase 3 sind ihre Ableitungsregeln bewiesen (Satz N6). Größenschranken und Statistiken bleiben Schätzungen oder analytische Aussagen.

### Schritt 3: Optimierer

Der Optimierer arbeitet auf einem E-Graph (Bibliothek `egg`). Er wendet alle zulässigen Regeln an, bis nichts Neues entsteht oder ein Budget erreicht ist, und wählt dann die billigste Variante.

- **Regeln** liegen als Daten in `rules/*.toml`, nicht im Compilercode. Jede Regel hat einen Namen, linke und rechte Seite, Nebenbedingungen und einen Prüfstatus (siehe Verifikation).
- **Regelgruppen der Version 1** · Filter nach unten schieben, Projektionen zusammenfassen, Join-Kommutativität und -Assoziativität, Aggregation vor den Join ziehen (Distributivgesetz), Semi-Join-Reduktion, überflüssiges `distinct` und `sort` entfernen, logischen Zugriff durch Indexzugriff ersetzen.
- **Budget** · Knoten- und Iterationsgrenze pro Abfrage (Startwert 50 000 Knoten, 30 Iterationen). Beide zählen Arbeit, nicht Zeit, und die Regeln werden in fester Reihenfolge angewendet. Derselbe Build liefert so auf jedem Rechner denselben Plan. Läuft das Budget ab, gilt der beste bisher gefundene Plan, und der Bericht vermerkt, dass die Suche unvollständig war. Eine Zeitgrenze (Standard 60 Sekunden) dient nur als Notbremse: Sie bricht den Build mit einem Fehler ab, statt still einen anderen Plan zu wählen.
- **Auswahl.** Gierige Extraktion zum Einstieg, optional ganzzahlige Optimierung. Der ILP-Solver läuft mit einem Thread, festem Startwert und einer Grenze für Iterationen statt Sekunden. Solverstatus, betrachteter Suchraum und gegebenenfalls separat prüfbares Zertifikat werden einzeln vermerkt.
- **Kostenmodell.** Der Trait `CostModel` bewertet jeden P-IR-Operator. Version 1 zählt Seitenzugriffe und Zeilen. Die Modellkonstanten werden gegen Messungen kalibriert und versioniert. Die Kosten der Zustellung an Abonnenten werden gesondert berechnet.
- **Planvarianten** · Liegen zwei Pläne je nach Datenverteilung vorn, werden beide ausgeliefert, zusammen mit einem Wächter der Form „wenn Grad von `orders.customer_id` > 1 000, nimm Variante B“.

#### Geschützte Zugriffsfilter

Rollenregeln dürfen durch keine nur getestete Regel verloren gehen. Deshalb stehen sie in der L-IR als eigener Knoten `Guard(policy_id, prädikat)` und nicht als gewöhnlicher Filter.

- **Für gewöhnliche Regeln undurchsichtig.** Regeln dürfen die Teilbäume unter und über einem Guard umformen. Den Guard selbst dürfen sie weder entfernen noch verschieben oder mit anderen Filtern verschmelzen.
- **Drei erlaubte Umformungen.** Nur Regeln mit Status `proved` und der Kennzeichnung `guard_safe = true` dürfen einen Guard verändern. Ein SMT-Nachweis reicht dafür nicht. Sie dürfen ihn bis direkt über den Tabellenzugriff schieben, ihn in einen Indexbereich umwandeln, der nachweislich genau die erlaubten Zeilen enthält, oder ihn entfernen, wenn ein vorhergehender Filter ihn nachweislich impliziert. Jede solche Umformung hinterlässt ein Zertifikat, das der Zertifikatsprüfer kontrolliert.
- **Prüfung nach der Extraktion.** Der Guard-Prüfer kontrolliert jeden P-IR-Plan. Für jeden Tabellenzugriff der L-IR muss im Plan ein Guard mit derselben `policy_id` liegen oder ein gültiges Zertifikat vorhanden sein. Der Prüfer ist klein, unabhängig vom Optimierer und Teil der vertrauenswürdigen Basis. Er ist in Lean geschrieben, seine Korrektheit ist Satz N3, und `mesa-guard` ruft die nach C übersetzte Fassung auf.
- **Folge eines Fehlers.** Ein Plan ohne vollständigen Nachweis wird verworfen. Es gilt der Basisplan, in dem alle Guards unverändert stehen.
- **Absicherung.** Mutationstests entfernen, verschieben oder schwächen Guards absichtlich. Der Prüfer muss jeden dieser Pläne ablehnen. Mutationen des Prüfers selbst müssen am Beweis von N3 scheitern.

### Schritt 4: P-IR

Die P-IR beschreibt einen konkreten Plan mit Operatoren, die jeweils genau eine Implementierung im Codegenerator und im Interpreter haben.

| Operator | Zweck | Ab Phase |
| --- | --- | --- |
| `Seek`, `RangeScan`, `FullScan` | Indexzugriffe | 2 |
| `Filter`, `Map` | Zeilenweise Arbeit | 2 |
| `IndexNestedLoop` | Join über Indexzugriff pro Zeile | 2 |
| `HashBuild`, `HashProbe` | Hash-Join | 3 |
| `HashAgg`, `SortedAgg` | Gruppierung | 3 |
| `Sort`, `TopK`, `Limit` | Ordnung | 3 |
| `GenericJoin` | Worst-case-optimaler Mehrwege-Join mit Variablenreihenfolge | 5 |
| `ViewRead`, `ViewMaintain` | Materialisierte Sichten | 6 |
| `Put`, `Delete`, `IndexMaintain` | Schreiben samt Indexpflege | 2 |
| `CheckRow`, `CheckRef` | Neue Zeile und Verweise im Schreibkontext prüfen | 2 |
| `CaptureChange` | Ersten alten und letzten neuen Zustand eines betroffenen Schlüssels erfassen | 2b, optional |

### Schritt 5: Codegenerierung

Aus jedem P-IR-Plan entsteht eine Rust-Funktion. Für generische Dateien bekommt jede konkrete Operation ihre eigene typsichere Signatur. Gleichartige interne Implementierungen dürfen sich Code teilen, wenn Typgrenzen, Ergebnisprojektion und Berechtigungen erhalten bleiben. Der Generator folgt dem datenzentrierten Modell von Neumann. Wo es der Operator erlaubt, fließen Zeilen durch eine gemeinsame verschachtelte Schleife. Blockierende Operationen wie Sortierungen erhalten eigene Arbeitsbereiche.

- Der Generator besteht aus Vorlagen pro Operator. Vorlagen sind der einzige Ort, an dem Storage-Aufrufe geschrieben werden.
- Zeilen werden nicht deserialisiert. Generierte Zugriffsfunktionen lesen Felder direkt aus den gespeicherten Bytes.
- Die Ausgabe ist lesbarer, formatierter Rust-Code in einer eigenen Crate. Sie wird nie von Hand geändert und trägt den Hash ihrer Eingabe.
- Die Erzeugung wird pro Operation zwischengespeichert. Änderungen an einer gemeinsam genutzten Sicht, einem Typ, einer Regel oder am Protokoll machen alle abhängigen Ergebnisse ungültig.
- Für abonnierbare Sichten entstehen zusätzlich ein Auswerter für die alte und neue Zeile, die erlaubte Projektion sowie ein typisierter Client-Cache. Der Generator muss für jede ausgelieferte Rolle dieselben Feldgrenzen wie bei der einmaligen Abfrage einhalten.

### Interpreter für die Verifikation

Der P-IR-Interpreter führt denselben physischen Plan wie der generierte Rust-Code aus. Er kann einen Fehler in der Codegenerierung überbrücken, wenn der Plan selbst geprüft ist und alle Zugriffsregeln erfüllt sind. Für fehlerhafte Umformungen ist er ungeeignet. Der L-IR-Interpreter rechnet unabhängig im Speicher und dient als Referenz für Tests, auch für Rollen, Änderungen und Abbrüche. Die ausführbare Lean-Semantik `mesa-spec` ist ein zweiter, unabhängig geschriebener Bezugspunkt.

## 10. Schlanker Server-Build

**Der Server enthält nur, was das Projekt tatsächlich benutzt.** Mesa erzeugt für jedes Projekt einen eigenen Server. Der Build kennt deshalb alle erreichbaren Operationen und kann bestimmen, welche Laufzeitbausteine gebraucht werden. Ein Projekt ohne `@watch` erhält weder Änderungserfassung noch Abo-Verteiler, Abo-Kanal oder Abo-Nachrichten im Protokoll. Dieser Code wird nicht bloß abgeschaltet, er fehlt in der ausführbaren Datei.

Davon profitieren drei Ziele. Die Datei und die Release-Übersetzung werden kleiner. Weniger Code ist von außen erreichbar. Und die Grundmessung aus Phase 2 läuft ohne Zutun auf einem Server ohne Live-Erweiterung.

Compiler, Optimierer, Referenzinterpreter, Migrationen, SDK-Generatoren und [Plugins](#23-plugin-schnittstelle) gehören nie zum Server. Sie bleiben im Werkzeug `mesa`.

### Bausteine und ihre Auslöser

| Baustein | Im Server enthalten, wenn | Umfasst |
| --- | --- | --- |
| `core` | immer | Unix-Socket, Handschlag, Sprungtabelle, Sitzungen und Autorisierung, Leser-Threads, LMDB-Lesepfad, Schlüssel- und Zeilenkodierung |
| `write` | mindestens eine erreichbare `txn` oder `@admin`-Operation | Schreiber-Thread, Schreibpfade, `CheckRow`, `CheckRef`, Indexpflege, Vorgangs-IDs und gespeicherte Antworten |
| `watch` | mindestens eine freigegebene Sicht mit `@watch` | `CaptureChange`, Commit-Nummer für Abonnements, Verteiler, Abo-Kanal, Abo-Nachrichten, Generationsverwaltung |
| `inspect` | `[inspect] enabled = true` | Inspektionssocket, `mesa-inspect`, SQL-Leseparser, freigegebene Katalogmetadaten |
| `backup` | standardmäßig, abwählbar | `SnapshotProvider` und Admin-Zugang für Sicherungen |
| `profile` | standardmäßig, abwählbar | Zähler pro Aufruf und Planschritt, Export des bereinigten Profils |
| `gateway` | mindestens eine `gateway`-Deklaration | Unter-Sitzungen, Bindungsprüfung, Wiederholungsschlüssel mit Subjekt |
| `privacy` | Abschnitt `[privacy]` vorhanden, ab Phase 2e | Schlüsselspeicher, Feldverschlüsselung, HMAC-Indizes, `mesa erase` |
| `replication` | Abschnitt `[replication]` vorhanden | Journal, Replikationsdienst, Raft-Anbindung, authentisierte Verbindungen zwischen Servern |
| `changefeed` | eine Sicht mit wiederaufnehmbarer Historie, ab Phase 6 | Änderungsprotokoll, Cursor, Aufbewahrung |
| Operatoren | von mindestens einem ausgelieferten Plan benutzt, Wächtervarianten eingeschlossen | etwa `HashBuild`, `HashProbe`, `Sort`, `TopK`, `GenericJoin` |
| Werttypen | in Schema, Parametern oder Ergebnissen verwendet | etwa Dezimalwerte und Zeitstempel |
| `interp-fallback` | nur bei ausdrücklicher Wahl | P-IR-Interpreter als Ausweichpfad für geprüfte Pläne |

`backup` bleibt Standard, weil Sicherung und Wiederherstellung zum ersten nutzbaren Kern gehören. Wer `backup` abwählt, erhält von `mesa check --backup` eine Warnung. Transaktionen für Datenumformungen laufen in `mesa migrate` bei gestopptem Server und lösen `write` im Server nicht aus. `mesa migrate` und `mesa load --offline` laufen im getrennt erzeugten Wartungsprogramm `mesa-maint`.

### Wie der Build auswählt

1. Grundlage ist die [aufgelöste Gesamtdatei](#8-aufgelöste-gesamtdatei) mit den wirksamen Freigaben. Eine `@watch`-Sicht ohne vollständige Freigabe löst `watch` nicht aus.
2. Die Projektkonfiguration ergänzt Bausteine, die nicht aus dem Quelltext folgen: `[inspect]`, `[replication]`, `[backup]` und `[profile]`.
3. Nach der Planwahl meldet der Optimierer die benutzten Operatoren und Werttypen.
4. Der Codegenerator schreibt die Server-Crate. Sie bindet die Laufzeit-Crates mit `default-features = false` und genau den ermittelten Cargo-Features ein. Der generierte Code enthält nur die Vorlagen benutzter Operatoren.
5. Bericht, `mesa features` und der Kopf der Gesamtdatei nennen jeden Baustein mit seinem Auslöser. Bei jedem weggelassenen Baustein steht der Grund.

```text
mesa features
  Projekt        handel
  Enthalten      core
                 backup       Standard
                 profile      Standard
                 decimal      shop.orders.OrderSummary.total
  Weggelassen    write        keine erreichbare txn
                 watch        keine freigegebene @watch-Sicht
                 inspect      Abschnitt [inspect] fehlt
                 replication  Abschnitt [replication] fehlt
                 gateway      keine gateway-Deklaration
                 privacy      Abschnitt [privacy] fehlt
  Operatoren     Seek, RangeScan, Filter, Map
  Server-Datei   noch nicht gemessen
```

Das Projekt `handel` bietet im Beispiel nur Leseoperationen an und definiert keine `@admin`-Operation. Sein Server enthält deshalb keinen Schreiber. Befüllt wird er bei gestopptem Server mit `mesa load --offline`. Ein realer Shop hätte mindestens eine `txn` und damit auch `write`.

### Ausdrückliche Vorgaben

```toml
[features]
watch   = "auto"   # Standard: nur bei Bedarf
inspect = "auto"
backup  = true
profile = false
```

- `auto` folgt dem ermittelten Bedarf.
- `false` bei vorhandenem Bedarf bricht den Build ab und nennt die auslösenden Objekte, etwa die Sicht `my_open_orders` mit ihrer `@watch`-Zeile. Damit lässt sich eine Obergrenze festschreiben, zum Beispiel für ein eingebettetes Gerät ohne Abonnements.
- `true` ohne Bedarf übernimmt den Baustein trotzdem. Der Bericht vermerkt ihn als unbenutzt. Das dient vor allem Vergleichsmessungen.

### Garantien und Prüfung

- **Nicht enthalten heißt nicht erreichbar.** Der Handschlag überträgt die Bausteinliste, und sie geht in den API-Hash ein. Eine Rahmenart eines fehlenden Bausteins, etwa ein Abo-Wunsch, beantwortet der Server mit einem Protokollfehler, bevor er Parameter liest. Das SDK enthält für fehlende Bausteine weder Methoden noch Typen. Ohne `@watch` gibt es im TypeScript-Client kein `WatchEvent` und keinen Abo-Code.
- **Keine Verschleppung über Abhängigkeiten.** Cargo vereinigt die Features eines Pakets über alle Pakete, die gemeinsam gebaut werden. Der Server wird deshalb als eigener Cargo-Workspace mit Resolver 2 gebaut, getrennt von Tests und Werkzeugen, die alle Bausteine aktivieren. `mesa features --verify` vergleicht die tatsächlich aktivierten Features über `cargo tree -e features` mit der erwarteten Liste.
- **Abwesenheit wird geprüft.** Jeder optionale Baustein trägt ein eindeutiges Markersymbol. Vor dem Entfernen der Symbole prüft ein CI-Test, dass ein Server ohne `watch` keinen Marker aus diesem Baustein enthält.
- **Testmatrix.** CI baut die kleinste Auswahl, die vollständige Auswahl und jede Auswahl, der genau ein optionaler Baustein fehlt. Differential- und Protokolltests laufen auf allen Varianten. Operationen, die in mehreren Varianten vorkommen, müssen überall dieselben Ergebnisse und Fehler liefern.
- **Kein Nachrüsten im Betrieb.** Ein fehlender Baustein lässt sich zur Laufzeit nicht aktivieren. Eine neue `@watch`-Sicht erfordert wie jede API-Änderung einen neuen Build und einen Serverwechsel.

### Größe und Geschwindigkeit

Weggelassene Bausteine verkleinern die Datei, ohne die Ausführung zu verlangsamen. Weitere Größenoptionen haben einen Preis und werden deshalb ausdrücklich gewählt.

```toml
[build]
optimize = "speed"      # oder "size"
max_server_bytes = 0    # 0 = keine Grenze, sonst Buildfehler bei Überschreitung
```

| Einstellung | Wirkung | Preis |
| --- | --- | --- |
| `speed` (Standard) | `opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, Symbole entfernt, Debuginformation getrennt aufbewahrt | Längere Release-Übersetzung |
| `size` | Wie `speed`, aber `opt-level = "s"` | Langsamere Ausführung möglich. Die Leistungshypothese aus Phase 2 gilt für `speed` und wird für `size` getrennt gemessen. |
| `panic = "abort"` | Nicht vorgesehen | Ein Fehler in einer einzigen Verbindung würde den ganzen Server beenden. LMDB bliebe konsistent, die Verfügbarkeit litte. |

Der Bericht weist die Größe der Server-Datei je Baustein und Crate aus. Phase 2 misst sie mit `cargo bloat`. Belastbare Zahlen gibt es erst nach dieser Messung.

## 11. Profil aus der Produktion

Die Laufzeit misst Datenverteilung und Last für spätere Builds. Das Profil enthält standardmäßig vergröberte Statistiken. Werte aus ausdrücklich freigegebenen, unkritischen Feldern können nach Prüfung hinzukommen. Das Profil erteilt keine Zugriffsrechte.

### Der Kreislauf

1. **Sammeln.** Der Server führt die Messwerte laufend mit, mit festem, kleinem Aufwand pro Aufruf.
2. **Exportieren.** `mesa profile export` erzeugt eine überprüfbare Datei. Nur das freigegebene, bereinigte Profil wird versioniert.
3. **Neu bauen.** `mesa build` liest das Profil. Kostenmodell und Planwahl rechnen mit gemessenen statt angenommenen Größen.
4. **Ausliefern.** Der neue Server läuft und sammelt weiter.

### Was im Profil steht

| Gruppe | Messwert | Beispiel |
| --- | --- | --- |
| Größen | Zeilenzahl pro Tabelle, Bytes pro Tabelle und Index, mittlere Zeilenlänge | `orders`: 1,2 Mio. Zeilen, 61 Bytes im Mittel |
| Anzahlen | verschiedene Werte pro Indexpräfix | `customers.by_country`: 43 verschiedene |
| Streuung | Zeilen pro Schlüssel als Minimum, Median, 99. Perzentil, Maximum, Anteil fehlender Werte | `orders` pro Kunde: 0 / 4 / 87 / 12 400 |
| Aufrufe | Häufigkeit pro Abfrage, Anteil am Gesamtaufkommen | `recent_orders`: 71 % aller Aufrufe |
| Parameter | pro Parameter: Zahl verschiedener Werte, Anteil der Aufrufe auf den häufigsten, Streuung der Treffermenge pro Aufruf, alles als Zahlen, ohne die Werte | revenue\_by\_customer.country: 3 Werte decken 94 % der Aufrufe, Treffer 12 / 900 / 410 000 |
| Freigegebene Werte | ausschließlich bei `profile_values` nach Exportprüfung | customers.country, DE 61 %, AT 9 % |
| Planschritte | geschätzte gegen tatsächliche Zeilenzahl, gelesene Seiten | Schritt 2: geschätzt 40, gemessen 3 100 |
| Zeiten | Latenz pro Abfrage als Perzentile, getrennt nach Plan und Kommunikation | p50 41 µs, davon 6 µs im Plan |
| Wächter | wie oft welche Planvariante gewählt wurde | Variante B in 2 % der Aufrufe |
| Abonnements | Größenklassen für Anfangszustand, Zahl der Empfänger, Änderungsbytes, Rückstände und Neuaufbau | 95 % der Änderungen betreffen höchstens zwei Empfänger |

Die Beispielwerte sind erfunden.

### Was nie im Profil steht

- Keine Werte aus Spalten mit der Markierung pii, auch nicht die häufigsten.
- Keine Aufrufparameter, die mit einer pii-Spalte verglichen oder in eine geschrieben werden.
- Keine Schlüssel, Bereichsgrenzen oder Verteilungen über Werte aus pii-Spalten.

Auch Sitzungsschlüssel, Vorgangs-IDs, Cursor, konkrete Partitionsschlüssel, Einzelereignisse und private Nutzlasten bleiben außerhalb des Profils. Kleine Gruppen werden zusammengefasst oder unterdrückt. Eine Freigabe für eine normale Abfrage ist keine Freigabe für Telemetrie.

### Was der Build damit tut

- **Pläne wählen.** Das Kostenmodell rechnet mit gemessenen Größen und Graden. Wo Schätzung und Messung eines Planschritts stark auseinanderliegen, wird die Schätzung korrigiert.
- **Varianten gezielt erzeugen.** Zweitpläne mit Wächter entstehen nur dort, wo die Streuung es rechtfertigt, und die Schwelle des Wächters kommt aus dem Profil.
- **Suchaufwand verteilen.** Häufige Abfragen bekommen ein größeres Budget im Optimierer und immer die ILP-Auswahl.
- **Indizes bewerten.** Der Build meldet Indizes, die nie gelesen werden, und Indizes, die eine häufige, teure Abfrage beschleunigen würden, jeweils mit den Schreibkosten.
- **Kostenmodell kalibrieren.** Die gemessenen Zeiten pro Operator justieren die Konstanten des Modells für diese Hardware.

### Parameter-Optimierung

Je nach Parameter kann dieselbe Abfrage zwölf oder vierhunderttausend Zeilen treffen. Ohne ausdrückliche Wertfreigabe arbeitet der Build mit zusammengefassten Häufigkeiten.

**Stufe 1 ohne konkrete Werte**

- Das Profil hält pro Parameter fest, wie stark die Treffermenge von Aufruf zu Aufruf schwankt.
- Schwankt sie stark, erzeugt der Build mehrere Planvarianten für kleine, mittlere und große Treffermengen. Die Grenzen dazwischen kommen aus dem Profil.
- Der generierte Wächter schätzt anhand lokal verfügbarer Statistiken die passende Größenklasse. Bei fehlender Information verwendet er den allgemeinen Plan. Eine exakte Treffermenge erfordert gegebenenfalls zusätzliche Zähler oder eine eigene Abfrage.
- Der konkrete Wert verlässt dabei nie den Server. Ins Profil gelangt nur, wie oft welche Variante lief.

**Stufe 2 für freigegebene Werte**

Bei `profile_values`, etwa für ein geprüftes Länderkürzel, darf das Profil häufige Werte enthalten. Der allgemeine Pfad bleibt erhalten.

- Das Profil enthält die häufigsten Werte des Parameters mit ihrem Anteil an den Aufrufen.
- Der Build erzeugt für sie einen eigenen Pfad, in dem der Wert als Konstante eingesetzt ist. Filter, Bereichsgrenzen und Planwahl sind darin schon zur Build-Zeit aufgelöst.
- Alle anderen Werte laufen über den allgemeinen Pfad aus Stufe 1.
- Für die Schätzung von Zwischenergebnissen stehen bei diesen Spalten außerdem echte Werteverteilungen zur Verfügung, nicht nur Anzahlen.

In beiden Stufen gilt: Jede Variante und jeder spezialisierte Pfad wird wie jeder andere Plan gegen die Abfrage geprüft.

### Sicherheit und Ehrlichkeit

- Das Profil darf ausschließlich zwischen zulässigen, semantisch gleichwertigen Varianten entscheiden. Es darf keine Zugriffsprüfung vereinfachen oder harte Kostenbudgets begründen.
- Ohne Profil baut alles wie bisher, mit den Annahmen des Kostenmodells.
- Der Bericht nennt bei jeder Planwahl das Profil, auf dem sie beruht: „bester Plan für Profil vom 14.12., Kostenmodell v3“.
- Der Server vergleicht seine laufenden Messwerte mit dem eingebauten Profil. Laufen sie um mehr als einen einstellbaren Faktor auseinander, meldet er, dass ein Neubau lohnt.

### Automatisieren

Ein nächtlicher Lauf holt das Profil, baut neu und schlägt die Änderung als Pull Request vor. Der Vergleich der Berichte zeigt, welche Abfragen andere Pläne bekommen und was das laut Benchmark bringt.

### Abnahmekriterium

Der Referenztest misst den Gewinn gegenüber dem Build ohne Profil und prüft je Abfrage eine vorab definierte Toleranz. Kontrollwerte aus `pii`, unmarkiertem Freitext, Sitzungen und Abonnements dürfen in keinem Export auftauchen. Die Rollenprüfung und die Ergebnisgleichheit müssen mit und ohne Profil bestehen.

## 12. Verifikation und Optimalitätsbericht

Korrektheit wird auf sechs Ebenen gesichert, und der Bericht sagt zu jeder Aussage, auf welcher Ebene sie steht: bewiesen, zertifiziert, asymptotisch oder gemessen.

### Die sechs Prüfebenen

| Ebene | Was geprüft wird | Wie | Wann |
| --- | --- | --- | --- |
| 1. Typsystem | Abfrage passt zum Schema, Effekte, Nullbarkeit, Budgets | Typprüfer | jeder Build |
| 2. Regeln | Jede Umschreibregel erhält die Bedeutung | Zufallstests über mehrere Semiringe, SMT-Solver, Lean (Pflicht bei `guard_safe`) | bei Aufnahme der Regel |
| 3. Plan gegen Eingabe | Erhalten bleiben Ergebnis, erlaubte Felder und Zeilen | Bewiesener Guard-Prüfer (N3), Regelzertifikate, Homomorphien nur im passenden Mengenfragment, sonst fragmentgerechter Nachweis oder beschränkte Tests | jeder Build |
| 4. Code gegen Referenz | Generierter Code, Interpreter, Lean-Semantik und SQLite liefern dasselbe | Differentialtests auf Zufallsdaten | jeder Build (kurz), nachts (lang) |
| 5. Storage | Kein Datenverlust, keine halben Transaktionen | Konformitätstests, Absturz- und Fehlerinjektion | bei Änderung an Storage oder Vorlagen |
| 6. Geschwindigkeit | Keine Verschlechterung | Benchmarks mit Schwellwert | jeder Build auf dem Hauptzweig |

### Prüfstatus von Regeln

Jede Regel in `rules/*.toml` trägt einen Status. Der Release-Build nutzt nur Regeln ab `tested`. Der Bericht weist den schwächsten verwendeten Status aus. Ein Testerfolg bleibt ein Testerfolg. Die eigentliche Durchsetzung von Rollenregeln darf keine nur statistisch geprüfte Optimierung entfernen. Technisch sichern das die [geschützten Zugriffsfilter](#geschützte-zugriffsfilter).

- `proposed`: neu, nur in Experimenten aktiv.
- `tested`: 100 000 Zufallsinstanzen über den Semiringen Boolesch, natürliche Zahlen, Min-Plus und Z ohne Gegenbeispiel.
- `smt`: vom SMT-Solver für alle Instanzen im entscheidbaren Fragment bewiesen.
- `proved`: maschinell geprüfter Beweis in Lean ohne `sorry` und nur mit zugelassenen Axiomen. Die Regel nennt den Satz, die CI prüft dessen Aussage gegen die Regel. Pflicht für `guard_safe = true`, siehe [Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise).

Der Regelprüfer selbst wird durch Mutationstests abgesichert: Absichtlich falsche Regeln (vertauschte Seiten, fehlende Nebenbedingung) müssen abgelehnt werden.

### Differentialtests im Einzelnen

- Ein Generator erzeugt zum Schema passende Datenbanken, gezielt auch leere Tabellen, extreme Schiefe, Duplikate, Grenzwerte und fehlende Werte.
- Jede Abfrage läuft mit Zufallsparametern auf fünf Wegen: Referenzinterpreter, ausführbare Lean-Semantik `mesa-spec`, P-IR-Interpreter, generierter Code, SQLite. `mesa-spec` läuft bei jedem Build auf kleinen Datenbanken und nachts auf allen.
- Verglichen wird als Multimenge, bei `Seq` auch die Reihenfolge.
- Schreibende Transaktionen werden in zufälligen Folgen ausgeführt. Danach müssen Inhalte und Indizes übereinstimmen. Kontrollierte Werte für `now()` und `auto` machen die Ergebnisse vergleichbar.
- Jede Abweichung wird automatisch auf das kleinste Gegenbeispiel verkleinert und als Regressionstest abgelegt.

Ab Phase 2 kommt der Vergleich über die generierten Client-Bibliotheken hinzu. Rust und TypeScript müssen für dieselben Anfragen identische Nutzdaten und Fehler liefern. Gemeinsame Testvektoren decken 64-Bit-Grenzen, Geldbeträge, fehlende Werte und unzulässige Felder ab. Der Server darf bei ungültigen Rahmen keine fachlichen Änderungen vornehmen. Tests decken unbekannte Methoden, falsche Rollen, ungültige Parametertypen und abgebrochene Verbindungen ab.

### Abnahmetests für Modulgrenzen und generische Dateien

- Den gleichen abstrakten Kundenschlüssel über unterschiedliche Aliase binden und seine Identität vergleichen. Die Zieltabellen bleiben dabei verschieden.
- Für jede Bindung das Resultat mit einer unabhängig verfassten konkreten Abfrage vergleichen. Die Instanziierung teilt sich keine Erzeugungslogik mit dieser Referenz.
- Ein falscher Schlüsseltyp, ein fehlendes Feld, ein ungeeignetes Indexpräfix und unzureichende Rollenrechte müssen jeweils vor der Auslieferung diagnostiziert werden.
- Ein generierter Name darf keine vorhandene Abfrage verdecken. Eine neue Vorlagenmethode ohne Freigabe in der Projektdatei bleibt für Clients gesperrt.

### Abnahmetests für Zugriffe und Live-Sichten

| Versuch | Gefordertes Ergebnis |
| --- | --- |
| Eine Bestell-ID wird statt einer Kunden-ID gebunden. | Typfehler vor Codegenerierung |
| Eine Shop-Abfrage filtert nach `note` oder exportiert das Feld. | Buildfehler mit Rolle, Feld und Quellort |
| Ein Shop ruft die Methode des Versands über ihre numerische ID auf. | Zugriff wird vor der Ausführung abgelehnt. |
| Ein Kunde mit vorhandenen Bestellungen soll gelöscht werden. | Verweisprüfung verhindert das Löschen. Keine Teiländerung. |
| Ein Käufer wiederholt einen bestätigten Vorgang nach abgerissener Antwort. | Identische ID, genau eine Bestellung, kein zusätzlicher Abo-Eintrag |
| Eine Anwendung ruft eine `txn` im SDK ohne Vorgangs-ID auf. | Typfehler beim Kompilieren der Anwendung |
| Ein Schreibrahmen kommt ohne Vorgangs-ID an. | Protokollfehler vor dem Lesen der Parameter, keine Ausführung |
| Commit zwischen Anmeldung und Ende des Anfangsstands | Vollständige Sicht ohne Lücke und ohne doppelte Meldung |
| Eine Transaktion ändert denselben Datensatz mehrfach oder bricht ab. | Nur die Nettowirkung nach Commit oder gar keine Meldung |
| Sichtbare Zeile verlässt den Filter, nur eine interne Notiz ändert sich oder ein Besitzer wechselt. | Entfernen, keine Meldung bzw. korrekt getrennte Ausgaben je Kunde |
| Berechtigung erlischt bei gefülltem Puffer. | Alte Generation liefert keine weiteren Blöcke, Cache wird verworfen. |
| Client liest zu langsam oder der Server startet neu. | Andere Leser und der Schreiber laufen weiter, betroffener Client baut einen frischen Stand auf. |
| Zwei Änderungen derselben Transaktion betreffen eine Sicht. | Kein Callback sieht den Zwischenstand. |
| Beliebige Folge von Inserts, Updates und Deletes | Cache jeder Rolle stimmt nach jedem verarbeiteten Commit mit der unabhängigen Neuberechnung überein. |
| Ein Gateway bindet eine Rolle, die ihm nicht zusteht, oder einen nicht existierenden Kunden. | Unter-Sitzung wird abgelehnt, keine Methode erreichbar |
| Zwei Unter-Sitzungen verwenden dieselbe Vorgangs-ID. | Zwei getrennte Vorgänge ohne gegenseitige Wirkung |
| Eine Regel entfernt oder verschiebt einen `Guard` ohne Zertifikat. | Guard-Prüfer verwirft den Plan, der Basisplan wird verwendet. |
| Eine Regel mit `guard_safe = true` hat nur den Status `smt` oder `tested`. | Regel wird nicht geladen. |
| Ein Insert verletzt `unique` an einer fremden, unsichtbaren Zeile. | Fehler `Conflict` ohne Hinweis auf die fremde Zeile |
| Ein fachlich abgebrochener Vorgang wird wiederholt, nachdem sich die Daten geändert haben. | Dieselbe Abbruchantwort, keine erneute Ausführung |
| Ein Ergebnis überschreitet `@max_rows`. | Typisierter Fehler `TooManyRows`, kein Teilergebnis |
| Zwei Builds desselben Stands auf verschiedenen Rechnern | Byteweise identische P-IR und identischer Server-Code |

Die unabhängige Referenz wertet die Regeln auf den Originalzeilen aus. Sie teilt weder den generierten Verteiler noch die optimierten Filter. Testfälle mit unzulässigen Daten vergleichen auch Rohantworten und Fehlerfelder. Der kleine Modelltest im Anhang deckt ausschließlich den Wechsel zwischen sichtbaren Zuständen und die Snapshot-Grenze ab.

### Was der Bericht aussagt und worauf es beruht

| Aussage | Stufe | Beruht auf | Grenze der Aussage |
| --- | --- | --- | --- |
| Logischer Plan entspricht der freigegebenen Abfrage | bewiesen, begrenzt geprüft, getestet oder offen | Lean-Sätze der benutzten Regeln (N5) mit Zertifikat, fragmentgerechter Nachweis oder geprüfte Fälle | umfasst nur die ausgewiesenen Schritte und Annahmen |
| Zugriffsregeln sind im Plan wirksam | im Modell bewiesen oder getestet | N2 und N3 mit Satzname und Commit der Spezifikation, Differentialtests | gilt für das Lean-Modell und den bewiesenen Guard-Prüfer, nicht für den Rust-Code. Schreibvorgänge mit ausgewiesenen Kanälen. |
| Kein dargestellter Plan ist im Modell billiger | modelloptimal, gegebenenfalls zertifiziert | Solverstatus und optional unabhängig geprüftes Zertifikat | Suchvollständigkeit und Kostenmodell separat angeben |
| Laufzeitschranke gilt | analytisch | Operatoren, Zugriffspfade und gültige Invarianten | Aussagen über Optimalität erfordern eine passende Untergrenze und deren Voraussetzungen |
| Latenz auf dieser Maschine | gemessen | Benchmark | gilt für diese Hardware und diese Datenverteilung |

### Beispiel eines Berichts

```text
mesa explain place_order --impact
  Rolle                    shop
  Eingabe                  total, Vorgangs-ID im Protokoll
  Kundenbindung            ctx.customer, vom Server gesetzt
  Schreiben                orders, by_customer_created, Vorgangsergebnis
  Geprüfte Bedingungen     Kundenverweis, Betrag, Status, Zugriffsregel
  Zugriffsnachweis         N2 schwache Form, Kanäle Kundenverweis und Conflict · N3
  Betroffene Sicht         my_open_orders
  Verteilung               eine Kundenpartition, F aktive Empfänger
  Projektion je Empfänger  id, total
  Erfolg                   maximal ein Insert pro passendem Abonnement
  Abbruch / Wiederholung   keine neue sichtbare Änderung
  Zustellung               nach Commit, Aufwand abhängig von F
  Latenz                   noch nicht gemessen
```

```text
mesa explain recent_german_orders
  Rolle                    reporting
  Plan                     deutsche Kunden, dann Bestellindex je Kunde
  Variablen                C Kunden, D davon in DE, N Bestellungen, K Treffer
  Obere Schranke           O(log(C+1) + D × (1 + log(N+1)) + K)
  Budget O(log n + K)      für diesen Plan widerlegt
  Gegenbeispiel            alle Kunden in DE, alle Bestellungen zu alt
  Watch                    Join außerhalb des ersten zulässigen Fragments
```

Das sind Muster für die geplante Ausgabe. Die Schranke setzt abdeckende B-Baum-Indizes voraus. Für die offene Sicht gilt analog, dass das Filtern nach Status alle Bestellungen des Kunden durchlaufen kann. Ein Index mit Präfix `(customer_id, status)` würde den Anfangsstand gezielter laden, kostet aber bei jedem Statuswechsel zusätzliche Indexpflege. `--impact` soll diesen Zielkonflikt für Lesen und Schreiben zusammen zeigen.

Der Bericht entsteht als JSON und als lesbarer Text. Die JSON-Fassung ist die Schnittstelle für Agenten und für den Vergleich zwischen Builds.

## 13. Maschinell geprüfte Nachweise

**Mesa beweist in Lean 4, was eine klare mathematische Bedeutung hat und zur vertrauenswürdigen Basis gehört.** Das sind die Semantik der L-IR, die Wirkung der Zugriffsregeln, der Guard-Prüfer, die Schlüsselkodierung und die Umschreibregeln. Was von Hardware, Nebenläufigkeit oder fremden Bibliotheken abhängt, bleibt bei Tests und Messungen.

Ein Lean-Beweis gilt für das Modell in `spec/lean/`, nicht unmittelbar für den ausgelieferten Rust-Code. Drei Brücken verbinden beides, siehe [Vom Modell zum Rust-Code](#vom-modell-zum-rust-code). Der Bericht nennt bei jeder bewiesenen Aussage den Satz und die Brücke, die sie trägt. „Bewiesen“ heißt in Mesa nie, dass der generierte Rust-Code bewiesen ist.

### Was bewiesen wird

Die Sätze tragen feste Nummern. Bericht, Regeldateien und Abnahmetests verweisen darauf.

| Nr. | Aussage | Ort im Bauplan | Brücke | Phase |
| --- | --- | --- | --- | --- |
| N1 | Semantik der L-IR einschließlich `Guard`, `Write`, `abort` und der Effekte von `proc` als ausführbare Lean-Definition. N1 ist keine Behauptung, sondern die verbindliche Fassung, auf die sich alle anderen Sätze beziehen. | [Semantik](#semantik), [Compiler-Pipeline](#9-compiler-pipeline) | Differentialtest | 1 |
| N2 | **Nichtinterferenz.** Stimmen zwei Datenbanken in den Zeilen und Feldern überein, die eine Rolle mit ihrem Kontext sehen darf, liefert jede vollständig geschützte `query` und `view` dasselbe Ergebnis und denselben fachlichen Fehler. Für `txn` gilt eine ausgewiesene schwächere Form, siehe unten. | [Identität und Rechte](#identität-und-rechte) | Modell | 1 |
| N3 | **Guard-Prüfer.** Akzeptiert der Prüfer einen P-IR-Plan zu einer L-IR, gilt N2 auch für diesen Plan. Eingeschlossen sind die drei erlaubten Guard-Umformungen. | [Geschützte Zugriffsfilter](#geschützte-zugriffsfilter) | Bewiesener Prüfer | 2 |
| N4 | **Schlüsselkodierung.** Die Kodierung ist injektiv und ordnungserhaltend, und `decode (encode k) = k`. Das gilt auch für zusammengesetzte Schlüssel und Zeichenketten mit Nullbytes. | [Storage-Engine](#18-storage-engine) | Differentialtest | 2 |
| N5 | **Umschreibregeln.** Jede Regel mit Status `proved` erhält die Bedeutung für jeden kommutativen Semiring oder für das in der Regel ausgewiesene Fragment. Für Regeln mit `guard_safe = true` ist N5 Pflicht. | [Optimierer](#schritt-3-optimierer), [Prüfstatus](#prüfstatus-von-regeln) | Zertifikat | 3 |
| N6 | **Abgeleitete Fakten.** Schlüssel, funktionale Abhängigkeiten, Eindeutigkeit und die Unterscheidung von `Set` und `Bag` gelten für jede Datenbank, die das Schema erfüllt. | [Analyse](#schritt-2-analyse) | Differentialtest | 3 |
| N7 | **Live-Sichten.** Ein Cache, der ab dem Anfangsstand bei `S` alle Blöcke nach der Tabelle in [Live-Sichten](#welche-änderung-ein-client-erhält) anwendet, stimmt nach jedem Commit mit der Neuberechnung der erlaubten Sicht überein. Abbrüche erzeugen keine Ausgabe. | [Live-Sichten](#16-live-sichten), [Anhang B](#b-ausführbares-modell-für-eine-einzelne-bestell-id) | Modell und Differentialtest | 2b |
| N8 | **Seitenweise Ergebnisse.** `@paged` gibt über alle Seiten keine Zeile doppelt aus, auch wenn sich die Daten zwischen zwei Seiten ändern. | [Seitenweise Ergebnisse](#seitenweise-ergebnisse) | Modell | 2 |
| N9 | **Wertsemantik.** Addition und Subtraktion von `decimal` sind exakt, Division rundet `half_even`, und Überlauf führt zu `Overflow` statt zum Abschneiden. | [Werte und Arithmetik](#werte-und-arithmetik) | Differentialtest | 1 |
| N10 | **Undurchsichtige Schlüssel.** Die Permutation für `auto` ist eine Bijektion auf 64 Bit. Zwei vergebene Zählerstände ergeben nie denselben Schlüssel. | [Automatische Schlüssel](#identität-und-rechte) | Differentialtest | 2 |

Spätere Kandidaten, jeweils erst bei Bedarf:

| Nr. | Aussage | Ort im Bauplan | Phase |
| --- | --- | --- | --- |
| N11 | Eine gegen den Vertrag geprüfte Spezialisierung ist wohlgetypt und liest keine Felder außerhalb des Vertrags. `apply` erweitert keine Rechte. | [Generische Dateien](#7-generische-dateien-und-statische-typisierung) | nach Phase 2 |
| N12 | Dieselbe Vorgangs-ID führt zu höchstens einer fachlichen Wirkung und stets zu derselben Antwort. | [Kommunikationsschicht](#14-kommunikationsschicht) | nach Phase 2 |
| N13 | Die Absenkung von L-IR nach P-IR erhält die Bedeutung für die Operatoren der Phasen 2 und 3. | [P-IR](#schritt-4-p-ir) | 4 |
| N14 | Z-Mengen und inkrementelle Pflege materialisierter Sichten, aufbauend auf der vorhandenen Lean-Formalisierung von DBSP | [Bauphasen](#27-bauphasen) | 6 |

**Die schwächere Form von N2 für Schreibvorgänge.** Eine `txn` kann von Zeilen abhängen, die die Rolle nicht sieht. Ein `unique` auf `email` scheitert an einer fremden Adresse, und `ref` prüft die Existenz eines Ziels. Mesa verbirgt dabei die Einzelheiten hinter `Conflict`, aber nicht die Tatsache des Scheiterns. Der Satz macht diese Kanäle ausdrücklich: Unsichtbare Daten beeinflussen die Antwort einer `txn` nur über die Ergebnisse der Eindeutigkeits- und Verweisprüfungen. Der Bericht listet je Operation, welche Kanäle sie hat. Ein weiterer Kanal ist ein Beweisfehler und damit ein Befund, kein Detail.

### Sätze in Lean, als Skizze

```lean
-- spec/lean/Mesa/Statements.lean (Auszug, Skizze)
theorem encode_injective : Function.Injective encode
theorem encode_lt_iff (a b : Key) : encode a < encode b ↔ a < b
theorem decode_encode (k : Key) : decode (encode k) = some k

theorem noninterference (q : ReadOp) (r : Role) (c : Ctx r)
    (hg : FullyGuarded q r) (db₁ db₂ : DB)
    (h : visible r c db₁ = visible r c db₂) :
    eval q r c db₁ = eval q r c db₂

theorem guardCheck_sound (l : LIR) (p : PIR) (r : Role)
    (hc : guardCheck l p = true) (hl : FullyGuarded l r) :
    Noninterferent (PIR.eval p) r
```

`visible` wertet die Zugriffsregeln einschließlich der [Mitgliedschaften](#mitgliedschaften-in-regeln) mit den Rechten des Servers aus. Damit deckt N2 auch Filter, Sortierung, Gruppierung und Join-Bedingungen auf gesperrten Feldern ab. N3 setzt eine Lean-Semantik der P-IR-Operatoren voraus. Jeder neue physische Operator braucht deshalb eine, bevor ein Plan mit ihm den Guard-Prüfer passieren kann.

### Vom Modell zum Rust-Code

1. **Differentialtest gegen die ausführbare Semantik.** Lean 4 übersetzt die Definitionen aus N1, N4 und N9 in ein Programm `mesa-spec`. Es läuft in [Prüfebene 4](#die-sechs-prüfebenen) als fünfter Weg neben Referenzinterpreter, P-IR-Interpreter, generiertem Code und SQLite. Eine Abweichung ist entweder ein Fehler der Implementierung oder der Spezifikation. Beide Fälle werden verkleinert und als Regressionstest abgelegt. Weil `mesa-spec` langsamer ist, läuft es bei jedem Build auf kleinen Datenbanken und nachts auf allen.
2. **Bewiesener Prüfer im Build.** Der Guard-Prüfer läuft nur in `mesa build`, nie im Server. Er ist in Lean geschrieben, N3 ist für genau diese Funktion bewiesen, und Lean übersetzt sie nach C. `mesa-guard` ruft sie über eine schmale Schnittstelle auf: L-IR und P-IR gehen als kanonische Bytes hinein, das Einlesen gehört zur bewiesenen Funktion. Vertrauenswürdig bleiben Lean-Kernel, Lean-Compiler, Lean-Laufzeit und diese Schnittstelle. Bis die Anbindung steht, läuft ein Rust-Zwilling, und jeder Build vergleicht seine Entscheidung mit der Lean-Fassung.
3. **Zertifikate für den Optimierer.** `egg` bleibt unvertraut. Für jeden ausgelieferten Plan schreibt der Optimierer die Folge der angewandten Regeln mit ihren Bindungen auf. Ein kleiner Zertifikatsprüfer kontrolliert, dass jeder Schritt eine Regel mit zulässigem Status ist und ihre Nebenbedingungen erfüllt. Bei jeder Umformung eines Guards muss die Regel `proved` sein. Der Zertifikatsprüfer ist der nächste Kandidat für denselben Weg wie der Guard-Prüfer.

### Von der Regeldatei zum Satz

```toml
[[rule]]
name       = "filter_through_join_left"
lhs        = "Select(p, Join(a, b, q))"
rhs        = "Join(Select(p, a), b, q)"
when       = ["free_vars(p) ⊆ cols(a)"]
status     = "proved"
lean       = "Mesa.Rules.filter_through_join_left"
guard_safe = false
```

- Ein Generator erzeugt aus `lhs`, `rhs` und `when` die erwartete Lean-Aussage.
- Die CI prüft, dass der unter `lean` genannte Satz genau diese Aussage hat. Ein schwächerer oder anders formulierter Satz kann eine Regel nicht tragen.
- Fehlt der Satz oder scheitert der Beweis, fällt die Regel auf den nächstniedrigeren Status zurück, den sie nachweisen kann. Eine Regel mit `guard_safe = true` wird dann nicht geladen.

### Regeln für die Lean-Fassung

- **Feste Werkzeugstände.** `lean-toolchain` und `lake-manifest.json` legen Lean und Mathlib fest. Eine Aktualisierung ist ein eigener Pull Request mit vollständigem Neuaufbau aller Beweise.
- **Keine Lücken.** `sorry` und `admit` sind verboten. Für jeden Satz prüft die CI mit `#print axioms` die benutzten Axiome. Zulässig sind nur `propext`, `Quot.sound` und `Classical.choice`. `native_decide` ist ausgeschlossen, weil es dem Compiler statt dem Kernel vertraut.
- **Aussagen und Beweise getrennt.** `Mesa/Spec/` enthält die Semantik, `Mesa/Statements.lean` die Aussagen. Beide sind Spezifikation, Änderungen daran brauchen eine menschliche Freigabe. Ihre Prüfsumme steht im Bericht, eine Änderung erscheint in `mesa report diff`. Beweise in `Mesa/Proofs/` darf jeder ändern, solange der Kernel sie annimmt.
- **Gemeinsame Versionsnummer.** Die Lean-Semantik trägt dieselbe Formatversion wie L-IR und P-IR. Ein Build mit abweichender Version bricht ab, statt alte Beweise für ein neues Format auszuweisen.
- **Ehrlicher Bericht.** Bei „bewiesen“ nennt der Bericht Satznummer, Satzname, Commit der Spezifikation und Brücke. Ohne N1 bis N4 weist er die Sicherheitszusage als getestet aus, nicht als bewiesen.

### Was nicht in Lean bewiesen wird

| Bereich | Stattdessen |
| --- | --- |
| Generierter Rust-Code und Codegenerator | Differentialtests, Guard-Prüfer auf der P-IR, Zertifikate |
| LMDB, Dauerhaftigkeit, Absturzverhalten | Konformitätstests, Fehlerinjektion, Restore-Proben |
| Nebenläufigkeit: Startprotokoll der Abos, Verteiler, Replikation, Raft | Model-Checking, etwa mit TLA+, als eigene Entscheidung, dazu die Abnahmetests der jeweiligen Kapitel |
| Kostenmodell, Latenz, Durchsatz | Messung, im Bericht als Messung gekennzeichnet |
| Kryptografie und Schlüsselspeicher | Geprüfte Bibliotheken, Tests der Löschkette |
| Plugin-Sandbox | `wasmtime` und die Abnahmetests der [Plugin-Schnittstelle](#23-plugin-schnittstelle) |

### Abnahmetests

| Versuch | Gefordertes Ergebnis |
| --- | --- |
| Ein Beweis enthält `sorry` oder benutzt ein nicht zugelassenes Axiom. | CI rot. Der Satz gilt als offen, der Bericht stuft betroffene Aussagen herab. |
| Eine Regel mit `guard_safe = true` hat keinen Satz, oder der Satz hat eine andere Aussage als die generierte. | Regel wird nicht geladen. Diagnose nennt Regel und Satz. |
| Eine Mutation des Guard-Prüfers in Lean lässt einen Guard aus. | Der Beweis von N3 scheitert. |
| `mesa-spec` und Referenzinterpreter weichen auf einer Zufallsdatenbank ab. | Verkleinertes Gegenbeispiel als Regressionstest, Release gesperrt |
| Die L-IR-Version steigt, die Lean-Semantik nicht. | Buildfehler |
| Eine Aussage in `Mesa/Statements.lean` ändert sich. | Neue Prüfsumme im Bericht, Änderung in `mesa report diff` sichtbar |
| Rust-Zwilling und Lean-Fassung des Guard-Prüfers entscheiden verschieden. | Build bricht ab, beide Entscheidungen im Bericht |

**Grenze.** Ein falsch formulierter Satz wird ebenso bewiesen wie ein richtiger. Deshalb werden die Aussagen getrennt geprüft, und die Differentialtests gegen SQLite und den Referenzinterpreter bleiben ein unabhängiger Blick auf dieselbe Bedeutung.

# Teil IV · Laufzeit und Clients

## 14. Kommunikationsschicht

Anwendung und Datenbank laufen auf demselben Rechner in getrennten Prozessen. Jede von der Anwendung aufgerufene Abfrage oder Transaktion entspricht einem Aufruf über einen Unix-Socket mit generiertem Binärprotokoll. Interne Aufrufe erzeugen keine weiteren Protokollrahmen. Ein Abonnement läuft auf einem getrennt begrenzten Kanal.

Das kompilierte Anwendungsprotokoll überträgt ausschließlich Methodennummern und typisierte Parameter für die zur Build-Zeit bekannten Aufrufe. Freier Abfragetext wird hier abgewiesen. Nur der optionale Inspektionszugang versteht interaktives SQL.

### Bestandteile

- **Server.** Der einzige Prozess, der die Datenbankdatei öffnet. Er enthält die generierten Abfragefunktionen, die Laufzeit und die Storage-Schicht.
- **Client-Bibliothek.** Sie enthält typisierte Methoden für die gewählte Anwendung, die Protokollkodierung und optional einen lokalen Cache pro Sicht. Der Server prüft jeden Aufruf selbst.
- **Protokoll.** Ein Rahmen enthält Länge, Art, stabile Methoden-ID, Aufrufnummer und Parameter. Schreibaufrufe tragen zusätzlich eine Vorgangs-ID. Nur Felder der freigegebenen Projektion werden serialisiert. Ein physisch ganzer Datensatz darf keine verborgenen Felder über den Socket tragen.
- **Handschlag.** Der Server prüft die lokale Identität. Beide Seiten gleichen Protokollversion, die Liste der enthaltenen Laufzeitbausteine und für jede Methode des Clients den Signatur-Hash ab. Das Manifest enthält Methoden-IDs, Effekte, Parameter, Antworttypen, Fehler und gegebenenfalls den Ergebnisschlüssel. Ein reiner Indexwechsel ändert den API-Hash nicht. Der Schema-Hash prüft die Kompatibilität der Datendatei mit dem Server. Geänderte Rechte oder eine geänderte Identitätszuordnung erzwingen eine neue Sitzungs- und Cache-Generation.
- **Versionswechsel.** Jede Methode hat einen Signatur-Hash aus Methoden-ID, Parametern, Ergebnistyp, fachlichen Fehlern und gegebenenfalls Ergebnisschlüssel. Ein Client darf sich verbinden, solange jede seiner Methoden auf dem Server mit gleichem Signatur-Hash existiert. Neue Methoden brechen deshalb keinen bestehenden Client. Eine geänderte oder entfernte Methode sperrt nur die Clients, die sie kennen, und der Handschlag nennt die betroffenen Methoden. Gelöschte Methoden-IDs bleiben reserviert. Der API-Hash über alle Methoden bleibt als Kennung des Builds erhalten.

### Ablauf eines Aufrufs

1. Der Client kodiert die Parameter und schreibt einen Rahmen auf den Socket.
2. Der Server validiert Länge, Rahmenart, Methoden-ID, Parameter und Rollenfreigabe. Er bezieht `ctx` ausschließlich aus der Sitzung und ruft die generierte Funktion auf.
3. Eine `query` läuft auf einem Leser-Thread mit eigenem Snapshot. Eine `txn` wird in die Warteschlange des einen Schreibers gestellt.
4. Lesergebnisse kommen blockweise. Puffer, Antwortgröße und Lebensdauer des Snapshots sind begrenzt. Ein unvollständiges Ergebnis endet mit Fehler. Ein Schreibaufruf bestätigt Erfolg erst nach dauerhaftem Commit.
5. Abbruchgründe aus Mesa (`abort NotFound`) kommen beim Client als typisierter Fehler an.

### Was daraus folgt

- **Keine offenen Transaktionen.** Da eine `txn` ein einziger Aufruf ist, kann ein abgestürzter Client keine Transaktion halb offen hinterlassen.
- **Vorgangs-ID ist Pflicht.** Jede generierte Methode einer `txn` verlangt die Vorgangs-ID als ersten Parameter. Die Anwendung erzeugt sie, etwa als UUIDv7, und speichert sie, bevor sie zum ersten Mal schreibt. Jede Wiederholung desselben fachlichen Vorgangs trägt dieselbe ID, auch nach einem Neustart der Anwendung. Das SDK bietet eine Hilfsfunktion zum Erzeugen, setzt aber nie selbst eine ID ein, wenn sie fehlt. Eine automatisch erzeugte ID pro Aufruf würde jede Wiederholung nach einem Absturz zu einem neuen Vorgang machen. Ein Schreibrahmen ohne Vorgangs-ID weist der Server vor dem Lesen der Parameter ab.
- **Verlorene Antwort.** Derselbe fachliche Vorgang wird mit derselben Vorgangs-ID wiederholt. Der Schreiber prüft im selben Schreibkontext den Schlüssel aus stabiler Identität, bei Gateways samt gebundenem Subjekt, Operation und Vorgangs-ID. Bei identischen Parametern liefert er nach erneuter Autorisierung die gespeicherte Antwort. Andere Parameter führen zu `RequestConflict`. Die fachliche Änderung, der Fingerabdruck der kanonisch kodierten Parameter und das Ergebnis werden atomar gespeichert. Gespeichert wird das Endergebnis, also auch ein fachlicher Abbruch wie `AlreadyClosed`. Eine Wiederholung liefert dadurch immer dieselbe Antwort, auch wenn sich der Datenstand inzwischen geändert hat. Vorgangs-IDs tragen ihren Erzeugungszeitpunkt, etwa als UUIDv7. Einträge werden nach `[limits] retain_requests` gelöscht (Vorschlag 7 Tage). Eine ID, die älter als diese Frist ist, lehnt der Server mit `RequestExpired` ab, statt sie erneut auszuführen.
- **Bündeln.** Ein Client kann mehrere Aufrufe in einem Schreibvorgang senden und die Antworten in derselben Reihenfolge lesen. Das verteilt den Preis des Prozesswechsels auf viele Abfragen.
- **Zugriffsschutz.** Dateirechte schützen den Socket. Rollen und Operationen beschränken den Datenzugriff. Serverkonfiguration, Datei und administrativer Zugriff liegen außerhalb der Reichweite normaler Clients.

### Nebenläufigkeit im Server

- Ein Thread pro Verbindung mit blockierendem Lesen und Schreiben. Lokal sind es wenige Verbindungen, und das hält den Server einfach.
- Ein fester Vorrat an Leser-Threads, ein Schreiber-Thread.
- Jede Rolle und jedes Gateway erhält einen festen Anteil am Leservorrat und an der Schreibwarteschlange (`[limits.roles]`). Ist der Anteil erschöpft, antwortet der Server mit `Busy` und einem Wartehinweis, statt die Warteschlange unbegrenzt wachsen zu lassen.
- Der Schreiber wartet nie auf den Fortschritt eines einzelnen Abonnenten. Der erste Stand verwendet synchrone Einzelcommits. Gemeinsames Schreiben folgt erst mit geprüfter Abbruchsemantik.

### Transporte

Der Transport ist ein Trait, der Rahmen sendet und empfängt. Das Protokoll darüber bleibt gleich.

| Transport | Zweck | Ab Phase |
| --- | --- | --- |
| Unix-Socket | Normalbetrieb auf einem Rechner | 2 |
| Im selben Prozess | Tests und die Messung, was die Schicht allein kostet | 2 |
| Gemeinsamer Speicher | Ringpuffer zwischen den Prozessen, spart Systemaufrufe | nach Messung |
| TCP mit TLS | Zugriff von Anwendungen auf anderen Rechnern | nicht geplant, möglich |

Verbindungen zwischen Mesa-Servern bei aktiver [Replikation](#22-replikation-pro-namespace) laufen über einen eigenen Trait `ClusterTransport` mit gegenseitiger TLS-Authentisierung. Er trägt Raft-Nachrichten, Änderungspakete und weitergeleitete Schreibaufrufe samt geprüfter Identität des Ursprungsservers. Das Anwendungsprotokoll bleibt davon getrennt. Ein Client kann über `ClusterTransport` keine Verbindung aufbauen.

### Was die Schicht kostet

Phase 2 erfasst leere Aufrufe, direkte Ausführung, Transport im selben Prozess und Unix-Socket separat. Ein Abo auf einem warmen Cache und eine Datenbankabfrage messen unterschiedliche Leistungen. Beide erhalten eigene Messreihen.

## 15. Automatisch generierte SDKs

**Jede freigegebene Mesa-Operation liefert beim Build die passende Methode mit Eingabe- und Ausgabetypen.** Der Entwickler schreibt die Abfrage einmal in einer `.mesa`-Datei. Die Anwendung bekommt Autovervollständigung für Namespaces, Methoden, Parameter und genau die Felder, die diese Abfrage zurückgibt. Es gibt keine zweite, von Hand gepflegte Typdefinition im Frontend.

### Beispiel für TypeScript

Das SDK-Beispiel erweitert das Projekt `handel` aus dem Kapitel [Generische Dateien](#7-generische-dateien-und-statische-typisierung). Die vier über `apply` erzeugten Methoden bleiben bestehen. Zu den Bestellungen kommt eine konkrete Abfrage hinzu. Dazu erweitert das Beispiel die bestehende Leseregel für `people.customer` ausdrücklich um das Feld `total` und fügt `shop.orders.summaries` zur Liste `project.expose` hinzu. Die private Notiz bleibt gesperrt.

```mesa
@export(people.customer)
query summaries() -> Set<OrderSummary> {
  orders.by_customer(customer_id = ctx.customer) |> map { id, total }
}
```

Die Projektdatei wählt die gewünschte Ausgabe. Der Pfad ist relativ zur `mesa.toml`. `core.customer` ist die aufgelöste öffentliche Rolle, auf die sich auch die lokalen Aliase `people.customer` und `crm.customer` beziehen.

```toml
[sdk.typescript]
role = "core.customer"
out_dir = "../generated"
```

Beim vorgeschlagenen `mesa build` entsteht automatisch das konfigurierte SDK. Im ausführbaren Beispiel übernimmt `python3 build.py` diesen Schritt. Der Aufrufer erhält einen bereits verbundenen Client.

```ts
import type { Client } from "./generated/client.js";

export async function example(db: Client) {
  const [order] = await db.shop.orders.summaries();
  if (!order) return null;

  const owned = await db.shop.orders.owns(order.id);
  return { id: order.id, total: order.total, owned };
}
```

Für `order` leitet TypeScript nach der Leerprüfung `OrderSummary` ab. Für `owned` ergibt sich `boolean`. Die Anwendung gibt keinen Ergebnistyp vor. Das SDK liefert die Katalogidentität des Schlüssels mit. Die folgenden Typen sind ein Auszug aus der erzeugten TypeScript-Datei.

```ts
declare const tableTag: unique symbol;
export type Id<Table extends string> = bigint & { readonly [tableTag]: Table };
declare const decimalTag: unique symbol;
export type Decimal12_2 = string & { readonly [decimalTag]: "decimal(12,2)" };

export interface OrderSummary {
  readonly id: Id<"sales::orders.orders">;
  readonly total: Decimal12_2;
}
```

`sales::orders.orders` bezeichnet im Beispiel das Modul `sales`, den relativen Namespace `orders` und die Tabelle `orders`. Das öffentliche Präfix `shop` wird getrennt davon konfiguriert. Eine Rechnungs-ID besitzt einen anderen Typ, selbst wenn beide Tabellen die Zahl 17 enthalten. Bei einer Umbenennung des öffentlichen Namespace bleiben die internen Identitäten erhalten. Die Namen der Client-Methoden ändern sich.

| Ausdruck in der Anwendung | Was der TypeScript-Compiler prüft |
| --- | --- |
| `await db.shop.orders.mine()` | Liefert eine schreibgeschützte Liste von Bestell-IDs |
| `await db.shop.orders.owns(order.id)` | Akzeptiert eine Bestell-ID und liefert `boolean` |
| `await db.shop.orders.owns(invoiceId)` | Weist eine Rechnungs-ID zurück |
| `order.note` | Feld fehlt im Ergebnistyp und ist für die Rolle gesperrt |
| `order.customer_id` | Im Filter lesbar, in dieser Projektion nicht enthalten |
| `await db.shop.orders.mine(17n)` | Kein Kundenparameter vorgesehen. Der Server bezieht die Identität aus der Sitzung. |
| `db.sql(...)` | Der Anwendungsclient hat keinen Zugang zu interaktivem SQL |

Ein Gateway erhält einen eigenen Client. `await gateway.session({ role: "core.customer", customer })` öffnet eine Unter-Sitzung und liefert einen Client mit genau den Methoden dieser Rolle. Der Kunde wird dort einmal gebunden und taucht in keiner Methode als Parameter auf.

### Ein API-Manifest für alle Zielsprachen

1. **Binden.** Der Compiler löst Module und Aliase auf, spezialisiert jede Vorlage und prüft Rollen und konkrete Ergebnistypen. Die öffentliche Schnittstelle ist die Schnittmenge aus `@export`, `project.expose` und der gewählten Rolle. Interne `proc`-Aufrufe und nicht veröffentlichte Hilfsabfragen bleiben intern.
2. **Vertrag erzeugen.** Ein sprachunabhängiges, versioniertes Manifest enthält pro Methode den aufgelösten Namen, die stabile Methoden-ID, die Art der Operation, Parameter, Ergebnisform, konkrete Feldtypen und mögliche fachliche Fehler. Bei `@watch` kommen Ergebnisschlüssel und Meldungstypen hinzu. Das öffentliche Manifest enthält keine Tabelleninhalte, Filterwerte aus Sitzungen oder privaten Abfragekörper.
3. **Clients erzeugen.** Die Rust- und TypeScript-Generatoren erhalten denselben Vertrag. Sie erzeugen Methoden, Datentypen sowie Kodierer und Dekodierer. Das TypeScript-Paket enthält ausführbares JavaScript und `.d.ts`-Deklarationen. Der physische Ausführungsplan bleibt auf dem Server. Weitere Zielsprachen benötigen nur einen passenden Client-Generator und einen Transportadapter.
4. **Kompatibilität prüfen.** Pro Methode bezeichnet ein deterministischer Signatur-Hash den Vertrag, der API-Hash den ganzen Build für die gewählte API-Variante. Der Server ermittelt die zulässige Rolle aus der Sitzung und prüft den zugehörigen Vertrag beim Verbindungsaufbau. Eine geänderte Signatur erfordert eine angepasste SDK-Version für die Anwendungen, die diese Methode verwenden. Neue Methoden erfordern das nicht. Ein reiner Wechsel des Ausführungsplans ändert den Vertrag nicht. Widerrufene Rechte gelten sofort, unabhängig vom API-Hash.
5. **Verbraucher prüfen.** `mesa build --check-sdk` soll in der CI veraltete Ausgaben melden. Danach prüft der Compiler der Anwendung alle tatsächlichen Verwendungen. Wenn `total` aus der Projektion entfernt wird, meldet TypeScript den Zugriff in der Anwendung. Ein nicht mehr erlaubtes, aber weiterhin abgefragtes Feld stoppt bereits den Mesa-Build.

Jede Zielsprache muss Namen eindeutig abbilden. Bei einer Kollision mit reservierten Methoden oder nach einer Namensumwandlung meldet der Build die betroffenen Pfade. Unbekannte Typen brechen die Erzeugung ab. Das SDK generiert dafür kein `any`.

### Vorgeschlagene Abbildung auf TypeScript

| Mesa | TypeScript | Bedeutung |
| --- | --- | --- |
| `bool`, `str` | `boolean`, `string` | Form und etwaige Beschränkungen beim Dekodieren prüfen |
| `u64`, `i64` | `bigint` | Voller Wertebereich. Für JSON-Adapter Dezimalzeichenfolgen auf der Leitung verwenden. |
| `Id<T>` | `Id<stabile Tabellenidentität>` | Schlüssel verschiedener Tabellen typseitig trennen |
| `decimal(p,s)` | Markierter Dezimalstring mit Präzision und Skala | Geldbeträge ohne Rundung durch Gleitkommazahlen übertragen |
| `timestamp` | Markierter Zeitstempel mit festgelegter UTC-Einheit | Präzision und Einheit im Vertrag festschreiben |
| `T?` | `T \| null` | Ein explizit fehlender Wert ist von einem gar nicht projizierten Feld verschieden |
| `Set<T>` und `Bag<T>` | `readonly T[]` | Mengen garantieren Eindeutigkeit, Bags dürfen Duplikate enthalten. Eine Reihenfolge gilt nur bei Zusage im Vertrag. |
| `query`, `view` | `Promise<R>` | Ausgabetyp genau aus der gewählten Projektion ableiten |
| `txn` mit fachlichen Abbrüchen | `Promise<Result<R, E>>` | Typisierte Erfolgs- und Fehlerfälle. Die Vorgangs-ID ist ein Pflichtparameter, bei jeder Wiederholung dieselbe. |
| `enum` | Union der Literale, etwa `"open" \| "closed"` | Unbekannte Werte lehnt der Dekodierer ab |
| `@paged` | `Promise<Page<R>>` mit `rows` und optionalem `next` | `next` ist ein undurchsichtiger Fortsetzungsschlüssel |
| `@watch` | `AsyncIterable<WatchEvent<R, K>>` | Typisierter Anfangsstand, Änderungen mit Schlüssel `K`, Rücksetzung und Rechteentzug |

Transport- und Protokollfehler werden getrennt von fachlichen Abbrüchen behandelt. Für den ersten TypeScript-Einsatz ist ein lokaler Node.js-Dienst mit einem Adapter für das Mesa-Socketprotokoll vorgesehen. Ein späterer Browserclient kann dieselben Typen über einen authentisierten Anwendungsdienst verwenden. Der Browser erhält keinen direkten Zugriff auf Datenbankdatei oder Unix-Socket.

### Grenzen und ausführbares Beispiel

An der Transportgrenze werden fremde Daten zunächst als `unknown` behandelt. Erst nach Prüfung von Antwortform, Feldern, Wertebereichen und Schlüsseln gibt der generierte Dekodierer ein typisiertes Ergebnis zurück. Ein Typzusatz für `Id<T>` kann im laufenden JavaScript eine absichtlich falsch deklarierte, numerisch gültige ID nicht erkennen. Der Server prüft jede Methode, Identität, Datenfreigabe und Integritätsbedingung eigenständig. Das SDK ist eine Entwicklungshilfe und keine Autorisierungsinstanz.

Der [Tabellenbrowser](#17-tabellenbrowser-und-interaktives-sql) erhält für spontanes SQL eine dynamische Spaltenbeschreibung mit geprüften Werten. Einen statischen Rückgabetyp für die Anwendung gibt es, sobald die Abfrage als benannte Mesa-Operation vorliegt, geprüft und freigegeben ist. Damit lässt sich eine Abfrage im Explorer ausprobieren und anschließend als typisierte Methode ausliefern.

**Im Archiv `Mesa-TypeScript-SDK.zip` enthalten** sind der kleine Python-Prüfer, die Beispielmodule, der Manifest- und TypeScript-Generator, das generierte SDK, der Testtransport und die Tests. Die fünf Leseoperationen umfassen zwei Spezialisierungen von `mine` und `owns` sowie die konkrete Projektion `summaries`. Der Beispielgenerator erkennt diese drei Ausdrucksformen. Er bildet interne IDs vereinfacht aus den gebundenen Namen. Der produktive Katalog muss sie dauerhaft verwalten. Transaktionen, Abonnements, ein echter Netzwerkadapter und weitere Zielsprachen sind Entwurfsumfang. Die Demo läuft nach dem Entpacken mit `node demo.mjs` im Projektordner.

### Einbindung in eine Rust-Anwendung

Alle Werkzeuge verwenden dieselbe Projektdatei. Ohne explizite Angabe liegt sie im aktuellen Projektverzeichnis. Die vorgeschlagene Option `--config <pfad>` erlaubt den Aufruf aus einem anderen Verzeichnis. Die folgenden Methoden entsprechen dem Einzelprojekt ohne Basispräfix. Die Anwendung mit mehreren Modulen und generischen Abfragen ist im Kapitel zur Projektkonfiguration vollständig beschrieben.

```rust
// build.rs der Anwendung: erzeugt die Client-Bibliothek app_db
fn main() {
    mesa_build::client("mesa.toml").unwrap();
}

// Server, als eigener Prozess auf demselben Rechner
// $ mesa serve --data data.mesa --socket /run/app/db.sock

// Skizze des generierten Shop-Clients innerhalb einer Anwendungsfunktion.
// Der lokale Server ordnet dem Betriebssystemkonto den Kunden zu.
let db = app_db::connect("/run/app/db.sock")?;
let initial = db.my_open_orders()?;

// Dieselbe ID für alle Versuche dieses fachlichen Vorgangs verwenden.
let request = load_or_create_request_id()?;
let id = db.place_order(request, dec!(19.90))?;
```

Mit der Erweiterung ersetzt das Abonnement das separate Laden des Anfangsstands. Ein Empfänger kann eine neue Ansicht vollständig aus dem lokalen Cache zeichnen. Die Benachrichtigung kommt nach dem atomaren Austausch.

```rust
let mut orders = db.watch_my_open_orders()?;
while let Some(change) = orders.next() {
    match change? {
        Ready | Changed => render(orders.snapshot()),
        ResetRequired => orders.reload()?,
        AccessRevoked => { clear_screen(); break; }
    }
}
```

Die Schleife läuft in der Anwendung. Die Sprache Mesa selbst bleibt schleifenfrei. Nach einem Verbindungsverlust markiert die Anwendung alte Daten als veraltet und baut die Verbindung neu auf. Das Beispiel zeigt die geplante API, keinen bereits verfügbaren Rust-Baustein.

## 16. Live-Sichten

### Wie ein Abonnement beginnt

Der einmalige Aufruf `db.my_open_orders()` liefert die erlaubte Menge zu einem Zeitpunkt. Der optionale Aufruf `db.watch_my_open_orders()` hält eine lokale Kopie derselben Menge aktuell. Die Schnittstelle erhält einen eigenen, begrenzten Ausgabekanal, damit große Änderungen gewöhnliche Antworten nicht aufhalten.

1. Der Server prüft Rolle, Sicht, Parameter und Ressourcenlimits. Er registriert die Sitzung beim Verteiler, bevor er den Lese-Snapshot öffnet. Ab diesem Zeitpunkt werden passende Änderungen vorläufig gepuffert.
2. Der Leser ermittelt im selben Snapshot die interne Commit-Nummer `S` und alle sichtbaren Zeilen. Der Client baut den Anfangsstand in einem separaten Puffer auf. Erst nach vollständigem Empfang veröffentlicht er ihn als `Ready`.
3. Der Verteiler verwirft vorgemerkte Änderungen bis einschließlich `S`. Alle späteren Änderungen werden genau einmal in Commit-Reihenfolge in den laufenden Kanal übernommen. Der Wechsel vom Puffer zum laufenden Kanal wird beim Verteiler serialisiert.
4. Eine Meldung umfasst alle sichtbaren Änderungen eines Commits für **ein Abonnement**. Der Cache wendet den gesamten Block atomar an. Erst dann benachrichtigt er die Anwendung. Zwei getrennte Abonnements dürfen kurzfristig unterschiedliche Stände zeigen.
5. Der Server hält für einen wartenden Client keine offene Lesetransaktion. Falls die Anfangsmenge oder ein Puffer das konfigurierte Limit überschreitet, bricht er den Aufbau ausdrücklich ab. Ein Client darf einen Teilstand nie als vollständige Sicht veröffentlichen.

Die Commit-Nummer bleibt intern. Am Socket zählt eine Sequenznummer nur ausgelieferte Blöcke innerhalb der aktuellen Abo-Generation. So kann der Client Lücken feststellen, ohne aus Nummernsprüngen auf die Transaktionen anderer Kunden schließen zu müssen. Eine bestätigte Schreibantwort kann vor dem passenden Cache-Update eintreffen. Wer sofort den aktuellen Zustand braucht, führt nach der Bestätigung eine neue `query` aus.

### Welche Änderung ein Client erhält

Die Referenz ist immer die nach Rollenregeln gefilterte und auf erlaubte Felder projizierte Sicht. Für jeden Schlüssel wird der Zustand vor dem ersten Schreiben mit dem nach dem letzten Schreiben derselben Transaktion verglichen.

| Vorher sichtbar | Nachher sichtbar | Ausgabe für den Client |
| --- | --- | --- |
| Nein | Nein | Keine Meldung |
| Nein | Ja | `Insert(id, row)` |
| Ja | Nein | `Remove(id)`, ohne verborgene neue Felder |
| Ja | Ja | `Update(id, row)` nur bei geänderter Projektion |

Ein Wechsel der Kunden-ID durch eine künftig erlaubte administrative Operation betrifft die alte und die neue Partition. Die alte verliert den Eintrag, die neue erhält ihn nur bei passender Sichtbarkeit. Ein in derselben Transaktion angelegter und wieder entfernter Eintrag erzeugt keine Meldung. Ein Abbruch erzeugt überhaupt keine Ausgabe. Direkte Primärschlüsseländerungen sind im ersten Stand gesperrt. Dass ein Cache, der diese Meldungen ab dem Anfangsstand anwendet, nach jedem Commit der Neuberechnung entspricht, ist Satz N7.

### Beispiel mit zwei Kunden

| Schritt | Datenbankaktion | Anzeige von Kunde A | Anzeige von Kunde B |
| --- | --- | --- | --- |
| 1 | Offene Bestellung 17 gehört A. Beide abonnieren. | `Ready({17})` | `Ready({})` |
| 2 | Der Versand schließt 17, die Transaktion bricht ab. | Unverändert | Unverändert |
| 3 | Der Versand schließt 17 und bestätigt. | `Remove(17)` | Keine Meldung |
| 4 | B legt Bestellung 18 an. | Keine Meldung | `Insert(18, …)` |
| 5 | B wiederholt denselben Aufruf nach verlorener Antwort. | Keine Meldung | Dieselbe Bestell-ID, kein zweiter Eintrag |

### Last, Verbindungsfehler und Rechtewechsel

Die Laufzeit ordnet Abonnements nach Sicht, serverseitiger Partition und Regelversion zu. Bei einer Bestelländerung genügt im einfachen Fall der Blick in die betroffene Partition. Für die Zuteilung wird die Kundenbindung des Empfängers ausgewertet, auch wenn der Versand die Änderung ausgelöst hat. Für *F* berechtigte Empfänger bleibt die Verteilung mindestens proportional zu *F*. Nur identische Sicht, Parameter, Berechtigung und Regelversion dürfen berechnete Ergebnisse teilen. Der Client hält jede Sicht getrennt, sodass das Abmelden einer Sicht keine Zeile aus einer anderen entfernt.

- **Überlast oder Lücke.** Bei vollem Puffer folgt `ResetRequired` oder ein Verbindungsabbruch. Die Bibliothek markiert den Cache als veraltet und ersetzt ihn durch einen frischen Anfangsstand. Pro Sitzung gelten Höchstwerte für Abonnements und Bytes. Die erste Version führt keine Historie für getrennte Clients.
- **Rechteentzug.** Der Server sperrt die alte Generation vor weiterer Ausgabe, verwirft wartende Blöcke und beendet die betroffenen Abos. Der generierte Client leert den Cache bei Entzug und Identitätswechsel. Bereits übermittelte Kopien lassen sich nicht zurückholen.
- **Neustart.** Ohne bestätigte Generation und passende fortlaufende Sequenz beginnt immer ein neuer Snapshot. Ein alter Cache wird nie stillschweigend aktuell erklärt.
- **Inaktive Funktion.** Ohne freigegebene `@watch`-Sicht enthält der Server weder Änderungspuffer noch Abo-Verteilung oder zusätzliche Commit-Zähler für `watch`. Der Code fehlt in der ausführbaren Datei, siehe [Schlanker Server-Build](#10-schlanker-server-build). Die Grundmessung bleibt separat reproduzierbar.

### Drei getrennte Zwecke

| Bedarf | Verfahren | Verhalten bei Ausfall |
| --- | --- | --- |
| Aktuelle Anzeige | `watch` ab Phase 2b | Neuen vollständigen Stand laden |
| Eine lokale Suchstruktur nachziehen | Optionales Änderungsprotokoll ab Phase 6 | Ab gespeichertem Stand fortsetzen oder nach Ablauf neu aufbauen |
| Eine Rechnung anstoßen | Optionale Auftragstabelle mit externem Verbraucher | Auftrag bleibt bis zur Bestätigung gespeichert, Wiederholung möglich |

Das optionale Änderungsprotokoll speichert freigegebene Änderungen und die interne Position in derselben Schreibtransaktion. Ein undurchsichtiger Cursor bindet Datenbankgeneration, Empfänger, Sicht, Parameter, Regelversion und letzte vollständig verarbeitete Position. `resume(after = cursor)` beginnt strikt danach. Ein Verbraucher speichert Ergebnis und Cursor gemeinsam. Ganze Commits bleiben zusammen. Bei abgelaufener Historie oder geänderter Berechtigung fordert der Server einen Neuaufbau. Es gibt keinen freien Zugriff auf ein internes Änderungsjournal.

Für zuverlässige Folgearbeit schreibt eine `txn` einen typisierten Auftrag mit eindeutiger ID in eine private Tabelle. Erst nach dem Commit kann ein berechtigter Prozess ihn abholen, ausführen und quittieren. Scheitert er zwischen Ausführung und Bestätigung, kann die Aufgabe erneut zugestellt werden. Der Empfänger muss mit derselben ID sicher wiederholen können. Externe E-Mails, Zahlungen und HTTP-Aufrufe bleiben außerhalb der Datenbanktransaktion. Flüchtige Ereignisse und eine allgemeine Zeitsteuerung werden zunächst zurückgestellt.

## 17. Tabellenbrowser und interaktives SQL

**Eine Tabelle anklicken und sofort sehen, was in ihr steht.** Dafür gibt es eine optionale lokale Oberfläche nach dem Vorbild von phpMyAdmin. Anwender können auch dann Daten ansehen, wenn für genau diesen Ausschnitt noch keine Abfrage in einer `.mesa`-Datei existiert. Eine neue Spalte oder Tabelle erscheint nach dem passenden Build und der Migration im freigegebenen Katalog. Für sie muss niemand eine eigene Oberfläche programmieren.

### Vom Tabellenbaum zur Abfrage

Links stehen die erreichbaren Namespaces und Tabellen. Rechts gibt es drei Ansichten, die denselben serverseitig geprüften Zugang nutzen.

| Ansicht | Was der Benutzer tun kann | Was der Server liefert |
| --- | --- | --- |
| Daten | Zeilen durchblättern, filtern, einen Datensatz öffnen, einer Referenz folgen | Eine begrenzte Seite mit lesbaren Feldern und typisierten Werten |
| Struktur | Feldtypen, optionale Werte, Schlüssel, Referenzen und Indizes prüfen | Den für die Sitzung freigegebenen Teil des Schemas |
| SQL | Den Text zur aktuellen Ansicht einsehen, verändern und direkt ausführen | Typisierte Ergebnisspalten oder eine Diagnose am fehlerhaften Ausdruck |

Das Beispiel ergänzt `shop.orders` um `status` und `created` sowie `core.customers` um `country` aus dem Einzelprojekt. Ein Klick auf *Offen* in der nach ID absteigenden Bestellliste erzeugt dieselbe Anfrage, die man in den Editor schreiben kann.

```sql
SELECT id, customer_id, created, status, total
FROM shop.orders
WHERE status = 'open'
ORDER BY id DESC
LIMIT 25
```

Ein Klick auf die Kundennummer 17 kann `SELECT * FROM core.customers WHERE id = 17 LIMIT 1` auslösen. Dazu müssen die Referenz und das Ziel für diese Sitzung freigegeben sein. Der Server prüft den Zugriff auf die Zielzeile erneut. Der Browser erhält nur die erlaubten Felder. Für gefilterte Spalten und Werte benutzt die reale Oberfläche geprüfte Feld-IDs und typisierte Parameter. Die SQL-Anzeige ist eine lesbare Darstellung dieser Anfrage.

### Drei unterschiedliche Aufgaben für Interpreter

| Pfad | Eingabe | Zweck |
| --- | --- | --- |
| `mesa-ref` | Logische Darstellung (L-IR) über Testdaten im Speicher | Unabhängige Referenz für Korrektheitstests |
| `mesa-interp` | Geprüfter physischer Plan (P-IR) | Vergleich mit dem generierten Rust-Code |
| `mesa-inspect` | Interaktiv eingegebener SQL-Text oder strukturierte Browseranfrage | Den aktuellen, zulässigen Datenbestand direkt in einem Lese-Snapshot untersuchen |

Der neue Interpreter arbeitet **absichtlich ohne Abfrageoptimierer**. Er verwendet das vorhandene Schema, die Typregeln und die serverseitigen Leseregeln. Die Referenz für Tests bleibt unabhängig. Der interaktive Pfad braucht weder Kostenmodell noch Planvarianten, Übersetzung in Rust oder erneuten Build. Die Oberfläche kann ohne Neuübersetzung der Datenbank aktualisiert werden, solange die Version des Inspektionsprotokolls passt.

1. Text in einen kleinen Syntaxbaum einlesen oder die strukturierte Browseranfrage in denselben Baum überführen. Genau eine zulässige Anweisung akzeptieren. Unbekannte Konstrukte werden vor dem Datenzugriff abgewiesen.
2. Tabellen, Spalten und Literale anhand des freigegebenen Katalogs binden. Bei `customer_id = 17` bekommt das Literal den Zieltyp `Id<core.customers>`. Ein falscher Typ scheitert vor dem Scan. Die Ergebnisbeschreibung entsteht jetzt. Die statisch typisierte Anwendungs-API behält ihren unveränderten Build.
3. Einen kurzen Lese-Snapshot öffnen, den Primärschlüssel in der gewählten Richtung durchlaufen, zuerst die Zeilenfreigabe und dann die Filter prüfen. Nur die freigegebene Projektion ausgeben. Ein exakter Primärschlüssel darf direkt über `get` aufgelöst werden. Dies ist eine feste Regel des Interpreters.
4. Bei ausreichenden Treffern die Seite abschließen, den Lesezugriff schließen und die erlaubten Werte zurückgeben. Eine weitere Seite beginnt mit einem neuen Snapshot. Änderungen zwischen zwei Klicks können daher sichtbar werden.

### Bewusst kleiner Sprachumfang

| Anweisung | Bedeutung |
| --- | --- |
| `SHOW NAMESPACES` | Zugängliche Namespaces auflisten |
| `SHOW TABLES IN shop` | Erreichbare Tabellen dieses Namespace auflisten |
| `DESCRIBE shop.orders` | Sichtbare Felder und Metadaten beschreiben |
| `SELECT * FROM shop.orders LIMIT 25` | Erste Zeilen mit allen lesbaren Feldern abrufen |
| `SELECT id, total FROM shop.orders WHERE total >= 100.00 AND status = 'open' ORDER BY id DESC LIMIT 10` | Typisierte Vergleiche, Konjunktion und begrenzte Ausgabe |

Der erste Umfang umfasst je Abfrage eine Tabelle, eine Spaltenliste oder `*`, die Vergleiche `=`, `!=`, `<`, `<=`, `>` und `>=` sowie `AND`. Standardreihenfolge ist der aufsteigende Primärschlüssel. Bei einem sichtbaren einfachen Schlüssel kann die Richtung mit `ORDER BY` gewechselt werden. Eine freie Sortierung, Joins, Aggregate, Unterabfragen, aufrufbare Funktionen, mehrere Anweisungen und schreibendes SQL bleiben vorerst ausgeschlossen. Der SQL-Parser darf mehr verstehen, als dieser Pfad ausführen darf. Maßgeblich ist die Positivliste für den vollständigen Syntaxbaum.

Der Browser kann später eine funktionierende Abfrage als Entwurf für eine `.mesa`-Datei übernehmen. Erst die gewöhnliche Typprüfung, Rollenbindung, Freigabe und Kompilierung machen daraus eine Methode der Anwendung. Eine spätere Schaltfläche für fachliche Änderungen könnte gezielt eine bereits freigegebene `txn` aufrufen.

### Freigabe im Projekt

Der folgende optionale Abschnitt ergänzt `mesa.toml` für einen Shop mit einer zusätzlichen, im Projekt deklarierten Rolle `support`. Diese Rolle darf im Beispiel die oben genannten Bestellfelder, die Kunden-ID, das Land und freigegebene Rechnungsfelder lesen. Der Abschnitt allein erteilt keine Leserechte.

```toml
[inspect]
enabled = true
roles = ["support"]
tables = ["shop.orders", "core.customers", "finance.invoices"]
page_size = 25
max_rows = 100
max_scanned_rows = 20000
max_result_bytes = 1048576
timeout_ms = 500
```

Ohne ausdrückliche Freigabe ist der Zugang abgeschaltet. Der Build prüft Namen, Richtlinien und positive Grenzen. `page_size` darf `max_rows` nicht übersteigen. Das Starten des lokalen Browsers über `mesa ui` setzt die Freigabe und eine zugelassene lokale Identität voraus. Die Zahlen sind Beispielwerte. Ohne Freigabe enthält der Server den Inspektionspfad nicht, siehe [Schlanker Server-Build](#10-schlanker-server-build).

- **Getrennter Eingang.** Ein lokaler Hilfsprozess bedient die Oberfläche und spricht über einen separaten, geschützten Unix-Socket mit dem Server. Er läuft unter der Identität des zugelassenen Bedieners. Nur der Server öffnet die aktive Datenbank. Die Browseranbindung verwendet eine lokale, kurzlebige Sitzung mit Herkunftsprüfung. Rollennamen oder Kunden-IDs aus dem Browser sind kein Identitätsnachweis.
- **Gleiche Datenregeln.** Wirksam ist die Schnittmenge aus Freigabe für die Inspektion und Leseregeln der gebundenen Rolle. Die Freigabe ist ein eigener, zu prüfender Einstiegspunkt. Freie Kombinationen von Feldern können mehr verraten als einzelne veröffentlichte Anwendungsmethoden. Deshalb erhält ein gewöhnlicher Anwendungsclient durch `@export` keinen Inspektionszugang.
- **Katalog und Ergebnis.** Versteckte Felder bleiben auch in `DESCRIBE`, `*`, Filtern, Sortierung, Indexnamen, Referenzen und Vervollständigung verborgen. Ein sichtbarer Verweis allein öffnet die Zieltabelle nicht. Für unzulässige und unbekannte Namen gilt dieselbe Diagnose. Schätzungen und Gesamtzahlen für die ganze Tabelle werden nicht übertragen.
- **Feste Grenzen.** `LIMIT 10` begrenzt nur die Treffer. Ein Filter ohne Treffer kann alle Zeilen besuchen. Die Laufzeit begrenzt zusätzlich gelesene Zeilen, Zeit, Ergebnisbytes, Textlänge, Verschachtelung und gleichzeitige Leser. Bei überschrittenem Budget schließt sie den Snapshot und meldet den Abbruch eindeutig. Eine unvollständige Suche darf nicht als leere Ergebnismenge erscheinen.
- **Blättern.** Ein undurchsichtiger Fortsetzungsschlüssel ist kurzlebig und an Sitzung, Rechteversion, Datenbankgeneration, Abfrage und Richtung gebunden. Der Server setzt nach dem letzten ausgegebenen Schlüssel fort. Jede Seite wird neu autorisiert. Eine Änderung am Filter oder an den Rechten verwirft den bisherigen Schlüssel. Replizierte Daten werden nur aus der zuständigen Gruppe nach deren Leseregeln gelesen.
- **Nachvollziehbarkeit.** Das Betriebsprotokoll hält Identität, Zeitpunkt, freigegebenes Objekt, Dauer und Ergebnisstatus fest. Rohwerte und SQL-Literale werden standardmäßig ausgelassen. Die Oberfläche zeigt Daten als Text an.

### Abnahme und Beispiel

Für denselben Datenstand müssen Tabellenklick und manuell eingegebene Abfrage dieselben erlaubten Zeilen in derselben Reihenfolge ergeben. Die Tests vergleichen die gemeinsame Teilmenge zusätzlich mit der logischen Referenz. Sie prüfen verborgene Felder in Filtern, verweigerte Fremdschlüsselziele, falsche Typen, Schreibversuche, mehrere Anweisungen, abgelaufene Cursor und einen teuren Filter ohne Treffer. Der Anwendungssocket muss Abfragetext auch bei eingeschaltetem Browser ablehnen.

Die eigenständige Datei `Mesa-Explorer.html` demonstriert die Bedienung und einen kleinen linearen Interpreter an erfundenen Daten. Die Rolle kann man dort zum Vergleich umschalten. Die Demo verwendet eine zusätzliche Beispielsitzung für den Kunden 17 und zeigt, wie sich Zeilen und Felder ändern. Sie enthält keinen echten Server, keine belastbare Zugriffskontrolle und keine Verbindung zu LMDB. Das Blättern arbeitet lokal auf dem begrenzten Demoergebnis. Die Beispieldaten verwenden Euro und UTC.

# Teil V · Daten und Betrieb

## 18. Storage-Engine

Version 1 nutzt LMDB hinter einem schmalen Trait. Eine eigene Speicher-Engine kommt erst infrage, wenn Messungen einen Engpass zeigen.

LMDB übernimmt Transaktionen, den Wiederanlauf nach einem Absturz und die Snapshot-Isolation. Mesa nutzt diese Grundlage für seine typisierten Zugriffe und die [Wiederherstellung](#20-backup-und-wiederherstellung).

### Die Storage-Schnittstelle

```rust
pub trait Store {
    type Read<'a>:  ReadTxn  where Self: 'a;
    type Write<'a>: WriteTxn where Self: 'a;
    fn read(&self)  -> Result<Self::Read<'_>>;    // Snapshot, blockiert nie
    fn write(&self) -> Result<Self::Write<'_>>;   // genau ein Schreiber
}

pub trait ReadTxn {
    fn get(&self, space: SpaceId, key: &[u8]) -> Result<Option<&[u8]>>;
    fn cursor(&self, space: SpaceId) -> Result<impl Cursor>;
}

pub trait Cursor {
    fn seek(&mut self, key: &[u8]) -> Result<Option<(&[u8], &[u8])>>;  // erster Eintrag >= key
    fn next(&mut self) -> Result<Option<(&[u8], &[u8])>>;
    fn prev(&mut self) -> Result<Option<(&[u8], &[u8])>>;
}

pub trait WriteTxn: ReadTxn {
    fn put(&mut self, space: SpaceId, key: &[u8], val: &[u8]) -> Result<()>;
    fn delete(&mut self, space: SpaceId, key: &[u8]) -> Result<bool>;
    fn commit(self) -> Result<()>;
}
```

Mehr braucht der generierte Code nicht. Für ein produktives Backend wird zusätzlich der getrennte Sicherungs- und Wiederherstellungsvertrag geprüft. Geplant sind drei: LMDB für den Betrieb, eine reine Speichervariante auf `BTreeMap` für Tests und ein Backend mit Fehlerinjektion.

### Physisches Layout

- **Schlüsselräume.** Tabellen und Indizes haben je einen eigenen sortierten Schlüsselraum. `meta` speichert Schema-Hash, Migrationsstand und den Schlüssel für undurchsichtige IDs. Statistiken hält der laufende Server im Arbeitsspeicher. Die privaten Einträge für Vorgangs-IDs gehören zur selben Datenbank. Die Erweiterung für Live-Sichten fügt eine interne Commit-Nummer hinzu. Ein dauerhaftes Änderungsprotokoll ist separat zuschaltbar.
- **Schlüssel** · ordnungserhaltend kodiert, sodass der Byte-Vergleich der Reihenfolge der Werte entspricht. Ganzzahlen big-endian mit gekipptem Vorzeichenbit, Zeichenketten mit Endmarke, zusammengesetzte Schlüssel durch Aneinanderhängen. Ein Nullbyte innerhalb einer Zeichenkette wird als `00 FF` kodiert, die Endmarke ist `00 00`. So bleiben Ordnung und Eindeutigkeit erhalten. Injektivität, Ordnungstreue und Rückweg sind Satz N4. Eigenschaftstests vergleichen die Rust-Kodierung mit der Lean-Fassung.
- **Zeilen** · festes Layout pro Tabelle. Vorn die Spalten fester Breite, dahinter eine Offset-Tabelle, dahinter die Daten variabler Länge. Jedes Feld ist ohne Kopie in O(1) lesbar.
- **Primärdaten** · nach Primärschlüssel geordnet gespeichert.
- **Sekundärindizes** · Schlüssel ist Indexspalten plus Primärschlüssel, Wert sind die mit `include` genannten Spalten. Deckt ein Index alle benötigten Spalten ab, wird die Tabelle gar nicht gelesen.
- **Schlüssellänge** · LMDB begrenzt Schlüssel standardmäßig auf 511 Bytes. Jedes Feld in einem Primär- oder Indexschlüssel braucht deshalb eine Längengrenze, für Zeichenketten `str[..n]`. Der Compiler berechnet die größte kodierte Länge jedes Schlüssels und lehnt Überschreitungen mit den beteiligten Feldern ab. Unbegrenzter Text ist als Nutzdaten möglich, nicht als Schlüssel.
- **Größe der Datei** · `[storage] map_size` legt die Obergrenze fest. Ab 80 % Füllung warnt der Server. Eine Vergrößerung verlangt, dass keine Transaktion offen ist. Der Server hält dafür kurz Leser und Schreiber an. `maxdbs` erhält feste Reserve für spätere Tabellen und Indizes. Die Datei schrumpft nicht von selbst. Platz gibt erst eine kompakte Kopie frei, siehe `mesa backup create --compact`.

### Indexformate als Erweiterungspunkt

Ein Indexformat ist ein Trait mit drei Teilen: welche Zugriffe es kann (Punkt, Bereich, Präfix-Iteration), was sie kosten, und Vorlagen für Lesen und Pflegen. Version 1 kennt nur den sortierten B-Baum-Index. Vorgesehen sind Hash-Index, Trie für den `GenericJoin`, spaltenweise sortierte Läufe für Aggregationen und materialisierte Sichten.

### Schreiben und Indexpflege

Generierter Code prüft die alte Zeile gegen das Zugriffsprädikat und den neuen Zustand gegen Änderungsrechte und Integritätsbedingungen. Er pflegt alle Indizes, Verweise und eindeutigen Schlüssel in derselben Transaktion. Für Änderungen an Primär- und Fremdschlüsseln zählt dazu auch die Prüfung eingehender Referenzen. Normale Clients dürfen keine internen Schlüsselräume beschreiben.

Mit `watch` erfasst der Schreiber pro Schlüssel nur die benötigten Felder des ersten und letzten Zustands. Er erhöht die Commit-Nummer im selben LMDB-Schreibvorgang. Erst nach erfolgreichem Commit übergibt er den unveränderlichen Block in Reihenfolge an den Verteiler. Scheitert die Übergabe, invalidiert die Laufzeit alle betroffenen Abo-Generationen oder schließt ihre Verbindungen. Ein Abbruch verwirft den vorbereiteten Block. Ein späterer Serverneustart erfordert einen neuen Anfangsstand.

### Transaktionen

- Leser sehen einen unveränderlichen Snapshot. Lange Snapshots können die Wiederverwendung freier Seiten verhindern. Die Laufzeit begrenzt daher Dauer und Puffer.
- Genau ein Schreiber führt alle Schritte einschließlich der entscheidungsrelevanten Lesezugriffe innerhalb derselben Schreibtransaktion aus. Die Warteschlange legt die serielle Reihenfolge fest.
- Dauerhaftigkeit im Kern ist `sync`. Die Bestätigung erfolgt erst nach dem dauerhaften Commit. Asynchrone Dauerhaftigkeit und gemeinsames Schreiben mehrerer Transaktionen bleiben separate Experimente mit eigenen Fehler- und Wiederanlauftests. Verfehlt der Einzelcommit die Schreibhypothese, ist Gruppencommit das erste Experiment.
- Ein fachlich abgebrochener Aufruf hinterlässt keine sichtbare Änderung, aber einen Wiederholungseintrag mit dem Abbruchgrund. Ein technischer Abbruch, etwa ein Absturz vor dem Commit, hinterlässt nichts. Eine identische Wiederholung eines bestätigten Vorgangs erzeugt keine zweite fachliche Änderung.

### Arbeitsspeicher und Dauerhaftigkeit

LMDB blendet die Datenbankdatei in den Adressraum des Servers ein. Leser können auf die Bytes eines gültigen Snapshots zugreifen. Eine Ausgabe an den Client besteht ausschließlich aus der erlaubten Projektion und darf keine Verweise über die Lebensdauer des Snapshots hinaus halten. Bei `abort` werden alle Änderungen der Transaktion verworfen.

Eine reine Arbeitsspeicher-Engine mit Schreibprotokoll und regelmäßigen Abbildern ist als zweites Backend hinter demselben `Store`-Trait möglich. Sie wäre bei schreiblastigen Anwendungen schneller, begrenzt die Datenmenge aber auf den Arbeitsspeicher und verlangt eigenen Code für den Wiederanlauf. Ob sie gebaut wird, entscheiden die Messungen aus Phase 2.

### Statistiken

Pro Tabelle werden Zeilenzahl und pro Index die Zahl verschiedener Präfixwerte sowie Gradstatistiken geführt. Periodisch ermittelte Werte helfen der Planwahl. Nur garantierte Grenzen dürfen einen Kostenbeweis tragen. Die Verteilung von Abonnements pro Partition, die Zahl geänderter Ergebniszeilen und die Menge versendeter Bytes werden getrennt erfasst.

### Wann lohnt sich eine eigene KV-Engine?

Die erste Eigenentwicklung ist der Mesa-Adapter mit typisierter Kodierung, Indexpflege, Tests und Wiederherstellungsvertrag. LMDB bleibt die Referenz. Für einen späteren Engine-Wechsel ist ein versionierter logischer Export mit geprüftem Import sinnvoll. Physische Abbilder sind an ein kompatibles Speicherformat gebunden.

Vor einer eigenen Engine muss ein reproduzierbarer Test eine konkrete Anforderung zeigen, die der vorhandene Stack verfehlt. Dazu mit gleicher Dauerhaftigkeit und denselben Daten die Warteschlange des einzelnen Schreibers, Indexpflege, Transport, Commit-Zeit und den Einfluss langer Snapshots getrennt messen. Eine zweite Engine wie `redb` lässt sich hinter demselben Vertrag vergleichen. Bei einer Warteschlange vor dem Store bleibt auch eine Engine mit mehreren Schreibern zunächst ungenutzt.

Erst wenn gezielte Verbesserungen und verfügbare Backends das Problem offenlassen, lohnt ein begrenzter Prototyp. Er muss die vorab definierte Zielgröße im Anwendungsbetrieb erreichen und dieselben Absturz-, Korruptions-, Migrations- und Restore-Tests bestehen. Ein dauerhaftes System auf LMDB ist ein vollständiges Projektergebnis.

## 19. Schemaänderungen und Migrationen

Für jede Schemaänderung beschreibt der Migrationsplan, wie sie durchgeführt wird, wie weit sie rückgängig gemacht werden kann und welcher Datenverlust dabei droht.

Die Datendatei speichert das vollständige Schema und dessen Hash. Ein inkompatibler Server startet erst nach der Migration. `mesa migrate --plan` betrachtet Änderungen aller eingebundenen Module gemeinsam.

| Änderung | Datendatei | Client | Bestehende Abonnements |
| --- | --- | --- | --- |
| Datei innerhalb der Auswahl verschoben | Kein Umbau | Namen bleiben gleich | Kein fachlicher Wechsel |
| Basis-Namespace geändert | Keine neue Tabelle | Freigabeliste und generierte Namen prüfen | Bei geänderter API neu verbinden |
| Modul entfernt oder Modul-ID geändert | Zuordnung und mögliche Löschungen vorab prüfen | Betroffene Verbraucher aufführen | Abhängige Sichten sperren oder neu aufbauen |
| Zusätzlicher Index | Index aufbauen | API bleibt gleich | Nach Serverstopp neu laden |
| Rückgabefeld oder Schlüsseltyp geändert | Je nach Schema | Signatur-Hash der betroffenen Methoden prüfen, nur deren Verbraucher neu erzeugen | Cache ersetzen |
| Zugriff enger gefasst | Üblicherweise unverändert | Neue Autorisierung erforderlich | Alte Generation sperren und Cache leeren |
| Filter der Sicht geändert | Üblicherweise unverändert | Semantikversion der Sicht erhöhen | Neu laden, alte Cursor ablehnen |

Eine Änderung am Abfragecode ohne Änderung des Ausgabeformats kann die Ergebnismenge ändern. Deshalb werden Sichtdefinition, Zugriffsversion und API getrennt versioniert. Die Prüfung umfasst auch gespeicherte Antworten auf wiederholte Schreibaufrufe. Unlesbare oder unzulässige alte Antworten dürfen keine erneute Ausführung auslösen.

### Hochmigrieren

1. Die betroffenen `.mesa`-Dateien oder Modulbindungen ändern und den vollständigen Quellbestand prüfen.
2. `mesa migrate` vergleicht das Schema in der Datei mit dem neuen und erzeugt die Schritte: Index anlegen und befüllen, Spalte mit Vorgabewert anfügen, Spalte ausblenden, Spalte, Tabelle oder Index umbenennen, Tabelle neu schreiben.
3. Hoch- und Runter-Richtung werden als Datei in `db/migrations/` abgelegt und eingecheckt. Die Dateien bilden die Kette der Schema-Versionen.
4. Vor dem Ausführen wird die Migration auf Zufallsdaten getestet: Das Ergebnis muss einer frisch aufgebauten Datenbank entsprechen, und Hoch gefolgt von Runter muss den Ausgangszustand liefern, soweit die Tabelle unten es zusagt.
5. Alten Server stoppen, ein vollständiges Abbild nach dem [Backup-Verfahren](#20-backup-und-wiederherstellung) erzeugen und prüfen, Migration ausführen, neuen Server starten. Die Migration läuft als eine Transaktion, wo die Größe es erlaubt, sonst in wiederaufsetzbaren Abschnitten mit Fortschritt in `meta`.

### Zurückmigrieren

`mesa migrate --down` führt die Runter-Richtung der letzten Migration aus. Was dabei möglich ist, hängt von der Änderung ab:

| Änderung beim Hochmigrieren | Runter-Richtung | Datenverlust beim Zurück |
| --- | --- | --- |
| Index dazu oder weg | erzeugt | keiner |
| Spalte oder Tabelle dazu | erzeugt | was seither in die neue Spalte oder Tabelle geschrieben wurde |
| Spalte oder Tabelle entfernt | erzeugt, solange nicht abgeschlossen | keiner bis zum Abschluss, danach nicht umkehrbar |
| Spalte oder Tabelle entfernt | bis zum Abschluss bei erhaltener Rückwärtskompatibilität | keiner nur bei weiter gültigen alten Pflichtfeldern und Verweisen |
| Spalte, Tabelle oder Index umbenannt | erzeugt | keiner |

Drei Mechanismen tragen das:

- **Entfernen in zwei Stufen.** Zuerst wird die Spalte oder Tabelle ausgeblendet. `mesa migrate --finalize` löscht die Daten. Eine verlustfreie Rückkehr setzt voraus, dass auch neue Schreibvorgänge die alte Struktur wiederherstellbar halten. Der Migrationstest schreibt deshalb zwischen den beiden Richtungen zusätzliche Zeilen.
- **Eigene Umformungen als Mesa-Transaktion.** Wer Daten umformt, schreibt eine `txn` für das Hoch und eine für das Runter. Fehlt die Rückrichtung, ist die Migration als nicht umkehrbar markiert.
- **Abbild als Notausgang.** Das vor einer Migration angelegte Abbild lässt sich zurückspielen. Dabei gehen spätere Schreibvorgänge verloren. Das Werkzeug verlangt dafür eine ausdrückliche Bestätigung und erzeugt eine neue Datenbankgeneration, damit keine alten Cursor weiterlaufen.

### Umbenennen

Ein neuer Name allein sieht für den Schemavergleich aus wie „alte Spalte weg, neue Spalte dazu“. Deshalb wird eine Umbenennung im Schema mit `was` ausdrücklich angesagt:

```
table customers {
  id:                         u64   key
  name_to_delete_2026_12_24:  str   pii was name
}
```

- Umbenennen ändert nur den Katalog, keine Zeile wird neu geschrieben. Es ist sofort fertig und in beide Richtungen verlustfrei.
- `was` übernimmt alle Markierungen der alten Spalte, hier `pii`. Fehlt eine Markierung der alten Spalte, meldet der Build einen Fehler. Das Entfernen von `pii` ist ein eigener Migrationsschritt `unmark pii` und braucht eine Freigabe durch einen Menschen.
- Jede Abfrage, die noch den alten Namen benutzt, bricht den Build mit einem Hinweis auf den neuen Namen ab. So zeigt der Compiler alle Stellen, die das Feld noch verwenden.
- Nach der Migration kann das `was` aus dem Schema entfernt werden. Die Kette in `db/migrations/` hält die Umbenennung fest.

Damit lässt sich ein Feld erst sichtbar als Löschkandidat markieren, eine Weile so betreiben und später entfernen. Das Entfernen selbst läuft dann wieder in zwei Stufen.

## 20. Backup und Wiederherstellung

**Für den ersten nutzbaren Kern liefert LMDB das vollständige Abbild. Mesa prüft, ob sich damit die Anwendung wieder starten lässt.** Der einfachste Betrieb braucht dafür weder Replikation noch ein dauerhaftes Änderungsjournal.

Eine versehentliche Löschung um 14:32 Uhr erklärt die Trennung. Alle aktuellen Replikate können die Löschung bereits übernommen haben. Mit dem letzten Vollbackup von 02:00 Uhr bekommt man den damaligen Stand zurück. Für den Stand unmittelbar vor der Löschung braucht man zusätzlich alle seither festgeschriebenen Änderungen bis einschließlich des letzten gewünschten Commits.

### Wer übernimmt welche Aufgabe?

| Ebene | Zuständigkeit |
| --- | --- |
| KV-Store | Transaktionen, Seitenverwaltung, Dauerhaftigkeit, Wiederanlauf nach Prozessabsturz und ein konsistentes Abbild einer Speicherumgebung |
| Mesa | Sicherungseinheit und Format festlegen, Versionen und Position prüfen, Wiederherstellung testen, alte Client-Zustände entwerten und später das Journal auswerten |
| Betrieb | Zeitplan, getrenntes Sicherungsziel, Verschlüsselung und Schlüsselzugriff, Aufbewahrung, Alarmierung und regelmäßiger Probelauf |

Die schmale Schnittstelle `Store` für generierte Abfragen bleibt erhalten. Der Betriebsdienst erhält eine getrennte Fähigkeit `SnapshotProvider` zum Erzeugen und Öffnen eines physischen Abbilds. Der Adapter meldet Format und unterstützte Optionen. Der Speicher für Tests darf diese Fähigkeit auslassen. Für produktive Backends gehören Sicherung und Wiederherstellung zum Konformitätstest. Eine Admin-Berechtigung ist erforderlich, da das Abbild private Felder sämtlicher Rollen enthält.

### Vom laufenden Server zum Vollbackup

1. **Einheit bestimmen.** Lokal enthält eine LMDB-Umgebung alle Tabellen und Schlüsselräume. Später entspricht eine Umgebung genau einer Speichergruppe. Zur Kopie gehören Tabellen, Indizes, Schema, Migrationsstand, ID-Zähler, gespeicherte Vorgangsergebnisse und dauerhafte Folgeaufträge. Ein halbfertiger Migrationsstand wird für reguläre Sicherungen gesperrt.
2. **Kopie erzeugen.** Der LMDB-Adapter nutzt etwa `heed::Env::copy_to_path` in einem geschützten temporären Verzeichnis. Ein einfaches Kopieren der geöffneten `data.mdb` durch den Dateimanager ist dafür ungeeignet. LMDB erzeugt die Sperrdatei am Ziel beim Öffnen neu. Der reguläre Schreiber kann während der Sicherung weiterarbeiten. Die Kopie kann die Wiederverwendung frei gewordener Seiten verzögern. Freien Platz, Laufzeit und Schreiblatenz überwachen. Die kompakte Variante spart freie Seiten und kostet zusätzliche CPU-Zeit.
3. **Stand aus der Kopie lesen.** Mesa öffnet das fertige Abbild isoliert und liest Datenbank-ID, Generation, Schemakennung, Formatversion und, soweit vorhanden, Gruppen-ID und letzte angewandte Position `S` aus diesem Stand. Die Kopie kann etwa bei Position 812 stehen, obwohl die Quelle nach dem Kopieren schon bei 829 ist. Würde das Manifest 829 nennen, gingen beim Nachspielen 17 Änderungen verloren. Ohne Journal ist keine fortlaufende Position erforderlich. Fehlt eine genaue Zeitmarke des Datenstands, dient auf dem Einzelserver der Beginn der Kopie als konservative Grundlage für die Altersprüfung.
4. **Wiederanlauf vorbereiten.** Ein versioniertes Manifest bindet die Angaben an Backup-ID, Engine und kompatible Plattform, Größe, Prüfsummen, Erstellungszeit sowie Kennungen von Server-Build und Migrationen. Den passenden Build, die Schemaquellen und die Migrationskette separat in einem geschützten, versionierten Archiv vorhalten. Das Abbild allein kann den generierten Anwendungscode nicht rekonstruieren.
5. **Geschützt ablegen.** Ein bewährtes Sicherungswerkzeug verschlüsselt und authentifiziert Daten und Manifest gemeinsam. Das Ziel liegt außerhalb des Ausfallbereichs des Servers. Mindestens eine Kopie ist offline oder gegen Löschen durch den Produktivzugang geschützt. Schlüssel getrennt sichern und ihre Wiederherstellung testen. Erst nach vollständiger Übertragung und Prüfung wird der Satz als fertig markiert. Abbrüche lassen den letzten gültigen Satz erhalten.

Für den ersten Prototyp eignet sich [restic](https://restic.readthedocs.io/en/stable/040_backup.html) als externes Werkzeug. Es erhält das abgeschlossene, während der Übertragung unveränderte Verzeichnis mit Abbild und Manifest. Mesa speichert die zugehörige Snapshot-ID. Ein [restic check --read-data](https://restic.readthedocs.io/en/stable/045_working_with_repos.html) liest die Daten des gesamten Archivs zur Integritätsprüfung. Für die Anwendungsprüfung wird gezielt [eine Sicherung zurückgeholt](https://restic.readthedocs.io/en/stable/050_restore.html) und mit Mesa geöffnet.

### Bedienung und Konfiguration

Die folgenden Befehle sind vorgeschlagene Admin-Befehle. Im lokalen Betrieb kann ein vorhandener Zeitplaner `create` aufrufen. Ein erfolgreiches `verify` prüft die gespeicherten Daten. Ein eigener Probelauf prüft auch den Serverstart.

```sh
mesa backup create --group local
mesa backup verify --id b042
mesa restore --id b042 --into ./probe-b042
```

`b042` steht für die von `create` zurückgegebene Kennung. Das Ziel von `restore` muss neu oder leer und exklusiv gesperrt sein. Der Befehl erzeugt einen isolierten Datenbestand ohne automatische Umschaltung. Die laufende Datenbank bleibt unangetastet.

```toml
# Beispiel für mesa.toml auf einem Einzelserver
[backup]
target = "offsite"
retain_full = 14

[backup.groups.local]
mode = "full"
max_age = "26h"
```

`offsite` ist ein logischer Verweis auf ein im Betrieb eingerichtetes Sicherungsziel. Schlüssel und Zugangsdaten liegen außerhalb der Projektdatei. `retain_full` zählt erfolgreich geprüfte Vollsicherungen je Gruppe. `max_age` ist die Alarmschwelle für das Alter des letzten extern gesicherten Datenstands. Bei einem täglichen Lauf lässt das Beispiel zwei Stunden Spielraum. Der Zeitplan wird separat eingerichtet. Die Zahlen sind Beispiele und hängen vom zulässigen Datenverlust ab.

**Mit Replikation** werden die Gruppennamen aus [Replikation pro Namespace](#22-replikation-pro-namespace) verwendet. Der folgende Block ersetzt `[backup.groups.local]` im Beispiel. `[backup]` bleibt bestehen.

```toml
[backup.groups.business]
mode = "full"
max_age = "26h"

[backup.groups.analytics]
mode = "full"
max_age = "48h"

[backup.groups.local_cache]
mode = "rebuild"
```

Damit werden `core.customers`, `shop.orders` und `finance.invoices` gemeinsam gesichert. Eine selektive Wiederherstellung nur der Bestellungen könnte auf inzwischen fehlende Kunden verweisen. Für eine Einzelkorrektur öffnet man den vollständigen Stand isoliert, vergleicht die betroffenen Zeilen und überträgt die Korrektur mit einer geprüften Mesa-Transaktion in die laufende Anwendung. So bleiben spätere gültige Bestellungen erhalten.

`rebuild` ist nur für nachweislich rekonstruierbare Daten zulässig. Bei aktiver Backup-Konfiguration meldet `mesa check --backup` fehlende oder unbekannte Gruppen. Für jede ausgesparte Gruppe muss ein Wiederaufbau dokumentiert und getestet sein. Ohne Replikationskonfiguration heißt der eine lokale Bestand `local`. Mehrere unabhängige Gruppen haben je einen eigenen Sicherungsstand. Ein gemeinsam konsistenter Zeitpunkt erfordert eine zusätzliche koordinierte Schreibpause samt Abgleich ausstehender gruppenübergreifender Aufträge.

### Wann ist eine Sicherung brauchbar?

| Prüfung | Erwartetes Ergebnis |
| --- | --- |
| `backup verify` | Die abgelegte Kopie lässt sich authentifizieren und entschlüsseln. Größe, Prüfsummen, Identität, Datenformat und Schema stimmen mit dem Manifest überein. |
| Isolierter Restore | Ein passender Build öffnet den Bestand. Primärdaten und Indizes stimmen überein, Referenzen sind gültig und Beispielabfragen liefern den erwarteten Stand. Externe Aufträge und Netzwerkzugriffe bleiben abgeschaltet. |
| Restore unter Schreiblast | Eine Testtransaktion legt eine Bestellung, ihren Wiederholungseintrag und einen Auftrag zusammen an. Die Kopie enthält entweder alle drei Einträge oder keinen. |
| Fehler während des Backups | Abbruch, Speicherplatzmangel, falscher Schlüssel, ein beschädigtes Byte oder ein inkompatibler Build führen zu einer eindeutigen Fehlermeldung. Die letzte gültige Kopie bleibt verfügbar. |
| Wiederinbetriebnahme | Schreibzugriff auf den Altbestand ist gesperrt. Aktuelle Berechtigungen und Widerrufe sind abgeglichen. Der Betreiber bestätigt den Datenstand und die mögliche Verlustspanne vor der Umschaltung. |

Bei einer produktiven Rücksetzung erzeugt Mesa eine neue Verlaufsgeneration. Alte Cursor, Abos und Wiederholungsversuche aus der verworfenen Zukunft werden zurückgewiesen. Clients laden einen neuen Anfangsstand. Bereits versandte Zahlungen oder E-Mails bleiben in der Außenwelt bestehen. Vor Freigabe der Auftragsverarbeitung müssen die betreffenden Vorgangs-IDs mit den Empfängern abgeglichen werden. Auch extern bekannte, seit der Sicherung vergebene IDs dürfen nicht unbemerkt neu vergeben werden.

Bei einem gesunden Cluster wird ein verlorener Knoten über den normalen Replikationsweg neu aufgebaut. Bei Verlust der gesamten Raft-Gruppe wird der geprüfte Anwendungsstand nach Stilllegung des alten Clusters in eine neu initialisierte Gruppe überführt. Die letzte angewandte Position dokumentiert die Herkunft. Alte Stimmen, Mitgliedschaften und Wahlzustände dürfen nicht in einen laufenden Verbund zurückkopiert werden.

**Zwei Messwerte entscheiden über den Betrieb.** Das RPO beschreibt den tolerierbaren Datenverlust in Zeit. Das RTO beschreibt die Zeit bis zur Wiederaufnahme des Betriebs. Ein erfolgreiches tägliches Backup lässt im ungünstigen Fall ungefähr einen Tag offen, bei ausgefallenen Läufen mehr. Maßgeblich ist das Alter des letzten tatsächlich wiederherstellbaren Stands, bei einer Lesekopie einschließlich ihres Rückstands. Beim Probelauf auch Download, Schlüsselzugriff, Prüfung, Start, Abgleich und Umschaltung messen.

### Später bis zu einem bestimmten Commit zurückgehen

Für kürzere Verlustfenster kann Mesa die [Änderungspakete der Replikation](#gemeinsames-format-für-die-replikation) auch ohne zweiten Server verwenden. Die Erweiterung heißt Point-in-Time Recovery (PITR). Das einfache Vollbackup bleibt eigenständig nutzbar.

1. Pro Gruppe den Verlauf ab Beginn der Sicherung vor Löschung schützen. Im lokalen und asynchronen Modus schreibt Mesa die vollständigen Änderungen und ihre Position atomar mit den Daten. Im Raft-Modus dürfen nur bestätigte Änderungen archiviert werden. Für den Wiederanlauf müssen auch Formatwechsel, Schemaänderungen und relevante interne Zustände abgedeckt sein.
2. Die Folge unabhängig von den Replikaten fortlaufend extern archivieren. Erst bestätigte Archivierung zählt für die Verlustspanne. Bei ausbleibender Übertragung alarmieren. Eine Client-Projektion aus `watch` kann ausgeblendete Felder oder ganze Transaktionen auslassen.
3. Ein passendes Vollbackup bei `S` öffnen und die lückenlose Folge nach `S` bis zur gewünschten Position derselben Verlaufsgeneration anwenden. Die ursprünglichen Änderungen werden übernommen, ohne Geschäftslogik oder externe Effekte erneut auszulösen. Bei einer Lücke oder unbekannten Schemaversion die Freigabe verweigern.
4. Im Beispiel wird die falsche Löschung durch Commit 950 identifiziert. Ein Abbild bei 812 und die Pakete 813 bis 949 ergeben den letzten Stand davor. Eine Uhrzeit dient als Suchhilfe für die genaue Commit-Grenze. Alte Sicherungen und Journalteile erst entfernen, wenn die verbleibenden Ketten das zugesagte Zeitfenster weiterhin abdecken.

## 21. Datenschutz

`pii` kennzeichnet Felder mit personenbezogenen Daten. Die Markierung wirkt an mehreren Stellen: Das [Profil](#11-profil-aus-der-produktion) und alle Logs, Fehler und Berichte lassen solche Werte aus, Umbenennungen übernehmen die Markierung, und ab Phase 2e lassen sich die Daten über einen Schlüssel pro Subjekt löschen, auch in Sicherungen und Kopien. Dieses Kapitel fasst die Regeln zusammen.

### Markierung im Schema

`pii` kennzeichnet schutzbedürftige Inhalte. `profile_values` erlaubt die gesondert geprüfte Ausfuhr konkreter Werte. Die Kombination beider Markierungen ist ein Typfehler.

```
table customers {
  id:      u64      key
  email:   str[..254] unique pii
  name:    str      pii
  country: str[2]   profile_values
}
```

- **Parameter erben die Markierung.** Der Compiler kennzeichnet Parameter als `pii`, sobald eine Abfrage sie mit einer `pii`-Spalte vergleicht oder in sie schreibt.
- **Schlüssel und Verweise.** Auch interne IDs können Personen identifizieren. Der Export enthält dafür nur freigegebene, aggregierte Angaben.
- **Markierungen sind Teil des Schemas.** `pii` und `profile_values` gehen in den Schema-Hash ein. `was` übernimmt alle Markierungen der alten Spalte. Wer `pii` entfernen will, braucht einen eigenen Migrationsschritt `unmark pii` mit Freigabe durch einen Menschen.
- **Ohne Markierung** bleiben Rohwerte gesperrt. `mesa check --pii` zeigt sensible Datenflüsse und explizite Exportfreigaben.
- **Ausgaben.** Der Schutz gilt für Profil, Logs, Fehler, Planberichte und Build-Artefakte. Die Ausgabe an eine berechtigte Anwendung richtet sich gesondert nach den Rollen und der deklarierten Projektion. Die Live-Ausgabe nutzt exakt dieselbe Projektion.

### Personenbezogene Daten löschen

Ein Kunde verlangt die Löschung seiner Daten. Seine Bestellungen müssen aus fachlichen Gründen bleiben, `on_delete restrict` verhindert das Löschen des Kundendatensatzes, und ältere Sicherungen, das PITR-Journal und Lesekopien enthalten die Daten weiterhin. Mesa löst das ab Phase 2e über einen Schlüssel pro Subjekt (Crypto-Shredding).

```toml
[privacy]
subjects  = ["core.customers"]
key_store = "/var/lib/mesa/handel/keys"
```

1. **Subjekt bestimmen.** `subjects` nennt die Tabellen, deren Zeilen Personen sind. Eine Tabelle mit `pii`-Feldern gehört zu dem Subjekt, auf das sie über genau einen Verweis zeigt, `shop.orders` also über `customer_id` zu `core.customers`. Ist das nicht eindeutig, verlangt der Build eine Angabe `subject <feld>` in der Tabelle.
2. **Verschlüsseln.** Der Server verschlüsselt jedes `pii`-Feld authentifiziert mit dem Schlüssel seines Subjekts. Die Subjektschlüssel liegen in einem eigenen Schlüsselspeicher außerhalb der Datendatei, geschützt durch einen Hauptschlüssel des Betriebs.
3. **Indizes.** Ein Index auf ein `pii`-Feld enthält statt des Klartexts einen HMAC-Wert mit einem projektweiten Schlüssel. Damit funktionieren Gleichheit und `unique`, etwa für `email`. Bereichsabfragen und Sortierung auf `pii`-Feldern sind ausgeschlossen. Mit dem projektweiten Schlüssel ließen sich bekannte Werte durch Ausprobieren wiederfinden. Er wird deshalb wie der Hauptschlüssel geschützt.
4. **Löschen.** `mesa erase --subject core.customers:17` vernichtet den Schlüssel des Subjekts und entfernt seine HMAC-Indexeinträge in der laufenden Datenbank. Danach sind seine `pii`-Felder in der Datenbank, im Journal und auf allen Kopien unlesbar.
5. **Lesen danach.** Optionale `pii`-Felder erscheinen als `none`. Eine Zeile mit einem gelöschten Pflichtfeld bleibt als anonymer Anker für Verweise bestehen, ist aber für alle Rollen unsichtbar.

Der Schlüsselspeicher wird getrennt von den Daten gesichert und kürzer aufbewahrt. Jede Löschung kommt zusätzlich in eine Löschliste, die nur Subjekt-IDs enthält. Ein Restore spielt nach dem Öffnen alle Löschungen aus dieser Liste erneut ein, die nach der Sicherung entstanden sind. Vollständig ist eine Löschung, sobald keine aufbewahrte Sicherung des Schlüsselspeichers den Schlüssel mehr enthält. `mesa check --pii` zeigt diese Frist.

Die Verschlüsselung kostet bei jedem Zugriff auf ein `pii`-Feld Rechenzeit. Phase 2e misst den Aufschlag gesondert. Felder ohne `pii` bleiben unberührt.

## 22. Replikation pro Namespace

**Entwurfsoption nach Version 1.** Die lokale Datenbank bleibt der erste Meilenstein. Ohne Abschnitt `[replication]` arbeiten sämtliche Namespaces wie bisher auf demselben lokalen Server. Mit aktivierter Replikation wählt der Betreiber pro Namespace eine Gruppe. Die Gruppe legt fest, wo Daten liegen, wer schreiben darf, wann die Antwort erfolgt und wie aktuell Leseergebnisse sein müssen.

### Welche Variante passt zu welchem Ziel?

| Ziel | Betriebsart | Wann ein Schreibvorgang als erfolgreich gilt | Verhalten bei Ausfall |
| --- | --- | --- | --- |
| Daten nur auf einem festgelegten Rechner | `local` | Nach dem lokalen dauerhaften Commit | Ohne diesen Rechner ist die Gruppe nicht verfügbar. |
| Günstige Lesekopie, etwa für Statistik | `primary_replica` mit `async` | Nach lokalem Commit samt Journal auf dem Primärserver | Die Kopie kann zurückliegen. Beim Umschalten können bereits bestätigte Änderungen fehlen. |
| Automatischer Wechsel des Schreibers für Geschäftsdaten | `raft` mit drei stimmberechtigten Knoten | Nach Raft-Commit durch eine Mehrheit und erfolgreicher lokaler Anwendung beim Leader | Bei Ausfall eines Knotens kann die Mehrheit fortfahren. Ohne Mehrheit bleiben neue bestätigte Schreibvorgänge aus. |
| Last auf mehreren Rechnern verteilen | Mehrere Gruppen mit unterschiedlichen Leadern | Jeweils nach den Regeln der betroffenen Gruppe | Unabhängige Gruppen können gleichzeitig schreiben. |
| Dieselbe Zeile an getrennten Standorten offline ändern | Echtes Multi-Primary mit nachträglicher Zusammenführung | Eine lokale Bestätigung müsste eine eigene Bedeutung erhalten. | Erfordert fachliche Konfliktregeln und bleibt eine Forschungsoption. |

Für den ersten Prototyp genügt ein Primärserver mit einer asynchronen Lesekopie. Wo der Verlust bereits bestätigter Bestellungen bei einem einzelnen Rechnerausfall ausgeschlossen werden muss, ist die nächste Zielstufe eine Raft-Gruppe mit drei unabhängigen Rechnern. Zwei stimmberechtigte Raft-Knoten brauchen beide Stimmen. Ein solches Paar reicht für die gewünschte Ausfalltoleranz nicht aus.

### Konfiguration im selben Projekt

Dieser Abschnitt ergänzt die `mesa.toml` des Mehrmodulbeispiels. `shop.metrics` und `shop.cache` stehen hier für zwei optionale weitere Bereiche. Die Namen `a`, `b`, `c` sind logische Knoten. Adressen und Zugangsdaten gehören zur jeweiligen Betriebsumgebung.

```toml
# Optionaler Abschnitt für mesa.toml
[replication]
unmatched = "error"

[replication.namespaces]
"core"         = "business"
"shop"         = "business"
"finance"      = "business"
"shop.metrics" = "analytics"
"shop.cache"   = "local_cache"

[replication.groups.business]
mode = "raft"
members = ["a", "b", "c"]
reads = "linearizable"

[replication.groups.analytics]
mode = "primary_replica"
primary = "a"
replicas = ["b"]
delivery = "async"
reads = "stale_ok"

[replication.groups.local_cache]
mode = "local"
node = "a"
```

| Objekt oder Namespace | Wirksame Regel | Begründung |
| --- | --- | --- |
| `core.customers` | `business` | Der gemeinsame Kundenschlüssel wird an einer Stelle verwaltet. |
| `shop.orders` | `business` | Erbt `shop`. Die Prüfung des Kunden beim Bestellen bleibt atomar. |
| `finance.invoices` | `business` | Erbt `finance`. Auch diese Tabelle referenziert den Kunden. |
| `shop.metrics.daily` | `analytics` | Die speziellere Regel `shop.metrics` gewinnt. |
| `shop.cache` | `local_cache` | Nur Knoten A hält die Daten dieses Bereichs. |
| `shared.CustomerQueries` | Keine Speichergruppe | Code ohne eigene Tabellen erzeugt keine zu replizierenden Daten. |

**Regelauflösung.** Der Compiler nimmt den längsten passenden Namespace auf vollständigen, durch Punkte getrennten Segmenten. `shop` erfasst `shop.orders`, aber kein `shopping`. Die Zuordnung bezieht sich auf den vollständigen Namespace der deklarierten Tabelle. Die Schreibweise eines Importalias ist unerheblich. Bei aktiver Replikation erfordert jeder datenhaltende Namespace eine Regel. Ein nicht abgedeckter Bereich, eine unbekannte Gruppe oder ungültige Gruppenmitglieder stoppen den Build. Für ein Einzelprojekt mit leerem Basispräfix kann `""` als explizite Rückfallregel dienen.

**Was gemeinsam repliziert wird.** Eine Tabelle hat einen einzigen zuständigen Datenbestand. Zu ihm gehören alle Zeilen einschließlich privater Felder, Schlüsselzähler, Vorgangsergebnisse und atomar erzeugte Folgeaufträge. Index- und abgeleitete Sichtdaten werden in der zuständigen Gruppe konsistent gepflegt. Ein gewöhnliches Client-Abonnement enthält dagegen nur erlaubte Projektionen. Für eine Kopie ohne personenbezogene Felder muss eine eigene bereinigte Tabelle oder Projektion veröffentlicht werden. Jede Vollkopie hat denselben Schutzbedarf wie die Quelle.

**Gruppengrenzen.** Eine Gruppe bildet zunächst eine atomare Einheit. Zwei Gruppen mit identischen Rechnern und Einstellungen bleiben getrennte Einheiten. Die erste verteilte Fassung erlaubt pro Abfrage, Sicht oder Transaktion genau eine datenhaltende Gruppe, einschließlich aller Hilfsaufrufe und Integritätsprüfungen. Auch eingehende Fremdschlüssel beim Löschen und synchron aktualisierte Sichten zählen dazu. Jede Instanz einer generischen Abfrage erhält ihre Gruppe aus den konkret gebundenen Tabellen.

Beispielsweise darf `core.customers` nicht auf eine asynchrone Gruppe verschoben werden, solange Bestellungen in `business` den Fremdschlüssel atomar prüfen müssen. Der Compiler benennt beide Objekte, die maßgeblichen Regeln und eine mögliche gemeinsame Platzierung.

```text
E_GROUP_BOUNDARY
  place_order → customer_exists → core.customers    analytics
  place_order → orders.insert                      business
  Ein gemeinsamer atomarer Zustand fehlt.
  Empfehlung  core und shop derselben Gruppe zuordnen.
```

Für Statistiken kann `place_order` in `business` einen dauerhaften Auftrag speichern. Ein Verbraucher aktualisiert `shop.metrics` in einer zweiten Transaktion und erkennt Wiederholungen anhand der Ereignis-ID. Die Statistik darf dann zeitweise zurückliegen. Bei einer Bestandsprüfung mit sofortiger Wirkung wäre diese Trennung fachlich ungeeignet.

### Gemeinsames Format für die Replikation

Jeder Rechner betreibt eine eigene lokale LMDB-Instanz je dort gehaltener Gruppe. Der generierte Schreibpfad ermittelt eine vollständige, typisierte Liste der fachlichen Änderungen einer Transaktion. Eine gruppenspezifische Laufzeit entscheidet über die Festschreibung.

| Bestandteil des Änderungspakets | Aufgabe |
| --- | --- |
| Gruppen-ID, Verlaufsgeneration und Version des Datenformats | Falsche Datenbestände und unvereinbare Formate abweisen |
| Vorgangs-ID mit Aufrufer, Operation, Parameterfingerabdruck und gespeicherter Antwort | Wiederholung nach einer verlorenen Antwort sicher behandeln |
| Stabile Tabellen-IDs, Schlüssel, neue Zeilenwerte und Löschungen | Alle fachlichen Änderungen gemeinsam übernehmen |
| Tatsächliche Werte von `now()`, vergebenen IDs und Zählerständen | Zeitstempel und IDs auf allen Kopien identisch halten |
| Interne Aufträge, zugriffsrelevante Zustandsänderungen und Prüfsumme | Folgearbeit und vollständigen Zustand gemeinsam erhalten |

Reihenfolge und Wiederanlaufposition stammen aus dem Journal beziehungsweise dem Raft-Protokoll. Ein Empfänger führt `place_order` nicht erneut als Kundenaufruf aus. Er wendet die bereits bestimmten Änderungen an und aktualisiert seine lokalen Indizes nach denselben geprüften Regeln. Der physische Ausführungsplan darf zwischen Rechnern variieren. Das Datenformat und die Bedeutung der Änderungen müssen übereinstimmen.

### Primärserver und Lesekopien

1. Der einzige Schreiber auf A führt die Transaktion aus. Fachliche Daten, Indizes, Vorgangsergebnis, fortlaufende Position und Journalpaket landen in **einer** dauerhaften LMDB-Transaktion. Dadurch gibt es keine Lücke zwischen lokalem Erfolg und Journal.
2. A kann nach dem lokalen Commit antworten. Der Replikationsdienst überträgt vollständige Pakete in Reihenfolge an B. Die Anwendung nutzt weiterhin den lokalen Socket.
3. B schreibt die Änderungen und die letzte angewandte Position zusammen fest. Bestätigte identische Wiederholungen sind harmlos. Fehlt eine Position, holt B sie nach. Widersprüchliche Einträge derselben Position stoppen die Übernahme.
4. Eine neue Kopie startet mit einem konsistenten Abbild und der darin festgehaltenen Position S. Die Quelle hält die folgenden Pakete während der Übertragung vor. B übernimmt anschließend alle Pakete nach S. Bei einer Lücke außerhalb der aufbewahrten Historie braucht B ein frisches Abbild.
5. Die erste Variante hat einen kontrollierten manuellen Rollenwechsel. Vor der Übernahme muss der alte Primärserver nachweisbar am weiteren Schreiben gehindert sein. Ein Timeout allein genügt nicht. Rückstand und möglicher Verlust werden ausgewiesen. Nach einer erzwungenen Übernahme beginnt eine neue Verlaufsgeneration. Der frühere Primärserver wird aus dem gültigen Stand wiederhergestellt.

Ein nach einem Absturz verlorenes asynchrones Paket kann auch den zugehörigen Wiederholungseintrag betreffen. Ein extern ausgeführter Auftrag lässt sich dadurch nicht zurückdrehen. Für diesen Fall braucht es eine über den Ausfall hinaus stabile fachliche ID beim Empfänger.

### Automatischer Wechsel mit Raft

Hier ändert sich die Reihenfolge gegenüber asynchroner Replikation. Die Änderung darf erst nach der gemeinsamen Entscheidung sichtbar werden.

1. Jede lokale Anwendung kann sich an ihren Mesa-Server wenden. Dieser ermittelt den Leader der Gruppe und leitet Schreibaufrufe samt geprüfter Aufruferidentität an ihn weiter. Eine lokale Betriebssystem-ID allein ist kein clusterweiter Identitätsnachweis. Serververbindungen laufen über `ClusterTransport` mit gegenseitiger Authentisierung, Verschlüsselung und eindeutiger Gruppenzuordnung. Bei einem Gateway wird das gebundene Subjekt mit übertragen.
2. Der Leader wartet auf den aktuellen bestätigten Anwendungsstand und prüft die Vorgangs-ID. Er führt die generierte Transaktion in einem privaten Arbeitszustand aus. Dieser stellt auch eigene unveröffentlichte Änderungen für innere Abfragen bereit. Der erste Entwurf erlaubt pro Gruppe höchstens einen offenen Schreibvorschlag. Die LMDB-Nutzdaten bleiben während der Abstimmung unverändert.
3. Der Leader schlägt das vollständige Paket mit seiner fachlichen Basisrevision im Raft-Log vor. Die Konsensbibliothek behandelt Amtszeiten, Wahl, dauerhafte Log-Einträge und Commit-Regeln. Ein lokaler Eintrag allein erlaubt keine Erfolgsmeldung.
4. Alle Knoten wenden bestätigte Einträge in Reihenfolge an. Pro Eintrag bilden Daten, Indizes, Ergebnis, Vorgangs-ID und `last_applied` eine lokale atomare Einheit. Ein bereits erledigter Vorgang wird nicht doppelt gebucht. Passt bei einem neuen Vorgang die fachliche Basisrevision nicht mehr, wird der Vorschlag deterministisch als wirkungslos verbucht und zur erneuten Prüfung zurückgegeben. Ein beschädigter Zustand oder ein Anwendungsfehler auf einem Knoten stoppt diesen Knoten und erfordert Wiederherstellung.
5. Erst nach Commit und erfolgreicher Anwendung beim Leader erhält der Client die Antwort. Ein Timeout kann einen offenen Ausgang bedeuten. Nach einem Wechsel prüft der neue Leader die gespeicherte Vorgangs-ID oder verarbeitet denselben Vorgang genau einmal im gültigen Verlauf. Neue Vorschläge warten, bis der neue Leader die vorherigen Entscheidungen übernommen hat.

Für Rust ist OpenRaft ein Kandidat für das Konsensprotokoll. Das bisherige `Store`-Trait reicht für den lokalen Ausführungspfad. Hinzu kommen ein privater Änderungspuffer mit Lesezugriff auf eigene Änderungen, eine dauerhafte Raft-Protokollablage für Log und Wahlzustand sowie die Anwendung und Wiederherstellung des bestätigten Zustands. Eine Raft-Bibliothek ersetzt die Integration dieser Bausteine nicht.

### Lesen, Abonnements und Folgearbeit

- **Aktuelle Abfrage.** Für `linearizable` stellt der Leader seine aktuelle Autorität über eine Raft-Lesebarriere sicher und wartet auf die Anwendung bis zur erforderlichen Position. Erst dann öffnet er den Lese-Snapshot.
- **Eigene Änderung sehen.** Die Schreibantwort kann eine undurchsichtige Gruppenposition liefern. Ein Folgeaufruf wartet auf mindestens diesen Stand oder wird zum zuständigen Server geleitet. Ein ungültiger Verlauf oder eine abgelaufene Wartefrist ergibt einen expliziten Fehler. Diese Mindestposition verspricht keine vollständige Aktualität.
- **Verzögerte Kopie.** `stale_ok` muss ausdrücklich zulässig sein. Für sensible Berechtigungsprüfungen ist ein nachweislich gültiger Autorisierungsstand nötig. Wenn er fehlt, verweigert die Kopie das Lesen oder leitet es an den zuständigen Server weiter.
- **Live-Sichten.** Erst angewandte, bestätigte Daten erzeugen Meldungen. Bei einem Serverwechsel lädt die erste Version einen neuen Anfangsstand und verwirft die alte Abo-Generation. Eine Kopie sendet ihren eigenen Clients nur freigegebene Projektionen.
- **Aufträge.** Nur die zuständige aktive Instanz vergibt Aufträge an Verbraucher. Eine Aufgabe braucht eine wiederverwendbare ID beim Empfänger. Eine Datenbankmehrheit garantiert keine einmalige externe Wirkung.

### Was Master-Master hier bedeuten kann

**Mehrere aktive Schreiber für verschiedene Daten.** Gruppe A kann auf Knoten 1 geführt werden, Gruppe B auf Knoten 2. Die zuständigen Leader arbeiten parallel. Das passt zu voneinander unabhängigen Namespaces. Hoher Schreibdurchsatz innerhalb eines einzelnen großen Namespace würde später eine weitere Aufteilung nach einem geprüften Partitionsschlüssel erfordern.

**Mehrere Einlieferungsstellen für dieselben Daten.** Alle drei Server nehmen Anfragen entgegen. Eine Gruppe legt weiterhin eine Reihenfolge fest. Damit bleibt die bestehende serialisierbare Transaktionssemantik erreichbar. Koordiniertes Multi-Primary mit nachträglicher Konfliktprüfung wäre eine alternative Architektur mit zusätzlichen Abbruchfällen.

**Schreiben bei getrennten Netzen.** Verkaufen zwei isolierte Standorte jeweils das letzte verfügbare Stück, können beide lokal Erfolg melden. Das spätere Bevorzugen des jüngeren Datensatzes macht keinen Verkauf rückgängig. Eine sichere Lösung braucht vorher verteilte Kontingente, eine koordinierte Entscheidung oder einen fachlichen Umgang mit Ablehnung und Ausgleich. Künftige Erweiterungen könnten konfliktfrei zusammenführbare Mengen oder Zähler zulassen. Der Compiler müsste die erlaubten Operationen und Invarianten jedes beteiligten Typs prüfen. Eine pauschale Option für beliebige `txn` wäre zu weitgehend.

### Betrieb und Abnahme

| Versuch | Gefordertes Verhalten |
| --- | --- |
| Primärserver stürzt nach lokalem Commit vor Übertragung ab. | Asynchronen Rückstand und möglichen Verlust bei Übernahme sichtbar machen. |
| Raft-Leader fällt vor Mehrheitsentscheidung aus. | Keine vorzeitige Erfolgsmeldung oder Live-Ausgabe. Wiederholung mit derselben ID klärt den Ausgang. |
| Leader fällt nach Commit vor der Antwort aus. | Der neue Leader rekonstruiert dasselbe Ergebnis. Es gibt keine zweite Bestellung. |
| Ein Knoten ist von zwei anderen getrennt. | Nur die Mehrheit kann neue Raft-Schreibvorgänge bestätigen. |
| Kopie erhält doppelte, fehlende oder beschädigte Pakete. | Duplikate erkennen, Lücken schließen, beschädigte Daten abweisen. |
| Ein Helfer oder eine generische Bindung greift auf eine zweite Gruppe zu. | Buildfehler mit Aufrufkette, Tabellen und wirksamen Regeln. |
| Eine Namespace-Änderung würde Tabellen in eine andere Gruppe verschieben. | Migration gesondert planen und keine neue leere Tabelle anlegen. |
| Derselbe Auftrag wird nach einem Wechsel erneut angeboten. | Der Empfänger verwendet dieselbe fachliche Vorgangs-ID. |

Ein Gruppenwechsel ist eine Datenmigration. Für die erste Umsetzung werden Schreibzugriffe des betroffenen Bereichs angehalten, offene Vorgänge abgeschlossen, ein konsistenter Stand kopiert und geprüft und die Zuständigkeit eindeutig umgeschaltet. Vor dem Freigeben der neuen Gruppe müssen die vorherigen Schreibrechte gesperrt sein. Mitgliedschaftsänderungen einer laufenden Raft-Gruppe laufen über deren Konsensprotokoll. Ein einfaches Neuladen der Datei reicht dafür nicht.

Getrennt zu messen sind p99 der Schreibbestätigung, Verzögerung bis zur Lesbarkeit auf einer Kopie, Größe des Journals, Wiederanlaufzeit und Rückstand je Gruppe. Mit höchstens einem offenen Schreibvorschlag pro Gruppe ist der Schreibdurchsatz einer Raft-Gruppe durch etwa eine Netzumlaufzeit pro Transaktion begrenzt. Mehrere Vorgänge in einem Vorschlag zu bündeln und Vorschläge zu überlappen, sind eigene Versuche mit eigenen Abnahmetests. Replikation ersetzt kein unabhängig aufbewahrtes und auf Wiederherstellung getestetes Backup. Eine irrtümliche Löschung wird ebenfalls vervielfältigt.

# Teil VI · Erweiterbarkeit und Werkzeuge

## 23. Plugin-Schnittstelle

**Plugins erweitern ein Mesa-Projekt, ohne den Compiler zu verändern.** Ein Projekt bindet sie in `mesa.toml` ein. Sie liefern zusätzliche Prüfungen, weitere Zielsprachen oder wiederkehrende Mesa-Bausteine. Plugins laufen ausschließlich beim Build und nie im Server.

Der Leitsatz lautet: **Ein Plugin kann den Build anhalten, aber niemals Zugriff erweitern.** Plugins erteilen keine Rechte, verändern keine generierten Server-Dateien und sehen nur die Zwischenformate, die sie ausdrücklich angefordert haben.

### Vier Arten

| Art | Läuft | Erhält | Liefert | Beispiele |
| --- | --- | --- | --- | --- |
| Analyse | Nach dem Schreiben der Gesamtdatei | Aufgelösten Syntaxbaum, auf Anforderung Bericht und bereinigtes Profil | Diagnosen | Namenskonventionen, `pii` für Felder wie `email` erzwingen, `t.scan()` ganz verbieten, Hausregeln für Kostenbudgets |
| Generator | Nach dem API-Manifest | Ausschließlich das öffentliche API-Manifest | Dateien in einem eigenen Ausgabeordner | SDK für Python, Kotlin oder Swift, OpenAPI-Beschreibung, Methodendokumentation |
| Quellerweiterung | Zwischen den beiden Auflösungsdurchgängen | Deklarationskatalog der handgeschriebenen Quellen und eigene Konfiguration | Mesa-Quelltext | Historientabellen mit passender `proc`, Standardabfragen je Tabelle, Löschhilfen für `pii`-Felder |
| Regelpaket | Beim Laden der Regeln | Nichts, reine Daten | Umschreibregeln im Format von `rules/*.toml` | Fachspezifische Vereinfachungen |

Analyse- und Generator-Plugins arbeiten wie die Plugins von `protoc`: Der Host übergibt eine vollständige Anfrage und erhält eine vollständige Antwort. Regeln aus einem Regelpaket starten als `proposed` und durchlaufen den Regelprüfer wie jede andere Regel. Der Release-Build verwendet sie erst ab `tested`.

### Was ein Plugin nie darf

- **Keine Freigaben.** Erzeugter Quelltext darf weder `role`, `policy` noch `@export` enthalten. Einträge in `project.expose`, `[inspect]` oder `[features]` kann ein Plugin ebenfalls nicht setzen. Eine erzeugte `query` oder `proc` wird erst über eine handgeschriebene, freigegebene Operation erreichbar.
- **Keine Eingriffe in fremden Code.** Ein Plugin kann bestehende Abfragen und Transaktionen nicht verändern. Wenn eine Transaktion eine erzeugte `proc` aufrufen soll, steht dieser Aufruf sichtbar im handgeschriebenen Quelltext.
- **Keine Daten.** Plugins laufen ohne Zugriff auf die Datenbank, Sitzungen, Schlüssel, Netzwerk, Uhr und Zufall. Ein Analyse-Plugin erhält das bereinigte Profil nur, wenn es dieses anfordert und das Projekt die Anforderung erlaubt.
- **Keine fremden Pfade.** Ein Generator gibt Dateien als Liste zurück. Der Host schreibt sie in den konfigurierten Ausgabeordner. Absolute Pfade, `..` und Verweise aus dem Ordner hinaus führen zum Abbruch.
- **Keine Ketten.** Quellerweiterungen sehen nur den Deklarationskatalog der handgeschriebenen Quellen, nicht die Ausgabe anderer Plugins. Die Reihenfolge der Plugins hat deshalb keinen Einfluss auf das Ergebnis.

### Ausführung in einer Sandbox

Plugins sind WebAssembly-Komponenten mit einer in WIT beschriebenen Schnittstelle. Der Host bettet `wasmtime` ein. Er stellt keine WASI-Schnittstellen für Dateisystem, Netzwerk, Uhr oder Zufall bereit. Eingaben gehen als Werte hinein, Ergebnisse kommen als Werte zurück.

Für die Begrenzung der Laufzeit verwendet der Host Fuel statt Epochen. Fuel kostet mehr Rechenzeit, bricht aber bei gleicher Eingabe immer an derselben Stelle ab. Damit bleibt der Build reproduzierbar. Zusätzlich gilt eine Speichergrenze pro Plugin. Plugins können in jeder Sprache entstehen, die WebAssembly-Komponenten erzeugt. Für Rust gibt es die Crate `mesa-plugin-sdk`.

Native Programme nach dem Vorbild von `protoc`, die eine Anfrage über die Standardeingabe lesen, sind als Ausnahme für lokale Entwicklungswerkzeuge zulässig. Sie laufen ohne Sandbox. Der Bericht kennzeichnet sie. Ein Release-Build lehnt sie ab, solange die Projektdatei nicht ausdrücklich `allow_native = true` setzt.

```wit
package mesa:plugin@1.0.0;

interface types {
  enum level { hint, warning, error }
  record location { file: string, line: u32, column: u32 }
  record diagnostic {
    level: level,
    code: string,
    message: string,
    at: option<location>,
    suggestion: option<string>,
  }
  record output-file { path: string, contents: list<u8> }
  record source-file { name: string, text: string }
}

world analysis {
  use types.{diagnostic};
  export check: func(resolved: string, config: string) -> list<diagnostic>;
}

world generator {
  use types.{diagnostic, output-file};
  export generate: func(manifest: string, config: string)
    -> result<list<output-file>, list<diagnostic>>;
}

world source {
  use types.{diagnostic, source-file};
  export expand: func(catalog: string, config: string)
    -> result<list<source-file>, list<diagnostic>>;
}
```

Die Zeichenketten `resolved`, `catalog` und `manifest` enthalten die versionierten JSON-Fassungen der jeweiligen Zwischenformate. `config` ist der Konfigurationsblock des Plugins aus `mesa.toml`. Diagnosen haben dasselbe Format wie `mesa check --json`.

### Einbindung im Projekt

```toml
[plugins.naming]
kind   = "analysis"
path   = "werkzeuge/mesa-naming-0.2.wasm"
sha256 = "9b1e…"
config = { table_case = "snake", require_pii = ["email", "name", "phone"] }

[plugins.python]
kind    = "generator"
path    = "../werkzeuge/mesa-sdk-python-0.4.wasm"
sha256  = "41d0…"
out_dir = "../generated/python"

[plugins.history]
kind      = "source"
path      = "werkzeuge/mesa-history-0.1.wasm"
sha256    = "c7aa…"
namespace = "audit"
config    = { tables = ["shop.orders.orders"] }
limits    = { fuel = 2_000_000_000, memory_mb = 256 }
```

- `path` gilt wie alle Pfade relativ zur `mesa.toml`. Mesa lädt keine Plugins selbst herunter.
- `sha256` ist Pflicht. Eine abweichende Datei bricht den Build ab.
- `namespace` legt bei Quellerweiterungen den Basis-Namespace fest. Erzeugte Objekte erhalten die Modul-ID `plugin.history`. Kollisionen mit handgeschriebenen Namen sind gewöhnliche Namenskonflikte mit beiden Fundstellen.
- Das Projekt kann die Stufe einzelner Diagnosecodes anpassen, etwa `levels = { "naming/case" = "warning" }`. `mesa build --deny-warnings` behandelt in der CI alle Warnungen als Fehler.

### Quellerweiterung am Beispiel

Das Plugin `history` erzeugt für jede konfigurierte Tabelle eine Historientabelle und eine `proc`, die den aktuellen Stand festhält. Quellerweiterungen schreiben vollständige Namen wie in der [Gesamtdatei](#8-aufgelöste-gesamtdatei) und brauchen deshalb keine Importe.

```mesa
// Erzeugt von Plugin history 0.1 · Eingabe shop.orders.orders
table audit.orders_history {
  id:       u64 key
  order_id: Id<shop.orders.orders>
  changed:  timestamp
  total:    decimal(12,2)
  index by_order(order_id, changed)
}

proc audit.record_orders(order: Id<shop.orders.orders>) {
  let o = shop.orders.orders.get(order) else abort NotFound
  audit.orders_history.insert { id: auto, order_id: order, changed: now(), total: o.total }
}
```

Das Plugin übernimmt nur Felder ohne `pii`. Die Notiz fehlt deshalb in der Historie. Die erzeugte Tabelle erhält keine Rechte. Eine `proc` läuft mit den Rechten des ursprünglichen Aufrufers. Wenn eine Versandtransaktion `audit.record_orders(id)` aufruft, braucht die Rolle eine handgeschriebene `insert`-Regel auf `audit.orders_history`. Erzeugter Code durchläuft Typprüfung, Rechteprüfung, Gruppenprüfung und Verifikation wie handgeschriebener Code. Er erscheint in der Gesamtdatei mit `@origin(module = "plugin.history", …)`.

#### Auflösung in zwei Durchgängen

Eine handgeschriebene Transaktion ruft `audit.record_orders(id)` auf, obwohl diese `proc` erst durch das Plugin entsteht. Deshalb löst der Build in zwei Durchgängen auf.

1. **Deklarationen sammeln.** Der Build liest die handgeschriebenen Quellen und sammelt Tabellen, Typen, Rollen und Signaturen. Bezüge in Namespaces, die in `mesa.toml` einer Quellerweiterung gehören, im Beispiel `audit`, bleiben offen. Körper werden noch nicht typgeprüft.
2. **Plugins ausführen.** Jede Quellerweiterung erhält diesen Deklarationskatalog und ihre Konfiguration und liefert Quelltext.
3. **Gemeinsam auflösen.** Handgeschriebene und erzeugte Quellen durchlaufen zusammen die normale Auflösung und Typprüfung. Ein offener Bezug, den kein Plugin erfüllt, ist ein gewöhnlicher Namensfehler mit Verweis auf das zuständige Plugin.

Ein Namespace, der einer Quellerweiterung gehört, darf keine handgeschriebenen Deklarationen enthalten. Er gehört damit vollständig dem Plugin und ist im Review über `mesa.lock` sichtbar.

### Sperrdatei und Review

`mesa.lock` hält je Plugin die Prüfsumme der Komponente und die Prüfsumme jeder Ausgabe fest. Ändert eine neue Plugin-Version oder eine geänderte Quelle die erzeugten Mesa-Dateien, hält `mesa build --locked` an. `mesa plugins update` übernimmt die neue Ausgabe, und der Diff der Gesamtdatei zeigt die Änderung im Pull Request. Erzeugte Geschäftslogik geht damit nicht ungesehen in einen Release.

### Versionen und Kompatibilität

- Die Schnittstelle trägt die Version `mesa:plugin@1`. Gesamtdatei, Katalog und API-Manifest haben eigene Formatversionen. Ein Plugin nennt die unterstützten Bereiche. Bei einer Abweichung lehnt der Host das Plugin mit einer klaren Diagnose ab.
- `mesa plugins check` führt jedes eingebundene Plugin auf einem Prüfkorpus von Beispielprojekten aus. Dazu gehören auch absichtlich ungültige Eingaben.

### Laufzeiterweiterungen

Implementierungen der Traits `Store`, `Transport` und `IndexFormat` aus fremden Crates sind keine Plugins im obigen Sinn. Ein Projekt nennt sie unter `[extensions]` mit fester Version. Der Build bindet sie über die normale Abhängigkeitsverwaltung von Cargo statisch in den Server ein. Sie müssen die Konformitätstests ihres Traits bestehen, gehören für dieses Projekt zur vertrauenswürdigen Basis und folgen den Regeln des [schlanken Server-Builds](#10-schlanker-server-build).

Dynamisch geladene Bibliotheken sind ausgeschlossen. Sie würden eine stabile Binärschnittstelle erfordern, die Optimierung über das ganze Programm verhindern und die Prüfung des ausgelieferten Funktionsumfangs aushebeln. Benutzerdefinierte Skalarfunktionen in Abfragen bleiben eine offene Entscheidung. Sie bräuchten eine Semantik in allen vier Fassungen und eine SQL-Entsprechung.

### Vertrauensgrenze

Plugin-Host, Sandbox, Eingabefilter und die Prüfung der Plugin-Ausgaben gehören zur vertrauenswürdigen Basis. Die Plugins selbst gehören nicht dazu. Erzeugter Mesa-Code wird wie handgeschriebener Code geprüft. Seine fachliche Richtigkeit sichert das Review über `mesa.lock`. Erzeugte SDKs sind wie die eingebauten eine Entwicklungshilfe. Der Server prüft jeden Aufruf selbst.

### Abnahmetests

| Versuch | Gefordertes Ergebnis |
| --- | --- |
| Eine Quellerweiterung liefert `policy`, `role` oder `@export`. | Buildfehler mit Plugin, Datei und Zeile |
| Ein Generator gibt `../server/src/lib.rs` als Pfad zurück. | Abbruch, keine Datei geschrieben |
| Ein Plugin läuft in eine Endlosschleife. | Abbruch nach Fuel-Grenze mit Diagnose. Der Abbruch erfolgt bei jedem Lauf an derselben Stelle. |
| Die Plugin-Datei passt nicht zu `sha256`. | Abbruch vor dem Laden |
| Neue Plugin-Ausgabe unter `--locked` | Abbruch mit Verweis auf `mesa plugins update` |
| Ein Generator erhält seine Eingabe. | Sie enthält weder private Abfragekörper noch Zugriffsregeln. |
| Dieselbe Eingabe zweimal | Byteweise identische Ausgabe |
| Eine handgeschriebene `txn` ruft eine erzeugte `proc` auf. | Der erste Durchgang lässt den Bezug offen, der zweite löst ihn auf. Fehlt die `proc`, Namensfehler mit Verweis auf das Plugin. |

## 24. Erweiterungspunkte

Die folgenden elf Erweiterungspunkte legen fest, welche Schnittstellen und Nachweise eine Änderung betrifft. Bei Sichten und Rechten durchlaufen Erweiterungen zusätzlich die Zugriffs- und Änderungstests. Sie betreffen den Compiler selbst. Erweiterungen, die ein Projekt ohne Änderung am Compiler einbindet, beschreibt die [Plugin-Schnittstelle](#23-plugin-schnittstelle).

| Was neu dazukommt | Wo es andockt | Was dafür zu liefern ist | Aufnahmebedingung |
| --- | --- | --- | --- |
| Umschreibregel | `rules/*.toml` | linke und rechte Seite, Nebenbedingungen, bei `guard_safe` ein Lean-Satz | Regelprüfer hebt sie auf `tested`, mit `guard_safe` nur als `proved` |
| Kostenmodell | Trait `CostModel` | Kostenfunktion pro Operator, Versionsnummer | Planqualität im Workload nicht schlechter, Bericht nennt die Version |
| Größenschranke oder Analyse | Analyse-Pass | neue Fakten im Fakten-Schema | Schranke auf Zufallsdaten nie verletzt |
| Physischer Operator | P-IR | Vorlage im Codegenerator, Implementierung im Interpreter, Lean-Semantik für den Guard-Prüfer (N3), Kostenfunktion, mindestens eine Regel, die ihn erzeugt | Differentialtests grün, messbarer Gewinn in mindestens einer Abfrage |
| Indexformat | Trait `IndexFormat` | Fähigkeiten, Kosten, Vorlagen für Lesen und Pflegen | Konformitätstests, Pflege nach Zufallsschreibfolgen korrekt |
| Storage-Backend | Trait `Store` | Implementierung | Konformitäts- und Absturztests |
| Frontend | L-IR | Übersetzer in L-IR | Differentialtests gegen eine Referenz der Quellsprache |
| SDK-Zielsprache | Öffentliches API-Manifest | Typabbildung, Client-Methoden, Kodierer, Dekodierer und Transportadapter | Gemeinsame Protokolltests, Typfehler bei ungültigen Signaturen, keine internen Methoden |
| Codegenerator-Ziel | P-IR | Vorlagen für das Ziel (C, WebAssembly, JIT) | Differentialtests gegen den Interpreter |
| Sprachbaustein | Grammatik, Typregel, L-IR | Semantik in allen vier Fassungen einschließlich Lean, mindestens eine Absenkung nach P-IR | SQL-Entsprechung vorhanden, N1 und N2 bleiben bewiesen, Äquivalenzprüfung bleibt für ihn machbar, menschliche Freigabe |
| Transport | Trait Transport | Verbindungsaufbau, Senden und Empfangen von Rahmen | Konformitätstests des Protokolls, Differentialtests über den Transport |

Die Reihenfolge der Tabelle ist die Reihenfolge der Kosten: Eine Regel ist eine Datei, ein Sprachbaustein berührt die vertrauenswürdige Basis. Im Zweifel wird eine Erkenntnis so weit oben wie möglich eingebaut.

### Der Weg einer neuen Erkenntnis

1. **Notiz** in `research/` anlegen: Quelle, Kernaussage, welche Abfragen des Workloads profitieren sollten und um wie viel.
2. **Hypothese** als messbare Aussage formulieren, etwa „Abfrage Q17 fällt von O(N²) auf O(N^1,5)“.
3. **Experiment** hinter einem Schalter `experimental-<name>` bauen. Der Hauptzweig bleibt unberührt, die Verifikation läuft trotzdem.
4. **Entscheiden** anhand von Bericht und Benchmark: aufnehmen, verwerfen oder zurückstellen. Die Entscheidung wird mit Begründung als Entscheidungsprotokoll in `adr/` abgelegt, auch wenn sie negativ ausfällt.
5. **Aufnehmen** heißt: Schalter entfernen, Spezifikation und Konformitätstests ergänzen, Versionsnummer des betroffenen Formats erhöhen.

### Was die Flexibilität technisch trägt

- **Versionierte Formate.** L-IR, P-IR, Regelformat, Fakten-Schema und Berichtsformat tragen eine Versionsnummer. Änderungen sind entweder abwärtskompatibel oder kommen mit einem Übersetzer von der alten Fassung.
- **Konformitätstests als Vertrag.** Jede Schnittstelle hat eine Testsammlung, die unabhängig von der Implementierung ist. Wer sie besteht, ist kompatibel.
- **Regeln und Kosten als Daten.** Die zwei Stellen, an denen am häufigsten Neues entsteht, lassen sich ändern, ohne den Compiler neu zu bauen.
- **Der Workload als Maßstab.** Jede Änderung wird an denselben Abfragen gemessen. Neue Anwendungsfälle erweitern den Workload und werden damit dauerhaft mitgeprüft.
- **Kein Wissen im Code versteckt.** Entscheidungen stehen in `adr/`, Begründungen für Regeln in der Regeldatei, Annahmen des Kostenmodells in dessen Dokumentation.

### Bereits absehbare Kandidaten

| Erkenntnis | Dockt an als | Eingeplant in |
| --- | --- | --- |
| Worst-case-optimale Joins | Operator `GenericJoin`, Indexformat Trie | Phase 5 |
| Aggregat-Pushdown über Semiringe (FAQ) | Regelgruppe | Phase 3, erweitert in 5 |
| Größenschranken aus Gradfolgen und ℓp-Normen | Analyse | nach Phase 4 |
| Inkrementelle Pflege über Z-Mengen (DBSP) | Operatoren `ViewRead`, `ViewMaintain`, Regelgruppe, Satz N14 auf Basis der Lean-Formalisierung von DBSP | Phase 6 |
| Gelernte Kostenmodelle | `CostModel` | nach Phase 4 |
| Gelernte Indizes | `IndexFormat` | offen |
| Speicherformate nach Art von Tensor-Compilern | `IndexFormat` und Vorlagen | offen |
| Vektorsuche für Retrieval | Indexformat und Sprachbaustein | offen, braucht Semantik für Näherungsergebnisse |

## 25. KI-Integration

Agenten dürfen Optimierungen vorschlagen. Freigaberegeln und Tests legen fest, welche Änderungen übernommen werden können.

### Aufgabenteilung

| Aufgabe | Agent darf | Freigabe durch |
| --- | --- | --- |
| Abfragen in Mesa oder SQL schreiben | frei | Typprüfer und Tests der Anwendung |
| Indizes vorschlagen | frei | Benchmark zeigt Gewinn, Schreibkosten im Bericht |
| Planvarianten und `pinned`-Pläne ausprobieren | frei | Prüfebene 3 und 4 |
| Neue Umschreibregel vorschlagen | als `proposed` | Regelprüfer hebt auf `tested` oder `smt` |
| Lean-Beweise schreiben oder reparieren | frei | Lean-Kernel, CI ohne `sorry` und nur mit zugelassenen Axiomen |
| Lean-Semantik oder Aussagen in `Mesa/Statements.lean` ändern | als Entwurf | Mensch, mit Diff der Aussagen und des Berichts |
| Kostenmodell kalibrieren | frei | Benchmarks, neue Modellversion |
| Migration entwerfen | frei | Migrationstest gegen Neuaufbau |
| Neuen Sprachbaustein oder Operator bauen | als Entwurf | Mensch, nach Aufnahmebedingungen |
| Prüfer, Semantik, Storage, Vorlagen, Rollen oder Exporte ändern | als Entwurf | Mensch, mit Review der betroffenen Datenflüsse |
| Analyse- oder Generator-Plugin schreiben | frei | `mesa plugins check`, Mensch bei Aufnahme in `mesa.toml` |
| Plugin einbinden, aktualisieren oder `mesa.lock` erneuern | als Entwurf | Mensch, mit Diff der Gesamtdatei |
| Bausteine über `[features]` erzwingen oder ausschließen | als Entwurf | Mensch, mit Funktionsbericht |
| Gateways, `@admin`-Operationen, `auto sequential` oder das Entfernen von `pii` | als Entwurf | Mensch, mit Diff von Zugriffsbericht und Gesamtdatei |
| Prüfschwellen senken, Tests abschalten, `sorry` oder weitere Axiome zulassen | nie | – |

### Die vertrauenswürdige Basis

Quellauflösung, Typprüfer, Referenzinterpreter, Regelprüfer, Codegenerator, Storage, Sitzungszuordnung und Durchsetzung der Zugriffsrechte bilden die vertrauenswürdige Basis. Mit Live-Sichten gehören dazu auch die Auswahl der Empfänger und die öffentliche Projektion. Mit 0.8 kommen Formatierer und Parser der Gesamtdatei, die Auswahl der Laufzeitbausteine sowie Plugin-Host und Sandbox hinzu. Mit 0.9 kommen Guard-Prüfer, Bindungsprüfung der Gateways, das Laden der Identitätsdatei sowie Schlüsselspeicher und Feldverschlüsselung hinzu. Mit 0.11 kommen Lean-Kernel, Lean-Compiler und Laufzeit, die Aussagen der Lean-Spezifikation und die Schnittstelle zwischen `mesa-guard` und dem übersetzten Lean-Prüfer hinzu. Die Lean-Beweise selbst gehören nicht dazu, der Kernel prüft sie. Jedes Gateway gehört für die Rollen, die es binden darf, ebenfalls dazu. Die Plugins selbst gehören nicht dazu. Änderungen brauchen menschliche Prüfung. Tests allein können Fehler in diesen Komponenten oder im Optimierer nicht ausschließen.

### Der Arbeitszyklus eines Agenten

1. `mesa check --json` liefert Diagnosen mit Ort, Ursache und Korrekturvorschlag in maschinenlesbarer Form.
2. `mesa resolve --json` liefert das ganze Projekt als einen aufgelösten Syntaxbaum. Der Agent muss Module, Aliase und Vorlagen nicht selbst auflösen.
3. `mesa explain <abfrage> --json` liefert L-IR, gewählten Plan, verworfene Alternativen mit Kosten und den Bericht.
4. Der Agent ändert Abfrage, Schema oder Regelvorschlag in den Quelldateien, nie in der Gesamtdatei.
5. `mesa verify` und `mesa bench` entscheiden. Nur was beide besteht, wird als Änderung vorgeschlagen.
6. Der Vergleich der Berichte und der Diff der Gesamtdatei vor und nach der Änderung sind die Begründung im Pull Request.

### Warum Mesa für Sprachmodelle geeignet ist

- Ein kleines, dokumentiertes Sprachfragment erlaubt gezielte Vorschläge mit konkreten Diagnosen.
- Fehler in Typen, Referenzen und Feldfreigaben lassen sich bereits beim Kompilieren erkennen. Fehler zur Laufzeit bleiben Teil der Tests.
- Automatische Vorschläge erhalten einen Bericht über Planänderungen, betroffene Sichten, Empfänger und Prüfstatus. Eine Erweiterung der Sichtbarkeit verlangt eine eigene Freigabe.
- Beweise lassen sich von Agenten schreiben, weil der Lean-Kernel jeden Vorschlag eindeutig annimmt oder ablehnt. Die Aussagen bleiben in Menschenhand.

### Suche nach neuen Regeln

Ein eigener, nachts laufender Auftrag lässt einen Agenten auf Abfragen mit schlechtem Verhältnis von gemessener zu theoretisch möglicher Laufzeit los. Er schlägt Regeln vor, der Regelprüfer filtert, die Benchmarks bewerten. Was übrig bleibt, landet als Vorschlag mit Beleg bei einem Menschen.

# Teil VII · Umsetzung

## 26. Repo-Struktur, Tooling und Abhängigkeiten

Das folgende Layout beschreibt den Compiler selbst. Anwendungsprojekte wählen ihre eigene Dateistruktur über `mesa.toml`. Der Compiler ist ein Cargo-Workspace, in dem jede Schicht eine eigene Crate ist.

```
mesa/
  spec/            project.md, grammar.ebnf, semantics.md, resolved.md, features.md,
                   access.md, identity.md, values.md, privacy.md, protocol.md,
                   watch.md, plugin.md, plugin.wit
  spec/lean/       Lake-Projekt: Semantik (Mesa/Spec), Aussagen (Mesa/Statements.lean),
                   Beweise (Mesa/Proofs), Regelsätze (Mesa/Rules)
  adr/             Entscheidungsprotokolle
  research/        Notizen zu neuen Erkenntnissen und Experimenten
  rules/           Umschreibregeln als TOML, mit Prüfstatus
  workload/        Referenzschema, 25 Abfragen, Datengenerator
  crates/
    mesa-project/    TOML, Dateiauswahl, Modulgraph und Aliase
    mesa-syntax/     Lexer, Parser, Diagnosen
    mesa-resolve/    Aufgelöster Syntaxbaum, Formatierer, Wiedereinlesen und JSON-Form der Gesamtdatei
    mesa-types/      Typprüfer, Schema-Katalog, Verträge und konkrete Typbindungen
    mesa-lir/        L-IR, Eigenschaften, JSON-Format
    mesa-ref/        Referenzinterpreter auf L-IR
    mesa-sql/        SQL-Frontend und L-IR-nach-SQL
    mesa-analysis/   Hypergraph-Klassen, Schranken, Wertebereiche
    mesa-opt/        E-Graph, Regellader, Kostenmodell, Extraktion
    mesa-pir/        P-IR, JSON-Format
    mesa-interp/     P-IR-Interpreter
    mesa-inspect/    Katalog, Bindung und linearer SQL-Leseinterpreter
    mesa-ui/         Optionaler lokaler Tabellenbrowser und Sitzungsanbindung
    mesa-codegen/    Serverseitige Rust-Ausgabe und Bausteinauswahl
    mesa-sdk/        SDK-Erzeugung aus dem öffentlichen Manifest für Rust und TypeScript
    mesa-store/      Store-Trait, SnapshotProvider, Backends, Kodierung
    mesa-backup/     Manifest, Sicherungsziele, Prüfung und isolierter Restore
    mesa-proto/      API-Manifest, Rahmen, Handshake, optionale Abo-Nachrichten
    mesa-runtime/    Identitäten, Autorisierung, Transaktionen, optionale Abo-Verteilung
    mesa-replica/    Optionaler Ausbau mit Gruppen, Log, Wiederanlauf und Raft-Anbindung
    mesa-server/     Serverrahmen: Verbindungen, Sprungtabelle, Leser und Schreiber
    mesa-client/     Verbindung, Bündelung, Wiederholung, Cache pro Abonnement
    mesa-guard/      Guard-Prüfer für Zugriffsfilter, unabhängig vom Optimierer, bindet die bewiesene
                     Lean-Fassung ein, mit Rust-Zwilling zum Vergleich
    mesa-keys/       Subjektschlüssel, Feldverschlüsselung, HMAC-Indizes, Löschliste
    mesa-maint/      Wartungsprogramm für migrate und load --offline
    mesa-verify/     Regelprüfer, Zertifikatsprüfer, Äquivalenzprüfung, Differentialtests
    mesa-spec/       Ausführbare Lean-Semantik als Testorakel, Lean-Aussagen aus rules/*.toml
    mesa-report/     Bericht, Vergleich
    mesa-plugin/     Plugin-Host, Sandbox, Eingabefilter, Ausgabeprüfung, Sperrdatei
    mesa-plugin-sdk/ Hilfen für Plugins in Rust
    mesa-cli/        Befehle
  tests/           Konformitätstests je Schnittstelle, Regressionsfälle
  benches/         Benchmarks gegen SQLite und PostgreSQL
```

Zur vertrauenswürdigen Basis zählen auch die sicherheitsrelevanten Teile von `mesa-project`, `mesa-resolve`, `mesa-runtime`, `mesa-proto`, `mesa-server`, `mesa-backup`, `mesa-plugin`, `mesa-guard`, `mesa-keys` und `mesa-client`. Dazu kommen die Aussagen in `spec/lean/` und die Schnittstelle von `mesa-guard` zum übersetzten Lean-Prüfer. Bei aktivierter Inspektion gehören auch `mesa-inspect` und die Sitzungsanbindung in `mesa-ui` zur vertrauenswürdigen Basis. Änderungen an Rechten, Ausgabefeldern und Empfängerzuordnung erscheinen im Review.

### Befehle

| Befehl | Zweck |
| --- | --- |
| `mesa modules` | Quellen, importierte Symbole, Namespaces und Freigaben anzeigen |
| `mesa check` | Projekt, Syntax, Imports und Typen prüfen, Diagnosen als Text oder JSON |
| `mesa explain <methode> --calls` | Aufrufgraph, Rollen, Effekte, Abhängigkeiten und transitive Kosten anzeigen |
| `mesa check --replication` | Namespace-Regeln auflösen und unzulässige Gruppenübergänge melden |
| `mesa expand <methode>` | Spezialisierte Abfrage, Quellorte, aufgelöste Typen, Rolle und zugehörige Vorlage ausgeben |
| `mesa resolve` | Aufgelöste Gesamtdatei schreiben, mit `--json` als Syntaxbaum |
| `mesa resolve --only <objekt>` | Ein Objekt mit allem, was es transitiv benötigt, als eigenständig prüfbaren Auszug ausgeben |
| `mesa check --resolved <datei>` | Eine Gesamtdatei wie ein Projekt mit einem Modul prüfen und die Hashes mit dem Quellbau vergleichen |
| `mesa features` | Enthaltene und weggelassene Laufzeitbausteine mit Auslöser anzeigen, mit `--verify` gegen die Cargo-Features prüfen |
| `mesa plugins list` | Eingebundene Plugins mit Art, Version, Prüfsumme und angeforderten Eingaben anzeigen |
| `mesa plugins check` | Plugins auf dem Prüfkorpus ausführen und Schnittstellenversionen prüfen |
| `mesa plugins update` | Neue Plugin-Ausgaben nach Review in `mesa.lock` übernehmen |
| `mesa build` | Pläne, Server, öffentliches Manifest, konfigurierte SDKs, Kurzverifikation und Bericht erzeugen |
| `mesa build --check-sdk` | Abweichungen zwischen vorhandenen und frisch berechneten SDK-Dateien melden, ohne sie zu überschreiben |
| `mesa build --locked` | Abbrechen, wenn Plugins andere Ausgaben liefern als in `mesa.lock` festgehalten |
| `mesa explain <abfrage>` | L-IR, Plan, Alternativen, Kosten |
| `mesa explain <txn> --impact` | Betroffene Indizes, Schreibprüfungen, Sichten, Empfänger und Arbeitsaufwand |
| `mesa check --access` | Rollen, erreichbare Methoden, gelesene und nach außen sichtbare Felder |
| `mesa verify --watch` | Zustandsvergleich je Rolle, Abbrüche, Überlast und Wiederaufbau ab Phase 2b |
| `mesa verify` | Alle Prüfebenen in voller Länge, einschließlich `lake build` und `mesa-spec` |
| `mesa bench` | Benchmarks, Vergleich mit Ausgangswerten |
| `mesa report diff <a> <b>` | Unterschiede zweier Berichte |
| `mesa rules check` | Regelprüfer über alle oder einzelne Regeln |
| `mesa proofs` | Lean-Sätze mit Status, Axiomen, Brücke und Zuordnung zu Regeln und Berichtsaussagen anzeigen |
| `mesa check --backup` | Abdeckung der Speichergruppen und Gültigkeit der Sicherungsregeln prüfen |
| `mesa backup create --group <gruppe>` | Vollständigen Stand einer Umgebung sichern und Kennung zurückgeben |
| `mesa backup verify --id <kennung>` | Abgelegte Kopie und authentifiziertes Manifest prüfen |
| `mesa restore --id <kennung> --into <pfad>` | Vollständigen Stand in einem isolierten, leeren Ziel wiederherstellen |
| `mesa migrate --plan` | Auswirkungen auf Datei, API, Regelversion und bestehende Clients anzeigen |
| `mesa migrate` | Migrationsplan testen und ausführen |
| `mesa ui` | Den freigegebenen lokalen Tabellenbrowser mit Strukturansicht und SQL-Editor öffnen |
| `mesa run <abfrage>` | Eine benannte Operation im lokalen Entwicklungsmodus mit ihren Zugriffsregeln ausführen |
| `mesa serve` | Datenbankdatei öffnen, Identitäten binden und Anwendungsaufrufe bedienen |
| `mesa identities check` | Identitätsdatei gegen den Katalog prüfen |
| `mesa identities reload` | Geänderte Identitätsdatei übernehmen und betroffene Sitzungen erneuern |
| `mesa load --op <operation> --file <datei>` | Typisierte Daten über eine `@admin`-Operation abschnittsweise und wiederaufsetzbar importieren |
| `mesa load --offline` | Bei gestopptem Server über das Wartungsprogramm importieren |
| `mesa erase --subject <tabelle>:<id>` | Schlüssel eines Subjekts vernichten, ab Phase 2e |
| `mesa profile export` | Ausschließlich freigegebene, bereinigte Statistiken ausgeben |

### Abhängigkeiten

Die Auswahl ist vorläufig. Versionen und Pflegezustand werden in Phase 0 geprüft und festgeschrieben.

| Zweck | Bibliothek | Ersatz, falls sie nicht trägt |
| --- | --- | --- |
| Implementierungssprache | Rust, stabiler Kanal | – |
| SQL-Parser | `sqlparser` | eigener Parser für die Teilmenge |
| E-Graph | `egg` | `egglog` |
| Storage | LMDB über `heed` | `redb` (reines Rust) |
| Lineare und ganzzahlige Programme | `good_lp` mit HiGHS | CBC |
| SMT | Z3 über `z3` | cvc5 |
| Beweisassistent | Lean 4 mit Lake und Mathlib, Stände festgeschrieben | Rocq (vormals Coq) |
| Eigenschaftstests | `proptest` | `quickcheck` |
| Benchmarks | `criterion` | `divan` |
| Referenzdatenbank | SQLite über `rusqlite` | DuckDB für Aggregationen |
| Fuzzing | `cargo-fuzz` | AFL |
| WebAssembly-Host für Plugins | `wasmtime` mit Komponentenmodell | native Plugins über Standardein- und -ausgabe |
| Größenanalyse der Server-Datei | `cargo-bloat` | `nm` und eigene Auswertung der Symbole |
| Authentifizierte Verschlüsselung und HMAC | RustCrypto `aes-gcm` und `hmac` | `ring` |

## 27. Bauphasen

Der erste nutzbare Kern bleibt Phase 2. Seit 0.9 enthält sie nur, was für die Messung und einen sicheren Betrieb nötig ist. Werkzeuge, die erst nach bestandener Messung nützen, stehen in Phase 2a. Die Ausbaustufen 2a bis 2e sind optional und beginnen erst nach bestandenem Go/No-Go. Die ursprünglichen Zeitschätzungen gelten als Orientierung für die bisherigen Aufgaben. Für ein kleines Team sind sie für Phase 0 bis 2 eher zu knapp. Realistischer sind mehrere Monate bis etwa ein Jahr, was eine erste Messung in Phase 0 umso wichtiger macht. Für die generischen Vorlagen, das Modulsystem, die Rechteprüfungen, Wiederholungen, Backup, TypeScript-SDK, Tabellenbrowser, Live-Funktionen, Gesamtdatei, Bausteinauswahl, Plugins und Lean-Nachweise gibt es noch keine belastbare Schätzung. Phase 2b ist ein optionaler Versuch nach dem Leistungstest. Sie kann unabhängig vom allgemeinen Optimierer durchgeführt werden.

### Vorgehen am Beispielprojekt Tafel

Seit 0.13 bestimmt ein Beispielprojekt die Reihenfolge. Tafel ist ein Ticketboard nach dem Vorbild von Trello, das wir selbst benutzen wollen. Das [Projektkonzept Tafel](Tafel-Projektkonzept.md) beschreibt Rollen, Schema und Operationen in Mesa-Syntax. Mesa wird so lange weiterentwickelt, bis Tafel vollständig darauf läuft.

Die Phasen weiter unten beschreiben, **was** gebaut wird. Die Meilensteine von Tafel bestimmen, **in welcher Reihenfolge**. Jeder Meilenstein ist ein dünner Durchstich durch alle Schichten, von Parser und Typprüfung über L-IR und Referenz bis zu Codegenerator und Server, jeweils nur so weit, wie Tafel es braucht.

| Meilenstein | Tafel kann danach | Aus den Phasen |
| --- | --- | --- |
| M0 Vorbereitung | – | Phase 0 ohne Leistungsmessung, Lean-Probesatz N4 |
| M1 Lesen | Ein Kommandozeilenwerkzeug zeigt Boards, Listen und Karten. | Phase 1 für Schema, Rollen und Leseabfragen |
| M2 Schreiben | Karten anlegen, verschieben mit WIP-Limit, kommentieren | Phase 2: Schreibpfad, Vorgangs-ID, LMDB, Socket, generierter Server und Rust-Client |
| M3 Team und Web | Web-Frontend, Rollen je Board, Eingang, Agenten | Phase 2 und 2a: Gateways, Identitätsdatei, Guard-Prüfer, TypeScript-SDK |
| M4 Live | Board, Kommentare, Verlauf und Eingang aktualisieren sich sofort. | Phase 2b |
| M5 Alltag | Wir benutzen Tafel selbst. Trello-Import. | Phase 2: Backup, Migrationen, Grenzen, `@admin`; Leistungsmessung aus Phase 0 |
| M6 Später | Statistik, Volltextsuche, Personendaten löschen | Phasen 2d, 2e und 3 |

- **Leitplanke.** Eine Anforderung von Tafel kommt nur in die Sprache, wenn sie die Leitprinzipien erfüllt. Jede bekommt ein Entscheidungsprotokoll in `adr/`. Sonst passt sich Tafel an, nicht Mesa.
- **Leistungsmessung.** Die Go/No-Go-Messung rückt von Phase 0 auf M5 und läuft mit den Abfragen von Tafel statt mit einem künstlichen Workload. Ein früher Probelauf mit handgeschriebenem LMDB-Pfad bleibt sinnvoll, sobald M2 steht.
- **Neue Anforderungen.** Tafel verlangt Dinge, die dieser Bauplan noch nicht vorsieht: Bindungsbedingungen für Rollen, ein `count` vor Phase 3, Mengen-Schreiboperationen in normalen Transaktionen, begrenzte Folgen als Parameter, mehrere Rollen in `@export` und optionale Felder in Indexschlüsseln. Das Projektkonzept führt sie als A1 bis A8.

| Phase | Ergebnis | Dauer (Schätzung) | Abnahmekriterium |
| --- | --- | --- | --- |
| 0 Fundament | Repo, CI, Spezifikation v0, Lean-Projekt in der CI, Referenz-Workload, Go/No-Go-Messung | 2–3 Wochen | Workload läuft auf SQLite, Ausgangswerte festgehalten. Lean-Projekt baut in der CI, Probesatz N4 bewiesen. Handgeschriebener LMDB-Pfad hinter dem Unix-Socket erreicht bei Punkt- und Bereichsabfragen mindestens das Doppelte von PostgreSQL, sonst Neuzuschnitt vor Phase 1. |
| 1 Sprache | Typen einschließlich `Id<T>` und `enum`, Wertsemantik, Rollen, Mitgliedschaften, Gateways, Sichten, aufgelöster Syntaxbaum mit JSON-Form, L-IR mit `Guard` und Referenz, Lean-Semantik (N1) mit N2 und N9 | 3–4 Wochen plus Aufwand für die neuen Sprachregeln und die Lean-Sätze | Workload im gemeinsamen SQL-Fragment gleich SQLite auf 10 000 Zufallsdatenbanken, Zugriffstests grün, Überlauf- und Kollationsfälle in Referenz und SQLite gleich, `mesa-spec` gleich Referenzinterpreter auf denselben Zufallsdatenbanken, N2 ohne `sorry` |
| 2 Kompilierter Kern | LMDB, `pinned`, Rollen mit bewiesenem Guard-Prüfer (N3), Gateway und Identitätsdatei, generierter Server, Rust-Client, Wiederholungen, Ergebnis- und Speichergrenzen, Paginierung, `@admin` und `mesa load`, Vollbackup und Restore | 6–8 Wochen zuzüglich der neuen Laufzeitaufgaben | Differentialtests, Negativtests und isolierter Restore unter Schreiblast grün. N3, N4, N8 und N10 bewiesen. Lesehypothese (3× PostgreSQL) getrennt für Punkte und Bereiche, Schreibhypothese (80 % von PostgreSQL) mit 1, 8 und 32 Schreibern prüfen. Go/No-Go. |
| 2a Werkzeuge | TypeScript-SDK, Gesamtdatei als Text mit Wiedereinlesen, automatische Bausteinauswahl | optional, nach bestandenem Go/No-Go | Bau aus Gesamtdatei und Quellen ergibt denselben Katalog. Server ohne `watch` und `inspect` enthält deren Marker nicht. Rust und TypeScript bestehen dieselben Protokolltests. |
| 2b Einfache Live-Sichten | `my_open_orders` mit Client-Cache und begrenzten Puffern | optional, offen | Nach jedem Commit derselbe Zustand wie bei Neuberechnung, korrekte Trennung zweier Kunden und Lastbericht, N7 bewiesen |
| 2c Tabellenbrowser | Lokaler Katalog, lesender SQL-Interpreter, Daten- und Strukturansicht | optional, offen | Identische Ergebnisse bei Klick und Eingabe, geprüfte Rechte und Lastgrenzen, unveränderte Anwendungs-API |
| 2d Plugins | WASM-Host, Analyse- und Generator-Plugins, danach Quellerweiterungen mit zweistufiger Auflösung und `mesa.lock` | optional, nach Phase 2a | Abnahmetests der Plugin-Schnittstelle grün, ein Beispiel-Generator erzeugt ein lauffähiges zweites SDK |
| 2e Personenbezogene Daten | Schlüssel pro Subjekt, Feldverschlüsselung, HMAC-Indizes, `mesa erase`, Löschliste beim Restore | optional, vor dem ersten Produktiveinsatz mit Personendaten | Nach `mesa erase` sind die Felder in Datenbank, Sicherung und Kopie unlesbar. Ein Restore spielt spätere Löschungen ein. Aufschlag pro Feldzugriff gemessen. |
| 3 Optimierer | E-Graph, Regelkatalog v1, Kostenmodell, `auto`, SQL-Frontend, Regelzertifikate, N5 und N6 | 4–6 Wochen | `auto`-Pläne höchstens 10 % langsamer als die besten Handpläne, alle Regeln mindestens `tested`, alle Regeln mit `guard_safe` als `proved`, identische Pläne auf zwei verschiedenen Rechnern, Guard-Prüfer lehnt alle Guard-Mutationen ab |
| 4 Nachweise | Klassifikation, Schranken, ILP-Auswahl, Äquivalenzprüfung, SMT, Lean-Aussagen aus den Regeldateien, N13, Bericht | 4–6 Wochen | Bericht für jede Abfrage, bewiesene Aussagen mit Satz, Commit und Brücke. Mutationen der Regeln und Freigaben werden gegen den bekannten Testkatalog geprüft. |
| 5 Joins und Aggregate | `GenericJoin`, Trie-Index, Aggregat-Pushdown, Planvarianten mit Wächtern, Profil aus der Produktion | 4–8 Wochen | Dreiecksabfrage skaliert gemessen mit N^1,5 statt N², Wächter wählen auf schiefen Daten die schnellere Variante |
| 6 Inkrementelle Sichten | Z-Mengen mit N14, materialisierte Sichten, optional Wiederaufnahme | 6–8 Wochen für die bisherigen Aufgaben | Sicht gleich Neuberechnung nach 1 Mio. zufälligen Änderungen. Wiederaufnahme nur bei gültiger Historie und Berechtigung. |
| 7 Betrieb und Agenten | Migrationen, JSON-Diagnosen, Sprachserver, Agentenzyklus, Regelsuche | laufend ab Phase 3 | Ein Agent fügt ohne Hilfe eine Abfrage samt Index hinzu und liefert einen grünen Pull Request |
| 8 Optional | Prototyp einer eigenen Storage-Engine, weitere Codegenerator-Ziele, N11 und N12 | offen | Für eine Engine sind ein belegter Engpass, ein Vergleich mit bestehenden Backends und bestandene Wiederanlauftests nötig. |

**Betrieb der Sicherungen.** Phase 2 umfasst das lokale Abbild, die geschützte Ablage über ein vorhandenes Sicherungswerkzeug, die Prüfung und eine isolierte Wiederherstellung. Phase 7 automatisiert Alarmierung und Wiederherstellungsproben. Die Zuordnung zu mehreren Speichergruppen folgt mit der Replikation. PITR bleibt ein eigener Ausbau nach Verifikation des vollständigen Änderungsjournals.

**Optionale Ausbaustufen für Replikation.** Zuerst werden die Namespace-Zuordnung und die Gruppenprüfung am Katalog implementiert. Nach einem stabilen lokalen Schreibpfad folgt die asynchrone Lesekopie. Für automatische Hochverfügbarkeit kommt ein eigener Versuch mit Raft und drei Knoten hinzu. Vor dem Produktiveinsatz müssen Ausfall-, Wiederanlauf- und Netztrennungstests aus dem Replikationskapitel bestanden sein. Koordiniertes oder unkoordiniertes Multi-Primary bleibt eine eigene Entscheidung.

### Phase 0: Fundament

- `spec/project.md` mit Dateiauswahl, Modul-IDs, Namespaces und Aliasen festlegen. Das Beispiel mit vier Modulen und zwei konkreten Tabellenbindungen dient als Referenzfall.

- Cargo-Workspace nach der Struktur im Abschnitt Repo-Struktur anlegen, CI mit Tests, Formatierung, Lints.
- `spec/grammar.ebnf` und `spec/semantics.md` in erster Fassung schreiben. Beide sind ab jetzt verbindlich und versioniert.
- Lake-Projekt `spec/lean/` mit festgeschriebenem Lean- und Mathlib-Stand in der CI, Prüfung auf `sorry` und Axiome. Als Probe Satz N4 für die Schlüsselkodierung beweisen. Er hängt nicht von der Sprache ab und zeigt früh, wie schnell das Team mit Lean vorankommt.
- Referenz-Workload festlegen: Schema und Operationen von Tafel als `.mesa` und als SQL, mit Testdaten. Die Bestellbeispiele dieses Bauplans und drei Graphmuster für Phase 5 ergänzen ihn.
- Datengenerator mit drei Größen (10³, 10⁵, 10⁷ Zeilen in der größten Tabelle) und zwei Verteilungen (gleichmäßig, Zipf).
- Benchmark mit `criterion`. SQLite direkt und hinter vergleichbarem Transport, PostgreSQL über Unix-Socket, handgeschriebener LMDB-Zugriff sowie Leerlaufkosten des Protokolls getrennt erfassen. Gleiche Ergebnisfelder, Indizes, Stapelgrößen, Zugriffsprüfungen und Dauerhaftigkeit vergleichen.
- Testkonten für zwei Kunden, Versand und Auswertung festlegen. Je Operation erwartete Zeilen und Felder so festhalten, dass die Testreferenz unabhängig vom Generator bleibt.
- Go/No-Go-Messung: Punkt- und Bereichsabfragen des Workloads von Hand gegen LMDB schreiben und hinter dem Unix-Socket mit demselben Rahmenformat bedienen. Ergebnis mit PostgreSQL mit vorbereiteten Anweisungen vergleichen. Liegt es unter dem Doppelten, wird der Zuschnitt vor Phase 1 neu entschieden. Den Schreibdurchsatz mit synchronem Commit im selben Aufbau als Ausgangswert festhalten.

### Phase 1: Sprache und Referenzinterpreter

- Lokale Quellen, relative Namespaces, modulübergreifende Schlüssel und Rollen implementieren. `contract`, `template` und `apply` für reine Abfragen prüfen. Zwei Tabellen mit derselben Vorlage müssen vier unterschiedliche Operationen mit passenden ID-Typen erzeugen. Konflikte mit beiden Quellorten ausgeben. Ein Dateiumzug muss die API unverändert lassen.
- Aufgelösten Syntaxbaum als feste Grenze zwischen Auflösung und Typprüfung einführen und seine JSON-Form in `spec/resolved.md` festlegen. Formatierer, Parser und Wiedereinlesen der Textform folgen in Phase 2a.
- `spec/values.md` mit Überlauf, Dezimalregeln, Aggregattypen, Zeichenketten und Zeitstempeln schreiben. `enum`, `insert … fields`, Mitgliedschaften in Regeln, `gateway`-Deklarationen und `Guard`-Knoten in Typprüfer und L-IR aufnehmen.

- Lexer und Parser für Schema, `query`, `view`, `txn`, `proc` und Rollenregeln mit Quellort und Korrekturvorschlag. Rekursive Aufrufe und unzulässige Schreibeffekte schon im Aufrufgraphen ablehnen.
- Typprüfer für tabellenspezifische IDs, Nullbarkeit, Ergebnistypen, Effekte, Sichtbarkeit, Existenz der Indizes und zulässige Feldprüfungen.
- Übersetzung nach L-IR und Ableitung der Eigenschaften (Schlüssel, Sortierung, Eindeutigkeit).
- Referenzinterpreter auf L-IR, rein im Speicher, bewusst naiv.
- Lean-Semantik der L-IR (N1) und Programm `mesa-spec` als zusätzlicher Weg im Differentialtest-Rahmen. Nichtinterferenz N2 für `query` und `view`, die schwächere Form für `txn` mit den Kanälen aus Eindeutigkeits- und Verweisprüfung. N9 als Orakel für `spec/values.md`.
- Übersetzer L-IR nach SQL für den Vergleich mit SQLite.
- Differentialtest-Rahmen mit `proptest` und automatischer Verkleinerung.

### Phase 2: Kompilierter Kern

- Server und Client aus derselben `mesa.toml` und demselben Katalog erzeugen. Einen aus mehreren Modulen referenzierten Schlüssel physisch einmal anlegen. Den gemeinsamen Migrationsplan prüfen. Ein Compile-Fail-Test mit der generierten Rust-API muss eine Rechnungs-ID an der Bestellmethode abweisen.

- `Store`-Trait mit drei Backends: LMDB, Speicher, Fehlerinjektion, Konformitätstests für alle drei.
- `SnapshotProvider` mit LMDB-Adapter und `mesa backup create`, `mesa backup verify`, `mesa restore` umsetzen. Kopieren unter Last, beschädigte Sicherungen, Platzmangel und einen Neustart aus der Kopie in CI prüfen.
- Schlüssel- und Zeilenkodierung mit generierten Zugriffsfunktionen, Eigenschaftstests für Ordnungstreue und Hin-und-zurück-Kodierung.
- P-IR mit den Operatoren der Phase 2, direkte Übersetzung L-IR nach P-IR entlang des geschriebenen Wegs, ohne Optimierer.
- Codegenerator mit einer Vorlage pro Operator, P-IR-Interpreter parallel dazu.
- Schreibpfade mit Indexpflege, Fremdschlüssel- und Eindeutigkeitsprüfung.
- Protokollformat festlegen und in `spec/protocol.md` beschreiben, `Transport`-Trait mit Unix-Socket und Variante im selben Prozess.
- Server mit Sprungtabelle, Leser-Threads und einem Schreiber. API-Hash, Peer-Zuordnung, Zugriffsprüfung, synchrone Einzelcommits und Wiederholungslogik integrieren.
- Versioniertes API-Manifest pro Rolle mit Signatur-Hash pro Methode und typisierter Rust-Client. Gemeinsame Testfälle prüfen Kodierung und Kompatibilität, Negativtests die Typgrenzen. Der TypeScript-Generator folgt in Phase 2a.
- Gateway mit Unter-Sitzungen, Identitätsdatei samt `mesa identities check` und `reload`, getrennter Admin-Socket für Betreiber.
- Guard-Prüfer für die direkt abgesenkten Pläne. Er läuft schon ohne Optimierer und prüft ab Phase 3 jeden optimierten Plan.
- Lean-Semantik der P-IR-Operatoren der Phase 2. Guard-Prüfer in Lean mit Beweis von N3, Übersetzung nach C und Anbindung in `mesa-guard`. Bis dahin läuft ein Rust-Zwilling, dessen Entscheidungen jeder Build mit der Lean-Fassung vergleicht.
- N4 für die Schlüsselkodierung mit Eigenschaftstests gegen die Rust-Kodierung, N8 für `@paged` und N10 für undurchsichtige Schlüssel.
- `@admin`-Operationen, `insert_all`, `mesa load` und das Wartungsprogramm `mesa-maint` für `migrate` und `load --offline`.
- Ergebnisgrenzen, `@paged`, Speicherbudget pro Aufruf, Anteile je Rolle, undurchsichtige Auto-IDs, allgemeiner `Conflict`-Fehler und Speicherung fachlicher Abbrüche.
- LMDB-Grenzen: Prüfung der Schlüssellänge im Compiler, `map_size` mit Warnung und Vergrößerung, Reserve bei `maxdbs`.
- Bündelung mehrerer Client-Aufrufe und Prüfung der Client-Version beim Verbindungsaufbau.
- `mesa build` und `mesa serve`, Schema und Schema-Hash in der Datenbankdatei.
- Laufzeit-Crates von Anfang an nach Bausteinen in Cargo-Features schneiden. Die automatische Auswahl folgt in Phase 2a.
- Generierte Funktionen direkt, über den Transport im Prozess und über den Unix-Socket messen. Den P-IR-Interpreter auf demselben Speicher als Kontrollgruppe einbeziehen. Die Grundmessung erfolgt ohne aktivierte Live-Erweiterung. Den Schreibdurchsatz mit 1, 8 und 32 gleichzeitigen Schreibaufrufen gegen PostgreSQL mit `synchronous_commit = on` messen. Verfehlt der Einzelcommit die Schreibhypothese, wird Gruppencommit als erster Versuch gemessen. Fehlende Operatoren wie Aggregate aus Phase 3 explizit ausweisen.

### Phase 2a · Werkzeuge nach dem Go/No-Go

- TypeScript-Generator aus demselben Manifest. Rust und TypeScript bestehen dieselben Protokolltests.
- Formatierer, Parser und Wiedereinlesen der Gesamtdatei. Eigenschaftstest: Für zufällig erzeugte Projekte ergibt der Bau aus der Gesamtdatei dieselbe L-IR und dieselben Hashes wie der Bau aus den Quellen. Zweimaliges Schreiben ergibt byteweise dieselbe Datei. Der Release-Build liest die Datei wieder ein.
- Bausteinauswahl aus Gesamtdatei und Projektkonfiguration, `[features]`, `mesa features --verify` und die Testmatrix aus kleinster, vollständiger und jeweils um einen Baustein verringerter Auswahl. Größe der Server-Datei je Baustein messen und im Bericht ausweisen.

### Phase 2b · Erster Versuch mit Live-Sichten

- Eine einzige Sicht mit einem Schlüssel und einem indizierten Partitionsfeld zulassen. Der Build weist alle anderen Formen mit einer konkreten Begründung zurück.
- Die Anzeige für zwei Kunden, das Anlegen und Schließen einer Bestellung, Wiederholungen und Abbrüche durch die gesamte Client-Server-Kette testen.
- Satz N7 beweisen. Das Python-Modell aus Anhang B bleibt als schneller Plausibilitätstest.
- Lastreihen mit 0, 1, 10 und 100 Abonnenten vergleichen. Einmal alle auf derselben Partition, einmal auf getrennten Partitionen. Messgrößen sind Schreibdurchsatz, p99 bis zur Commit-Antwort, p99 bis zur Cache-Aktualisierung, gepufferte Bytes, Empfänger pro Commit und Neuaufbauten.
- Bei identischer Last auch periodisches Abfragen messen. Unter derselben maximalen Verzögerung vergleichen, wie viele Abfragen, Bytes und CPU-Zeit beide Verfahren benötigen. Vor der Messung ein zulässiges Schreibbudget pro Zielanwendung festlegen.
- Die Erweiterung wird erst Standard, wenn die Abnahmetests bestehen und der Anwendungsfall gegenüber periodischen Abfragen profitiert. Ohne hinreichenden Nutzen bleibt die Sicht eine normale Abfrage.

### Phase 2c · Tabellenbrowser

- Nach Phase 2 die erlaubten Metadaten und den lokalen Zugang über `spec/inspect.md` spezifizieren. Ein erster Tabellenklick braucht nur Katalog, Lese-Snapshot und Primärschlüssel. Phase 2b und der Optimierer sind unabhängig davon.
- Die lesende SQL-Teilmenge mit dem Parser für `mesa-sql` begrenzen. Text und Browserfilter auf dieselbe typisierte Anfrage abbilden. Am Anwendungssocket keine neuen Anweisungen zulassen.
- Strukturansicht, Datensatzansicht, Navigation über Referenzen und SQL-Editor gegen dieselbe Serverprüfung testen. Die Last des Browsers in einer separaten Messreihe erfassen.

### Phase 2d · Plugins

- WIT-Schnittstelle `mesa:plugin@1` und `spec/plugin.md` festlegen. Host mit `wasmtime`, Fuel- und Speichergrenze, ohne WASI-Zugriffe auf Dateisystem, Netzwerk, Uhr und Zufall.
- Zuerst Analyse- und Generator-Plugins. Als Beispiele dienen eine Namensprüfung und ein kleiner Python-Client, der dieselben gemeinsamen Protokolltests wie Rust und TypeScript besteht.
- Danach Quellerweiterungen mit zweistufiger Auflösung, Verbot von Freigaben, Modul-ID `plugin.<name>` und `mesa.lock`. Regelpakete folgen mit Phase 3.
- Die Plugin-Schnittstelle bleibt bis zum Abschluss dieser Phase als experimentell gekennzeichnet. Erst danach gilt die Versionsnummer als Kompatibilitätszusage.

### Phase 2e · Personenbezogene Daten

- `[privacy]`, Bestimmung der Subjekte, Schlüsselspeicher mit Hauptschlüssel, Feldverschlüsselung und HMAC-Indizes.
- `mesa erase`, Löschliste und ihr Einspielen beim Restore. Test: Nach `erase` und Restore einer älteren Sicherung sind die Felder unlesbar.
- Aufschlag pro Feldzugriff gesondert messen.

### Phase 3: Optimierer

- L-IR als `egg`-Sprache, Regelformat und Lader für `rules/*.toml`.
- Regelkatalog v1 mit den sieben Gruppen aus dem Abschnitt Compiler-Pipeline, jede Regel mit Zufallstest.
- Kostenmodell v1 und Kalibrierlauf, der die Konstanten aus Messungen bestimmt.
- Gierige Extraktion, Budgets nach Knoten und Iterationen, Absenkung nach P-IR mit Hash-Join, Aggregation, Sortierung. Test auf zwei unterschiedlich schnellen Rechnern: identische Pläne.
- Regeln mit `guard_safe`, jede mit Lean-Satz (N5), Zertifikate für die drei erlaubten Guard-Umformungen und ein Zertifikatsprüfer für die Regelfolge jedes ausgelieferten Plans.
- N6 für die abgeleiteten Fakten zu Schlüsseln, Eindeutigkeit und `Set`/`Bag`.
- SQL-Frontend auf Basis von `sqlparser`, mit Übersetzung der NULL-Logik.
- `mesa explain`.

### Phase 4: Nachweise und Bericht

- Hypergraph-Analyse: GYO-Reduktion, free-connex, q-hierarchisch.
- AGM-Schranke als lineares Programm, Verfeinerung durch Schlüssel und Grade.
- ILP-Extraktion mit dokumentiertem Status und optionaler unabhängiger Zertifikatsprüfung.
- Homomorphieprüfung im geeigneten Mengenfragment. Für Multimengen und Reihenfolgen eigene Verfahren und klar begrenzte Tests.
- SMT-Anbindung für Regeln, Mutationstests für den Regelprüfer.
- Generator für Lean-Aussagen aus `rules/*.toml` und Prüfung, dass jeder genannte Satz genau diese Aussage hat. `mesa proofs`. N13 für die Absenkung von L-IR nach P-IR.
- Bericht als JSON und Text, Vergleich zweier Berichte als eigener Befehl.

### Phase 5 bis 8

In Phase 5 werden die Join-Pläne, in Phase 6 die inkrementelle Pflege erweitert. Ein Join wird nur abonnierbar, wenn die Änderungen aller beteiligten Tabellen und ihrer Zugriffsregeln korrekt abgebildet sind. Erst danach lohnt sich für ausgewählte Sichten eine wiederaufnehmbare Historie. Eine dauerhaft gespeicherte Auftragstabelle bleibt ein unabhängiges Anwendungsmuster. Der erste Bedarf entscheidet über die Reihenfolge der Phasen 5 und 6.

### Regel für jede Phase

Eine Phase ist erst abgeschlossen, wenn ihr Abnahmekriterium in der CI als automatischer Test läuft. Ein Lean-Satz zählt als Abnahme, wenn `lake build` ihn ohne `sorry` und nur mit zugelassenen Axiomen annimmt. Ein Kriterium, das nur einmal von Hand geprüft wurde, gilt nicht.

## 28. Risiken und offene Entscheidungen

Das größte Risiko für die Leistungshypothese bleibt der feste Aufwand pro Aufruf. Der erste Vergleich prüft daher den Kern vor der Freigabe der Live-Funktionen.

| Risiko | Folge | Gegenmaßnahme | Frühester Hinweis |
| --- | --- | --- | --- |
| Gemeinsames Modul ändert seinen veröffentlichten Typ | Mehrere Verbraucher brechen gleichzeitig | Abhängigkeitsbericht, Prüfung aller Verbraucher und gezieltes Update | Phase 1 |
| Quelldatei fehlt oder Dateimuster trifft unerwartete Tabellen | Falscher Katalog oder unbeabsichtigter Migrationsvorschlag | Ausgewählte Dateien und Katalogänderungen vor jeder Migration prüfen | Phase 1 und 2 |
| Zu viele Spezialisierungen | Build-Dauer und Binärgröße steigen | Bindungen pro Vorlage im Bericht zählen, unveränderte Ergebnisse wiederverwenden | Phase 2 |
| Gewinn gegenüber PostgreSQL zu klein | Das Leistungsversprechen entfällt | Erste Go/No-Go-Messung mit handgeschriebenem Pfad in Phase 0, endgültig nach Phase 2. Bei Durchfallen das Endziel ohne Leistungsversprechen weiterverfolgen oder aufhören. | Ende Phase 0 |
| Beispielprojekt formt Mesa zu eng | Die Sprache sammelt Sonderfälle eines einzigen Projekts | Leitprinzipien als Aufnahmebedingung, Entscheidungsprotokoll je Anforderung aus Tafel | M1 |
| Umfang wächst über ein kleines Team hinaus | Version 1 wird nie fertig | Umfang von Version 1 laut Endziel festhalten, alles andere als Forschungsstrang führen | Phase 0 |
| E-Graph wächst unkontrolliert | Build-Zeiten von Minuten | Budgets, Regeln in Stufen anwenden, Join-Reihenfolge bei vielen Tabellen getrennt per dynamischer Programmierung | Phase 3, erste Abfrage mit mehr als fünf Joins |
| Kostenmodell trifft die Wirklichkeit nicht | Zertifiziert optimale Pläne sind gemessen langsam | Kalibrierung gegen Messungen, Planvarianten, Abweichung von Schätzung und Messung im Bericht | Phase 3 |
| Sprache wächst über die Prüfbarkeit hinaus | Äquivalenz nicht mehr entscheidbar, Nachweise werden zu Tests | Aufnahmebedingungen für Bausteine, Bericht weist Teststatus ehrlich aus | jeder neue Baustein |
| Fehler in der vertrauenswürdigen Basis | Falsche Ergebnisse trotz grüner Prüfung | Basis klein halten, Lean-Nachweise für Semantik, Guards und Kodierung, fünffacher Vergleich inklusive SQLite und `mesa-spec`, Fuzzing | dauerhaft |
| Bag-Semantik und fehlende Werte | Subtile Abweichungen von SQL | Kein NULL in Mesa, Duplikate im Typ, Testgenerator erzeugt beides gezielt | Phase 1 |
| Veraltete Client-Typen oder gerundete Beträge und IDs | Fehlerhafte Aufrufe und Datenverlust bei der Übertragung | API-Hash, typisierte Dekodierer, Tests mit Extremwerten und Prüfung im Verbraucher-Build | Phase 2 |
| Freie Lesekombinationen legen mehr offen als eine einzelne Anwendungsmethode | Sensible Daten werden kombinierbar | Inspektion separat freigeben, Katalog und Projektion gemeinsam prüfen, standardmäßig deaktivieren | Phase 2c |
| Interaktive Filter lesen große Tabellen | Hohe Leselast und lange Snapshots | Scan-, Zeit-, Größen- und Parallelitätsgrenzen auch bei wenigen Treffern testen | Phase 2c |
| Sicherung ist unbrauchbar oder zu alt | Datenverlust oder langer Ausfall | Geschützte externe Kopie, Alter überwachen, echten Restore samt Schlüsselzugriff üben | Phase 2 |
| Langes Online-Backup verzögert Seitenwiederverwendung | Datei wächst unter Schreiblast | Platzreserve, Zeitbudget und Schreiblast beim Kopieren testen | Phase 2 |
| Ein Schreiber reicht nicht | Schreiblastige Anwendungen fallen weg | Warteschlange und Commit-Kosten getrennt messen, Bündelung und unabhängige Gruppen prüfen | erste echte Anwendung |
| Datenverteilung ändert sich im Betrieb | Vorkompilierter Plan wird langsam | Wächter mit geprüften Varianten, Warnung bei geänderter Verteilung | Phase 5 |
| Lange Build-Zeiten durch generierten Code | Langsamer Entwicklungszyklus | Cache pro Abfrage, Interpreter im Entwicklungsmodus, Kompilierung nur für Release | Phase 2 |
| Prozesswechsel bestimmt die Latenz | Bei Punktabfragen bringt der kompilierte Plan kaum messbaren Gewinn | Aufrufe bündeln, ganze Transaktion in einem Aufruf, Transport über gemeinsamen Speicher | Phase 2, dreistufige Messung |
| Zu viele Abonnements derselben Partition | Eine Änderung erzeugt sehr viele Ausgaben | Empfängerzahl messen, Puffer begrenzen, Überlast explizit melden | Phase 2b |
| Rechte ändern sich während einer Sitzung | Veraltete Projektion im Cache oder Ausgabepuffer | Generation sperren, neu autorisieren, neuen Anfangsstand verlangen | Phase 2 und 2b |
| Änderungsverlauf wächst | Zusätzliche Speicher- und Schreibkosten | Nur ausgewählte Sichten protokollieren, Aufbewahrung begrenzen und Neuaufbau testen | Phase 6 |
| Gesamtdatei weicht vom tatsächlich Gebauten ab | Review und Analyse prüfen etwas anderes als den Server | Wiedereinlesen im Release-Build, Vergleich der L-IR und Hashes, Eigenschaftstest über Zufallsprojekte | Phase 1 |
| Gesamtdatei wird bei großen Projekten unhandlich | Diffs und Reviews werden unübersichtlich | Feste Sortierung, Auszüge mit `--only`, Werkzeuge auf der JSON-Form | erstes Projekt mit vielen Bindungen |
| Bausteinauswahl übersieht einen Bedarf | Server lehnt eine freigegebene Operation ab | Bedarf aus der Gesamtdatei ableiten, Protokolltests auf allen Varianten der Testmatrix | Phase 2 |
| Cargo-Features werden über Abhängigkeiten doch aktiviert | Abgewählter Code landet in der Server-Datei | Eigener Workspace für den Server, `mesa features --verify`, Markerprüfung in CI | Phase 2 |
| Testmatrix der Bausteine wächst | Lange CI-Läufe | Nur kleinste, vollständige und um je einen Baustein verringerte Auswahl in jedem Lauf, weitere Kombinationen nachts | Phase 2 |
| Bösartiges oder fehlerhaftes Plugin | Fehlerhafter Code oder Abfluss von Projektinterna | Sandbox ohne Dateisystem und Netzwerk, Prüfsummen, Verbot von Freigaben, Review über `mesa.lock` | Phase 2d |
| Plugins hängen an internen Formaten | Jede Compileränderung bricht Plugins | Versionierte JSON-Formate, unterstützte Bereiche je Plugin, Prüfkorpus | Phase 2d |
| Einzelner Schreiber und synchroner Commit sind zu langsam | Schreiblastige Anwendungen fallen weg | Eigene Schreibhypothese, Gruppencommit als erster Versuch, unabhängige Gruppen | Ausgangswert in Phase 0, Prüfung in Phase 2 |
| Kompromittiertes Gateway | Zugriff auf alle Kunden der gebundenen Rollen | Getrennte Konten und Rollen je Gateway, nur nötige Rollen in `may_bind`, Betriebsprotokoll | Phase 2 |
| Fehler im Guard-Prüfer | Rollenregel fehlt im Plan trotz grüner Prüfung | Prüfer klein und unabhängig vom Optimierer, in Lean bewiesen (N3), Mutationstests, Vergleich mit der Referenz | Phase 2 und 3 |
| Raft mit einem offenen Vorschlag pro Gruppe | Schreibdurchsatz durch die Netzumlaufzeit begrenzt | Bündeln mehrerer Vorgänge pro Vorschlag und überlappende Vorschläge als eigene Versuche | Replikationsversuch |
| Verschlüsselung pro Feld kostet zu viel | Langsamere Zugriffe auf Tabellen mit Personendaten | `pii` nur wo nötig, Aufschlag messen, entschlüsselte Subjektschlüssel pro Lesevorgang zwischenspeichern | Phase 2e |
| LMDB-Datei läuft voll | Schreibvorgänge scheitern | Warnung ab 80 %, geplante Vergrößerung, kompakte Kopie | Phase 2 |
| Lean-Aussage ist falsch formuliert | Ein Beweis bestätigt die falsche Eigenschaft | Aussagen getrennt prüfen, Differentialtests gegen SQLite und Referenzinterpreter als unabhängiger Blick | Phase 1 |
| Lean-Modell und Rust-Code laufen auseinander | Ein Beweis gilt für ein anderes Programm | `mesa-spec` in jedem Differentialtest, gemeinsame Formatversion, Rust-Zwilling des Guard-Prüfers mit Vergleich | Phase 1 |
| Beweispflege bei jeder Änderung der L-IR | Sprachänderungen werden teuer | L-IR klein halten, Beweise je Operator modular, Lean-Semantik als Aufnahmebedingung für Bausteine | jeder neue Baustein |
| Fehlende Erfahrung mit Lean | N1 bis N4 verzögern Phase 1 und 2 | Probesatz N4 in Phase 0, Beweise durch Agenten mit Prüfung durch den Kernel, Umfang zunächst auf N1 bis N10 begrenzen | Ende Phase 0 |
| Schnittstelle zwischen übersetztem Lean-Code und Rust | Fehler außerhalb des Beweises | Kanonisches Byteformat, Einlesen im bewiesenen Teil, Rust-Zwilling mit Vergleich | Phase 2 |

### Vor Phase 0 zu entscheiden

- [x] **Erste Zielanwendung.** Entschieden: Tafel, ein Ticketboard nach dem Vorbild von Trello, siehe [Projektkonzept Tafel](Tafel-Projektkonzept.md). Agenten-Speicher, Feature-Store und eingebettete Geräte bleiben Kandidaten für später.
- [ ] **Eigene Syntax oder in Rust eingebettet.** Empfehlung: eigene `.mesa`-Dateien, weil sie als Ganzes analysierbar, von jeder Wirtssprache nutzbar und für Sprachmodelle einfacher sind. Gegenargument: schlechtere Editor-Unterstützung bis zum Sprachserver.
- [ ] **LMDB oder `redb`.** Empfehlung: LMDB wegen kopierfreier Lesezugriffe. `redb` wäre ohne C-Abhängigkeit.
- [ ] **Daten ganz im Arbeitsspeicher.** Empfehlung: mit LMDB beginnen, weil Lesen dort bereits aus dem Speicher kommt und Dauerhaftigkeit gelöst ist. Eine reine Arbeitsspeicher-Engine wird als zweites Backend gemessen, wenn Schreiben der Engpass ist.
- [ ] **Vertrauensgrenze.** Getrennte lokale Dienstkonten und für Endnutzer ein Gateway festlegen. Zu klären ist, wie das Gateway der ersten Zielanwendung Endnutzer authentisiert und welche Rollen es binden darf. Direktes Einblenden der Datei durch normale Clients würde die Zugriffskontrolle umgehen und bleibt ausgeschlossen.
- [ ] **Schwellen der Go/No-Go-Messung.** Vorschlag: handgeschriebener Pfad mindestens 2× PostgreSQL bei Punkt- und Bereichsabfragen, Schreiben mindestens 80 %.
- [ ] **Umfang der SQL-Teilmenge.** Jede Erweiterung kostet Semantik- und Prüfarbeit. Der Vorschlag im Abschnitt Zugriffssprache ist die untere Grenze.
- [ ] **Namen und Lizenz.** Mesa ist ein Arbeitsname und mehrfach vergeben.
- [ ] **Vollständige Namen von Tabellen.** In der Gesamtdatei heißt die Bestelltabelle `shop.orders.orders`, weil Namespace und Tabellenname gleich lauten. Das Kapitel zum Tabellenbrowser verwendet kürzer `shop.orders`. Zu entscheiden ist, ob es eine Kurzform gibt oder ob Beispiele den Tabellennamen vom letzten Namespace-Segment unterscheiden.
- [ ] **Plugins nur als WebAssembly oder auch nativ.** Empfehlung: WebAssembly als Regel, native Programme nur für lokale Werkzeuge und im Release-Build nur nach ausdrücklicher Freigabe.
- [ ] **Umfang der Lean-Nachweise und Zuständigkeit.** Empfehlung: N1 bis N4 verbindlich für Phase 1 und 2, weitere Sätze nach Bedarf. Zu klären ist, wer die Aussagen prüft und ob der Guard-Prüfer dauerhaft aus Lean übersetzt oder als geprüfter Rust-Zwilling ausgeliefert wird.

### Später zu entscheiden, sobald Messungen vorliegen

- [ ] Lohnt die ILP-Extraktion bei jedem Build oder nur auf Anforderung?
- [ ] Welche Abfragen bekommen Planvarianten, und wie viele höchstens?
- [ ] Wird Phase 5 oder Phase 6 zuerst gebaut? Das hängt davon ab, ob die Zielanwendung eher Joins oder eher laufend aktuelle Auswertungen braucht.
- [ ] Wie viel Zeit seit der letzten gesicherten Änderung und wie viel Ausfallzeit sind je Gruppe tragbar? Genügen Vollbackups oder braucht es ein extern archiviertes Journal?
- [ ] Ab welchem Punkt rechtfertigen die Messungen eine eigene Storage-Engine?
- [ ] Reicht das Laden einer frischen Sicht nach Abbruch, oder benötigt eine Anwendung einen dauerhaft gespeicherten Verlauf?
- [ ] Welche Verzögerung darf der Client tolerieren, und wie viele Empfänger darf eine einzige Transaktion bedienen?
- [ ] Wie groß ist die Server-Datei je Baustein, und lohnt `optimize = "size"` für eingebettete Ziele?
- [ ] Brauchen Zielanwendungen benutzerdefinierte Skalarfunktionen, und welche Semantik und SQL-Entsprechung hätten sie?
- [ ] Reichen `exists`-Mitgliedschaften in Regeln, oder braucht die Zielanwendung Hierarchien?
- [ ] Welche Aufbewahrungsfrist gilt für Wiederholungseinträge und für Sicherungen des Schlüsselspeichers?
- [ ] Die Anforderungen A1 bis A8 aus dem Projektkonzept Tafel, jeweils vor dem Meilenstein, der sie braucht. Am wichtigsten ist A1, die Bindungsbedingung für Rollen, weil Rollen je Board sonst nur über ein Gateway mit voller Vertrauensstellung gingen.

# Anhang

## A. Quellen und Entscheidungen

Stand der Recherche ist der 16. Dezember 2026. Grundlage sind Produkt- und Werkzeugdokumentationen und die unten verlinkten wissenschaftlichen Arbeiten. Die Produktbeschreibungen dienen als Vorbilder. Die vorgeschlagenen Mesa-Typen, Befehle, Einschränkungen und Protokolle sind eigene Entwurfsentscheidungen. Die beiden Produkte wurden für diesen Vergleich nicht selbst betrieben oder gegeneinander gemessen.

### Grundlagen, auf denen der Plan aufbaut

Die folgenden Grundlagen stammen aus dem ursprünglichen Plan. Die gezielt geprüften Produktdokumentationen und die daraus abgeleiteten Entscheidungen folgen danach.

- Trennung von Bedeutung und Ausführung: Halide (Ragan-Kelley et al.), TACO (Kjolstad et al.).
- Datenzentrierte Codegenerierung: Neumann, „Efficiently Compiling Efficient Query Plans for Modern Hardware“, 2011.
- E-Graphs: Willsey et al., `egg`, 2021.
- Semiring-Semantik: Green, Karvounarakis, Tannen, „Provenance Semirings“, 2007, Abo Khamis, Ngo, Rudra, „FAQ“, 2016.
- Worst-case-optimale Joins: Atserias, Grohe, Marx (AGM-Schranke), Ngo, Porat, Ré, Rudra, Veldhuizen (Leapfrog Triejoin).
- Azyklische Abfragen: Yannakakis, 1981.
- Dichotomien: Bagan, Durand, Grandjean, 2007, Berkholz, Keppeler, Schweikardt, 2017.
- Äquivalenz: Chandra, Merlin, 1977, Chaudhuri, Vardi, 1993 (Multimengen).
- Inkrementelle Berechnung: Budiu et al., DBSP, 2023.

### SpacetimeDB

| Nachgelesen | Folgerung für Mesa |
| --- | --- |
| [Transaktionen und Reducer](https://spacetimedb.com/docs/databases/transactions-atomicity/) und [Client-Generierung](https://spacetimedb.com/docs/clients/codegen/) | Ein Reducer läuft atomar. Mesa behält eine `txn` pro Aufruf und generiert nur die freigegebene Schnittstelle. |
| [Private Tabellen](https://spacetimedb.com/docs/tables/access-permissions/) und [Views](https://spacetimedb.com/docs/functions/views/) | Daten werden über eine ausgewählte Leseoperation verfügbar. Das Beispiel beschränkt die Ergebnismenge anhand des Aufrufers. |
| [Semantik der Abonnements](https://spacetimedb.com/docs/clients/subscriptions/semantics/) und [Hinweise zu überlappenden Abos](https://spacetimedb.com/docs/clients/subscriptions/) | Konsistenter Anfangsstand, vollständige Übernahme vor den Callbacks. Mesa garantiert dies zunächst je einzelner Sicht und hält überlappende Caches getrennt. |
| [Event Tables](https://spacetimedb.com/docs/tables/event-tables/) und [Schedule Tables](https://spacetimedb.com/docs/tables/schedule-tables) | Flüchtige Benachrichtigungen und zeitgesteuerte Aufrufe sind unterschiedliche Werkzeuge. Beide bleiben optional. |
| [Automatische Migrationen](https://spacetimedb.com/docs/databases/automatic-migrations/) | API-Kompatibilität auch dann bewerten, wenn sich die Daten ohne Verlust migrieren lassen. |

### SurrealDB

| Nachgelesen | Folgerung für Mesa |
| --- | --- |
| [Record IDs](https://surrealdb.com/docs/reference/query-language/language-primitives/data-types/record-ids) und [Record References](https://surrealdb.com/docs/reference/query-language/language-primitives/record-references) | SurrealDB verbindet Tabelle und Kennung und bietet Regeln für eingehende Referenzen. Mesa verankert die Tabelle im statischen Typ und prüft das Ziel beim Schreiben. |
| [Record Links und Graph Relations](https://surrealdb.com/docs/learn/data-models/graph/record-links-vs-graph-relations) und [Beziehungen mit Eigenschaften](https://surrealdb.com/docs/learn/data-models/graph/creating-relations) | Ein einfacher Verweis reicht oft aus. Beziehungen mit eigenen Eigenschaften bekommen bei Mesa explizite Tabellen. |
| [Rechte pro Benutzer](https://surrealdb.com/docs/learn/security/authorization/permissions-and-row-level-security) und [Feldvalidierung](https://surrealdb.com/docs/learn/schema-management/tables-and-fields/fields-and-validation) | Zugriff und Datenprüfung in der Schemabeschreibung zusammenführen. Mesa wählt ein eigenes, kleineres Regelwerk mit expliziter Feldfreigabe. |
| [Live Queries](https://surrealdb.com/docs/learn/querying/real-time/live-queries) und [Changefeeds](https://surrealdb.com/docs/learn/querying/real-time/changefeeds) | Zustellung an aktuelle Empfänger und eine wiederholbar lesbare Historie getrennt planen. Vorherigen und neuen Zustand für Filterwechsel berücksichtigen. |
| [Asynchrone Events](https://surrealdb.com/docs/reference/query-language/statements/define/event) und [Grenzen von Transaktionen](https://surrealdb.com/docs/learn/querying/concepts-and-guides/outside-the-transaction) | Aufträge zusammen mit der fachlichen Änderung speichern. Eine externe Wirkung muss wiederholbar sein. |

Technische Randbedingungen ergeben sich aus der [Linux-Dokumentation zu Unix-Sockets](https://man7.org/linux/man-pages/man7/unix.7.html) und den [Hinweisen von LMDB zu lang laufenden Lesetransaktionen](https://github.com/LMDB/lmdb/blob/mdb.master3/libraries/liblmdb/lmdb.h).

### TypeScript als SDK-Ziel

| Quelle | Bedeutung für den Entwurf |
| --- | --- |
| [TypeScript-Handbuch zu unique symbol](https://www.typescriptlang.org/docs/handbook/symbols.html#unique-symbol) | Typspezifische Markierung für ID- und Dezimaltypen |
| [TypeScript-Handbuch zu Type Assertions](https://www.typescriptlang.org/docs/handbook/2/everyday-types.html#type-assertions) | Typzusicherungen ersetzen keine Laufzeitprüfung der eingehenden Daten |
| [TypeScript zu @ts-expect-error](https://www.typescriptlang.org/docs/handbook/release-notes/typescript-3-9.html#ts-expect-error-comments) | Negativtests schlagen fehl, wenn eine ehemals abgelehnte Verwendung typkorrekt wird |

### Sicherung, Wiederherstellung und Betriebsziele

| Quelle | Bedeutung für den Entwurf |
| --- | --- |
| [Rust-Adapter heed, Env::copy_to_path](https://docs.rs/heed/latest/heed/struct.Env.html#method.copy_to_path) und [LMDB, mdb_copy](https://manpages.debian.org/testing/lmdb-utils/mdb_copy.1.en.html) | Online-Kopie der Umgebung, neue Sperrdatei am Ziel, optionale Kompaktierung und Speicherbedarf während des Kopierens |
| [CISA, StopRansomware Guide](https://www.cisa.gov/sites/default/files/2025-03/StopRansomware-Guide%20508.pdf#page=5) | Verschlüsselte Offlinekopien und regelmäßige Wiederherstellungsproben |
| [PostgreSQL, Continuous Archiving and Point-in-Time Recovery](https://www.postgresql.org/docs/current/continuous-archiving.html) | Vorbild für Basissicherung und lückenlose Archivierung. Mesa sieht dafür eigene logische Änderungspakete vor. |
| [etcd, Disaster Recovery](https://etcd.io/docs/v3.6/op-guide/recovery/) | Vorbild für eine neue Clusteridentität und das Verwerfen veralteter Client-Sichten nach einer Rücksetzung |

### Replikation und Konsistenz

| Quelle | Bedeutung für den Entwurf |
| --- | --- |
| [PostgreSQL über Streaming-Replikation](https://www.postgresql.org/docs/current/warm-standby.html) und [Rollenwechsel](https://www.postgresql.org/docs/current/warm-standby-failover.html) | Verlustfenster der asynchronen Replikation und Absicherung gegen zwei gleichzeitig aktive Primärserver |
| [Raft, insbesondere Abschnitte 5, 7 und 8](https://raft.github.io/raft.pdf) und [etcd zur Mehrheitsbildung](https://etcd.io/docs/v3.6/faq/) | Log, Wahlen, Wiederholungen, aktuelle Lesezugriffe und Ausfalltoleranz |
| [OpenRaft State Machine](https://docs.rs/openraft/latest/openraft/storage/trait.RaftStateMachine.html) und [Raft-API](https://docs.rs/openraft/latest/openraft/raft/struct.Raft.html) | Dauerhafte Anwendung, Wiederherstellung und Lesebarrieren in Rust |
| [Dqlite über Replikation](https://discourse.dqlite.io/t/replication/28) und [rqlite zu nichtdeterministischen Funktionen](https://rqlite.io/docs/api/non-deterministic/) | Entscheidungen vor Sichtbarkeit der Änderung und einheitliche Zeit- und Zufallswerte. Mesa schlägt logische Änderungen als eigenes Format vor. |
| [CockroachDB über die Replikationsschicht](https://www.cockroachlabs.com/docs/stable/architecture/replication-layer) | Vorbild für mehrere unabhängige Raft-Gruppen. Mesa ordnet sie im Vorschlag per Namespace zu. |
| [MySQL Group Replication](https://dev.mysql.com/doc/refman/8.4/en/group-replication-summary.html) und [Multi-Primary](https://dev.mysql.com/doc/refman/8.4/en/group-replication-multi-primary-mode.html) | Gleichzeitige Schreibvorschläge, Konfliktprüfung und Abbruchfälle |
| [Bailis et al., Coordination Avoidance in Database Systems](https://www.bailis.org/papers/ca-vldb2015.pdf) | Bedingungen für den Erhalt von Invarianten bei unabhängigen Änderungen |

### Gesamtdatei, Bausteinauswahl und Plugins

| Quelle | Bedeutung für den Entwurf |
| --- | --- |
| [Cargo, Feature-Resolver Version 2](https://doc.rust-lang.org/cargo/reference/resolver.html#feature-resolver-version-2) und [RFC 2957](https://rust-lang.github.io/rfcs/2957-cargo-features2.html) | Cargo vereinigt Features eines Pakets über gemeinsam gebaute Pakete. Resolver 2 trennt Entwicklungsabhängigkeiten, die nicht gebaut werden. Deshalb ein eigener Workspace für den Server und eine Prüfung mit `cargo tree -e features`. |
| [Cargo, Profile](https://doc.rust-lang.org/cargo/reference/profiles.html) | Standardwerte und Wirkung von `opt-level`, `lto`, `codegen-units`, `panic` und `strip` für die Einstellungen `speed` und `size` |
| [protoc, Plugin-Protokoll](https://protobuf.dev/reference/cpp/api-docs/google.protobuf.compiler.plugin.pb) | Vorbild für Generator-Plugins mit vollständiger Anfrage und Antwort und für die Ausnahme nativer Programme |
| [WIT im WebAssembly-Komponentenmodell](https://component-model.bytecodealliance.org/design/wit.html) | Typisierte, sprachunabhängige Schnittstelle für Plugins ohne gemeinsamen Speicher |
| [Wasmtime, Unterbrechen der Ausführung](https://docs.wasmtime.dev/examples-interrupting-wasm.html) | Fuel ist deterministisch und teurer, Epochen sind schneller und nicht deterministisch. Mesa wählt Fuel für reproduzierbare Builds. |

### Maschinell geprüfte Nachweise

- Lean 4: de Moura, Ullrich, „The Lean 4 Theorem Prover and Programming Language“, CADE 2021. Grundlage für Semantik, Sätze und die Übersetzung des Guard-Prüfers nach C.
- Verifikationsgeleitete Entwicklung: Disselkoen et al., „How We Built Cedar: A Verification-Guided Approach“, 2024. Vorbild für das Zusammenspiel aus Lean-Modell, Beweisen und Differentialtests gegen eine Rust-Implementierung.
- Maschinell geprüfte SQL-Umformungen: Chu et al., „HoTTSQL: Proving Query Rewrites with Univalent SQL Semantics“, PLDI 2017.
- Budiu et al. geben für DBSP eine Lean-Formalisierung ihrer Sätze an. Sie ist Ausgangspunkt für N14.

Die Syntax der internen Aufrufe, die Zuordnung der Replikationsgruppen, das Sicherungsverfahren, die Inspektionsschnittstelle, das Format der Gesamtdatei, die Bausteinliste und die Plugin-Schnittstelle sind Mesa-Entwürfe. Es wurde keine laufende Mesa-Instanz gesichert oder wiederhergestellt. Der Python-Prüfer aus 0.3 deckt nur sein damaliges Vorlagenbeispiel ab. Die gesonderte Fassung im SDK-Archiv ergänzt die konkrete Bestellprojektion, das Manifest und den TypeScript-Generator. Weder ein neuer Compiler noch ein laufender Cluster oder ein Leistungstest ist Bestandteil dieser Fassung. Die Gesamtdatei im Beispiel ist von Hand nach den beschriebenen Regeln erstellt. Die Ergänzungen aus 0.9 (Gateway, Guards, Admin-Operationen, Wertsemantik, Paginierung, Signatur-Hashes und Schlüssel pro Subjekt) sind ebenfalls Entwürfe ohne Implementierung. Größen der Server-Datei und ein lauffähiger Plugin-Host liegen noch nicht vor. Die Lean-Sätze aus 0.11 sind Formulierungen und Skizzen. Keiner ist bisher bewiesen.

## B. Ausführbares Modell für eine einzelne Bestell-ID

Der folgende Python-Test aus Version 0.2 wurde für diese Fassung erneut ausgeführt. Er prüft **29.478 Kombinationen** aus drei aufeinanderfolgenden Datenständen, zwei Kunden und drei möglichen Snapshot-Positionen. Jeder Stand hat 17 Möglichkeiten einschließlich einer fehlenden Zeile. Nach Anwendung der relevanten Änderungen muss die sichtbare Projektion mit dem direkten Lesen übereinstimmen.

Der Test ist ein kleines Modell der Übergänge. Er verwendet dieselbe Projektionsfunktion auf beiden Pfaden. Er prüft weder den zukünftigen Compiler noch echte Nebenläufigkeit, Zustellung, Rechteentzug oder Speicherfehler. Dafür gelten die gesonderten Abnahmetests. Ab Phase 2b deckt Satz N7 dieselbe Aussage für alle Zustände, beliebig viele Kunden und beliebig lange Verläufe ab. Das Modell bleibt als schneller Plausibilitätstest erhalten.

```python
from itertools import product

# Eine Bestell-ID. Zustand = Kunde, offen, Betrag in Cent, interne Notiz.
states = [None] + list(product("AB", [False, True], [500, 700], ["x", "y"]))

def view(row, who):
    return row[2] if row and row[0] == who and row[1] else None

def delta(old, new, who):
    a, b = view(old, who), view(new, who)
    if a == b:
        return None
    if b is None:
        return ("Remove", None)
    return ("Insert" if a is None else "Update", b)

cases = 0
for history in product(states, repeat=3):
    for who, cut in product("AB", range(3)):
        cache = view(history[cut], who)
        for pos in (1, 2):
            if pos <= cut:
                continue
            before, after = history[pos - 1], history[pos]
            change = delta(before, after, who)
            if change:
                op, value = change
                assert (op == "Insert") == (cache is None)
                assert (op == "Remove") == (value is None)
                cache = value
            assert cache == view(after, who)
        assert cache == view(history[-1], who)
        cases += 1
print(cases)
```

## C. Versionsverlauf

**Neu in 0.13** · Ein Beispielprojekt bestimmt die Reihenfolge: Tafel, ein Ticketboard nach dem Vorbild von Trello, beschrieben im [Projektkonzept Tafel](Tafel-Projektkonzept.md). Die [Bauphasen](#27-bauphasen) erhalten einen Abschnitt mit den Meilensteinen M0 bis M6, jeder ein dünner Durchstich durch alle Schichten. Die Leistungsmessung rückt auf M5 und läuft mit den Abfragen von Tafel. Die erste Zielanwendung ist entschieden. Die Anforderungen A1 bis A8 aus Tafel stehen als offene Entscheidungen im Plan, dazu ein neues Risiko.

**Neu in 0.12** · Ein Abschnitt [Endziel](#endziel) stellt Sicherheit, Typsicherheit und Nachweisbarkeit vor die Geschwindigkeit und legt den Umfang von Version 1 fest. Die Leistungshypothesen erklären, warum Mesa beim Schreiben unter vielen gleichzeitigen Schreibern hinter PostgreSQL liegen darf. Verfehlt Phase 0 die Schwelle, geht Mesa ohne Leistungsversprechen weiter. Die Vorgangs-ID ist ein Pflichtparameter jeder `txn`, das SDK erzeugt sie nie selbst. Neue Abnahmetests und zwei Risiken sind ergänzt, die Zeitschätzung für Phase 0 bis 2 ist eingeordnet.

**Neu in 0.11** · Das neue Kapitel [Maschinell geprüfte Nachweise](#13-maschinell-geprüfte-nachweise) zieht Lean von der optionalen Phase 8 in den Kern. Die L-IR-Semantik ist in Lean verbindlich und ausführbar. Bewiesen werden sollen die Nichtinterferenz der Zugriffsregeln, die Korrektheit des Guard-Prüfers, die Schlüsselkodierung, Umschreibregeln, abgeleitete Fakten, Live-Sichten, Paginierung, Wertsemantik und undurchsichtige Schlüssel. Regeln mit `guard_safe` brauchen einen Lean-Beweis. Drei Brücken verbinden Modell und Rust-Code: `mesa-spec` als fünfter Weg in den Differentialtests, ein aus Lean übersetzter Guard-Prüfer und Zertifikate für den Optimierer. Die Kapitel ab 13 sind um eins verschoben. Phasen, Erweiterungspunkte, KI-Aufgaben, Repo-Struktur, Risiken und Quellen sind angepasst. Ein Tippfehler im Verlauf von 0.10 ist korrigiert.

**Neu in 0.10** · Neuordnung ohne inhaltliche Änderung. Die Kapitel sind nummeriert und in sieben Teile gegliedert. Gateway, Identitätsdatei und Admin-Operationen bilden ein eigenes Kapitel. Die Markierung `pii` und das Löschen personenbezogener Daten stehen gemeinsam im Kapitel Datenschutz. Schemaänderungen und Migrationen sind ein eigenes Kapitel. Das Rust-Beispiel zur Einbindung steht beim SDK, die Frage nach einer eigenen KV-Engine bei der Storage-Engine. Die optionalen Ausbaustufen nach Phase 2 heißen jetzt in ihrer Reihenfolge 2a bis 2e, die Werkzeuge kommen als 2a zuerst. Der Versionsverlauf steht jetzt hier im Anhang.

**Neu in 0.9** · Diese Fassung schließt Lücken aus einer Durchsicht von 0.8. Ein [Gateway für Endnutzer](#gateway-für-endnutzer) macht den Kernanwendungsfall in Version 1 möglich. [Geschützte Zugriffsfilter](#geschützte-zugriffsfilter) sichern technisch ab, dass keine Optimierung eine Rollenregel entfernt. Budgets zählen Arbeit statt Zeit, damit Builds reproduzierbar bleiben. [Admin-Operationen](#admin-operationen-und-datenimport) bringen Daten in den Server, eine [Identitätsdatei](#betreiber-und-identitätsdatei) trennt Betreiber von Anwendungsrollen. Neu sind außerdem eine Schreibhypothese, eine Go/No-Go-Messung schon in Phase 0, eine festgelegte [Wertsemantik](#werte-und-arithmetik), begrenzte und [seitenweise Ergebnisse](#seitenweise-ergebnisse), Signatur-Hashes pro Methode und das [Löschen personenbezogener Daten](#personenbezogene-daten-löschen) über Schlüssel pro Subjekt. Phase 2 enthält nur noch, was für die Messung und einen sicheren Betrieb nötig ist.

**Neu in 0.8** · Die [aufgelöste Gesamtdatei](#8-aufgelöste-gesamtdatei) zeigt das ganze Projekt nach Modulauflösung und Spezialisierung als eine einzige, wieder einlesbare Mesa-Datei. Der [schlanke Server-Build](#10-schlanker-server-build) übernimmt nur die Laufzeitbausteine, die das Projekt tatsächlich verwendet. Ohne `@watch` enthält der Server weder Abo-Verteiler noch Änderungserfassung. Die [Plugin-Schnittstelle](#23-plugin-schnittstelle) erlaubt Prüfungen, Generatoren und Quellerweiterungen außerhalb des Compilers. Freigaben und Zugriffsregeln bleiben dabei in Menschenhand.

**Neu in 0.7** · [Automatisch generierte SDKs](#15-automatisch-generierte-sdks) liefern für jede freigegebene Operation die passenden Parameter, Ergebnistypen und Methoden. Das ausführbare TypeScript-Beispiel zeigt getrennte Bestell- und Rechnungs-IDs sowie den Zugriff auf eine konkrete Projektion.

**Neu in 0.6** · Der optionale [Tabellenbrowser mit interaktivem SQL](#17-tabellenbrowser-und-interaktives-sql) zeigt verfügbare Daten, Strukturen und Referenzen. Ein eigener, bewusst unoptimierter Leseinterpreter beantwortet spontane Abfragen. Die Anwendung behält ihre kompilierte, typisierte Schnittstelle.

**Neu in 0.5** · [Backup und Wiederherstellung](#20-backup-und-wiederherstellung) gehören zum ersten nutzbaren Kern. Die neue Fassung trennt das native LMDB-Abbild von der Prüfung durch Mesa, beschreibt den Umgang mit Speichergruppen und nennt [Kriterien für eine eigene KV-Engine](#wann-lohnt-sich-eine-eigene-kv-engine).

**Neu in 0.4** · [Abfragen in Abfragen und Transaktionen](#abfragen-in-abfragen-und-transaktionen) laufen im Kontext ihres Aufrufers. Wiederverwendbare Schreibschritte können als `proc` definiert werden. Das optionale Kapitel [Replikation pro Namespace](#22-replikation-pro-namespace) beschreibt, welche Daten gemeinsam auf welchen Servern liegen und wie der Compiler die Grenzen prüft.

**Neu in 0.3** · Über eine zentrale [`mesa.toml`](#6-projektkonfiguration-und-namespaces) kann ein Projekt beliebig verteilte Dateien und Ordner unter eigenen Namespaces kombinieren. [Generische Dateien](#7-generische-dateien-und-statische-typisierung) machen dieselben Abfragen auf unterschiedlichen Tabellen nutzbar. Alle Bindungen werden vor der Auslieferung typgeprüft.
