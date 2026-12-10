// SPDX-License-Identifier: GPL-3.0-or-later

//! All German UI texts of the prototype in one place (later replaced by Fluent, ADR-0008).
//! Texts that belong to the sample job itself (names, field values, check messages) stay in
//! `sample.rs`.

use egui::Key;

use crate::icons::Icon;
use crate::lang::{Tx, tr};
use crate::model::{Ctx, Prov, Region, Tool, Workspace};
use crate::palette::Group;
use crate::panels::PanelId;
use crate::sample::{self, CHECKS, CheckTarget};
use crate::state::Dim;
use crate::tokens::Theme;

// --- Window and chrome -----------------------------------------------------------------------
/// Window title.
pub const WINDOW_TITLE: Tx = Tx::new(
    "Spork Imposer – Design-Prototyp",
    "Spork Imposer – design prototype",
);
/// Tag at the right of the header.
pub const PROTOTYPE_TAG: Tx = Tx::new(
    "Design-Prototyp · Beispieldaten",
    "Design prototype · sample data",
);
/// Document tabs.
pub const DOC_TABS: [&str; 2] = ["Broschüre_A5.spork", "Visitenkarten.spork"];
/// Name of the "+" tab.
pub const NEW_TAB: Tx = Tx::new("Neuer Auftrag", "New job");
/// Tooltip of the "+" tab.
pub const NEW_TAB_TIP: Tx = Tx::new(
    "Neuer Auftrag (Start und Schnellstart)",
    "New job (start page and quick start)",
);
/// Search field placeholder.
pub const SEARCH_PLACEHOLDER: Tx = Tx::new("Suchen oder Befehl …", "Search or command …");
/// Short placeholder for narrow windows.
pub const SEARCH_SHORT: Tx = Tx::new("Suchen …", "Search …");
/// Accessible name and tooltip of the search field.
pub const PALETTE_OPEN: Tx = Tx::new("Befehlspalette öffnen", "Open command palette");
/// Primary export button in the tab row.
pub const EXPORT_BUTTON: Tx = Tx::new("Exportieren ▸", "Export ▸");
/// Export button in the output panel.
pub const EXPORT: Tx = Tx::new("Exportieren", "Export");
/// Tooltip of the checks badge.
pub const CHECKS_BADGE_TIP: Tx = Tx::new("Prüfungen anzeigen", "Show checks");
/// Default status line.
pub const STATUS_HINT: Tx = Tx::new(
    "Klicken: auswählen · Umschalt: hinzufügen",
    "Click: select · Shift: add",
);
/// Pointer outside the sheet.
pub const POINTER_NONE: Tx = Tx::new("x – y –", "x – y –");
/// Sources status.
pub const SOURCES_OK: Tx = Tx::new("Quellen ✓", "Sources ✓");
/// No tasks.
pub const TASKS_NONE: Tx = Tx::new("keine", "none");
/// Shortcuts.
pub const SC_PALETTE: Tx = Tx::new("Strg+K", "Ctrl+K");
/// Shortcut export.
pub const SC_EXPORT: Tx = Tx::new("Strg+E", "Ctrl+E");
/// Shortcut undo.
pub const SC_UNDO: Tx = Tx::new("Strg+Z", "Ctrl+Z");
/// Shortcut redo.
pub const SC_REDO: Tx = Tx::new("Strg+Umschalt+Z", "Ctrl+Shift+Z");
/// Shortcut zoom to fit.
pub const SC_ZOOM_FIT: Tx = Tx::new("Strg+0", "Ctrl+0");
/// Shortcut new.
pub const SC_NEW: Tx = Tx::new("Strg+N", "Ctrl+N");
/// Shortcut open.
pub const SC_OPEN: Tx = Tx::new("Strg+O", "Ctrl+O");
/// Shortcut save.
pub const SC_SAVE: Tx = Tx::new("Strg+S", "Ctrl+S");
/// Shortcuts of the workspaces.
#[must_use]
pub fn sc_workspace(i: usize) -> String {
    crate::lang::shortcut(&format!("Ctrl+Alt+{}", i + 1))
}

// --- Menus -----------------------------------------------------------------------------------
/// Menu names.
pub const MENU_FILE: Tx = Tx::new("Datei", "File");
/// Menu.
pub const MENU_EDIT: Tx = Tx::new("Bearbeiten", "Edit");
/// Menu.
pub const MENU_JOB: Tx = Tx::new("Auftrag", "Job");
/// Menu.
pub const MENU_PAGES: Tx = Tx::new("Seiten", "Pages");
/// Menu.
pub const MENU_SHEET: Tx = Tx::new("Bogen", "Sheet");
/// Menu.
pub const MENU_MARKS: Tx = Tx::new("Marken", "Marks");
/// Menu.
pub const MENU_VIEW: Tx = Tx::new("Ansicht", "View");
/// Menu.
pub const MENU_WINDOW: Tx = Tx::new("Fenster", "Window");
/// Menu.
pub const MENU_AUTOMATION: Tx = Tx::new("Automatisierung", "Automation");
/// Menu.
pub const MENU_HELP: Tx = Tx::new("Hilfe", "Help");
/// Menu item.
pub const MENU_OPEN_SAMPLE: Tx = Tx::new("Beispielauftrag öffnen", "Open sample job");
/// Menu item.
pub const MENU_OPEN: Tx = Tx::new("Öffnen …", "Open …");
/// Menu item.
pub const MENU_SAVE: Tx = Tx::new("Speichern", "Save");
/// Menu item.
pub const MENU_QUIT: Tx = Tx::new("Beenden", "Quit");
/// Menu item.
pub const MENU_CUT: Tx = Tx::new("Ausschneiden", "Cut");
/// Menu item.
pub const MENU_COPY: Tx = Tx::new("Kopieren", "Copy");
/// Menu item.
pub const MENU_PASTE: Tx = Tx::new("Einfügen", "Paste");
/// Menu item.
pub const MENU_JOB_PROPERTIES: Tx = Tx::new("Auftragseigenschaften …", "Job properties …");
/// Menu item.
pub const MENU_ADD_SOURCE: Tx = Tx::new("Quelle hinzufügen …", "Add source …");
/// Menu item.
pub const MENU_ASSIGN: Tx = Tx::new("Seiten zuweisen …", "Assign pages …");
/// Menu item.
pub const MENU_ROTATE: Tx = Tx::new("Seite drehen", "Rotate page");
/// Menu item.
pub const MENU_ADD_SHEET: Tx = Tx::new("Bogen hinzufügen", "Add sheet");
/// Menu item.
pub const MENU_MARK_SET: Tx = Tx::new("Markensatz wählen …", "Choose mark set …");
/// Menu item.
pub const MENU_ADD_MARK: Tx = Tx::new("Marke hinzufügen", "Add mark");
/// Menu item.
pub const MENU_PALETTE: Tx = Tx::new("Befehlspalette", "Command palette");
/// Menu item.
pub const MENU_HOTFOLDER: Tx = Tx::new("Hotfolder einrichten …", "Set up hot folder …");
/// Menu item.
pub const MENU_PROCESSES: Tx = Tx::new("Abläufe …", "Processes …");
/// Menu item.
pub const MENU_MANUAL: Tx = Tx::new("Handbuch", "Manual");
/// Menu item.
pub const MENU_ABOUT: Tx = Tx::new("Über Spork Imposer", "About Spork Imposer");

