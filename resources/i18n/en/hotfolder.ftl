# SPDX-License-Identifier: GPL-3.0-or-later
# Findings of the hotfolder (hotfolder-finding-<code>, spec hotfolder 3.3).

hotfolder-finding-e-hf-config-syntax =
    The configuration cannot be read: { $message }{ $line ->
        [0] {""}
       *[other] { " " }(line { $line }, column { $column })
    }
hotfolder-finding-e-hf-duplicate-name = Two hotfolders are called “{ $name }”.
hotfolder-finding-e-hf-dir-missing = The folder “{ $path }” is missing or is not a folder.
hotfolder-finding-e-hf-dir-overlap = The folder “{ $path }” overlaps the input folder “{ $other }” of the hotfolder “{ $name }”.
hotfolder-finding-e-hf-template =
    { $problem ->
        [missing] The template “{ $template }” is not in the library.
        [unknown] The template “{ $template }” has no parameter “{ $param }”.
       *[value] The value “{ $value }” is not valid for the parameter “{ $param }”.
    }
hotfolder-finding-e-hf-regex =
    { $problem ->
        [unknown-group] The group “{ $group }” is not a parameter of the template.
        [no-group] The expression needs a named group “group”.
       *[syntax] The expression cannot be compiled: { $detail }
    }
hotfolder-finding-e-hf-cycle = The chaining forms a circle: { $chain }
hotfolder-finding-e-hf-action =
    { $problem ->
        [program] The “run” action needs an absolute program path.
        [url] The “webhook” action needs an https or http address.
        [header] The “webhook” action needs “header” and “header_env” together.
        [chain] The “chain” action does not name an existing hotfolder.
        [subdir] The subfolder of the action leaves the target folder.
       *[target] The action has no target folder.
    }
hotfolder-finding-e-hf-mapped-drive = “{ $path }” lies on a mapped network drive. Windows services do not see it; use the UNC path.
hotfolder-finding-w-hf-http = The webhook to “{ $host }” is sent unencrypted (http).
hotfolder-finding-w-hf-network-events = “{ $path }” lies on a network drive; switch on “polling_only”.
hotfolder-finding-w-hf-no-error-action = There is no error action, and the error folder “{ $path }” lies next to the input folder.
hotfolder-finding-e-hf-pattern =
    { $problem ->
        [unknown] The pattern names the unknown variable “{ $variable }”.
       *[syntax] The pattern is malformed at “{ $variable }”.
    }
hotfolder-finding-e-hf-sidecar-invalid =
    { $problem ->
        [size] The sidecar file is larger than 64 KB ({ $detail } bytes).
        [template] The sidecar file must not name a template as a path: { $detail }
        [profile] The sidecar file must not name an output profile as a path: { $detail }
        [param] “{ $detail }” is not a parameter name.
        [pages] The page selection may only name file names: { $detail }
        [subdir] The subfolder “{ $detail }” is not allowed.
        [version] Version { $detail } of the sidecar file is not supported.
       *[json] The sidecar file is not valid: { $detail }
    }
hotfolder-finding-e-hf-sidecar-conflict = Two different sidecar files in one group: “{ $first }” and “{ $second }”.
hotfolder-finding-e-hf-owned = This configuration is already being processed: { $owner }
hotfolder-finding-e-hf-too-large = An input file is larger than allowed.
hotfolder-finding-e-hf-unstable = An input file was not completely written in time.
hotfolder-finding-e-hf-data-missing = The data source of an input file is missing.
hotfolder-finding-e-hf-data-conflict = The input files of a batch name different data sources.
hotfolder-finding-e-hf-check = The check reports errors; see the log for details.
hotfolder-finding-e-hf-input = An input file cannot be used.
hotfolder-finding-e-hf-encrypted = An input file is encrypted and no password fits.
hotfolder-finding-e-hf-io = Reading or writing failed.
hotfolder-finding-e-hf-internal = Processing stopped; see the log for details.
hotfolder-finding-e-hf-timeout = The job exceeded the time limit.
hotfolder-finding-e-hf-memory = The job exceeded the memory limit.
hotfolder-finding-e-hf-input-changed = An input file is missing or was changed.
hotfolder-finding-e-hf-cancelled = The job was cancelled.

# Status in the notification area (spork-hotfolderd tray, spec hotfolder 11.2).
tray-look-ready = Hot folders ready
tray-look-working = Hot folders working
tray-look-error = Hot folder errors
tray-look-offline = No hot folder service connected
tray-part-idle = ready
tray-part-paused = paused
tray-part-disabled = disabled
tray-part-unreadable = input folder not readable
tray-part-waiting = { $count } waiting
tray-part-running = { $count } running
tray-part-errors = { $count ->
        [one] 1 error in 24 h
       *[other] { $count } errors in 24 h
    }
tray-none = No hot folders yet
tray-open = Open Spork Imposer
tray-pause-all = Pause all
tray-resume-all = Resume all
tray-logs = Open log folder
tray-quit = Quit
tray-notify-title = Error in hot folder “{ $name }”
tray-notify-body = { $count ->
        [one] A job failed.
       *[other] { $count } jobs failed.
    }
