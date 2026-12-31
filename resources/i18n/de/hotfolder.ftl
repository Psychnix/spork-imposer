# SPDX-License-Identifier: GPL-3.0-or-later
# Befunde des Hotfolders (hotfolder-finding-<code>, Spec hotfolder 3.3).

hotfolder-finding-e-hf-config-syntax =
    Die Konfiguration ist nicht lesbar: { $message }{ $line ->
        [0] {""}
       *[other] { " " }(Zeile { $line }, Spalte { $column })
    }
hotfolder-finding-e-hf-duplicate-name = Zwei Hotfolder heißen „{ $name }“.
hotfolder-finding-e-hf-dir-missing = Der Ordner „{ $path }“ fehlt oder ist kein Ordner.
hotfolder-finding-e-hf-dir-overlap = Der Ordner „{ $path }“ überschneidet sich mit dem Eingangsordner „{ $other }“ des Hotfolders „{ $name }“.
hotfolder-finding-e-hf-template =
    { $problem ->
        [missing] Die Vorlage „{ $template }“ ist nicht in der Bibliothek.
        [unknown] Die Vorlage „{ $template }“ hat keinen Parameter „{ $param }“.
       *[value] Der Wert „{ $value }“ ist für den Parameter „{ $param }“ ungültig.
    }
hotfolder-finding-e-hf-regex =
    { $problem ->
        [unknown-group] Die Gruppe „{ $group }“ ist kein Parameter der Vorlage.
        [no-group] Der Ausdruck braucht eine benannte Gruppe „group“.
       *[syntax] Der Ausdruck ist nicht übersetzbar: { $detail }
    }
hotfolder-finding-e-hf-cycle = Die Verkettung bildet einen Kreis: { $chain }
hotfolder-finding-e-hf-action =
    { $problem ->
        [program] Nachaktion „run“ braucht einen absoluten Programmpfad.
        [url] Nachaktion „webhook“ braucht eine Adresse mit https oder http.
        [header] Nachaktion „webhook“ braucht „header“ und „header_env“ zusammen.
        [chain] Nachaktion „chain“ nennt keinen vorhandenen Hotfolder.
        [subdir] Der Unterordner der Nachaktion verlässt den Zielordner.
       *[target] Der Nachaktion fehlt der Zielordner.
    }
hotfolder-finding-e-hf-mapped-drive = „{ $path }“ liegt auf einem zugeordneten Netzlaufwerk. Windows-Dienste sehen es nicht; verwenden Sie den UNC-Pfad.
hotfolder-finding-w-hf-http = Der Webhook an „{ $host }“ überträgt unverschlüsselt (http).
hotfolder-finding-w-hf-network-events = „{ $path }“ liegt auf einem Netzlaufwerk; schalten Sie „polling_only“ ein.
hotfolder-finding-w-hf-no-error-action = Es gibt keine Fehleraktion, und der Fehlerordner „{ $path }“ liegt neben dem Eingangsordner.
hotfolder-finding-e-hf-pattern =
    { $problem ->
        [unknown] Das Muster nennt die unbekannte Variable „{ $variable }“.
       *[syntax] Das Muster ist fehlerhaft bei „{ $variable }“.
    }
hotfolder-finding-e-hf-sidecar-invalid =
    { $problem ->
        [size] Die Sidecar-Datei ist größer als 64 KB ({ $detail } Bytes).
        [template] Die Sidecar-Datei darf keine Vorlage als Pfad nennen: { $detail }
        [profile] Die Sidecar-Datei darf kein Ausgabeprofil als Pfad nennen: { $detail }
        [param] „{ $detail }“ ist kein Parametername.
        [pages] Die Seitenauswahl darf nur Dateinamen nennen: { $detail }
        [subdir] Der Unterordner „{ $detail }“ ist nicht erlaubt.
        [version] Die Version { $detail } der Sidecar-Datei wird nicht unterstützt.
       *[json] Die Sidecar-Datei ist ungültig: { $detail }
    }
hotfolder-finding-e-hf-sidecar-conflict = Zwei verschiedene Sidecar-Dateien in einer Dateigruppe: „{ $first }“ und „{ $second }“.
hotfolder-finding-e-hf-owned = Diese Konfiguration wird schon verarbeitet: { $owner }
hotfolder-finding-e-hf-too-large = Eine Eingabedatei ist größer als erlaubt.
hotfolder-finding-e-hf-unstable = Eine Eingabedatei wurde nicht rechtzeitig fertig geschrieben.
hotfolder-finding-e-hf-data-missing = Die Datenquelle zu einer Eingabedatei fehlt.
hotfolder-finding-e-hf-data-conflict = Die Eingabedateien eines Stapels nennen verschiedene Datenquellen.
hotfolder-finding-e-hf-check = Die Prüfung meldet Fehler; Einzelheiten stehen im Protokoll.
hotfolder-finding-e-hf-input = Eine Eingabedatei ist nicht verwendbar.
hotfolder-finding-e-hf-encrypted = Eine Eingabedatei ist verschlüsselt, und kein Passwort passt.
hotfolder-finding-e-hf-io = Lesen oder Schreiben ist gescheitert.
hotfolder-finding-e-hf-internal = Die Verarbeitung ist abgebrochen; Einzelheiten stehen im Protokoll.
hotfolder-finding-e-hf-timeout = Der Auftrag hat das Zeitlimit überschritten.
hotfolder-finding-e-hf-memory = Der Auftrag hat das Speicherlimit überschritten.
hotfolder-finding-e-hf-input-changed = Eine Eingabedatei fehlt oder wurde verändert.
hotfolder-finding-e-hf-cancelled = Der Auftrag wurde abgebrochen.

# Statusanzeige im Infobereich (spork-hotfolderd tray, Spec hotfolder 11.2).
tray-look-ready = Hotfolder bereit
tray-look-working = Hotfolder arbeiten
tray-look-error = Fehler bei den Hotfoldern
tray-look-offline = Kein Hotfolder-Dienst verbunden
tray-part-idle = bereit
tray-part-paused = angehalten
tray-part-disabled = deaktiviert
tray-part-unreadable = Eingangsordner nicht lesbar
tray-part-waiting = { $count } wartend
tray-part-running = { $count } läuft
tray-part-errors = { $count ->
        [one] 1 Fehler in 24 h
       *[other] { $count } Fehler in 24 h
    }
tray-none = Noch keine Hotfolder
tray-open = Spork Imposer öffnen
tray-pause-all = Alle anhalten
tray-resume-all = Alle fortsetzen
tray-logs = Protokollordner öffnen
tray-quit = Beenden
tray-notify-title = Fehler im Hotfolder „{ $name }“
tray-notify-body = { $count ->
        [one] Ein Auftrag ist fehlgeschlagen.
       *[other] { $count } Aufträge sind fehlgeschlagen.
    }