// --- Commands --------------------------------------------------------------------------------
/// Command.
pub const CMD_EXPORT: Tx = Tx::new("Exportieren", "Export");
/// Command.
pub const CMD_UNDO: Tx = Tx::new("Rückgängig", "Undo");
/// Command.
pub const CMD_REDO: Tx = Tx::new("Wiederholen", "Redo");
/// Command.
pub const CMD_ZOOM_FIT: Tx = Tx::new("Zoom einpassen", "Fit zoom");
/// Command.
pub const CMD_SIDE_FRONT: Tx = Tx::new("Vorderseite anzeigen", "Show front");
/// Command.
pub const CMD_SIDE_BACK: Tx = Tx::new("Rückseite anzeigen", "Show back");
/// Command.
pub const CMD_SIDE_BOTH: Tx = Tx::new("Beide Seiten anzeigen", "Show both sides");
/// Command.
pub const CMD_NEXT_SHEET: Tx = Tx::new("Nächster Bogen", "Next sheet");
/// Command.
pub const CMD_PREVIOUS_SHEET: Tx = Tx::new("Vorheriger Bogen", "Previous sheet");
/// Command.
pub const CMD_NEW: Tx = Tx::new("Neuer Auftrag", "New job");

// --- Palette ---------------------------------------------------------------------------------
/// Accessible name of the palette dialog.
pub const PALETTE_NAME: Tx = Tx::new("Befehlspalette", "Command palette");
/// Hint in the empty search field.
pub const PALETTE_HINT: Tx = Tx::new(
    "Befehl, Einstellung, Panel oder Bogen suchen …",
    "Search command, setting, panel or sheet …",
);
/// Accessible name of the search field.
pub const PALETTE_SEARCH: Tx = Tx::new("Befehl suchen", "Search command");
/// No hits.
pub const PALETTE_EMPTY: Tx = Tx::new("Keine Treffer", "No results");
/// Pin tooltip.
pub const PIN: Tx = Tx::new("Anheften", "Pin");
/// Unpin tooltip.
pub const UNPIN: Tx = Tx::new("Lösen", "Unpin");

/// Accessible name of a pin button.
#[must_use]
pub fn pin_name(title: &str, pinned: bool) -> String {
    match (pinned, crate::lang::get() == crate::lang::Lang::De) {
        (true, true) => format!("„{title}“ lösen"),
        (false, true) => format!("„{title}“ anheften"),
        (true, false) => format!("Unpin “{title}”"),
        (false, false) => format!("Pin “{title}”"),
    }
}

/// Group heading in the palette.
#[must_use]
pub fn group_name(group: Group) -> &'static str {
    match group {
        Group::Pinned => tr("Angeheftet", "Pinned"),
        Group::Commands => tr("Befehle", "Commands"),
        Group::Settings => tr("Einstellungen", "Settings"),
        Group::Panels => tr("Panels", "Panels"),
        Group::Workspaces => tr("Arbeitsbereiche", "Workspaces"),
        Group::Sheets => tr("Bögen", "Sheets"),
        Group::Recent => tr("Zuletzt geöffnet", "Recently opened"),
    }
}

/// Palette entry that switches the theme.
#[must_use]
pub fn theme_title(current: Theme) -> String {
    match current {
        Theme::Dark => tr("Thema umschalten: Hell", "Switch theme: light").to_owned(),
        Theme::Light => tr("Thema umschalten: Dunkel", "Switch theme: dark").to_owned(),
    }
}

// --- Workspaces and panels -------------------------------------------------------------------
/// Name of a workspace.
#[must_use]
pub fn workspace_name(ws: Workspace) -> &'static str {
    match ws {
        Workspace::Start => tr("Start", "Start"),
        Workspace::Pages => tr("Seiten", "Pages"),
        Workspace::Impose => tr("Ausschießen", "Impose"),
        Workspace::Marks => tr("Marken", "Marks"),
        Workspace::Folds => tr("Falzen", "Folding"),
        Workspace::Output => tr("Ausgabe", "Output"),
        Workspace::Automation => tr("Automatisierung", "Automation"),
    }
}

/// Accessible name of a workspace tab.
#[must_use]
pub fn workspace_tab_name(name: &str) -> String {
    format!("{} {name}", tr("Arbeitsbereich", "Workspace"))
}

