# ADR-0024: Session-Client im Crate `spork-session`

## Status
Akzeptiert.

## Datum
2026-12-09

## Kontext
Plan 3.3 legt den Session-Client (`SessionHandle`, `MockSession`) in die App (`app/src/session/`). In M6b entstehen dazu die aufgezeichneten Sitzungen für rund 20 Referenzaufträge (`fixtures/mock-session/`). Aufgezeichnet wird mit der echten Session; wiedergegeben wird in Panel-Tests, in der Komponenten-Galerie und später im Hotfolder-Dienst und in Werkzeugen ohne Oberfläche. Läge der Client in der App, müsste das Aufzeichnen die App mitbauen, und Dienst und CLI könnten den Session-Thread nicht nutzen.

## Entscheidung
- `SessionHandle` (Session-Thread mit Kanälen), `MockSession`, `Recorder` und das Aufzeichnungsformat (`Recording`, `Exchange`) liegen in `crates/spork-session` (Modul `client`). Beide Clients implementieren dieselbe Schnittstelle `SessionClient`.
- Die App behält in `app/src/session/` nur ihre Anbindung: den Wecker (`request_repaint`), die Zuordnung von Antworten zu wartenden Panels und den Ansichtszustand je Fenster.
- `spork-session` bleibt frei von Oberflächen-Toolkits; der Wecker ist eine einfache Funktion.

## Konsequenzen
- Aufzeichnungen entstehen mit `cargo test -p spork-session` beziehungsweise einem kleinen Werkzeug im selben Crate, ohne App-Build.
- Hotfolder-Dienst und CLI können später denselben Session-Thread verwenden.
- Die Regel „kein Panel greift an der Session vorbei auf Engine oder Dateien zu“ (3.3) gilt unverändert: Panels sehen nur `SessionClient`.

## Alternativen/Fallback
- Client in der App wie geplant: verworfen, weil Aufzeichnen und Dienst dann die App bräuchten.
- Eigenes Crate `spork-session-client`: verworfen, weil es nur aus diesem Modul bestünde und dieselben Abhängigkeiten hätte.

## Verweise
- [03-architektur.md](../plan/03-architektur.md) (3.3, 3.4)
- [Spec Session-RPC](../specs/session-rpc.md) (Abschnitt 11)
- [ADR-0015](0015-session-rpc-transportunabhaengig.md)
