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