/// Accessible name of a document tab.
#[must_use]
pub fn doc_tab_name(name: &str, changed: bool) -> String {
    if changed {
        format!("{name} ({})", tr("geändert", "modified"))
    } else {
        name.to_owned()
    }
}

/// Panel title (also its accessible name).
#[must_use]
pub fn panel_title(panel: PanelId) -> &'static str {
    match panel {
        PanelId::Recent => tr("Zuletzt geöffnet", "Recently opened"),
        PanelId::DropZone => tr("Datei ablegen", "Drop file"),
        PanelId::QuickStart => tr("Schnellstart", "Quick start"),
        PanelId::Library => tr("Bibliothek", "Library"),
        PanelId::Examples => tr("Beispielaufträge", "Example jobs"),
        PanelId::News => tr("Neuigkeiten", "News"),
        PanelId::Sources => tr("Quellen", "Sources"),
        PanelId::PageGrid | PanelId::PageList => tr("Seiten", "Pages"),
        PanelId::Inspector => tr("Inspector", "Inspector"),
        PanelId::Checks => tr("Prüfungen", "Checks"),
        PanelId::History => tr("Verlauf", "History"),
        PanelId::Suggestions => tr("Layout-Vorschläge", "Layout suggestions"),
        PanelId::PagePreview => tr("Seitenvorschau", "Page preview"),
        PanelId::Structure => tr("Struktur", "Structure"),
        PanelId::Canvas => tr("Canvas", "Canvas"),
        PanelId::SheetBar => tr("Bogenleiste", "Sheet strip"),
        PanelId::Tasks => tr("Aufgaben", "Tasks"),
        PanelId::MarkList => tr("Marken-Liste", "Marks list"),
        PanelId::VariableData => tr("Variable Daten", "Variable data"),
        PanelId::FoldEditor => tr("Falzschema-Editor", "Fold scheme editor"),
        PanelId::FoldCatalog => tr("Falzschema-Katalog", "Fold scheme catalogue"),
        PanelId::Fold3d => tr("3D-Falzvorschau", "3D fold preview"),
        PanelId::SignaturePlan => tr("Signaturplan", "Signature plan"),
        PanelId::Creep => tr("Bundzuwachs", "Creep"),
        PanelId::OutputPreview => tr("Ausgabevorschau", "Output preview"),
        PanelId::OutputPanel => tr("Ausgabe", "Output"),
        PanelId::CutPlan => tr("Schnittplan", "Cut plan"),
        PanelId::Stats => tr("Statistik & Kosten", "Statistics & cost"),
        PanelId::Hotfolders => tr("Hotfolder", "Hotfolders"),
        PanelId::RuleEditor => tr("Regel-Editor", "Rule editor"),
        PanelId::Queue => tr("Warteschlange", "Queue"),
        PanelId::Log => tr("Protokoll", "Log"),
        PanelId::CliGenerator => tr("CLI-Befehlsgenerator", "CLI command generator"),
    }
}

/// Palette title of a panel (distinct from workspaces of the same name).
#[must_use]
pub fn panel_entry(panel: PanelId) -> String {
    match panel {
        PanelId::PageGrid => tr("Seiten (Raster)", "Pages (grid)").to_owned(),
        PanelId::PageList => tr("Seiten (kompakt)", "Pages (compact)").to_owned(),
        PanelId::OutputPanel => tr("Ausgabe (Panel)", "Output (panel)").to_owned(),
        other => panel_title(other).to_owned(),
    }
}

/// Label of an inspector field in the current language (the German label is the key).
#[must_use]
pub fn field_label(label: &str) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        return label.to_owned();
    }
    en_label(label).unwrap_or(label).to_owned()
}

/// English field and section labels.
fn en_label(label: &str) -> Option<&'static str> {
    Some(match label {
        "Name" => "Name",
        "Auftrag" => "Job",
        "Endformat" => "Trim size",
        "Seitenzahl" => "Page count",
        "Bogenformat" => "Sheet format",
        "Druckart" => "Work style",
        "Greiferrand" => "Gripper margin",
        "Ausrichtung" => "Alignment",
        "Kopfsteg" => "Head gutter",
        "Seitensteg" => "Side gutter",
        "Bundsteg" => "Spine gutter",
        "Vorfalz" => "Lip",
        "Anschnitt" => "Bleed",
        "Nutzung" => "Utilisation",
        "Bogenrotation" => "Sheet rotation",
        "Passermarken" => "Registration marks",
        "Länge" => "Length",
        "Abstand zum Anschnitt" => "Distance to bleed",
        "Bogen" => "Sheet",
        "Anordnung" => "Arrangement",
        "Kennzahlen" => "Key figures",
        "Erweitert" => "Advanced",
        "Teil" => "Part",
        "Layout" => "Layout",
        "Nutzen" => "Slot",
        "Seite" => "Page",
        "Marke" => "Mark",
        _ => return None,
    })
}

/// Accessible name of a keyboard region.
#[must_use]
pub fn region_name(region: Region) -> &'static str {
    match region {
        Region::Header => tr("Bereich Kopfzeile", "Region header"),
        Region::Toolbar => tr("Bereich Werkzeugleiste", "Region toolbar"),
        Region::LeftDock => tr("Bereich linkes Dock", "Region left dock"),
        Region::Canvas => tr("Bereich Arbeitsfläche", "Region canvas"),
        Region::RightDock => tr("Bereich rechtes Dock", "Region right dock"),
        Region::BottomDock => tr("Bereich unteres Dock", "Region bottom dock"),
        Region::Status => tr("Bereich Statusleiste", "Region status bar"),
    }
}

/// Title of the empty states.
pub const NOT_IN_PROTOTYPE_TITLE: Tx =
    Tx::new("Im Prototyp nicht enthalten", "Not part of the prototype");
/// Notice for functions that the prototype does not have.
pub const NOT_IN_PROTOTYPE: Tx =
    Tx::new("Im Prototyp nicht enthalten.", "Not part of the prototype.");

