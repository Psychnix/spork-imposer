# Sicherheitsrichtlinie

## Sicherheitslücken melden
Bitte melde Sicherheitslücken **nicht** in öffentlichen Issues, Discussions oder Pull Requests.

Melde sie privat über GitHub: Reiter **Security** → **Report a vulnerability**, direkt unter <https://github.com/Psychnix/spork-imposer/security/advisories/new>. Die Meldung sehen nur die Betreuer des Projekts.

Hilfreich sind:
- die betroffene Komponente (Desktop-App, Kommandozeile, Hotfolder-Dienst, Worker) und die Version oder der Commit;
- das Betriebssystem;
- Schritte zum Nachvollziehen, bei Bedarf mit Beispieldatei. Bitte nur Dateien schicken, die du weitergeben darfst, und keine echten Kundendaten;
- die Auswirkung, soweit bekannt.

## Was uns besonders interessiert
Spork Imposer liest fremde PDF-, Bild- und Auftragsdateien und läuft als Hotfolder-Dienst unbeaufsichtigt. Besonders wichtig sind deshalb:
- Speicherfehler oder Codeausführung beim Lesen präparierter Dateien;
- Lesen oder Schreiben außerhalb der eingerichteten Ordner;
- Netzwerkzugriffe, die niemand eingerichtet hat, und Zugangsdaten oder persönliche Daten in Logs und Diagnosepaketen.

Lücken in mitgelieferten Bibliotheken (zum Beispiel PDFium, qpdf, zlib, libjpeg, libzint) melde bitte auch beim jeweiligen Projekt. Hier zählt, welche Version wir ausliefern.

## Ablauf
- Spork Imposer wird derzeit von einer Person betreut. Der Eingang wird so bald wie möglich bestätigt.
- Die Lücke wird im privaten Advisory besprochen und behoben. Danach wird das Advisory veröffentlicht. Auf Wunsch wirst du dort als Finder genannt.

## Unterstützte Versionen
Es gibt noch kein Release. Bis dahin wird nur der aktuelle Stand von `main` korrigiert. Ab dem ersten Release steht hier, welche Versionen Korrekturen bekommen.

---

# Security policy

## Reporting a vulnerability
Please do **not** report vulnerabilities in public issues, discussions or pull requests.

Report them privately on GitHub: tab **Security** → **Report a vulnerability**, or directly at <https://github.com/Psychnix/spork-imposer/security/advisories/new>. Only the project maintainers can see the report.

Helpful details:
- the affected component (desktop app, command line, hotfolder service, worker) and the version or commit;
- the operating system;
- steps to reproduce, with a sample file if needed. Please send only files you may share, and no real customer data;
- the impact, as far as known.

## What matters most
Spork Imposer reads PDF, image and job files from others and runs unattended as a hotfolder service. Of particular interest are:
- memory errors or code execution when reading crafted files;
- reading or writing outside the configured folders;
- network access nobody configured, and credentials or personal data in logs and diagnostic packages.

Please also report vulnerabilities in bundled libraries (for example PDFium, qpdf, zlib, libjpeg, libzint) to the respective project. What matters here is the version we ship.

## Process
- Spork Imposer is currently maintained by one person. Receipt is confirmed as soon as possible.
- The vulnerability is discussed and fixed in the private advisory, which is then published. On request, you are credited there as the reporter.

## Supported versions
There is no release yet. Until then, only the current state of `main` is fixed. From the first release on, this section lists which versions receive fixes.
