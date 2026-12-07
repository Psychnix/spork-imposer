# 01 – Zielgruppen, Arbeitsabläufe und Anforderungen

> Für wen Spork Imposer gebaut wird und was ein Ausschießprogramm in der Druckvorstufe leisten muss. Verbindlich sind der Funktionskatalog (Kap. 02) und die Designprinzipien (7.1).

## 1.1 Zielgruppen und Rollen
- **Druckvorstufe im Bogenoffset** (Akzidenzen, Bücher, Zeitschriften): Falzbogen und Signaturplan, Druck- und Wendearten, Platte, Daten für Druck und Weiterverarbeitung.
- **Digitaldruck und Copyshop:** viele kleine Auflagen, Broschüren und Nutzenware, personalisierte Drucksachen, Weiterverarbeitung auf Schneid- und Rillautomaten.
- **Großformat und Werbetechnik:** Kacheln, Sammelformen, Konturschnitt auf Schneideplottern.
- **Buchbinderei, Kleinverlag, Selbstverlag:** Lagen, Fadenheftung, Leseexemplar und Falzdummy zur Abstimmung.
- **Integratoren** (Webshop, Auftragsverwaltung, Workflow-System): CLI, Job-JSON, Hotfolder, JDF/XJDF.
- **Rollen:** Bediener (täglich, schnell, tastaturnah) · Gelegenheitsnutzer (Schnellstart, Vorschläge) · Administrator (Vorlagen, Hotfolder, Team-Bibliothek).
- **Arbeitssituation:** viele kleine Aufträge unter Termindruck. Ein Fehler im Ausschießen zeigt sich oft erst an der Maschine oder in der Weiterverarbeitung und wird dort teuer. Offset und Digitaldruck sind gleichrangig (0.2).

## 1.2 Produktarten und Arbeitsablauf
- **Produktarten** wie im Schnellstart (7.8): Broschüre, Buch/Katalog, Falzflyer, Visitenkarten und andere Nutzen, Etiketten, nummerierte Tickets, Poster/Kacheln, Kalender und Blöcke mit Kopfbindung, Sammelform, Freie Montage.
- **Grundablauf:** PDF ablegen (Analyse im Hintergrund) → Produkt wählen → Endformat, Seitenzahl und Bindung vorausgefüllt → Presse und Papier → Layout-Vorschläge mit Kennzahlen → in den Arbeitsbereichen Seiten, Ausschießen, Marken und Falzen verfeinern → Ausgabe: Ausgabevorschau, Prüfung, PDF und Datenexporte → als Vorlage für Hotfolder und CLI sichern.
- **Wiederkehrende Aufträge** laufen über Vorlage und Hotfolder oder über die CLI ohne Oberfläche. Jeder Schritt ist jederzeit erreichbar.

## 1.3 Leistungsschwerpunkte (IDs nach Kap. 02)
Geordnet nach dem Produktionsweg.
- **Quellen und Seiten vorbereiten:** PDF-Import mit Reparatur und Quellanalyse (A01, A08), Rasterbilder (A02, A03), Seitenfolge je Produktteil (B01), Bereichsausdrücke (B02), Anpassungen je Seite (B09), Boxen bearbeiten und Anschnitt erzeugen (B10, B11).
- **Gefalzte Produkte planen:** Falzschema-Katalog mit Simulation und eigene Schemata (C05, C06), Signaturplan (C07), Rückstich-, Klebe- und Fadenheftung (C01, C02), Lagen und Doppelnutzen (C03), Bundzuwachs (C08, C09), Mehrteiler mit Rückenbreite (C10), Buchdecken (C11), Falzflyer (C12), Kopfbindung (C13).
- **Nutzen und Montage planen:** Step & Repeat mit Auto-Fit (C14) und Belegungsmustern (C15), Dutch Cut (C16), Etikettenraster (C17), N-up fortlaufend (C18), Schneiden & Stapeln (C19), Kacheln (C20), Freie Montage (C21), Sammelform (C22, C23).
- **Bogen, Presse, Papier:** Pressen- und Papier-Bibliothek (D01, D02), Laufrichtung (D03), Auto-Bogengröße (D05), Druckarten (D06), Duplex-Wendeart (D07), Platte (D08); Abstände und Anschnitt nach JDF-StripCell (E01–E04).
- **Planung und Kosten:** Seitenverteilung auf Layouts (C24), Layout-Vorschläge mit Kostenmodell (C25), Ergiebigkeit und Kosten (D09), Überschreibungen je Nutzen (C26).
- **Marken:** Schnitt-, Falz- und Flattermarken (F01–F03), Passkreuze und Farbkontrollstreifen (F04, F06), Überdrucken und Freistellrand (F07), Bogenbeschriftung und Textmarken (F11, F12), Nummerierung (F15), Barcodes (F16), Sichtbarkeit und Versatz nach Regeln (F20, F21), Kollisionsprüfung (F22), Markensätze (F19).
- **Variable Daten:** Datenquellen, Felder, getrennte Ausgabe und Datensatzprüfung (G01–G07).
- **Ausgabe:** PDF und PDF/X mit Ausgabeprofilen (I01–I03), bitidentische Ausgabe (I04), Aufteilen und Ausgabelage (I05, I06), große Bögen (I07), Proofs und Laufzettel (I08, I09).
- **Druck und Weiterverarbeitung:** Duplex-Passerkorrektur je Presse (D10), JDF/XJDF und CIP3 (I11, I12), Schnittdaten und Schnittplan (I13, H10), Passermarken für Schneideplotter und Schneid-/Rillautomaten (F08), Verarbeitungsebenen (F10), Marken entlang einer Kante (F09).
- **Über alle Schritte:** Prüfung und Vorschau (H01–H10), Automatisierung und Integration (J01–J12), Oberfläche und Plattform (K01–K17).