/// One sentence about what an empty workspace is for.
#[must_use]
pub fn empty_purpose(ws: Workspace) -> &'static str {
    match ws {
        Workspace::Marks => tr(
            "Hier legst du Marken und Markensätze fest: Schnitt-, Falz- und Passermarken, Farbkontrollstreifen und Beschriftungen.",
            "Here you define marks and mark sets: cut, fold and registration marks, colour bars and labels.",
        ),
        Workspace::Folds => tr(
            "Hier wählst du das Falzschema und prüfst Falzfolge und Seitenlage am fertigen Bogen.",
            "Here you choose the fold scheme and check fold sequence and page position on the finished sheet.",
        ),
        _ => tr(
            "Hier richtest du Hotfolder und Abläufe ein, die Aufträge ohne Oberfläche abarbeiten.",
            "Here you set up hot folders and processes that handle jobs without a user interface.",
        ),
    }
}

// --- Tools -----------------------------------------------------------------------------------
/// Name of a tool.
#[must_use]
pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => tr("Auswählen", "Select"),
        Tool::Hand => tr("Hand", "Hand"),
        Tool::Zoom => tr("Zoom", "Zoom"),
        Tool::Assign => tr("Seite zuweisen", "Assign page"),
        Tool::Transform => tr("Nutzen transformieren", "Transform copy"),
        Tool::Mark => tr("Marke", "Mark"),
        Tool::Guide => tr("Hilfslinie", "Guide"),
        Tool::Measure => tr("Messen", "Measure"),
        Tool::Text => tr("Text", "Text"),
    }
}

/// Key of a tool.
#[must_use]
pub fn tool_key(tool: Tool) -> Key {
    match tool {
        Tool::Select => Key::V,
        Tool::Hand => Key::H,
        Tool::Zoom => Key::Z,
        Tool::Assign => Key::A,
        Tool::Transform => Key::T,
        Tool::Mark => Key::M,
        Tool::Guide => Key::G,
        Tool::Measure => Key::I,
        Tool::Text => Key::X,
    }
}

/// Tooltip with name and key.
#[must_use]
pub fn tool_tip(tool: Tool) -> String {
    format!("{} ({})", tool_name(tool), tool_key(tool).name())
}

/// Icon of a tool.
#[must_use]
pub fn tool_icon(tool: Tool) -> Icon {
    match tool {
        Tool::Select => Icon::Select,
        Tool::Hand => Icon::Hand,
        Tool::Zoom => Icon::Zoom,
        Tool::Assign => Icon::Assign,
        Tool::Transform => Icon::Transform,
        Tool::Mark => Icon::Mark,
        Tool::Guide => Icon::Guide,
        Tool::Measure => Icon::Measure,
        Tool::Text => Icon::Text,
    }
}

/// Tool options of tools without a function in the prototype.
#[must_use]
pub fn tool_no_function(tool: Tool) -> String {
    format!(
        "{}: {}",
        tool_name(tool),
        tr(
            "im Prototyp ohne Funktion.",
            "does nothing in the prototype."
        )
    )
}

/// Tool options row in workspaces without tools.
pub const NO_TOOL_OPTIONS: Tx = Tx::new(
    "In diesem Arbeitsbereich gibt es keine Werkzeugoptionen.",
    "This workspace has no tool options.",
);
/// Tool options of the hand.
pub const HAND_HINT: Tx = Tx::new(
    "Ziehen verschiebt die Ansicht. Die Leertaste schaltet vorübergehend auf die Hand.",
    "Drag to pan the view. The space bar switches to the hand temporarily.",
);
/// Tool options of the zoom.
pub const ZOOM_HINT: Tx = Tx::new(
    "Klicken zoomt hinein, Umschalt+Klick hinaus. Das Mausrad zoomt immer.",
    "Click zooms in, Shift+click zooms out. The mouse wheel always zooms.",
);
/// Align left.
pub const ALIGN_LEFT: Tx = Tx::new("Links ausrichten", "Align left");
/// Align centre.
pub const ALIGN_CENTER: Tx = Tx::new("Mittig ausrichten", "Align centre");
/// Distribute.
pub const DISTRIBUTE: Tx = Tx::new("Gleichmäßig verteilen", "Distribute evenly");
/// Hint why the align buttons are off.
pub const NEEDS_MULTI: Tx = Tx::new(
    "Ausrichten und Verteilen brauchen mindestens zwei gewählte Nutzen.",
    "Align and distribute need at least two selected copies.",
);
/// Snap toggle name.
pub const SNAP: Tx = Tx::new("Einrasten", "Snap");
/// Snap tooltip.
pub const SNAP_TIP: Tx = Tx::new(
    "Einrasten an Marken und Kanten ein- oder ausschalten",
    "Switch snapping to marks and edges on or off",
);
/// Snap state.
pub const SNAP_ON: Tx = Tx::new("Einrasten an", "Snapping on");
/// Snap state.
pub const SNAP_OFF: Tx = Tx::new("Einrasten aus", "Snapping off");
/// Unit label.
pub const UNIT: Tx = Tx::new("Einheit", "Unit");
/// Units.
pub const UNITS: [&str; 4] = ["mm", "cm", "pt", "in"];

