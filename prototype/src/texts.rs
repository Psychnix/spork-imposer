// SPDX-License-Identifier: GPL-3.0-or-later

//! All German UI texts of the prototype in one place (later replaced by Fluent, ADR-0008).
//! Texts that belong to the sample job itself (names, field values, check messages) stay in
//! `sample.rs`.

use egui::Key;

use crate::icons::Icon;
use crate::model::{Ctx, Prov, Region, Tool, Workspace};
use crate::palette::Group;
use crate::panels::PanelId;
use crate::sample::{self, CHECKS, CheckTarget};
use crate::state::Dim;
use crate::tokens::Theme;

// --- Window and chrome -----------------------------------------------------------------------
/// Window title.
pub const WINDOW_TITLE: &str = "Spork Imposer – Design-Prototyp";
/// Tag at the right of the header.
pub const PROTOTYPE_TAG: &str = "Design-Prototyp · Beispieldaten";
/// Document tabs.
pub const DOC_TABS: [&str; 2] = ["Broschüre_A5.spork", "Visitenkarten.spork"];
/// Name of the "+" tab.
pub const NEW_TAB: &str = "Neuer Auftrag";
/// Tooltip of the "+" tab.
pub const NEW_TAB_TIP: &str = "Neuer Auftrag (Start und Schnellstart)";
/// Search field placeholder.
pub const SEARCH_PLACEHOLDER: &str = "Suchen oder Befehl …";
/// Short placeholder for narrow windows.
pub const SEARCH_SHORT: &str = "Suchen …";
/// Accessible name and tooltip of the search field.
pub const PALETTE_OPEN: &str = "Befehlspalette öffnen";
/// Primary export button in the tab row.
pub const EXPORT_BUTTON: &str = "Exportieren ▸";
/// Export button in the output panel.
pub const EXPORT: &str = "Exportieren";
/// Tooltip of the checks badge.
pub const CHECKS_BADGE_TIP: &str = "Prüfungen anzeigen";
/// Default status line.
pub const STATUS_HINT: &str = "Klicken: auswählen · Umschalt: hinzufügen";
/// Pointer outside the sheet.
pub const POINTER_NONE: &str = "x – y –";
/// Sources status.
pub const SOURCES_OK: &str = "Quellen ✓";
/// No tasks.
pub const TASKS_NONE: &str = "keine";
/// Shortcuts.
pub const SC_PALETTE: &str = "Strg+K";
/// Shortcut export.
pub const SC_EXPORT: &str = "Strg+E";
/// Shortcut undo.
pub const SC_UNDO: &str = "Strg+Z";
/// Shortcut redo.
pub const SC_REDO: &str = "Strg+Umschalt+Z";
/// Shortcut zoom to fit.
pub const SC_ZOOM_FIT: &str = "Strg+0";
/// Shortcut new.
pub const SC_NEW: &str = "Strg+N";
/// Shortcut open.
pub const SC_OPEN: &str = "Strg+O";
/// Shortcut save.
pub const SC_SAVE: &str = "Strg+S";
/// Shortcuts of the workspaces.
pub const SC_WORKSPACES: [&str; 7] = [
    "Strg+1", "Strg+2", "Strg+3", "Strg+4", "Strg+5", "Strg+6", "Strg+7",
];

// --- Menus -----------------------------------------------------------------------------------
/// Menu names.
pub const MENU_FILE: &str = "Datei";
/// Menu.
pub const MENU_EDIT: &str = "Bearbeiten";
/// Menu.
pub const MENU_JOB: &str = "Auftrag";
/// Menu.
pub const MENU_PAGES: &str = "Seiten";
/// Menu.
pub const MENU_SHEET: &str = "Bogen";
/// Menu.
pub const MENU_MARKS: &str = "Marken";
/// Menu.
pub const MENU_VIEW: &str = "Ansicht";
/// Menu.
pub const MENU_WINDOW: &str = "Fenster";
/// Menu.
pub const MENU_AUTOMATION: &str = "Automatisierung";
/// Menu.
pub const MENU_HELP: &str = "Hilfe";
/// Menu item.
pub const MENU_OPEN_SAMPLE: &str = "Beispielauftrag öffnen";
/// Menu item.
pub const MENU_OPEN: &str = "Öffnen …";
/// Menu item.
pub const MENU_SAVE: &str = "Speichern";
/// Menu item.
pub const MENU_QUIT: &str = "Beenden";
/// Menu item.
pub const MENU_CUT: &str = "Ausschneiden";
/// Menu item.
pub const MENU_COPY: &str = "Kopieren";
/// Menu item.
pub const MENU_PASTE: &str = "Einfügen";
/// Menu item.
pub const MENU_JOB_PROPERTIES: &str = "Auftragseigenschaften …";
/// Menu item.
pub const MENU_ADD_SOURCE: &str = "Quelle hinzufügen …";
/// Menu item.
pub const MENU_ASSIGN: &str = "Seiten zuweisen …";
/// Menu item.
pub const MENU_ROTATE: &str = "Seite drehen";
/// Menu item.
pub const MENU_ADD_SHEET: &str = "Bogen hinzufügen";
/// Menu item.
pub const MENU_MARK_SET: &str = "Markensatz wählen …";
/// Menu item.
pub const MENU_ADD_MARK: &str = "Marke hinzufügen";
/// Menu item.
pub const MENU_PALETTE: &str = "Befehlspalette";
/// Menu item.
pub const MENU_HOTFOLDER: &str = "Hotfolder einrichten …";
/// Menu item.
pub const MENU_PROCESSES: &str = "Abläufe …";
/// Menu item.
pub const MENU_MANUAL: &str = "Handbuch";
/// Menu item.
pub const MENU_ABOUT: &str = "Über Spork Imposer";

