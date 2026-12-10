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
pub const WINDOW_TITLE: Tx = Tx::new("Spork Imposer – Design-Prototyp", "Spork Imposer – Design-Prototyp");
/// Tag at the right of the header.
pub const PROTOTYPE_TAG: Tx = Tx::new("Design-Prototyp · Beispieldaten", "Design-Prototyp · Beispieldaten");
/// Document tabs.
pub const DOC_TABS: [&str; 2] = ["Broschüre_A5.spork", "Visitenkarten.spork"];
/// Name of the "+" tab.
pub const NEW_TAB: Tx = Tx::new("Neuer Auftrag", "Neuer Auftrag");
/// Tooltip of the "+" tab.
pub const NEW_TAB_TIP: Tx = Tx::new("Neuer Auftrag (Start und Schnellstart)", "Neuer Auftrag (Start und Schnellstart)");
/// Search field placeholder.
pub const SEARCH_PLACEHOLDER: Tx = Tx::new("Suchen oder Befehl …", "Suchen oder Befehl …");
/// Short placeholder for narrow windows.
pub const SEARCH_SHORT: Tx = Tx::new("Suchen …", "Suchen …");
/// Accessible name and tooltip of the search field.
pub const PALETTE_OPEN: Tx = Tx::new("Befehlspalette öffnen", "Befehlspalette öffnen");
/// Primary export button in the tab row.
pub const EXPORT_BUTTON: Tx = Tx::new("Exportieren ▸", "Exportieren ▸");
/// Export button in the output panel.
pub const EXPORT: Tx = Tx::new("Exportieren", "Exportieren");
/// Tooltip of the checks badge.
pub const CHECKS_BADGE_TIP: Tx = Tx::new("Prüfungen anzeigen", "Prüfungen anzeigen");
/// Default status line.
pub const STATUS_HINT: Tx = Tx::new("Klicken: auswählen · Umschalt: hinzufügen", "Klicken: auswählen · Umschalt: hinzufügen");
/// Pointer outside the sheet.
pub const POINTER_NONE: Tx = Tx::new("x – y –", "x – y –");
/// Sources status.
pub const SOURCES_OK: Tx = Tx::new("Quellen ✓", "Quellen ✓");
/// No tasks.
pub const TASKS_NONE: Tx = Tx::new("keine", "keine");
/// Shortcuts.
pub const SC_PALETTE: Tx = Tx::new("Strg+K", "Strg+K");
/// Shortcut export.
pub const SC_EXPORT: Tx = Tx::new("Strg+E", "Strg+E");
/// Shortcut undo.
pub const SC_UNDO: Tx = Tx::new("Strg+Z", "Strg+Z");
/// Shortcut redo.
pub const SC_REDO: Tx = Tx::new("Strg+Umschalt+Z", "Strg+Umschalt+Z");
/// Shortcut zoom to fit.
pub const SC_ZOOM_FIT: Tx = Tx::new("Strg+0", "Strg+0");
/// Shortcut new.
pub const SC_NEW: Tx = Tx::new("Strg+N", "Strg+N");
/// Shortcut open.
pub const SC_OPEN: Tx = Tx::new("Strg+O", "Strg+O");
/// Shortcut save.
pub const SC_SAVE: Tx = Tx::new("Strg+S", "Strg+S");
/// Shortcuts of the workspaces.
#[must_use]
pub fn sc_workspace(i: usize) -> String {
    crate::lang::shortcut(&format!("Ctrl+Alt+{}", i + 1))
}