// --- Status bar ------------------------------------------------------------------------------
/// Pointer position text.
#[must_use]
pub fn pointer(x: f32, y: f32) -> String {
    let text = format!("x {x:.1} mm   y {y:.1} mm");
    if crate::lang::get() == crate::lang::Lang::De {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Zoom text.
#[must_use]
pub fn status_zoom(percent: u32) -> String {
    format!("{} {percent} %", tr("Zoom", "Zoom"))
}

/// Sheet count text.
#[must_use]
pub fn status_sheets(n: usize) -> String {
    format!("{} {n}", tr("Bögen", "Sheets"))
}

/// Utilisation text.
#[must_use]
pub fn status_usage(value: &str) -> String {
    format!("{} {value}", tr("Nutzung", "Utilisation"))
}

/// Background tasks text.
#[must_use]
pub fn background_tasks(state: &str) -> String {
    format!("{}: {state}", tr("Hintergrundaufgaben", "Background tasks"))
}

/// Running tasks.
#[must_use]
pub fn tasks_running(n: usize) -> String {
    format!("{n} {}", tr("läuft", "running"))
}

/// Accessible name of the status bar counts.
#[must_use]
pub fn status_counts_name(warnings: usize, infos: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!("Prüfungen: {warnings} Warnungen, {infos} Hinweis")
    } else {
        format!("Checks: {warnings} warnings, {infos} hint")
    }
}

/// Accessible name of the checks badge.
#[must_use]
pub fn checks_badge_name(n: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!("Prüfungen: {n} Meldungen")
    } else {
        format!("Checks: {n} messages")
    }
}

// --- Canvas ----------------------------------------------------------------------------------
/// Accessible name of the canvas.
pub const PANEL_CANVAS: Tx = Tx::new("Canvas", "Canvas");
/// Previous sheet.
pub const SHEET_PREVIOUS: Tx = Tx::new("Vorheriger Bogen", "Previous sheet");
/// Next sheet.
pub const SHEET_NEXT: Tx = Tx::new("Nächster Bogen", "Next sheet");
/// Side switch group name.
pub const SIDE_GROUP: Tx = Tx::new("Seite", "Side");
/// Side names.
pub const SIDE_FRONT: Tx = Tx::new("Vorder", "Front");
/// Side names.
pub const SIDE_BACK: Tx = Tx::new("Rück", "Back");
/// Side names.
pub const SIDE_BOTH: Tx = Tx::new("Beide", "Both");
/// Long side names.
pub const SIDE_FRONT_LONG: Tx = Tx::new("Vorderseite", "Front");
/// Long side names.
pub const SIDE_BACK_LONG: Tx = Tx::new("Rückseite", "Back");
/// Navigator name.
pub const NAVIGATOR: Tx = Tx::new("Mini-Navigator", "Mini navigator");
/// Navigator tooltip.
pub const NAVIGATOR_TIP: Tx = Tx::new(
    "Klicken oder ziehen setzt den Bildausschnitt",
    "Click or drag to set the visible area",
);

/// "Bogen 2".
#[must_use]
pub fn sheet_title(sheet: usize) -> String {
    format!("{} {}", tr("Bogen", "Sheet"), sheet + 1)
}

/// "Bogen 1/2" for the canvas header.
#[must_use]
pub fn sheet_counter(sheet: usize) -> String {
    format!(
        "{} {}/{}",
        tr("Bogen", "Sheet"),
        sheet + 1,
        sample::SHEET_COUNT
    )
}

/// Name of a dimension chain.
#[must_use]
pub fn dim_name(dim: Dim) -> &'static str {
    match dim {
        Dim::Spine => tr("Bundsteg", "Spine gutter"),
        Dim::Side => tr("Seitensteg", "Side gutter"),
        Dim::Head => tr("Kopfsteg", "Head gutter"),
    }
}

/// Accessible name of the inline input of a dimension chain.
#[must_use]
pub fn dim_edit_name(dim: Dim) -> String {
    format!("{} {}", dim_name(dim), tr("bearbeiten", "edit"))
}

/// Hover text of a dimension chain.
#[must_use]
pub fn dim_tooltip(dim: Dim, value: &str) -> String {
    format!(
        "{} {value}. {}",
        dim_name(dim),
        tr(
            "Doppelklick bearbeitet den Wert.",
            "Double-click edits the value."
        )
    )
}

/// Accessible name of a dimension chain.
#[must_use]
pub fn dim_accessible(dim: Dim, value: &str) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!(
            "Maßkette {}: {value}, Doppelklick oder Eingabetaste zum Bearbeiten",
            dim_name(dim)
        )
    } else {
        format!(
            "Dimension chain {}: {value}, double-click or Enter to edit",
            dim_name(dim)
        )
    }
}

/// Location of an imposed copy.
#[must_use]
pub fn cell_location(sheet: usize, cell: usize) -> String {
    format!(
        "{} {}, {} {}",
        tr("Bogen", "Sheet"),
        sheet + 1,
        tr("Nutzen", "Copy"),
        cell + 1
    )
}

/// Value of the canvas node when a copy is selected.
#[must_use]
pub fn cell_description(sheet: usize, cell: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!(
            "{} ausgewählt, Vorderseite Seite {}, Rückseite Seite {}",
            cell_location(sheet, cell),
            sample::front_page(sheet, cell),
            sample::back_page(sheet, cell)
        )
    } else {
        format!(
            "{} selected, front page {}, back page {}",
            cell_location(sheet, cell),
            sample::front_page(sheet, cell),
            sample::back_page(sheet, cell)
        )
    }
}

/// Value of the canvas node when only the sheet is selected.
#[must_use]
pub fn sheet_description(sheet: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!("Bogen {} ausgewählt, 8 Nutzen je Bogenseite", sheet + 1)
    } else {
        format!("Sheet {} selected, 8 copies per sheet side", sheet + 1)
    }
}