// --- Commands --------------------------------------------------------------------------------
/// Command.
pub const CMD_EXPORT: &str = "Exportieren";
/// Command.
pub const CMD_UNDO: &str = "Rückgängig";
/// Command.
pub const CMD_REDO: &str = "Wiederholen";
/// Command.
pub const CMD_ZOOM_FIT: &str = "Zoom einpassen";
/// Command.
pub const CMD_SIDE_FRONT: &str = "Vorderseite anzeigen";
/// Command.
pub const CMD_SIDE_BACK: &str = "Rückseite anzeigen";
/// Command.
pub const CMD_SIDE_BOTH: &str = "Beide Seiten anzeigen";
/// Command.
pub const CMD_NEXT_SHEET: &str = "Nächster Bogen";
/// Command.
pub const CMD_PREVIOUS_SHEET: &str = "Vorheriger Bogen";
/// Command.
pub const CMD_NEW: &str = "Neuer Auftrag";

// --- Palette ---------------------------------------------------------------------------------
/// Accessible name of the palette dialog.
pub const PALETTE_NAME: &str = "Befehlspalette";
/// Hint in the empty search field.
pub const PALETTE_HINT: &str = "Befehl, Einstellung, Panel oder Bogen suchen …";
/// Accessible name of the search field.
pub const PALETTE_SEARCH: &str = "Befehl suchen";
/// No hits.
pub const PALETTE_EMPTY: &str = "Keine Treffer";
/// Pin tooltip.
pub const PIN: &str = "Anheften";
/// Unpin tooltip.
pub const UNPIN: &str = "Lösen";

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
        PanelId::Recent => "Zuletzt geöffnet",
        PanelId::DropZone => "Datei ablegen",
        PanelId::QuickStart => "Schnellstart",
        PanelId::Sources => "Quellen",
        PanelId::PageGrid | PanelId::PageList => "Seiten",
        PanelId::Inspector => "Inspector",
        PanelId::Checks => "Prüfungen",
        PanelId::PagePreview => "Seitenvorschau",
        PanelId::Structure => "Struktur",
        PanelId::Canvas => "Canvas",
        PanelId::SheetBar => "Bogenleiste",
        PanelId::Tasks => "Aufgaben",
        PanelId::OutputPreview => "Ausgabevorschau",
        PanelId::OutputPanel => "Ausgabe",
    }
}