// --- Menus -----------------------------------------------------------------------------------
/// Menu names.
pub const MENU_FILE: Tx = Tx::new("Datei", "Datei");
/// Menu.
pub const MENU_EDIT: Tx = Tx::new("Bearbeiten", "Bearbeiten");
/// Menu.
pub const MENU_JOB: Tx = Tx::new("Auftrag", "Auftrag");
/// Menu.
pub const MENU_PAGES: Tx = Tx::new("Seiten", "Seiten");
/// Menu.
pub const MENU_SHEET: Tx = Tx::new("Bogen", "Bogen");
/// Menu.
pub const MENU_MARKS: Tx = Tx::new("Marken", "Marken");
/// Menu.
pub const MENU_VIEW: Tx = Tx::new("Ansicht", "Ansicht");
/// Menu.
pub const MENU_WINDOW: Tx = Tx::new("Fenster", "Fenster");
/// Menu.
pub const MENU_AUTOMATION: Tx = Tx::new("Automatisierung", "Automatisierung");
/// Menu.
pub const MENU_HELP: Tx = Tx::new("Hilfe", "Hilfe");
/// Menu item.
pub const MENU_OPEN_SAMPLE: Tx = Tx::new("Beispielauftrag öffnen", "Beispielauftrag öffnen");
/// Menu item.
pub const MENU_OPEN: Tx = Tx::new("Öffnen …", "Öffnen …");
/// Menu item.
pub const MENU_SAVE: Tx = Tx::new("Speichern", "Speichern");
/// Menu item.
pub const MENU_QUIT: Tx = Tx::new("Beenden", "Beenden");
/// Menu item.
pub const MENU_CUT: Tx = Tx::new("Ausschneiden", "Ausschneiden");
/// Menu item.
pub const MENU_COPY: Tx = Tx::new("Kopieren", "Kopieren");
/// Menu item.
pub const MENU_PASTE: Tx = Tx::new("Einfügen", "Einfügen");
/// Menu item.
pub const MENU_JOB_PROPERTIES: Tx = Tx::new("Auftragseigenschaften …", "Auftragseigenschaften …");
/// Menu item.
pub const MENU_ADD_SOURCE: Tx = Tx::new("Quelle hinzufügen …", "Quelle hinzufügen …");
/// Menu item.
pub const MENU_ASSIGN: Tx = Tx::new("Seiten zuweisen …", "Seiten zuweisen …");
/// Menu item.
pub const MENU_ROTATE: Tx = Tx::new("Seite drehen", "Seite drehen");
/// Menu item.
pub const MENU_ADD_SHEET: Tx = Tx::new("Bogen hinzufügen", "Bogen hinzufügen");
/// Menu item.
pub const MENU_MARK_SET: Tx = Tx::new("Markensatz wählen …", "Markensatz wählen …");
/// Menu item.
pub const MENU_ADD_MARK: Tx = Tx::new("Marke hinzufügen", "Marke hinzufügen");
/// Menu item.
pub const MENU_PALETTE: Tx = Tx::new("Befehlspalette", "Befehlspalette");
/// Menu item.
pub const MENU_HOTFOLDER: Tx = Tx::new("Hotfolder einrichten …", "Hotfolder einrichten …");
/// Menu item.
pub const MENU_PROCESSES: Tx = Tx::new("Abläufe …", "Abläufe …");
/// Menu item.
pub const MENU_MANUAL: Tx = Tx::new("Handbuch", "Handbuch");
/// Menu item.
pub const MENU_ABOUT: Tx = Tx::new("Über Spork Imposer", "Über Spork Imposer");

// --- Commands --------------------------------------------------------------------------------
/// Command.
pub const CMD_EXPORT: Tx = Tx::new("Exportieren", "Exportieren");
/// Command.
pub const CMD_UNDO: Tx = Tx::new("Rückgängig", "Rückgängig");
/// Command.
pub const CMD_REDO: Tx = Tx::new("Wiederholen", "Wiederholen");
/// Command.
pub const CMD_ZOOM_FIT: Tx = Tx::new("Zoom einpassen", "Zoom einpassen");
/// Command.
pub const CMD_SIDE_FRONT: Tx = Tx::new("Vorderseite anzeigen", "Vorderseite anzeigen");
/// Command.
pub const CMD_SIDE_BACK: Tx = Tx::new("Rückseite anzeigen", "Rückseite anzeigen");
/// Command.
pub const CMD_SIDE_BOTH: Tx = Tx::new("Beide Seiten anzeigen", "Beide Seiten anzeigen");
/// Command.
pub const CMD_NEXT_SHEET: Tx = Tx::new("Nächster Bogen", "Nächster Bogen");
/// Command.
pub const CMD_PREVIOUS_SHEET: Tx = Tx::new("Vorheriger Bogen", "Vorheriger Bogen");
/// Command.
pub const CMD_NEW: Tx = Tx::new("Neuer Auftrag", "Neuer Auftrag");

// --- Palette ---------------------------------------------------------------------------------
/// Accessible name of the palette dialog.
pub const PALETTE_NAME: Tx = Tx::new("Befehlspalette", "Befehlspalette");
/// Hint in the empty search field.
pub const PALETTE_HINT: Tx = Tx::new("Befehl, Einstellung, Panel oder Bogen suchen …", "Befehl, Einstellung, Panel oder Bogen suchen …");
/// Accessible name of the search field.
pub const PALETTE_SEARCH: Tx = Tx::new("Befehl suchen", "Befehl suchen");
/// No hits.
pub const PALETTE_EMPTY: Tx = Tx::new("Keine Treffer", "Keine Treffer");
/// Pin tooltip.
pub const PIN: Tx = Tx::new("Anheften", "Anheften");
/// Unpin tooltip.
pub const UNPIN: Tx = Tx::new("Lösen", "Lösen");