## 1.4 Anforderungen an die Bedienung
Verbindlich sind die Designprinzipien in 7.1. Abgenommen wird nach der Audit-Checkliste in 7.11 (M14).

## 1.5 Rahmenbedingungen
- **Plattform:** Windows, macOS und Linux; Desktop-App, CLI und Hotfolder-Dienst aus einer Engine (0.2). Sehr große Dateien und Datenmengen (Budgets 9.4).
- **Unterstützte Systeme** (festgelegt 2026-12-06):

  | System | Versionen | Getestet von |
  |---|---|---|
  | Windows | Windows 10 22H2 und Windows 11, 64 Bit (x86-64) | CI (Windows Server) bei jedem PR; Windows 10 auf dem Rechner des Projektinhabers |
  | macOS | macOS 13 und neuer, Apple Silicon und Intel (PDFium verlangt macOS 13, ADR-0005) | CI (Apple Silicon) bei jedem PR; Mac-Tester |
  | Linux | 64 Bit (x86-64), glibc ab 2.35 (z. B. Ubuntu 22.04, Debian 12, Fedora 36 und rollende Distributionen wie CachyOS), X11 oder Wayland mit libxkbcommon (unter X11 auch libxkbcommon-x11), Vulkan oder OpenGL 3.3 / OpenGL ES 3.0 (ADR-0013) | CI (Ubuntu 24.04 und CachyOS) bei jedem PR; Cloud-Umgebung |

  - Die Mindestversionen werden beim Bauen erzwungen: macOS über das Deployment-Target 13.0, Windows über das MSVC-Ziel von Rust (läuft ab Windows 10). Die glibc-Untergrenze prüft die CI an den gebauten Programmen.
  - Ältere macOS-Versionen als die des Mac-Testers sind nur über das Deployment-Target abgesichert (R19).
- **Offenheit:** GPL-3.0-or-later; Job-JSON, Vorlagen, Sidecar und Hotfolder-TOML mit JSON-Schema in `schema/` (J02, J08, Kap. 11); Betrieb ohne Netz, keine Telemetrie (ADR-012).
- **Sprache:** DE und EN zu 1.0 für Oberfläche, Hilfe und Handbuch; weitere über Weblate (K03, Kap. 11).
- **Unversehrte Daten:** Quellseiten werden als Form-XObjects platziert, weder gerastert noch farblich umgerechnet (Kap. 06).
- **Nicht-Ziele:** 0.2a.

## 1.6 Normen und Spezifikationen
- **PDF:** ISO 32000 (Seitenboxen, Form-XObjects, optionale Inhalte); PDF/X-4 und PDF/X-1a als Ausgabeziele; PDF/VT und PDF/X-6 in 2.x.
- **Auftragsdaten:** JDF 1.7, XJDF 2.1/2.2 (CIP4); CIP4 Pagination Catalog 1.5 als Falzkatalog und Testorakel (5.3); CIP3 PPF 3.0.
- **Verarbeitungsebenen:** ISO 19593-1. **Barrierefreiheit:** WCAG 2.2 AA (7.9).
- Umsetzung in Kap. 06 und 08; eigener (X)JDF-Serializer nach ADR-011.

## 1.7 Ziel des Projekts
Ein freies Ausschießprogramm für Offset und Digitaldruck: Desktop-App, CLI und Hotfolder-Dienst aus einer Engine, Job-JSON und Vorlagen als Schnittstelle zu Auftragsverwaltung und Workflow, gebaut für den täglichen Einsatz in der Vorstufe – vom Kunden-PDF bis zu den Daten für Druck und Weiterverarbeitung.