// --- Structure, checks, tasks ----------------------------------------------------------------
/// Layout name.
pub const LAYOUT_NAME: Tx = Tx::new("Layout 1", "Layout 1");
/// Part name.
pub const PART_NAME: Tx = Tx::new("Teil „Inhalt“", "Part “Content”");
/// Structure tree part node.
pub const TREE_PART: Tx = Tx::new("Teil „Inhalt“", "Part “Content”");
/// Hover text of a check.
pub const CHECK_TIP: Tx = Tx::new("Klicken springt zur Stelle", "Click to go to the location");
/// Severity name.
pub const SEVERITY_WARNING: Tx = Tx::new("Warnung", "Warning");
/// Severity name.
pub const SEVERITY_INFO: Tx = Tx::new("Hinweis", "Hint");
/// No tasks.
pub const NO_TASKS: Tx = Tx::new("Keine Aufgaben.", "No tasks.");
/// Spot colour notice.
pub const SPOT_NOTICE: Tx = Tx::new(
    "Sonderfarbe ‚HKS 43 K‘ steckt in Broschuere_A5_innen.pdf.",
    "Spot colour ‚HKS 43 K‘ is in Broschuere_A5_innen.pdf.",
);
/// Notice after adopting the sample job.
pub const ADOPTED: Tx = Tx::new("Beispielauftrag übernommen.", "Sample job adopted.");

/// Job node of the tree.
#[must_use]
pub fn tree_job() -> String {
    format!("{} “{}”", tr("Auftrag", "Job"), sample::JOB_NAME)
}

/// Sheet node of the tree.
#[must_use]
pub fn tree_sheet(sheet: usize) -> String {
    format!(
        "{} {} ({})",
        tr("Bogen", "Sheet"),
        sheet + 1,
        tr("V/R", "F/B")
    )
}

/// Imposed copy node of the tree.
#[must_use]
pub fn tree_cell(sheet: usize, cell: usize) -> String {
    format!(
        "{} {} · {} {}/{}",
        tr("Nutzen", "Copy"),
        cell + 1,
        tr("Seiten", "pages"),
        sample::front_page(sheet, cell),
        sample::back_page(sheet, cell)
    )
}

/// Done tasks.
#[must_use]
pub fn tasks_done(n: u32) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        if n == 1 {
            "1 Aufgabe abgeschlossen".to_owned()
        } else {
            format!("{n} Aufgaben abgeschlossen")
        }
    } else if n == 1 {
        "1 task finished".to_owned()
    } else {
        format!("{n} tasks finished")
    }
}

/// Title of the export task.
#[must_use]
pub fn export_task(files: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!("Export: {files} Dateien schreiben")
    } else {
        format!("Export: writing {files} files")
    }
}

/// Accessible name of a sheet bar item.
#[must_use]
pub fn sheet_bar_name(sheet: usize, warns: bool) -> String {
    let base = format!(
        "{} {} {} {}",
        tr("Bogen", "Sheet"),
        sheet + 1,
        tr("von", "of"),
        sample::SHEET_COUNT
    );
    if warns {
        format!("{base}, {}", tr("eine Warnung", "one warning"))
    } else {
        base
    }
}

// --- Pages -----------------------------------------------------------------------------------
/// Source ok.
pub const SOURCE_OK: Tx = Tx::new("Quelle ok", "Source ok");
/// Badge.
pub const BADGE_NO_BLEED: Tx = Tx::new("Anschnitt fehlt", "Bleed missing");
/// Badge.
pub const BADGE_ROTATED: Tx = Tx::new("gedreht", "rotated");
/// Preview size slider.
pub const PREVIEW_SIZE: Tx = Tx::new("Vorschaugröße", "Preview size");
/// Page format line.
pub const PAGE_FORMAT_LINE: Tx =
    Tx::new("148 × 210 mm, Anschnitt 3 mm", "148 × 210 mm, bleed 3 mm");
/// Not placed.
pub const NOT_PLACED: Tx = Tx::new("Nicht platziert", "Not placed");

/// Pages of a source.
#[must_use]
pub fn source_pages(n: u8) -> String {
    format!("{n} {}", tr("Seiten", "pages"))
}

/// "Seite 17".
#[must_use]
pub fn page_title(page: u8) -> String {
    format!("{} {page}", tr("Seite", "Page"))
}

/// "Seite 17".
#[must_use]
pub fn page_ref(page: u8) -> String {
    format!("{} {page}", tr("Seite", "Page"))
}

/// Accessible name of a page card.
#[must_use]
pub fn page_card_name(page: u8, badges: impl IntoIterator<Item = &'static str>) -> String {
    let mut name = format!("{} {page}", tr("Seite", "Page"));
    for badge in badges {
        name.push_str(", ");
        name.push_str(badge);
    }
    name
}

/// Accessible name of the page preview.
#[must_use]
pub fn page_preview_name(page: u8) -> String {
    format!(
        "{} {} {page}",
        tr("Vorschau", "Preview"),
        tr("Seite", "page")
    )
}

// --- Inspector -------------------------------------------------------------------------------
/// Source of inherited values.
pub const SRC_JOB: Tx = Tx::new("dem Auftrag", "the job");
/// Source of inherited values.
pub const SRC_LAYOUT: Tx = Tx::new("dem Layout", "the layout");
/// Source of inherited values.
pub const SRC_SOURCE: Tx = Tx::new("der Quelle", "the source");
/// Value of the missing bleed.
pub const BLEED_MISSING: Tx = Tx::new("fehlt", "missing");
/// Prefix of the accessible names of provenance symbols.
pub const PROV_PREFIX: Tx = Tx::new("Herkunft:", "Origin:");
/// Prefix of the accessible names of legend entries.
pub const LEGEND_PREFIX: Tx = Tx::new("Legende:", "Legend:");
/// Provenance names.
pub const PROV_COMPUTED: Tx = Tx::new("berechnet", "computed");
/// Provenance names.
pub const PROV_MANUAL: Tx = Tx::new("manuell überschrieben", "manually overridden");
/// Provenance names.
pub const PROV_PRESET: Tx = Tx::new("aus Vorlage/Preset", "from template/preset");
/// Provenance names.
pub const PROV_INHERITED: Tx = Tx::new("geerbt", "inherited");
/// Provenance names.
pub const PROV_WARNING: Tx = Tx::new("erzeugt Prüfmeldung", "raises a check message");
/// Prefix of the accessible name of a path bar segment.
pub const PATH_PREFIX: Tx = Tx::new("Pfad", "Path");
/// Prefix of the accessible name of a section header.
pub const SECTION_PREFIX: Tx = Tx::new("Sektion", "Section");
/// Legend heading.
pub const LEGEND_TITLE: Tx = Tx::new("Herkunft der Werte", "Origin of values");
/// Unknown choice.
pub const UNKNOWN_CHOICE: Tx = Tx::new(
    "Dieser Wert steht nicht zur Auswahl.",
    "This value is not available for selection.",
);