/// Accessible name of a pin button.
#[must_use]
pub fn pin_name(title: &str, pinned: bool) -> String {
    if pinned {
        format!("„{title}“ lösen")
    } else {
        format!("„{title}“ anheften")
    }
}

/// Group heading in the palette.
#[must_use]
pub fn group_name(group: Group) -> &'static str {
    match group {
        Group::Pinned => "Angeheftet",
        Group::Commands => "Befehle",
        Group::Settings => "Einstellungen",
        Group::Panels => "Panels",
        Group::Workspaces => "Arbeitsbereiche",
        Group::Sheets => "Bögen",
        Group::Recent => "Zuletzt geöffnet",
    }
}

/// Palette entry that switches the theme.
#[must_use]
pub fn theme_title(current: Theme) -> String {
    match current {
        Theme::Dark => "Thema umschalten: Hell".to_owned(),
        Theme::Light => "Thema umschalten: Dunkel".to_owned(),
    }
}

// --- Workspaces and panels -------------------------------------------------------------------
/// Name of a workspace.
#[must_use]
pub fn workspace_name(ws: Workspace) -> &'static str {
    match ws {
        Workspace::Start => "Start",
        Workspace::Pages => "Seiten",
        Workspace::Impose => "Ausschießen",
        Workspace::Marks => "Marken",
        Workspace::Folds => "Falzen",
        Workspace::Output => "Ausgabe",
        Workspace::Automation => "Automatisierung",
    }
}

/// Accessible name of a workspace tab.
#[must_use]
pub fn workspace_tab_name(name: &str) -> String {
    format!("Arbeitsbereich {name}")
}

/// Accessible name of a document tab.
#[must_use]
pub fn doc_tab_name(name: &str, changed: bool) -> String {
    if changed {
        format!("{name} (geändert)")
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
        Region::Header => "Bereich Kopfzeile",
        Region::Toolbar => "Bereich Werkzeugleiste",
        Region::LeftDock => "Bereich linkes Dock",
        Region::Canvas => "Bereich Arbeitsfläche",
        Region::RightDock => "Bereich rechtes Dock",
        Region::BottomDock => "Bereich unteres Dock",
        Region::Status => "Bereich Statusleiste",
    }
}

/// Title of the empty states.
pub const NOT_IN_PROTOTYPE_TITLE: Tx = Tx::new("Im Prototyp nicht enthalten", "Im Prototyp nicht enthalten");
/// Notice for functions that the prototype does not have.
pub const NOT_IN_PROTOTYPE: Tx = Tx::new("Im Prototyp nicht enthalten.", "Im Prototyp nicht enthalten.");

/// One sentence about what an empty workspace is for.
#[must_use]
pub fn empty_purpose(ws: Workspace) -> &'static str {
    match ws {
        Workspace::Marks => {
            "Hier legst du Marken und Markensätze fest: Schnitt-, Falz- und Passermarken, Farbkontrollstreifen und Beschriftungen."
        }
        Workspace::Folds => {
            "Hier wählst du das Falzschema und prüfst Falzfolge und Seitenlage am fertigen Bogen."
        }
        _ => "Hier richtest du Hotfolder und Abläufe ein, die Aufträge ohne Oberfläche abarbeiten.",
    }
}

// --- Tools -----------------------------------------------------------------------------------
/// Name of a tool.
#[must_use]
pub fn tool_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Select => "Auswählen",
        Tool::Hand => "Hand",
        Tool::Zoom => "Zoom",
        Tool::Assign => "Seite zuweisen",
        Tool::Transform => "Nutzen transformieren",
        Tool::Mark => "Marke",
        Tool::Guide => "Hilfslinie",
        Tool::Measure => "Messen",
        Tool::Text => "Text",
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
    format!("{}: im Prototyp ohne Funktion.", tool_name(tool))
}

