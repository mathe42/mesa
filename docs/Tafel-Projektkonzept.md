# Tafel – das erste Projekt auf Mesa

**Projektkonzept 0.1 · 16. Dezember 2026**  
Tafel ist ein Arbeitsname. Das Konzept gehört zum [Mesa-Bauplan](Mesa-Bauplan-v0.13.md) ab Fassung 0.13. Alle Mesa-Schreibweisen sind Vorschläge und folgen dem Bauplan, wo er sie schon festlegt.

Tafel hat zwei Aufgaben. Es ist ein Ticketboard nach dem Vorbild von Trello, das wir selbst täglich benutzen wollen. Und es treibt die Entwicklung von Mesa: Jede Funktion in Mesa entsteht, weil Tafel sie braucht. Mesa wird so lange weiterentwickelt, bis Tafel vollständig darauf läuft.

## Inhalt

- [1. Was Tafel besser macht als Trello](#1-was-tafel-besser-macht-als-trello)
- [2. Was die erste Fassung nicht kann](#2-was-die-erste-fassung-nicht-kann)
- [3. Rollen und Sichtbarkeit](#3-rollen-und-sichtbarkeit)
- [4. Schema](#4-schema)
- [5. Zugriffsregeln](#5-zugriffsregeln)
- [6. Operationen](#6-operationen)
- [7. Was Tafel von Mesa verlangt](#7-was-tafel-von-mesa-verlangt)
- [8. Meilensteine](#8-meilensteine)
- [9. Aufbau von Tafel](#9-aufbau-von-tafel)
- [10. Offene Entscheidungen](#10-offene-entscheidungen)

## 1. Was Tafel besser macht als Trello

| Idee | Was man als Nutzer merkt | Was Mesa dafür liefert |
| --- | --- | --- |
| **Alles live** | Verschiebt jemand eine Karte, sehen es alle sofort, ohne Neuladen. Der eigene Eingang aktualisiert sich von selbst. | `@watch` auf Karten je Board, auf Aktivität und auf den Eingang je Nutzer |
| **Tastatur zuerst** | Befehlspalette, jede Aktion per Kürzel, Antworten ohne spürbare Wartezeit | Lokaler Server, kompilierte Abfragen ohne Parser im Aufrufpfad |
| **WIP-Limits, die gelten** | Eine volle Spalte nimmt keine weitere Karte an. Das ist eine Regel, kein Hinweis. | Prüfung in derselben `txn`, Abbruch mit `WipLimitReached` |
| **Was kann ich jetzt tun?** | Eine Sicht mit meinen Karten, die nicht mehr blockiert sind | Abhängigkeiten als eigene Tabelle, Anti-Join mit `not exists` |
| **Feine Sichtbarkeit** | Gäste lesen mit, sehen aber keine internen Notizen. Nur Admins verwalten Mitglieder. | Rollen mit Feldregeln, durchgesetzt im Server |
| **Agenten im Team** | Claude oder ein anderer Agent legt Karten an und kommentiert, mit eng begrenzten Rechten | Eigene Rolle über ein eigenes Gateway |
| **Nachvollziehbar** | Jede Änderung steht im Verlauf der Karte und des Boards. | `proc` für den Verlauf, in jeder `txn` aufgerufen |
| **Nie doppelt** | Ein Doppelklick oder eine abgerissene Verbindung legt keine zweite Karte an. | Vorgangs-ID als Pflichtparameter |
| **Ein Programm, eigene Daten** | Selbst gehostet, Sicherung eingebaut | Schlanker Server, `mesa backup` |
| **Trello-Import** | Bestehende Boards ziehen mit um. | `@admin`-Operationen und `mesa load` |

## 2. Was die erste Fassung nicht kann

Diese Grenzen folgen aus Version 1 von Mesa. Jede ist ein Kandidat für später, wenn Tafel sie wirklich braucht.

- **Keine Volltextsuche.** Die erste Suche findet Karten über den Anfang des Titels. Groß- und Kleinschreibung werden über ein zusätzliches Feld ausgeglichen, siehe [A4](#7-was-tafel-von-mesa-verlangt).
- **Keine Dateianhänge.** Karten speichern höchstens Links zu Dateien, die anderswo liegen.
- **Kein Offline-Betrieb** und keine Replikation.
- **Karten bleiben auf ihrem Board.** Ein Umzug auf ein anderes Board ist Kopieren und Archivieren. So bleibt die Partition einer Live-Sicht stabil.
- **Keine Statistik** wie Durchlaufzeit je Spalte, bis Mesa Aggregate kann (Phase 3).
- **Keine Benachrichtigung per E-Mail.** Externe Wirkungen kommen später über eine Auftragstabelle.

## 3. Rollen und Sichtbarkeit

Tafel arbeitet mit Rollen je Board. Ein Nutzer, der drei Boards offen hat, hat drei Unter-Sitzungen beim Gateway. Jede ist an Nutzer und Board gebunden.

| Rolle | Gebunden an | Darf | Darf nicht |
| --- | --- | --- | --- |
| `me` | Nutzer | Eigene Boards auflisten, eigenen Eingang lesen und abhaken, „Was kann ich jetzt tun?“ | Fremde Eingänge lesen |
| `viewer` | Nutzer und Board | Listen, Karten, Kommentare und Verlauf lesen | Interne Notizen lesen, irgendetwas schreiben |
| `member` | Nutzer und Board | Alles lesen, Karten und Kommentare anlegen und ändern | Listen und Mitglieder verwalten |
| `admin` | Nutzer und Board | Zusätzlich Listen, WIP-Limits und Mitglieder verwalten | – |
| `agent` | Board | Karten lesen und anlegen, kommentieren | Interne Notizen lesen, Karten archivieren, Mitglieder sehen |

Gebunden werden die Rollen über zwei Gateways: `web` für das Frontend und `agentd` für Agenten. Ob ein Nutzer überhaupt Mitglied des Boards ist, prüft der **Server** beim Öffnen der Unter-Sitzung, nicht das Gateway. Das braucht eine Bindungsbedingung, die Mesa noch nicht kennt ([A1](#7-was-tafel-von-mesa-verlangt)).

```mesa
gateway web    may_bind me, viewer, member, admin
gateway agentd may_bind agent
```

## 4. Schema

```mesa
enum MemberLevel  { viewer, member, admin }
enum LinkKind     { blocks, relates }
enum ActivityKind { created, moved, edited, assigned, commented, archived, linked }
enum InboxKind    { mention, assigned }

table users {
  id:      u64          key
  handle:  str[..32]    unique
  name:    str[..120]   pii
  email:   str[..254]   unique pii
  created: timestamp    readonly
}

table boards {
  id:       u64        key
  title:    str[..120]
  created:  timestamp  readonly
  archived: bool
}

table memberships {
  id:       u64            key
  board_id: Id<boards>     ref boards.id on_delete restrict
  user_id:  Id<users>      ref users.id  on_delete restrict
  level:    MemberLevel
  index by_user_board(user_id, board_id) unique include(level)
  index by_board(board_id, user_id) include(level)
}

table lists {
  id:        u64          key
  board_id:  Id<boards>   ref boards.id on_delete restrict
  title:     str[..80]
  rank:      str[..64]
  wip_limit: u32                        // 0 heißt unbegrenzt
  is_done:   bool                       // Karten hier gelten als erledigt
  index by_board_rank(board_id, rank) include(title, wip_limit, is_done)
}

table cards {
  id:            u64            key
  board_id:      Id<boards>     ref boards.id on_delete restrict  readonly
  list_id:       Id<lists>      ref lists.id  on_delete restrict
  title:         str[..200]
  title_fold:    str[..200]               // für die Suche, siehe A4
  description:   str[..20000]
  internal_note: str[..4000]?
  rank:          str[..64]
  due:           timestamp?
  assignee:      Id<users>?     ref users.id on_delete restrict
  done:          bool
  archived:      bool
  created:       timestamp      readonly
  updated:       timestamp
  index by_board(board_id, list_id, rank) include(title, due, assignee, done, archived)
  index by_list_rank(list_id, rank) include(archived)
  index by_assignee(assignee, due)        // optionales Feld im Schlüssel, siehe A7
  index by_title(board_id, title_fold)
}

table card_links {
  id:        u64        key
  from_card: Id<cards>  ref cards.id on_delete restrict
  to_card:   Id<cards>  ref cards.id on_delete restrict
  kind:      LinkKind
  index by_from(from_card, to_card)
  index by_to(to_card, from_card) include(kind)
}

table comments {
  id:       u64          key
  card_id:  Id<cards>    ref cards.id on_delete restrict
  board_id: Id<boards>   ref boards.id on_delete restrict
  author:   Id<users>    ref users.id  on_delete restrict
  body:     str[..10000]
  created:  timestamp    readonly
  index by_card_created(card_id, created)
}

table activity {
  id:       u64            key
  board_id: Id<boards>     ref boards.id on_delete restrict
  card_id:  Id<cards>?
  actor:    Id<users>
  kind:     ActivityKind
  summary:  str[..200]
  at:       timestamp      readonly
  index by_board_at(board_id, at)
}

table inbox {
  id:       u64          key
  user_id:  Id<users>    ref users.id on_delete restrict
  board_id: Id<boards>
  card_id:  Id<cards>
  kind:     InboxKind
  read:     bool
  at:       timestamp    readonly
  index by_user_at(user_id, at) include(read)
}
```

- **Reihenfolge über Rang-Zeichenketten.** Listen und Karten tragen einen Rang wie `"m"`, `"mg"` oder `"t"`. Das Frontend berechnet beim Verschieben einen Rang zwischen den Nachbarn. Die Bytesortierung von Mesa ordnet die Karten. Ein Verschieben ändert genau eine Zeile.
- **`board_id` steht auch an Kommentaren und Aktivität.** So lässt sich jede Live-Sicht nach Board partitionieren, ohne Join.
- **`done` steht an der Karte.** `move_card` setzt das Feld aus `lists.is_done`. Die Sicht „Was kann ich jetzt tun?“ muss dann nicht in die Listentabelle schauen.

## 5. Zugriffsregeln

Ein Auszug für Karten, Mitgliedschaften und den Eingang. Die übrigen Tabellen folgen demselben Muster.

```mesa
role me(user: Id<users>)
role viewer(user: Id<users>, board: Id<boards>)
  bind_if exists(memberships.by_user_board(user_id = user, board_id = board))
role member(user: Id<users>, board: Id<boards>)
  bind_if exists(memberships.by_user_board(user_id = user, board_id = board)
                 |> filter level != "viewer")
role admin(user: Id<users>, board: Id<boards>)
  bind_if exists(memberships.by_user_board(user_id = user, board_id = board)
                 |> filter level == "admin")
role agent(board: Id<boards>)

policy viewer on cards {
  read where board_id == ctx.board and not archived
       fields(id, board_id, list_id, title, description, rank, due, assignee, done, updated)
}

policy member on cards {
  read   where board_id == ctx.board
         fields(id, board_id, list_id, title, description, internal_note,
                rank, due, assignee, done, archived, updated)
  insert fields(id, board_id, list_id, title, title_fold, description, internal_note,
                rank, due, assignee, done, archived, created, updated)
         check board_id == ctx.board and not archived
  update where board_id == ctx.board
         fields(list_id, title, title_fold, description, internal_note,
                rank, due, assignee, done, archived, updated)
}

policy agent on cards {
  read   where board_id == ctx.board and not archived
         fields(id, list_id, title, description, rank, due, done)
  insert fields(id, board_id, list_id, title, title_fold, description, rank,
                done, archived, created, updated)
         check board_id == ctx.board and not archived and not done
}

policy me on inbox {
  read   where user_id == ctx.user fields(id, board_id, card_id, kind, read, at)
  update where user_id == ctx.user fields(read)
}

policy member on inbox {
  insert fields(id, user_id, board_id, card_id, kind, read, at)
         check board_id == ctx.board
           and exists(memberships.by_user_board(user_id = user_id, board_id = ctx.board))
}
```

- `bind_if` ist der Vorschlag für [A1](#7-was-tafel-von-mesa-verlangt). Der Server wertet die Bedingung beim Öffnen der Unter-Sitzung aus. Ändert sich eine Mitgliedschaft, beendet er die betroffenen Unter-Sitzungen über eine neue Generation, wie beim Rechteentzug im Bauplan.
- Die Regel für den Eingang verhindert, dass ein Mitglied Erwähnungen an Nutzer außerhalb des Boards schickt.
- Interne Notizen sieht nur `member`. Eine Viewer-Abfrage, die nach `internal_note` filtert, scheitert schon beim Build.

## 6. Operationen

| Operation | Art | Rolle | Zweck | Meilenstein |
| --- | --- | --- | --- | --- |
| `my_boards` | `query` | `me` | Boards, in denen ich Mitglied bin | M1 |
| `board_lists` | `query` | `viewer`, `member`, `admin`, `agent` | Listen eines Boards mit WIP-Limit | M1 |
| `board_cards` | `view`, ab M4 mit `@watch` | `viewer`, `member`, `agent` | Alle offenen Karten des Boards | M1 |
| `card_detail` | `query` | `viewer`, `member` | Eine Karte mit Beschreibung | M1 |
| `card_note` | `query` | `member` | Die interne Notiz einer Karte | M3 |
| `card_comments` | `view`, ab M4 mit `@watch` | `viewer`, `member`, `agent` | Kommentare einer Karte | M2 |
| `board_activity` | `view`, `@paged`, ab M4 mit `@watch` | `viewer`, `member` | Verlauf des Boards | M2 |
| `my_inbox` | `view`, ab M4 mit `@watch` | `me` | Erwähnungen und Zuweisungen | M3 |
| `my_ready_cards` | `query` | `me` | Meine Karten, offen und nicht blockiert | M3 |
| `search_cards` | `query` | `member` | Karten nach Titelanfang | M3 |
| `create_card` | `txn` | `member`, `agent` | Karte anlegen | M2 |
| `move_card` | `txn` | `member` | Verschieben mit WIP-Prüfung | M2 |
| `update_card` | `txn` | `member` | Titel, Beschreibung, Notiz, Fälligkeit | M2 |
| `assign_card` | `txn` | `member` | Zuweisen, mit Eintrag im Eingang | M3 |
| `archive_card` | `txn` | `member` | Archivieren | M2 |
| `add_comment` | `txn` | `member`, `agent` | Kommentieren, mit Erwähnungen | M2 |
| `link_cards` | `txn` | `member` | „blockiert“ oder „gehört zu“ | M3 |
| `mark_read` | `txn` | `me` | Eintrag im Eingang abhaken | M3 |
| `create_list`, `update_list` | `txn` | `admin` | Listen und WIP-Limits | M2 |
| `rebalance_ranks` | `txn` | `member` | Ränge einer Liste neu verteilen | M5 |
| `invite_member`, `remove_member` | `txn` | `admin` | Mitglieder verwalten | M3 |
| `import_trello` | `@admin(load)` | Betreiber | Boards aus Trello übernehmen | M5 |

Drei Operationen ausgeschrieben:

```mesa
record CardSummary {
  id:       Id<cards>
  list_id:  Id<lists>
  title:    str[..200]
  rank:     str[..64]
  due:      timestamp?
  assignee: Id<users>?
  done:     bool
}

@export(viewer, member, agent)
@watch(key = id, partition = board_id)
@max_rows(2000)
view board_cards() -> Set<CardSummary> {
  cards.by_board(board_id = ctx.board)
    |> filter not archived
    |> map { id, list_id, title, rank, due, assignee, done }
}

proc log_activity(card: Id<cards>, kind: ActivityKind, summary: str[..200]) {
  activity.insert { id: auto, board_id: ctx.board, card_id: some(card),
                    actor: ctx.user, kind, summary, at: now() }
}

@export(member)
txn move_card(card: Id<cards>, to_list: Id<lists>, rank: str[..64]) {
  let c = cards.get(card) else abort NotFound
  let l = lists.get(to_list) else abort NotFound
  if l.board_id != c.board_id { abort WrongBoard }
  if c.list_id != to_list and l.wip_limit > 0
     and count(cards.by_list_rank(list_id = to_list) |> filter not archived) >= l.wip_limit {
    abort WipLimitReached
  }
  cards.update(card) { list_id: to_list, rank, done: l.is_done, updated: now() }
  log_activity(card, "moved", l.title)
}

record Mention { user_id: Id<users> }

@export(member, agent)
txn add_comment(card: Id<cards>, body: str[..10000],
                mentions: Seq<Mention> @max_rows(20)) {
  let c = cards.get(card) else abort NotFound
  comments.insert { id: auto, card_id: card, board_id: c.board_id,
                    author: ctx.user, body, created: now() }
  inbox.insert_all(mentions |> map { id: auto, user_id, board_id: c.board_id,
                                     card_id: card, kind: "mention", read: false, at: now() })
  log_activity(card, "commented", c.title)
}
```

`ctx.user` gibt es bei der Rolle `agent` nicht. Für Agenten braucht `log_activity` daher einen eigenen Akteur, etwa einen Dienstnutzer je Agent, der in der Rolle gebunden ist. Das ist eine kleine Anpassung der Rolle `agent(board, as_user)`.

„Was kann ich jetzt tun?“ als Anti-Join:

```mesa
@export(me)
@max_rows(200)
query my_ready_cards() -> Seq<CardSummary> {
  cards.by_assignee(assignee = some(ctx.user))
    |> filter not archived and not done
    |> filter not exists(card_links.by_to(to_card = id)
                         |> filter kind == "blocks"
                         |> join b in cards.get(from_card)
                         |> filter not b.done)
    |> map { id, list_id, title, rank, due, assignee, done }
}
```

## 7. Was Tafel von Mesa verlangt

Diese Liste ist der eigentliche Ertrag des Konzepts: Lücken, die erst am echten Projekt sichtbar werden. Jede Anforderung wird vor ihrer Aufnahme an den Leitprinzipien des Bauplans gemessen.

| Nr. | Anforderung | Warum Tafel sie braucht | Stand im Bauplan | Vorschlag |
| --- | --- | --- | --- | --- |
| A1 | **Bindungsbedingung für Rollen** (`bind_if`) mit automatischem Entzug | Rollen je Board. Ohne sie müsste das Gateway die Mitgliedschaft prüfen und gehörte für alle Boards zur vertrauenswürdigen Basis. Mit ihr ist `ctx.board` eine einfache Gleichheit, und die Live-Sichten bleiben abonnierbar. | Neu. Der Server prüft bisher nur, ob das Gateway die Rolle binden darf und ob der Kunde existiert. Regeln mit `exists` sind in Phase 2b nicht abonnierbar. | Bedingung aus dem Regelfragment (Vergleiche, `exists`), beim Binden geprüft. Eine Schreiboperation auf der Mitgliedschaftstabelle beendet betroffene Unter-Sitzungen. Wird Teil von Satz N2. |
| A2 | **`count` über einen Indexbereich** innerhalb einer `txn` | WIP-Limit | Aggregate kommen erst mit Phase 3 | Ein `count` ohne Gruppierung als eigener, früher Baustein mit Kosten O(log n + k) |
| A3 | **Mehrere Rollen in `@export`** | Dieselbe Sicht für Viewer, Mitglieder und Agenten | Beispiele zeigen eine Rolle | Liste erlauben. Jede Rolle erhält ihre eigene Projektion und ihren eigenen Plan. |
| A4 | **Vergleich ohne Groß- und Kleinschreibung** | Suche nach Titel | Ausdrücklich nicht in Version 1 | Zunächst ein Feld `title_fold`, das die Anwendung füllt. Später eine definierte Funktion `fold()` mit Semantik in allen Fassungen. |
| A5 | **Mengen-Schreiboperationen mit begrenzter Eingabe** in normalen `txn` | Erwähnungen an mehrere Nutzer, Ränge einer Liste neu verteilen | `insert_all` nur in `@admin` | `insert_all` und `update_all` über eine Parameterfolge mit Pflichtgrenze `@max_rows`, mit denselben Regeln je Zeile |
| A6 | **Begrenzte Folgen als Parameter** (`Seq<Mention> @max_rows(20)`) | Erwähnungen | Parameter sind skalar oder Datensätze | Folgen mit fester Obergrenze. Das Protokoll lehnt längere ab, bevor der Server sie liest. |
| A7 | **Optionale Felder in Indexschlüsseln** | Karten nach Zuständigem | Schlüsselkodierung kennt kein `none` | Feste Kodierung für `none`, die vor allen Werten sortiert. Ergänzung von Satz N4. |
| A8 | **Rolle ohne Nutzerbezug mit eigenem Akteur** | Agenten im Verlauf | Rollen tragen beliebige Kontextwerte | Kein neues Konzept nötig. Nur Konvention: Agenten binden einen Dienstnutzer. |

## 8. Meilensteine

Jeder Meilenstein ist ein dünner Durchstich durch alle Schichten von Mesa. Tafel kann danach etwas Neues, und Mesa kann genau so viel mehr, wie dafür nötig ist.

| Meilenstein | Tafel kann danach | Mesa liefert dafür | Bauplan | Abnahme |
| --- | --- | --- | --- | --- |
| **M0 Vorbereitung** | – | Repo, CI, Schema und Operationen von Tafel als `.mesa` und als SQL, Testdaten, Lean-Projekt mit Probesatz N4 | Phase 0 | CI grün, SQL-Fassung läuft auf SQLite |
| **M1 Lesen** | Ein Kommandozeilenwerkzeug zeigt Boards, Listen und Karten aus Testdaten. | Parser und Typprüfung für Schema, Rollen ohne `bind_if` und Leseabfragen, L-IR mit Guard, Referenzinterpreter, Lean-Semantik N1, A3 | Phase 1 | Jede Leseoperation gleich SQLite auf Zufallsdaten, Zugriffstests grün |
| **M2 Schreiben** | Karten anlegen, verschieben mit WIP-Limit, kommentieren, Verlauf | `txn`, `proc`, Vorgangs-ID, LMDB, Unix-Socket, generierter Server und Rust-Client, Indexpflege, A2, A5, A6 | Phase 2 | Differentialtests mit Schreibfolgen, Wiederholung erzeugt keine zweite Karte, Abbruch hinterlässt nichts |
| **M3 Team und Web** | Web-Frontend, mehrere Nutzer und Boards, Rollen, Eingang, „Was kann ich jetzt tun?“, Agenten | A1, Gateways, Identitätsdatei, Feldregeln, Guard-Prüfer mit N2 und N3, TypeScript-SDK, A7 | Phase 2 und 2a | Viewer sieht keine Notizen, Entzug der Mitgliedschaft beendet die Sitzung, TypeScript- und Rust-Client bestehen dieselben Protokolltests |
| **M4 Live** | Board, Kommentare, Verlauf und Eingang aktualisieren sich sofort. | `@watch` für eine Tabelle mit Partition | Phase 2b | Cache gleich Neuberechnung nach jeder Änderungsfolge, zwei Boards bleiben getrennt |
| **M5 Alltag** | Wir benutzen Tafel selbst. Trello-Import, Ränge neu verteilen. | Backup und Restore, Migrationen, Paginierung, Ergebnisgrenzen, `@admin` und `mesa load`, **Leistungsmessung mit den Abfragen von Tafel** gegen PostgreSQL und SQLite | Phase 2 und 0 | Restore unter Schreiblast, Schemaänderung per Migration ohne Datenverlust, Messbericht liegt vor |
| **M6 Später** | Statistik je Spalte, Volltextsuche, Personendaten löschen, Verlauf als Plugin | Aggregate, `fold()`, Phase 2e, Quellerweiterung `history` | Phasen 2d, 2e, 3 | Je nach Funktion |

Zwei Regeln gelten für alle Meilensteine:

- **Der Bauplan bleibt die Leitplanke.** Eine Anforderung von Tafel kommt nur in die Sprache, wenn sie eine festgelegte Semantik hat und sich prüfen lässt. Sonst passt Tafel sich an, nicht Mesa.
- **Tafel benutzt nur Mesa.** Kein Nebenspeicher und keine direkte Abfrage an der Datenbank vorbei. Wo Mesa etwas noch nicht kann, wartet die Funktion von Tafel.

## 9. Aufbau von Tafel

| Teil | Aufgabe | Ab |
| --- | --- | --- |
| `tafel-db/` | Die `.mesa`-Dateien und `mesa.toml` von Tafel. Zugleich der Referenzfall für den Mesa-Compiler. | M0 |
| `tafel-cli` | Kommandozeilenwerkzeug in Rust über den generierten Rust-Client. Erster Nutzer jeder neuen Funktion. | M1 |
| Mesa-Server | Der von Mesa erzeugte Server für Tafel | M2 |
| `tafel-web` | Gateway `web` in Node.js mit dem TypeScript-SDK, dazu das Frontend. Anmeldung und Sitzungen liegen im Gateway. | M3 |
| `tafel-agentd` | Gateway `agentd` für Agenten, etwa als MCP-Server, damit Claude Karten anlegen und kommentieren kann | M3 |

## 10. Offene Entscheidungen

- [ ] **Frontend.** Vorschlag: TypeScript mit einem schlanken Framework und einer Befehlspalette. Die Wahl betrifft Mesa nicht, nur das SDK muss passen.
- [ ] **Anmeldung im Gateway.** Für den Eigengebrauch reicht zunächst ein lokales Konto. Später Passkeys oder ein bestehender Anbieter.
- [ ] **Rollen je Board oder eine Rolle mit Board-Parameter pro Aufruf.** Das Konzept wählt Rollen je Board, weil dann `ctx.board` fest ist und Live-Sichten einfach bleiben.
- [ ] **A1 bis A7 einzeln entscheiden**, jeweils mit Eintrag in `adr/` des Mesa-Repos, bevor der Meilenstein beginnt, der sie braucht.
- [ ] **Name.** Tafel ist ein Arbeitsname.