/// Legend entries.
#[must_use]
pub fn legend() -> [(Prov, &'static str); 5] {
    [
        (Prov::Computed, PROV_COMPUTED.s()),
        (Prov::Manual, PROV_MANUAL.s()),
        (Prov::Preset, PROV_PRESET.s()),
        (Prov::Inherited, PROV_INHERITED.s()),
        (Prov::Warning, PROV_WARNING.s()),
    ]
}

/// Name of an inspector context tab.
#[must_use]
pub fn ctx_name(ctx: Ctx) -> &'static str {
    match ctx {
        Ctx::Job => tr("Auftrag", "Job"),
        Ctx::Part => tr("Teil", "Part"),
        Ctx::Layout => tr("Layout", "Layout"),
        Ctx::Sheet => tr("Bogen", "Sheet"),
        Ctx::Cell => tr("Nutzen", "Copy"),
        Ctx::Page => tr("Seite", "Page"),
        Ctx::Mark => tr("Marke", "Mark"),
        Ctx::Output => tr("Ausgabe", "Output"),
    }
}

/// Error for a length outside its range.
#[must_use]
pub fn range_error(label: &str, max: f64) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        format!("{label} muss zwischen 0 und {max:.0} mm liegen.")
    } else {
        format!("{label} must be between 0 and {max:.0} mm.")
    }
}

/// Tooltip of a provenance symbol: meaning and origin in words.
#[must_use]
pub fn prov_tooltip(prov: Prov, source: &str, calc: &str, warn: Option<CheckTarget>) -> String {
    let de = crate::lang::get() == crate::lang::Lang::De;
    match prov {
        Prov::None => String::new(),
        Prov::Computed => tr(
            "Wird aus Auftrag, Layout und Presse berechnet. Kein Eingriff.",
            "Computed from job, layout and press. No override.",
        )
        .to_owned(),
        Prov::Manual if calc.is_empty() => tr(
            "Von Hand überschrieben. Ein Klick setzt auf den berechneten Wert zurück.",
            "Overridden by hand. A click resets to the computed value.",
        )
        .to_owned(),
        Prov::Manual if de => {
            format!("Von Hand überschrieben. Berechnet wäre {calc}. Ein Klick setzt darauf zurück.")
        }
        Prov::Manual => {
            format!("Overridden by hand. Computed would be {calc}. A click resets to it.")
        }
        Prov::Preset if de => format!(
            "Kommt aus einer Vorlage oder einem Preset ({source}). Ein Klick zeigt die Quelle."
        ),
        Prov::Preset => {
            format!("Comes from a template or preset ({source}). A click shows the source.")
        }
        Prov::Inherited if de => format!("Geerbt von {source}. Ein Klick zeigt, von wo."),
        Prov::Inherited => format!("Inherited from {source}. A click shows where from."),
        Prov::Warning => {
            let message = warn
                .and_then(|t| CHECKS.iter().find(|c| c.target == t))
                .map_or("", |c| c.text);
            if de {
                format!("Erzeugt eine Prüfmeldung: {message}. Ein Klick springt zur Meldung.")
            } else {
                format!("Raises a check message: {message}. A click jumps to the message.")
            }
        }
    }
}

/// Note shown below a field after a click on its provenance symbol.
#[must_use]
pub fn source_note(prov: Prov, source: &str) -> String {
    match prov {
        Prov::Inherited => format!("{} {source}", tr("Geerbt von", "Inherited from")),
        _ => format!("{}: {source}", tr("Quelle", "Source")),
    }
}

// --- Output ----------------------------------------------------------------------------------
/// Fixed preview line (spec 7.1 no. 17).
pub const PREVIEW_NOTE: Tx = Tx::new(
    "Geometrie exakt · Farbe näherungsweise",
    "Geometry exact · colour approximate",
);
/// Segmented control name.
pub const PREVIEW_SHEET: Tx = Tx::new("Vorschau Bogen", "Preview sheet");
/// Accessible name of the preview image.
pub const PANEL_OUTPUT_PREVIEW_IMAGE: Tx = Tx::new("Bogenvorschau", "Sheet preview");
/// Profile.
pub const PROFILE_NAME: Tx = Tx::new("PDF/X-4", "PDF/X-4");
/// Profile source.
pub const PROFILE_SOURCE: Tx = Tx::new("Bibliothek: Ausgabeprofile", "Library: output profiles");
/// Section.
pub const SEC_PDF: Tx = Tx::new("PDF-Optionen", "PDF options");
/// Section.
pub const SEC_SPLIT: Tx = Tx::new("Aufteilung", "Splitting");
/// Section.
pub const SEC_DATA: Tx = Tx::new("Datenexporte", "Data exports");
/// Section.
pub const SEC_TARGET: Tx = Tx::new("Zielordner", "Target folder");
/// Row.
pub const PDF_VERSION: Tx = Tx::new("PDF-Version", "PDF version");
/// Row.
pub const PDF_CONTENT: Tx = Tx::new("Seiteninhalt", "Page content");
/// Value.
pub const PDF_CONTENT_VALUE: Tx =
    Tx::new("unverändert als Form-XObject", "unchanged as form XObject");