/// Tool options row in workspaces without tools.
pub const NO_TOOL_OPTIONS: Tx = Tx::new("In diesem Arbeitsbereich gibt es keine Werkzeugoptionen.", "In diesem Arbeitsbereich gibt es keine Werkzeugoptionen.");
/// Tool options of the hand.
pub const HAND_HINT: Tx = Tx::new("Ziehen verschiebt die Ansicht. Die Leertaste schaltet vorübergehend auf die Hand.", "Ziehen verschiebt die Ansicht. Die Leertaste schaltet vorübergehend auf die Hand.");
/// Tool options of the zoom.
pub const ZOOM_HINT: Tx = Tx::new("Klicken zoomt hinein, Umschalt+Klick hinaus. Das Mausrad zoomt immer.", "Klicken zoomt hinein, Umschalt+Klick hinaus. Das Mausrad zoomt immer.");
/// Align left.
pub const ALIGN_LEFT: Tx = Tx::new("Links ausrichten", "Links ausrichten");
/// Align centre.
pub const ALIGN_CENTER: Tx = Tx::new("Mittig ausrichten", "Mittig ausrichten");
/// Distribute.
pub const DISTRIBUTE: Tx = Tx::new("Gleichmäßig verteilen", "Gleichmäßig verteilen");
/// Hint why the align buttons are off.
pub const NEEDS_MULTI: Tx = Tx::new("Ausrichten und Verteilen brauchen mindestens zwei gewählte Nutzen.", "Ausrichten und Verteilen brauchen mindestens zwei gewählte Nutzen.");
/// Snap toggle name.
pub const SNAP: Tx = Tx::new("Einrasten", "Einrasten");
/// Snap tooltip.
pub const SNAP_TIP: Tx = Tx::new("Einrasten an Marken und Kanten ein- oder ausschalten", "Einrasten an Marken und Kanten ein- oder ausschalten");
/// Snap state.
pub const SNAP_ON: Tx = Tx::new("Einrasten an", "Einrasten an");
/// Snap state.
pub const SNAP_OFF: Tx = Tx::new("Einrasten aus", "Einrasten aus");
/// Unit label.
pub const UNIT: Tx = Tx::new("Einheit", "Einheit");
/// Units.
pub const UNITS: [&str; 4] = ["mm", "cm", "pt", "in"];

// --- Status bar ------------------------------------------------------------------------------
/// Pointer position text.
#[must_use]
pub fn pointer(x: f32, y: f32) -> String {
    format!("x {x:.1} mm   y {y:.1} mm").replace('.', ",")
}

/// Zoom text.
#[must_use]
pub fn status_zoom(percent: u32) -> String {
    format!("Zoom {percent} %")
}

/// Sheet count text.
#[must_use]
pub fn status_sheets(n: usize) -> String {
    format!("Bögen {n}")
}

/// Utilisation text.
#[must_use]
pub fn status_usage(value: &str) -> String {
    format!("Nutzung {value}")
}

/// Background tasks text.
#[must_use]
pub fn background_tasks(state: &str) -> String {
    format!("Hintergrundaufgaben: {state}")
}

/// Running tasks.
#[must_use]
pub fn tasks_running(n: usize) -> String {
    format!("{n} läuft")
}

/// Accessible name of the status bar counts.
#[must_use]
pub fn status_counts_name(warnings: usize, infos: usize) -> String {
    format!("Prüfungen: {warnings} Warnungen, {infos} Hinweis")
}

/// Accessible name of the checks badge.
#[must_use]
pub fn checks_badge_name(n: usize) -> String {
    format!("Prüfungen: {n} Meldungen")
}

// --- Canvas ----------------------------------------------------------------------------------
/// Accessible name of the canvas.
pub const PANEL_CANVAS: Tx = Tx::new("Canvas", "Canvas");
/// Previous sheet.
pub const SHEET_PREVIOUS: Tx = Tx::new("Vorheriger Bogen", "Vorheriger Bogen");
/// Next sheet.
pub const SHEET_NEXT: Tx = Tx::new("Nächster Bogen", "Nächster Bogen");
/// Side switch group name.
pub const SIDE_GROUP: Tx = Tx::new("Seite", "Seite");
/// Side names.
pub const SIDE_FRONT: Tx = Tx::new("Vorder", "Vorder");
/// Side names.
pub const SIDE_BACK: Tx = Tx::new("Rück", "Rück");
/// Side names.
pub const SIDE_BOTH: Tx = Tx::new("Beide", "Beide");
/// Long side names.
pub const SIDE_FRONT_LONG: Tx = Tx::new("Vorderseite", "Vorderseite");
/// Long side names.
pub const SIDE_BACK_LONG: Tx = Tx::new("Rückseite", "Rückseite");
/// Navigator name.
pub const NAVIGATOR: Tx = Tx::new("Mini-Navigator", "Mini-Navigator");
/// Navigator tooltip.
pub const NAVIGATOR_TIP: Tx = Tx::new("Klicken oder ziehen setzt den Bildausschnitt", "Klicken oder ziehen setzt den Bildausschnitt");

