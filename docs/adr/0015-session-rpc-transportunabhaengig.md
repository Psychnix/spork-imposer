# ADR-0015: Session-RPC ohne festen Transport

## Status
Akzeptiert

## Datum
2026-12-05

## Kontext
Die Oberfläche spricht mit dem Rust-Kern. Im ersten Plan war diese Schnittstelle als Satz von Tauri-Commands gedacht. Dieselben Aufrufe braucht aber auch die Verbindung der App zum Hotfolder-Dienst, ein möglicher Electron-Rückfall und später eine REST-API.

## Entscheidung
Befehle, Ereignisse, Daten-Ausschnitte und der Ansichtszustand (Auswahl, aktiver Bogen) sind serde-Typen in `spork-session`. Der direkte Aufruf in der App, lokaler Socket, stdio und später REST sind dünne Adapter um diese eine Schnittstelle.

## Konsequenzen
- Ein Wechsel der Oberflächentechnik betrifft nur den Adapter. Seit ADR-0017 ruft die native Oberfläche die Schnittstelle im selben Prozess auf; Socket und spätere REST-API bleiben Adapter.
- Mehrere Fenster zeigen denselben Zustand, weil er in der Session liegt und nicht im Fenster.
- Die UI abonniert Ausschnitte statt des Gesamtzustands; große Aufträge bleiben flüssig.

## Alternativen/Fallback
–

## Verweise
- [03-architektur.md](../plan/03-architektur.md) (3.3, 3.4)
- [04-domaenenmodell.md](../plan/04-domaenenmodell.md) (4.9)