/// Switch.
pub const EMBED_MARKS: Tx = Tx::new("Marken einbetten", "Embed marks");
/// Row.
pub const SPLIT_MODE: Tx = Tx::new("Aufteilung", "Splitting");
/// Value.
pub const SPLIT_VALUE: Tx = Tx::new("Eine Datei je Bogenseite", "One file per sheet side");
/// Row.
pub const PATTERN: Tx = Tx::new("Dateinamen-Muster", "File name pattern");
/// Warning.
pub const PATTERN_COLLISION: Tx = Tx::new(
    "Das Muster erzeugt gleiche Dateinamen; Dateien würden überschrieben.",
    "The pattern produces identical file names; files would be overwritten.",
);
/// Data exports.
#[must_use]
pub fn data_exports() -> [&'static str; 3] {
    [
        "JDF",
        tr("Schnittdaten", "Cut data"),
        tr("Bericht", "Report"),
    ]
}
/// Target folder name.
pub const TARGET_FOLDER: Tx = Tx::new("Zielordner", "Target folder");
/// Button.
pub const CHOOSE: Tx = Tx::new("Wählen …", "Choose …");

/// Live list heading.
#[must_use]
pub fn files_written(n: usize) -> String {
    if crate::lang::get() == crate::lang::Lang::De {
        if n == 1 {
            "Es wird 1 Datei geschrieben:".to_owned()
        } else {
            format!("Es werden {n} Dateien geschrieben:")
        }
    } else if n == 1 {
        "1 file will be written:".to_owned()
    } else {
        format!("{n} files will be written:")
    }
}

// --- Start and quick start -------------------------------------------------------------------
/// Drop zone title.
pub const DROP_TITLE: Tx = Tx::new(
    "PDF hier ablegen oder Datei wählen",
    "Drop a PDF here or choose a file",
);
/// Drop zone hint.
pub const DROP_HINT: Tx = Tx::new(
    "Die Quelle bleibt unverändert; Seiten werden nur platziert.",
    "The source stays unchanged; pages are only placed.",
);
/// Quick start title.
pub const QUICK_TITLE: Tx = Tx::new("Schnellstart", "Quick start");
/// Step names.
#[must_use]
pub fn quick_steps() -> [&'static str; 3] {
    [
        tr("Quelle", "Source"),
        tr("Produkt", "Product"),
        tr("Layout-Vorschläge", "Layout suggestions"),
    ]
}
/// Step 1.
pub const STEP1_TITLE: Tx = Tx::new(
    "Welche Quelle soll ausgeschossen werden?",
    "Which source should be imposed?",
);
/// Step 1 hint.
pub const STEP1_HINT: Tx = Tx::new(
    "Lege oben ein PDF ab oder nimm das Beispiel.",
    "Drop a PDF above or use the sample.",
);
/// Button.
pub const USE_SAMPLE: Tx = Tx::new("Beispiel-PDF verwenden", "Use sample PDF");
/// Analysis running.
pub const ANALYSING: Tx = Tx::new("Analyse läuft …", "Analysis running …");
/// Analysis result.
pub const SAMPLE_SUMMARY: Tx = Tx::new(
    "Broschuere_A5_innen.pdf · 32 Seiten · 148 × 210 mm · Anschnitt 3 mm · CMYK + 1 Sonderfarbe",
    "Broschuere_A5_innen.pdf · 32 pages · 148 × 210 mm · bleed 3 mm · CMYK + 1 spot colour",
);
/// Step 2.
pub const STEP2_TITLE: Tx = Tx::new(
    "Was möchtest du produzieren?",
    "What do you want to produce?",
);
/// Hint below the products.
pub const PRODUCT_SUGGESTED: Tx = Tx::new(
    "aus Seitenzahl und Format vorgeschlagen",
    "suggested from page count and format",
);
/// Section.
pub const DETAILS: Tx = Tx::new("Eckdaten", "Key data");
/// Field.
pub const FORMAT: Tx = Tx::new("Endformat", "Trim size");
/// Field.
pub const PAGE_COUNT: Tx = Tx::new("Seitenzahl", "Page count");
/// Field.
pub const BINDING: Tx = Tx::new("Bindung", "Binding");
/// Field.
pub const PRESS: Tx = Tx::new("Presse", "Press");
/// Field.
pub const PAPER: Tx = Tx::new("Papier", "Paper");
/// Combo heading.
pub const FAVOURITES: Tx = Tx::new("Favoriten", "Favourites");
/// Combo heading.
pub const ALL_ITEMS: Tx = Tx::new("Alle", "All");
/// Step 3.
pub const STEP3_TITLE: Tx = Tx::new("Layout-Vorschläge", "Layout suggestions");
/// KPI.
pub const KPI_USAGE: Tx = Tx::new("Nutzung", "Utilisation");
/// KPI.
pub const KPI_FORMS: Tx = Tx::new("Formen:", "Forms:");
/// KPI.
pub const KPI_COST: Tx = Tx::new("Kosten", "Cost");
/// Button.
pub const NEXT: Tx = Tx::new("Weiter ▸", "Next ▸");
/// Button.
pub const BACK: Tx = Tx::new("◂ Zurück", "◂ Back");
/// Button.
pub const CHOOSE_OTHER: Tx = Tx::new("Andere Quelle", "Other source");
/// Button.
pub const ADOPT: Tx = Tx::new("Übernehmen", "Adopt");

/// Accessible name of a step tab.
#[must_use]
pub fn step_name(index: usize, name: &str) -> String {
    format!("{} {}: {name}", tr("Schritt", "Step"), index + 1)
}

/// Accessible name of a recent file card.
#[must_use]
pub fn recent_name(name: &str, date: &str) -> String {
    format!("{name}, {} {date}", tr("zuletzt geöffnet", "last opened"))
}

/// Notice for a recent file that is not part of the prototype.
#[must_use]
pub fn recent_not_loaded(name: &str) -> String {
    format!(
        "{name}: {}",
        tr("im Prototyp nicht enthalten.", "not part of the prototype.")
    )
}