/// "Bogen 2".
#[must_use]
pub fn sheet_title(sheet: usize) -> String {
    format!("Bogen {}", sheet + 1)
}

/// "Bogen 1/2" for the canvas header.
#[must_use]
pub fn sheet_counter(sheet: usize) -> String {
    format!("Bogen {}/{}", sheet + 1, sample::SHEET_COUNT)
}

/// Name of a dimension chain.
#[must_use]
pub fn dim_name(dim: Dim) -> &'static str {
    match dim {
        Dim::Spine => "Bundsteg",
        Dim::Side => "Seitensteg",
        Dim::Head => "Kopfsteg",
    }
}

/// Accessible name of the inline input of a dimension chain.
#[must_use]
pub fn dim_edit_name(dim: Dim) -> String {
    format!("{} bearbeiten", dim_name(dim))
}

/// Hover text of a dimension chain.
#[must_use]
pub fn dim_tooltip(dim: Dim, value: &str) -> String {
    format!(
        "{} {value}. Doppelklick bearbeitet den Wert.",
        dim_name(dim)
    )
}

/// Accessible name of a dimension chain.
#[must_use]
pub fn dim_accessible(dim: Dim, value: &str) -> String {
    format!(
        "Maßkette {}: {value}, Doppelklick oder Eingabetaste zum Bearbeiten",
        dim_name(dim)
    )
}

/// Location of an imposed copy.
#[must_use]
pub fn cell_location(sheet: usize, cell: usize) -> String {
    format!("Bogen {}, Nutzen {}", sheet + 1, cell + 1)
}

/// Value of the canvas node when a copy is selected.
#[must_use]
pub fn cell_description(sheet: usize, cell: usize) -> String {
    format!(
        "{} ausgewählt, Vorderseite Seite {}, Rückseite Seite {}",
        cell_location(sheet, cell),
        sample::front_page(sheet, cell),
        sample::back_page(sheet, cell)
    )
}

/// Value of the canvas node when only the sheet is selected.
#[must_use]
pub fn sheet_description(sheet: usize) -> String {
    format!("Bogen {} ausgewählt, 8 Nutzen je Bogenseite", sheet + 1)
}

// --- Structure, checks, tasks ----------------------------------------------------------------
/// Layout name.
pub const LAYOUT_NAME: Tx = Tx::new("Layout 1", "Layout 1");
/// Part name.
pub const PART_NAME: Tx = Tx::new("Teil „Inhalt“", "Teil „Inhalt“");
/// Structure tree part node.
pub const TREE_PART: Tx = Tx::new("Teil „Inhalt“", "Teil „Inhalt“");
/// Hover text of a check.
pub const CHECK_TIP: Tx = Tx::new("Klicken springt zur Stelle", "Klicken springt zur Stelle");
/// Severity name.
pub const SEVERITY_WARNING: Tx = Tx::new("Warnung", "Warnung");
/// Severity name.
pub const SEVERITY_INFO: Tx = Tx::new("Hinweis", "Hinweis");
/// No tasks.
pub const NO_TASKS: Tx = Tx::new("Keine Aufgaben.", "Keine Aufgaben.");
/// Spot colour notice.
pub const SPOT_NOTICE: Tx = Tx::new("Sonderfarbe ‚HKS 43 K‘ steckt in Broschuere_A5_innen.pdf.", "Sonderfarbe ‚HKS 43 K‘ steckt in Broschuere_A5_innen.pdf.");
/// Notice after adopting the sample job.
pub const ADOPTED: Tx = Tx::new("Beispielauftrag übernommen.", "Beispielauftrag übernommen.");

/// Job node of the tree.
#[must_use]
pub fn tree_job() -> String {
    format!("Auftrag „{}“", sample::JOB_NAME)
}

/// Sheet node of the tree.
#[must_use]
pub fn tree_sheet(sheet: usize) -> String {
    format!("Bogen {} (V/R)", sheet + 1)
}

/// Imposed copy node of the tree.
#[must_use]
pub fn tree_cell(sheet: usize, cell: usize) -> String {
    format!(
        "Nutzen {} · Seiten {}/{}",
        cell + 1,
        sample::front_page(sheet, cell),
        sample::back_page(sheet, cell)
    )
}

/// Done tasks.
#[must_use]
pub fn tasks_done(n: u32) -> String {
    if n == 1 {
        "1 Aufgabe abgeschlossen".to_owned()
    } else {
        format!("{n} Aufgaben abgeschlossen")
    }
}

