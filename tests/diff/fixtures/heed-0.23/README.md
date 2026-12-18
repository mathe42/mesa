# Speicher aus dem Stand mit heed

`data.mdb` ist ein TODO-Speicher, angelegt vom letzten Stand mit heed 0.23.1 (Commit 94974cf). Er wurde unter Linux (ubuntu:24.04, Rust 1.98.1) mit `generator.rs` erzeugt, als `tests/diff/src/bin/heed-fixture.rs` jenes Stands. `expected.txt` ist sein Inhalt, ausgegeben mit derselben Funktion wie `tests/diff/src/compat.rs`.

Der Test `tests/compat.rs` öffnet eine Kopie mit dem heutigen Stand (`mesa-lmdb`), vergleicht den Inhalt Zeile für Zeile und schreibt weiter darauf (ADR 0019). `generator.rs` wird nicht mit dem Repo übersetzt.