/// Palette title of a panel (distinct from workspaces of the same name).
#[must_use]
pub fn panel_entry(panel: PanelId) -> String {
    match panel {
        PanelId::PageGrid => "Seiten (Raster)".to_owned(),
        PanelId::PageList => "Seiten (kompakt)".to_owned(),
        PanelId::OutputPanel => "Ausgabe (Panel)".to_owned(),
        other => panel_title(other).to_owned(),
    }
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
pub const NOT_IN_PROTOTYPE_TITLE: &str = "Im Prototyp nicht enthalten";
/// Notice for functions that the prototype does not have.
pub const NOT_IN_PROTOTYPE: &str = "Im Prototyp nicht enthalten.";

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
pub const NO_TOOL_OPTIONS: &str = "In diesem Arbeitsbereich gibt es keine Werkzeugoptionen.";
/// Tool options of the hand.
pub const HAND_HINT: &str =
    "Ziehen verschiebt die Ansicht. Die Leertaste schaltet vorübergehend auf die Hand.";
/// Tool options of the zoom.
pub const ZOOM_HINT: &str = "Klicken zoomt hinein, Umschalt+Klick hinaus. Das Mausrad zoomt immer.";
/// Align left.
pub const ALIGN_LEFT: &str = "Links ausrichten";
/// Align centre.
pub const ALIGN_CENTER: &str = "Mittig ausrichten";
/// Distribute.
pub const DISTRIBUTE: &str = "Gleichmäßig verteilen";
/// Hint why the align buttons are off.
pub const NEEDS_MULTI: &str = "Ausrichten und Verteilen brauchen mindestens zwei gewählte Nutzen.";
/// Snap toggle name.
pub const SNAP: &str = "Einrasten";
/// Snap tooltip.
pub const SNAP_TIP: &str = "Einrasten an Marken und Kanten ein- oder ausschalten";
/// Snap state.
pub const SNAP_ON: &str = "Einrasten an";
/// Snap state.
pub const SNAP_OFF: &str = "Einrasten aus";
/// Unit label.
pub const UNIT: &str = "Einheit";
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
pub const PANEL_CANVAS: &str = "Canvas";
/// Previous sheet.
pub const SHEET_PREVIOUS: &str = "Vorheriger Bogen";
/// Next sheet.
pub const SHEET_NEXT: &str = "Nächster Bogen";
/// Side switch group name.
pub const SIDE_GROUP: &str = "Seite";
/// Side names.
pub const SIDE_FRONT: &str = "Vorder";
/// Side names.
pub const SIDE_BACK: &str = "Rück";
/// Side names.
pub const SIDE_BOTH: &str = "Beide";
/// Long side names.
pub const SIDE_FRONT_LONG: &str = "Vorderseite";
/// Long side names.
pub const SIDE_BACK_LONG: &str = "Rückseite";
/// Navigator name.
pub const NAVIGATOR: &str = "Mini-Navigator";
/// Navigator tooltip.
pub const NAVIGATOR_TIP: &str = "Klicken oder ziehen setzt den Bildausschnitt";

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
pub const LAYOUT_NAME: &str = "Layout 1";
/// Part name.
pub const PART_NAME: &str = "Teil „Inhalt“";
/// Structure tree part node.
pub const TREE_PART: &str = "Teil „Inhalt“";
/// Hover text of a check.
pub const CHECK_TIP: &str = "Klicken springt zur Stelle";
/// Severity name.
pub const SEVERITY_WARNING: &str = "Warnung";
/// Severity name.
pub const SEVERITY_INFO: &str = "Hinweis";
/// No tasks.
pub const NO_TASKS: &str = "Keine Aufgaben.";
/// Spot colour notice.
pub const SPOT_NOTICE: &str = "Sonderfarbe ‚HKS 43 K‘ steckt in Broschuere_A5_innen.pdf.";
/// Notice after adopting the sample job.
pub const ADOPTED: &str = "Beispielauftrag übernommen.";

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
pub const SOURCE_OK: &str = "Quelle ok";
/// Badge.
pub const BADGE_NO_BLEED: &str = "Anschnitt fehlt";
/// Badge.
pub const BADGE_ROTATED: &str = "gedreht";
/// Preview size slider.
pub const PREVIEW_SIZE: &str = "Vorschaugröße";
/// Page format line.
pub const PAGE_FORMAT_LINE: &str = "148 × 210 mm, Anschnitt 3 mm";
/// Not placed.
pub const NOT_PLACED: &str = "Nicht platziert";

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
pub const SRC_JOB: &str = "dem Auftrag";
/// Source of inherited values.
pub const SRC_LAYOUT: &str = "dem Layout";
/// Source of inherited values.
pub const SRC_SOURCE: &str = "der Quelle";
/// Value of the missing bleed.
pub const BLEED_MISSING: &str = "fehlt";
/// Prefix of the accessible names of provenance symbols.
pub const PROV_PREFIX: &str = "Herkunft:";
/// Prefix of the accessible names of legend entries.
pub const LEGEND_PREFIX: &str = "Legende:";
/// Provenance names.
pub const PROV_COMPUTED: &str = "berechnet";
/// Provenance names.
pub const PROV_MANUAL: &str = "manuell überschrieben";
/// Provenance names.
pub const PROV_PRESET: &str = "aus Vorlage/Preset";
/// Provenance names.
pub const PROV_INHERITED: &str = "geerbt";
/// Provenance names.
pub const PROV_WARNING: &str = "erzeugt Prüfmeldung";
/// Prefix of the accessible name of a path bar segment.
pub const PATH_PREFIX: &str = "Pfad";
/// Prefix of the accessible name of a section header.
pub const SECTION_PREFIX: &str = "Sektion";
/// Legend heading.
pub const LEGEND_TITLE: &str = "Herkunft der Werte";
/// Unknown choice.
pub const UNKNOWN_CHOICE: &str = "Dieser Wert steht nicht zur Auswahl.";

/// Legend entries.
pub const LEGEND: [(Prov, &str); 5] = [
    (Prov::Computed, PROV_COMPUTED),
    (Prov::Manual, PROV_MANUAL),
    (Prov::Preset, PROV_PRESET),
    (Prov::Inherited, PROV_INHERITED),
    (Prov::Warning, PROV_WARNING),
];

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
pub const PREVIEW_NOTE: &str = "Vorschau: Geometrie exakt, Farben nur näherungsweise";
/// Segmented control name.
pub const PREVIEW_SHEET: &str = "Vorschau Bogen";
/// Accessible name of the preview image.
pub const PANEL_OUTPUT_PREVIEW_IMAGE: &str = "Bogenvorschau";
/// Profile.
pub const PROFILE_NAME: &str = "PDF/X-4";
/// Profile source.
pub const PROFILE_SOURCE: &str = "Bibliothek: Ausgabeprofile";
/// Section.
pub const SEC_PDF: &str = "PDF-Optionen";
/// Section.
pub const SEC_SPLIT: &str = "Aufteilung";
/// Section.
pub const SEC_DATA: &str = "Datenexporte";
/// Section.
pub const SEC_TARGET: &str = "Zielordner";
/// Row.
pub const PDF_VERSION: &str = "PDF-Version";
/// Row.
pub const PDF_CONTENT: &str = "Seiteninhalt";
/// Value.
pub const PDF_CONTENT_VALUE: &str = "unverändert als Form-XObject";
/// Switch.
pub const EMBED_MARKS: &str = "Marken einbetten";
/// Row.
pub const SPLIT_MODE: &str = "Aufteilung";
/// Value.
pub const SPLIT_VALUE: &str = "Eine Datei je Bogenseite";
/// Row.
pub const PATTERN: &str = "Dateinamen-Muster";
/// Warning.
pub const PATTERN_COLLISION: &str =
    "Das Muster erzeugt gleiche Dateinamen; Dateien würden überschrieben.";
/// Data exports.
pub const DATA_EXPORTS: [&str; 3] = ["JDF", "Schnittdaten", "Bericht"];
/// Target folder name.
pub const TARGET_FOLDER: &str = "Zielordner";
/// Button.
pub const CHOOSE: &str = "Wählen …";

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
pub const DROP_TITLE: &str = "PDF hier ablegen oder Datei wählen";
/// Drop zone hint.
pub const DROP_HINT: &str = "Die Quelle bleibt unverändert; Seiten werden nur platziert.";
/// Quick start title.
pub const QUICK_TITLE: &str = "Schnellstart";
/// Step names.
pub const QUICK_STEPS: [&str; 3] = ["Quelle", "Produkt", "Layout-Vorschläge"];
/// Step 1.
pub const STEP1_TITLE: &str = "Welche Quelle soll ausgeschossen werden?";
/// Step 1 hint.
pub const STEP1_HINT: &str = "Lege oben ein PDF ab oder nimm das Beispiel.";
/// Button.
pub const USE_SAMPLE: &str = "Beispiel-PDF verwenden";
/// Analysis running.
pub const ANALYSING: &str = "Analyse läuft …";
/// Analysis result.
pub const SAMPLE_SUMMARY: &str =
    "Broschuere_A5_innen.pdf · 32 Seiten · 148 × 210 mm · Anschnitt 3 mm · CMYK + 1 Sonderfarbe";
/// Step 2.
pub const STEP2_TITLE: &str = "Was möchtest du produzieren?";
/// Hint below the products.
pub const PRODUCT_SUGGESTED: &str = "aus Seitenzahl und Format vorgeschlagen";
/// Section.
pub const DETAILS: &str = "Eckdaten";
/// Field.
pub const FORMAT: &str = "Endformat";
/// Field.
pub const PAGE_COUNT: &str = "Seitenzahl";
/// Field.
pub const BINDING: &str = "Bindung";
/// Field.
pub const PRESS: &str = "Presse";
/// Field.
pub const PAPER: &str = "Papier";
/// Combo heading.
pub const FAVOURITES: &str = "Favoriten";
/// Combo heading.
pub const ALL_ITEMS: &str = "Alle";
/// Step 3.
pub const STEP3_TITLE: &str = "Layout-Vorschläge";
/// KPI.
pub const KPI_USAGE: &str = "Nutzung";
/// KPI.
pub const KPI_FORMS: &str = "Formen:";
/// KPI.
pub const KPI_COST: &str = "Kosten";
/// Button.
pub const NEXT: &str = "Weiter ▸";
/// Button.
pub const BACK: &str = "◂ Zurück";
/// Button.
pub const CHOOSE_OTHER: &str = "Andere Quelle";
/// Button.
pub const ADOPT: &str = "Übernehmen";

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