/// Title of the export task.
#[must_use]
pub fn export_task(files: usize) -> String {
    format!("Export: {files} Dateien schreiben")
}

/// Accessible name of a sheet bar item.
#[must_use]
pub fn sheet_bar_name(sheet: usize, warns: bool) -> String {
    if warns {
        format!("Bogen {}, Warnung", sheet + 1)
    } else {
        format!("Bogen {}", sheet + 1)
    }
}

// --- Pages -----------------------------------------------------------------------------------
/// Source ok.
pub const SOURCE_OK: Tx = Tx::new("Quelle ok", "Quelle ok");
/// Badge.
pub const BADGE_NO_BLEED: Tx = Tx::new("Anschnitt fehlt", "Anschnitt fehlt");
/// Badge.
pub const BADGE_ROTATED: Tx = Tx::new("gedreht", "gedreht");
/// Preview size slider.
pub const PREVIEW_SIZE: Tx = Tx::new("Vorschaugröße", "Vorschaugröße");
/// Page format line.
pub const PAGE_FORMAT_LINE: Tx = Tx::new("148 × 210 mm, Anschnitt 3 mm", "148 × 210 mm, Anschnitt 3 mm");
/// Not placed.
pub const NOT_PLACED: Tx = Tx::new("Nicht platziert", "Nicht platziert");

/// Pages of a source.
#[must_use]
pub fn source_pages(n: u8) -> String {
    format!("{n} Seiten")
}

/// "Seite 17".
#[must_use]
pub fn page_title(page: u8) -> String {
    format!("Seite {page}")
}

/// "Seite 17".
#[must_use]
pub fn page_ref(page: u8) -> String {
    format!("Seite {page}")
}

/// Accessible name of a page card.
#[must_use]
pub fn page_card_name(page: u8, badges: impl IntoIterator<Item = &'static str>) -> String {
    let mut name = format!("Seite {page}");
    for badge in badges {
        name.push_str(", ");
        name.push_str(badge);
    }
    name
}

/// Accessible name of the page preview.
#[must_use]
pub fn page_preview_name(page: u8) -> String {
    format!("Vorschau Seite {page}")
}

// --- Inspector -------------------------------------------------------------------------------
/// Source of inherited values.
pub const SRC_JOB: Tx = Tx::new("dem Auftrag", "dem Auftrag");
/// Source of inherited values.
pub const SRC_LAYOUT: Tx = Tx::new("dem Layout", "dem Layout");
/// Source of inherited values.
pub const SRC_SOURCE: Tx = Tx::new("der Quelle", "der Quelle");
/// Value of the missing bleed.
pub const BLEED_MISSING: Tx = Tx::new("fehlt", "fehlt");
/// Prefix of the accessible names of provenance symbols.
pub const PROV_PREFIX: Tx = Tx::new("Herkunft:", "Herkunft:");
/// Prefix of the accessible names of legend entries.
pub const LEGEND_PREFIX: Tx = Tx::new("Legende:", "Legende:");
/// Provenance names.
pub const PROV_COMPUTED: Tx = Tx::new("berechnet", "berechnet");
/// Provenance names.
pub const PROV_MANUAL: Tx = Tx::new("manuell überschrieben", "manuell überschrieben");
/// Provenance names.
pub const PROV_PRESET: Tx = Tx::new("aus Vorlage/Preset", "aus Vorlage/Preset");
/// Provenance names.
pub const PROV_INHERITED: Tx = Tx::new("geerbt", "geerbt");
/// Provenance names.
pub const PROV_WARNING: Tx = Tx::new("erzeugt Prüfmeldung", "erzeugt Prüfmeldung");
/// Prefix of the accessible name of a path bar segment.
pub const PATH_PREFIX: Tx = Tx::new("Pfad", "Pfad");
/// Prefix of the accessible name of a section header.
pub const SECTION_PREFIX: Tx = Tx::new("Sektion", "Sektion");
/// Legend heading.
pub const LEGEND_TITLE: Tx = Tx::new("Herkunft der Werte", "Herkunft der Werte");
/// Unknown choice.
pub const UNKNOWN_CHOICE: Tx = Tx::new("Dieser Wert steht nicht zur Auswahl.", "Dieser Wert steht nicht zur Auswahl.");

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
        Ctx::Job => "Auftrag",
        Ctx::Part => "Teil",
        Ctx::Layout => "Layout",
        Ctx::Sheet => "Bogen",
        Ctx::Cell => "Nutzen",
        Ctx::Page => "Seite",
        Ctx::Mark => "Marke",
        Ctx::Output => "Ausgabe",
    }
}

