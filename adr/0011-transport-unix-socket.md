# 0011 – Transport: Unix-Socket auf allen Systemen, später QUIC

**Status:** angenommen (Rückfrage am 2026-12-17)  
**Datum:** 2026-12-17  
**Bezug:** MVP-Konzept 0.3, Abschnitte 2, 6 und 8; Bauplan v0.13, Schicht „Kommunikation“ (`Transport`-Trait) und Abschnitt 5 (Identität)

## Problem

Server und Client sprechen laut Konzept über einen Unix-Socket. In Rust gibt es `std::os::unix::net` nur auf Unix-Systemen. Entwickelt wird aber auch unter Windows. Außerdem soll es später neben dem lokalen Socket einen Zugang über das Netz geben.

## Optionen

1. **Unix-Socket auf allen Systemen:** auf Linux und macOS aus `std`, auf Windows (ab Windows 10 1803, `AF_UNIX`) über die Bibliothek `uds_windows`.
2. **TCP über Loopback** auf Windows oder überall: nur `std`, aber ohne Identität des Aufrufers und nicht im Sinne des Konzepts.
3. **Named Pipes** auf Windows: Sie liefern eine lokale Identität, brauchen aber `unsafe` oder eine Bibliothek wie `interprocess`, und das Adressmodell ist ein anderes.
4. **UDP:** Das Protokoll braucht einen zuverlässigen, geordneten Bytestrom. Mit UDP müssten Bestätigung, Wiederholung und Zerlegung nachgebaut werden.

## Entscheidung

- **Im MVP gibt es nur Unix-Sockets, auf allen Systemen.** Auf Windows kommen sie aus `uds_windows`. `socket = "./run/todo.sock"` in `mesa.toml` gilt überall, Konzept §4.2 bleibt unverändert.
- **Es gibt keinen TCP-Transport im MVP und kein UDP.**
- **Für den späteren Zugang über das Netz ist QUIC vorgesehen,** mit eigener Authentisierung. Dafür kommt dann ein eigenes ADR.
- **Nahtstelle ist der `Transport`-Trait aus dem Bauplan.** Er liefert Bytestromverbindungen. Beim Annehmen einer Verbindung gibt der Server eine Beschreibung des Gegenübers mit, die im MVP niemand auswertet. Rahmenformat, Methoden-IDs, Vorgangs-ID und Verteilung bleiben vom Transport unabhängig.
- **Kein stiller Wechsel zwischen Transporten.** Der Client verbindet sich mit genau der Adresse, die man ihm gibt.

## Begründung

Der Unix-Socket entspricht dem Konzept und dem Identitätsmodell des Bauplans: Dienste werden über ihr Betriebssystemkonto erkannt. Mit `uds_windows` gilt er auch unter Windows, ohne `unsafe` in eigenem Code. QUIC bietet für das Netz zuverlässige, geordnete Ströme mit eingebautem TLS. Ein TCP-Zwischenschritt würde eine Konfiguration und eine Angriffsfläche schaffen, die später wieder ersetzt würden.

## Folgen

- Neue Abhängigkeit in S4: `uds_windows`, nur für Windows (`[target.'cfg(windows)'.dependencies]`).
- **Rollen auf Windows:** `AF_UNIX` liefert dort keine Peer-Credentials, nur die Prozess-ID des Gegenübers. Bevor auf Windows Rollen gelten, braucht es eine eigene Entscheidung.
- **Pfadlänge:** Socketpfade sind auf etwa 108 Bytes begrenzt. Der Server prüft das beim Start und meldet einen zu langen Pfad klar.
- **Messungen in S6:** Die Hypothese des Bauplans bezieht sich auf PostgreSQL über einen Unix-Socket. Die maßgebliche Messung läuft unter Linux; Messungen unter Windows stehen gesondert im Bericht.