/// Error for a length outside its range.
#[must_use]
pub fn range_error(label: &str, max: f64) -> String {
    format!("{label} muss zwischen 0 und {max:.0} mm liegen.")
}

/// Tooltip of a provenance symbol: meaning and origin in words.
#[must_use]
pub fn prov_tooltip(prov: Prov, source: &str, calc: &str, warn: Option<CheckTarget>) -> String {
    match prov {
        Prov::None => String::new(),
        Prov::Computed => {
            "Wird aus Auftrag, Layout und Presse berechnet. Kein Eingriff.".to_owned()
        }
        Prov::Manual if calc.is_empty() => {
            "Von Hand überschrieben. Ein Klick setzt auf den berechneten Wert zurück.".to_owned()
        }
        Prov::Manual => {
            format!("Von Hand überschrieben. Berechnet wäre {calc}. Ein Klick setzt darauf zurück.")
        }
        Prov::Preset => format!(
            "Kommt aus einer Vorlage oder einem Preset ({source}). Ein Klick zeigt die Quelle."
        ),
        Prov::Inherited => format!("Geerbt von {source}. Ein Klick zeigt, von wo."),
        Prov::Warning => {
            let message = warn
                .and_then(|t| CHECKS.iter().find(|c| c.target == t))
                .map_or("", |c| c.text);
            format!("Erzeugt eine Prüfmeldung: {message}. Ein Klick springt zur Meldung.")
        }
    }
}

/// Note shown below a field after a click on its provenance symbol.
#[must_use]
pub fn source_note(prov: Prov, source: &str) -> String {
    match prov {
        Prov::Inherited => format!("Geerbt von {source}"),
        _ => format!("Quelle: {source}"),
    }
}

// --- Output ----------------------------------------------------------------------------------
/// Fixed preview line (spec 7.1 no. 17).
pub const PREVIEW_NOTE: Tx = Tx::new("Vorschau: Geometrie exakt, Farben nur näherungsweise", "Vorschau: Geometrie exakt, Farben nur näherungsweise");
/// Segmented control name.
pub const PREVIEW_SHEET: Tx = Tx::new("Vorschau Bogen", "Vorschau Bogen");
/// Accessible name of the preview image.
pub const PANEL_OUTPUT_PREVIEW_IMAGE: Tx = Tx::new("Bogenvorschau", "Bogenvorschau");
/// Profile.
pub const PROFILE_NAME: Tx = Tx::new("PDF/X-4", "PDF/X-4");
/// Profile source.
pub const PROFILE_SOURCE: Tx = Tx::new("Bibliothek: Ausgabeprofile", "Bibliothek: Ausgabeprofile");
/// Section.
pub const SEC_PDF: Tx = Tx::new("PDF-Optionen", "PDF-Optionen");
/// Section.
pub const SEC_SPLIT: Tx = Tx::new("Aufteilung", "Aufteilung");
/// Section.
pub const SEC_DATA: Tx = Tx::new("Datenexporte", "Datenexporte");
/// Section.
pub const SEC_TARGET: Tx = Tx::new("Zielordner", "Zielordner");
/// Row.
pub const PDF_VERSION: Tx = Tx::new("PDF-Version", "PDF-Version");
/// Row.
pub const PDF_CONTENT: Tx = Tx::new("Seiteninhalt", "Seiteninhalt");
/// Value.
pub const PDF_CONTENT_VALUE: Tx = Tx::new("unverändert als Form-XObject", "unverändert als Form-XObject");
/// Switch.
pub const EMBED_MARKS: Tx = Tx::new("Marken einbetten", "Marken einbetten");
/// Row.
pub const SPLIT_MODE: Tx = Tx::new("Aufteilung", "Aufteilung");
/// Value.
pub const SPLIT_VALUE: Tx = Tx::new("Eine Datei je Bogenseite", "Eine Datei je Bogenseite");
/// Row.
pub const PATTERN: Tx = Tx::new("Dateinamen-Muster", "Dateinamen-Muster");
/// Warning.
pub const PATTERN_COLLISION: Tx = Tx::new("Das Muster erzeugt gleiche Dateinamen; Dateien würden überschrieben.", "Das Muster erzeugt gleiche Dateinamen; Dateien würden überschrieben.");
/// Data exports.
#[must_use]
pub fn data_exports() -> [&'static str; 3] {
    ["JDF", tr("Schnittdaten", "Cut data"), tr("Bericht", "Report")]
}
/// Target folder name.
pub const TARGET_FOLDER: Tx = Tx::new("Zielordner", "Zielordner");
/// Button.
pub const CHOOSE: Tx = Tx::new("Wählen …", "Wählen …");

/// Live list heading.
#[must_use]
pub fn files_written(n: usize) -> String {
    if n == 1 {
        "Es wird 1 Datei geschrieben:".to_owned()
    } else {
        format!("Es werden {n} Dateien geschrieben:")
    }
}

// --- Start and quick start -------------------------------------------------------------------
/// Drop zone title.
pub const DROP_TITLE: Tx = Tx::new("PDF hier ablegen oder Datei wählen", "PDF hier ablegen oder Datei wählen");
/// Drop zone hint.
pub const DROP_HINT: Tx = Tx::new("Die Quelle bleibt unverändert; Seiten werden nur platziert.", "Die Quelle bleibt unverändert; Seiten werden nur platziert.");
/// Quick start title.
pub const QUICK_TITLE: Tx = Tx::new("Schnellstart", "Schnellstart");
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
pub const STEP1_TITLE: Tx = Tx::new("Welche Quelle soll ausgeschossen werden?", "Welche Quelle soll ausgeschossen werden?");
/// Step 1 hint.
pub const STEP1_HINT: Tx = Tx::new("Lege oben ein PDF ab oder nimm das Beispiel.", "Lege oben ein PDF ab oder nimm das Beispiel.");
/// Button.
pub const USE_SAMPLE: Tx = Tx::new("Beispiel-PDF verwenden", "Beispiel-PDF verwenden");
/// Analysis running.
pub const ANALYSING: Tx = Tx::new("Analyse läuft …", "Analyse läuft …");
/// Analysis result.
pub const SAMPLE_SUMMARY: Tx = Tx::new("Broschuere_A5_innen.pdf · 32 Seiten · 148 × 210 mm · Anschnitt 3 mm · CMYK + 1 Sonderfarbe", "Broschuere_A5_innen.pdf · 32 Seiten · 148 × 210 mm · Anschnitt 3 mm · CMYK + 1 Sonderfarbe");
/// Step 2.
pub const STEP2_TITLE: Tx = Tx::new("Was möchtest du produzieren?", "Was möchtest du produzieren?");
/// Hint below the products.
pub const PRODUCT_SUGGESTED: Tx = Tx::new("aus Seitenzahl und Format vorgeschlagen", "aus Seitenzahl und Format vorgeschlagen");
/// Section.
pub const DETAILS: Tx = Tx::new("Eckdaten", "Eckdaten");
/// Field.
pub const FORMAT: Tx = Tx::new("Endformat", "Endformat");
/// Field.
pub const PAGE_COUNT: Tx = Tx::new("Seitenzahl", "Seitenzahl");
/// Field.
pub const BINDING: Tx = Tx::new("Bindung", "Bindung");
/// Field.
pub const PRESS: Tx = Tx::new("Presse", "Presse");
/// Field.
pub const PAPER: Tx = Tx::new("Papier", "Papier");
/// Combo heading.
pub const FAVOURITES: Tx = Tx::new("Favoriten", "Favoriten");
/// Combo heading.
pub const ALL_ITEMS: Tx = Tx::new("Alle", "Alle");
/// Step 3.
pub const STEP3_TITLE: Tx = Tx::new("Layout-Vorschläge", "Layout-Vorschläge");
/// KPI.
pub const KPI_USAGE: Tx = Tx::new("Nutzung", "Nutzung");
/// KPI.
pub const KPI_FORMS: Tx = Tx::new("Formen:", "Formen:");
/// KPI.
pub const KPI_COST: Tx = Tx::new("Kosten", "Kosten");
/// Button.
pub const NEXT: Tx = Tx::new("Weiter ▸", "Weiter ▸");
/// Button.
pub const BACK: Tx = Tx::new("◂ Zurück", "◂ Zurück");
/// Button.
pub const CHOOSE_OTHER: Tx = Tx::new("Andere Quelle", "Andere Quelle");
/// Button.
pub const ADOPT: Tx = Tx::new("Übernehmen", "Übernehmen");

/// Accessible name of a step tab.
#[must_use]
pub fn step_name(index: usize, name: &str) -> String {
    format!("Schritt {}: {name}", index + 1)
}

/// Accessible name of a recent file card.
#[must_use]
pub fn recent_name(name: &str, date: &str) -> String {
    format!("{name}, zuletzt geöffnet {date}")
}

/// Notice for a recent file that is not part of the prototype.
#[must_use]
pub fn recent_not_loaded(name: &str) -> String {
    format!("{name}: im Prototyp nicht enthalten.")
}
