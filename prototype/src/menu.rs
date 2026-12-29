// SPDX-License-Identifier: GPL-3.0-or-later

//! The menu tree of `commands.md` sections 3 to 12: ids, titles in both languages, shortcuts of
//! the preset "Standard" and availability conditions with their reasons.
//!
//! The tree is static data. Only the commands that the prototype can show do something (view
//! modes, overlays and presets, theme, UI scale, workspace switch, palette, focus mode, sheet
//! navigation, undo and redo); all others report "no function in the prototype".

use egui::Ui;

use crate::lang::{shortcut, tr};
use crate::model::{Ctx, Workspace};
use crate::panels::PanelId;
use crate::sample::RECENTS;
use crate::state::{Cmd, State};
use crate::tokens::Theme;
use crate::view::{Overlay, Overlays, Preset, ViewMode};

/// Availability conditions (`commands.md` 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cond {
    /// `always`.
    Always,
    /// `doc`.
    Doc,
    /// `writable`.
    Writable,
    /// `saved`.
    Saved,
    /// `can_undo`.
    CanUndo,
    /// `can_redo`.
    CanRedo,
    /// `no_export`.
    NoExport,
    /// `sel(page)`.
    SelPage,
    /// `sel1(page)`.
    Sel1Page,
    /// `sel1(source)`.
    Sel1Source,
    /// `sel(slot)`.
    SelSlot,
    /// `sel(mark)`.
    SelMark,
    /// `sel(slot)` with `gen(manual)` or `sel(mark)`.
    SelCopyable,
    /// Selection not empty.
    SelAny,
    /// Exactly two slots selected.
    TwoSlots,
    /// `layout`.
    Layout,
    /// `gen(signature)`.
    GenSignature,
    /// `gen(manual)`.
    GenManual,
    /// `grid`.
    Grid,
    /// `clipboard`.
    Clipboard,
    /// `data`.
    Data,
    /// `service`.
    Service,
    /// `sep_worker`.
    SepWorker,
    /// `no_text_focus`.
    NoTextFocus,
    /// A page is selected and the generator is a step-and-repeat grid.
    PageGrid,
}

impl Cond {
    /// Whether the condition holds in the prototype state.
    #[must_use]
    pub fn holds(self, st: &State) -> bool {
        let layout = st.doc == 0;
        let slot = layout && matches!(st.selection.ctx, Ctx::Cell | Ctx::Page);
        match self {
            Self::Always | Self::Doc | Self::Writable => true,
            Self::Saved => st.doc == 0,
            Self::CanUndo => st.fields.can_undo(),
            Self::CanRedo => st.fields.can_redo(),
            Self::NoExport => st.tasks.is_empty(),
            Self::SelPage | Self::Sel1Page => slot,
            Self::SelSlot => slot,
            Self::SelMark | Self::SelCopyable => st.selection.ctx == Ctx::Mark,
            Self::SelAny => slot || st.selection.ctx == Ctx::Mark,
            Self::Layout | Self::GenSignature => layout,
            Self::NoTextFocus => !st.was_typing,
            Self::Sel1Source
            | Self::TwoSlots
            | Self::GenManual
            | Self::Grid
            | Self::Clipboard
            | Self::Data
            | Self::Service
            | Self::SepWorker
            | Self::PageGrid => false,
        }
    }

    /// The reason shown as tooltip when the condition fails (`cmd-why-<condition>`).
    #[must_use]
    pub fn why(self) -> &'static str {
        match self {
            Self::Always => "",
            Self::Doc => tr("Kein Auftrag geöffnet.", "No job is open."),
            Self::Writable => tr("Der Auftrag ist schreibgeschützt.", "The job is read-only."),
            Self::Saved => tr(
                "Der Auftrag hat noch keinen Dateipfad.",
                "The job has no file path yet.",
            ),
            Self::CanUndo => tr(
                "Es gibt nichts zum Rückgängigmachen.",
                "There is nothing to undo.",
            ),
            Self::CanRedo => tr(
                "Es gibt nichts zum Wiederherstellen.",
                "There is nothing to redo.",
            ),
            Self::NoExport => tr(
                "Für diesen Auftrag läuft bereits eine Aufgabe.",
                "A task is already running for this job.",
            ),
            Self::SelPage => tr("Wähle mindestens eine Seite.", "Select at least one page."),
            Self::Sel1Page => tr("Wähle genau eine Seite.", "Select exactly one page."),
            Self::Sel1Source => tr("Wähle genau eine Quelle.", "Select exactly one source."),
            Self::SelSlot => tr(
                "Wähle mindestens einen Nutzen.",
                "Select at least one slot.",
            ),
            Self::SelMark => tr("Wähle eine Marke.", "Select a mark."),
            Self::SelCopyable => tr(
                "Wähle eine Marke oder einen Nutzen der freien Montage.",
                "Select a mark or a slot of a free layout.",
            ),
            Self::SelAny => tr("Die Auswahl ist leer.", "The selection is empty."),
            Self::TwoSlots => tr("Wähle genau zwei Nutzen.", "Select exactly two slots."),
            Self::Layout => tr("Kein aktives Layout.", "There is no active layout."),
            Self::GenSignature => tr(
                "Nur bei Falzbogen-Layouts (Signatur).",
                "Only for folded-sheet layouts (signature).",
            ),
            Self::GenManual => tr("Nur bei freier Montage.", "Only for free layouts."),
            Self::Grid => tr("Nur bei Raster-Layouts.", "Only for grid layouts."),
            Self::Clipboard => tr(
                "Die Zwischenablage enthält keine Spork-Objekte.",
                "The clipboard holds no Spork objects.",
            ),
            Self::Data => tr(
                "Der Auftrag hat keine Datenquelle.",
                "The job has no data source.",
            ),
            Self::Service => tr(
                "Der Hotfolder-Dienst ist nicht erreichbar.",
                "The hotfolder service cannot be reached.",
            ),
            Self::SepWorker => tr(
                "Der optionale Separations-Worker ist nicht installiert.",
                "The optional separations worker is not installed.",
            ),
            Self::NoTextFocus => tr(
                "Nicht verfügbar, solange ein Eingabefeld den Fokus hat.",
                "Not available while a text field has the focus.",
            ),
            Self::PageGrid => tr(
                "Nur bei Raster-Layouts mit gewählter Seite.",
                "Only for grid layouts with a selected page.",
            ),
        }
    }
}

/// One command entry of the menu.
#[derive(Debug, Clone, Copy)]
pub struct Item {
    /// Command id.
    pub id: &'static str,
    /// German title.
    pub de: &'static str,
    /// English title.
    pub en: &'static str,
    /// Shortcut of the preset "Standard" (canonical English spelling), empty for none.
    pub sc: &'static str,
    /// All conditions must hold.
    pub cond: &'static [Cond],
}

impl Item {
    /// Title in the current language.
    #[must_use]
    pub fn title(&self) -> &'static str {
        tr(self.de, self.en)
    }

    /// The first failing condition, if any.
    #[must_use]
    pub fn failing(&self, st: &State) -> Option<Cond> {
        self.cond.iter().copied().find(|c| !c.holds(st))
    }
}

/// Dynamic lists in submenus (`commands.md` 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListKind {
    /// Recent files.
    Recent,
    /// Output profiles.
    ExportProfile,
    /// Sheet formats.
    Format,
    /// Workspaces.
    Workspace,
    /// Panels.
    Panel,
    /// Mark sets.
    MarkSet,
    /// Parts of the job.
    Part,
    /// UI scale steps.
    UiScale,
}

/// UI scale steps in percent.
pub const UI_SCALES: [u32; 8] = [80, 90, 100, 110, 125, 150, 175, 200];

/// A node of the menu tree.
#[derive(Debug, Clone, Copy)]
pub enum Node {
    /// A command.
    Entry(Item),
    /// A submenu that lists items of a dynamic list; the item is the list command.
    List(Item, ListKind),
    /// A submenu with a German and an English title.
    Sub(&'static str, &'static str, &'static [Node]),
    /// A separator.
    Sep,
}

/// A top-level menu.
#[derive(Debug, Clone, Copy)]
pub struct Menu {
    /// German title.
    pub de: &'static str,
    /// English title.
    pub en: &'static str,
    /// Entries.
    pub nodes: &'static [Node],
}

const fn e(
    id: &'static str,
    de: &'static str,
    en: &'static str,
    sc: &'static str,
    cond: &'static [Cond],
) -> Node {
    Node::Entry(Item {
        id,
        de,
        en,
        sc,
        cond,
    })
}

const fn l(
    id: &'static str,
    de: &'static str,
    en: &'static str,
    kind: ListKind,
    cond: &'static [Cond],
) -> Node {
    Node::List(
        Item {
            id,
            de,
            en,
            sc: "",
            cond,
        },
        kind,
    )
}

const fn s(de: &'static str, en: &'static str, nodes: &'static [Node]) -> Node {
    Node::Sub(de, en, nodes)
}

const SEP: Node = Node::Sep;
const ALWAYS: &[Cond] = &[Cond::Always];
const DOC: &[Cond] = &[Cond::Doc];
const WRITABLE: &[Cond] = &[Cond::Writable];
const LAYOUT: &[Cond] = &[Cond::Layout];
const NO_EXPORT: &[Cond] = &[Cond::Doc, Cond::NoExport];
const SEL_PAGE: &[Cond] = &[Cond::SelPage];
const SEL_SLOT: &[Cond] = &[Cond::SelSlot];
const SEL_MARK: &[Cond] = &[Cond::SelMark];
const SEL1_PAGE: &[Cond] = &[Cond::Sel1Page];
const SIGNATURE: &[Cond] = &[Cond::GenSignature];
const GRID: &[Cond] = &[Cond::Grid];
const NO_TEXT: &[Cond] = &[Cond::NoTextFocus];
const LAYOUT_NO_TEXT: &[Cond] = &[Cond::Layout, Cond::NoTextFocus];
const MANUAL_SLOT: &[Cond] = &[Cond::GenManual, Cond::SelSlot];
const ALIGN: &[Cond] = &[Cond::GenManual, Cond::TwoSlots];
const DATA: &[Cond] = &[Cond::Data];
const SERVICE: &[Cond] = &[Cond::Service];
const SAVED: &[Cond] = &[Cond::Saved];

const FILE: &[Node] = &[
    e("file.new", "Neu", "New", "Ctrl+N", ALWAYS),
    e(
        "file.new_from_template",
        "Neu aus Vorlage …",
        "New from template…",
        "Ctrl+Shift+N",
        ALWAYS,
    ),
    e("file.open", "Öffnen …", "Open…", "Ctrl+O", ALWAYS),
    l(
        "file.open_recent",
        "Zuletzt geöffnet",
        "Open recent",
        ListKind::Recent,
        ALWAYS,
    ),
    SEP,
    e("file.close", "Schließen", "Close", "Ctrl+W", DOC),
    e("file.save", "Speichern", "Save", "Ctrl+S", WRITABLE),
    e(
        "file.save_as",
        "Speichern unter …",
        "Save as…",
        "Ctrl+Shift+S",
        DOC,
    ),
    e(
        "file.save_as_template",
        "Als Vorlage speichern …",
        "Save as template…",
        "",
        DOC,
    ),
    e(
        "file.pack",
        "Paket erstellen (.sporkpack) …",
        "Create package (.sporkpack)…",
        "",
        DOC,
    ),
    SEP,
    e(
        "file.add_sources",
        "Quellen hinzufügen …",
        "Add sources…",
        "Ctrl+I",
        WRITABLE,
    ),
    e(
        "file.replace_source",
        "Quelle ersetzen …",
        "Replace source…",
        "",
        &[Cond::Writable, Cond::Sel1Source],
    ),
    e(
        "file.check_links",
        "Verknüpfungen prüfen",
        "Check links",
        "",
        DOC,
    ),
    SEP,
    e("file.export", "Exportieren", "Export", "Ctrl+E", NO_EXPORT),
    l(
        "file.export_profile",
        "Exportieren mit Profil",
        "Export with profile",
        ListKind::ExportProfile,
        NO_EXPORT,
    ),
    s(
        "Proof exportieren",
        "Export proof",
        &[
            e(
                "file.export_proof.reader",
                "Leseexemplar",
                "Reader copy",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_proof.scheme",
                "Ausschießmuster",
                "Imposition scheme",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_proof.dummy",
                "Falzdummy",
                "Folding dummy",
                "",
                NO_EXPORT,
            ),
        ],
    ),
    s(
        "Daten exportieren",
        "Export data",
        &[
            e("file.export_data.jdf", "JDF 1.7", "JDF 1.7", "", NO_EXPORT),
            e(
                "file.export_data.xjdf",
                "XJDF 2.x",
                "XJDF 2.x",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.xjdf_zip",
                "XJDF-Paket",
                "XJDF package",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.ppf",
                "CIP3 PPF",
                "CIP3 PPF",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.cut_dxf",
                "Schnittdaten DXF",
                "Cut data DXF",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.cut_svg",
                "Schnittdaten SVG",
                "Cut data SVG",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.cut_csv",
                "Schnittdaten CSV",
                "Cut data CSV",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.cut_plan",
                "Schnittplan (PDF)",
                "Cut plan (PDF)",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.report",
                "Auftragsbericht (PDF)",
                "Job report (PDF)",
                "",
                NO_EXPORT,
            ),
            e(
                "file.export_data.report_html",
                "Auftragsbericht (HTML)",
                "Job report (HTML)",
                "",
                NO_EXPORT,
            ),
        ],
    ),
    SEP,
    e(
        "file.settings",
        "Einstellungen",
        "Settings",
        "Ctrl+,",
        ALWAYS,
    ),
    e("file.quit", "Beenden", "Quit", "Ctrl+Q", ALWAYS),
];

const EDIT: &[Node] = &[
    e(
        "edit.undo",
        "Rückgängig",
        "Undo",
        "Ctrl+Z",
        &[Cond::CanUndo],
    ),
    e(
        "edit.redo",
        "Wiederherstellen",
        "Redo",
        "Ctrl+Shift+Z",
        &[Cond::CanRedo],
    ),
    e(
        "edit.last_step_values",
        "Werte des letzten Schritts ändern",
        "Change values of the last step",
        "",
        &[Cond::CanUndo],
    ),
    SEP,
    e(
        "edit.cut",
        "Ausschneiden",
        "Cut",
        "Ctrl+X",
        &[Cond::SelCopyable],
    ),
    e(
        "edit.copy",
        "Kopieren",
        "Copy",
        "Ctrl+C",
        &[Cond::SelCopyable],
    ),
    e(
        "edit.paste",
        "Einfügen",
        "Paste",
        "Ctrl+V",
        &[Cond::Clipboard, Cond::Layout],
    ),
    e(
        "edit.duplicate",
        "Duplizieren",
        "Duplicate",
        "Ctrl+D",
        &[Cond::SelCopyable],
    ),
    e("edit.delete", "Löschen", "Delete", "Del", &[Cond::SelAny]),
    SEP,
    e(
        "edit.select_all",
        "Alles auswählen",
        "Select all",
        "Ctrl+A",
        DOC,
    ),
    e(
        "edit.select_none",
        "Auswahl aufheben",
        "Select none",
        "Ctrl+Shift+A",
        DOC,
    ),
    e(
        "edit.invert_selection",
        "Auswahl umkehren",
        "Invert selection",
        "",
        DOC,
    ),
    s(
        "Auswählen",
        "Select",
        &[
            e(
                "edit.select_similar.same_page",
                "Gleiche Seite",
                "Same page",
                "",
                SEL_SLOT,
            ),
            e(
                "edit.select_similar.same_row",
                "Gleiche Zeile",
                "Same row",
                "",
                SEL_SLOT,
            ),
            e(
                "edit.select_similar.same_column",
                "Gleiche Spalte",
                "Same column",
                "",
                SEL_SLOT,
            ),
            e(
                "edit.select_similar.with_issues",
                "Mit Prüfmeldung",
                "With check message",
                "",
                &[Cond::Layout],
            ),
            e(
                "edit.select_similar.overrides",
                "Alle Überschreibungen",
                "All overrides",
                "",
                &[Cond::Layout],
            ),
        ],
    ),
    SEP,
    e(
        "edit.command_palette",
        "Befehlspalette",
        "Command palette",
        "Ctrl+K",
        ALWAYS,
    ),
    e(
        "edit.shortcuts",
        "Tastenkürzel …",
        "Keyboard shortcuts…",
        "",
        ALWAYS,
    ),
];

const JOB: &[Node] = &[
    e("job.info", "Auftragsinfo", "Job info", "", DOC),
    s(
        "Teil hinzufügen",
        "Add part",
        &[
            e("job.add_part.cover", "Umschlag", "Cover", "", WRITABLE),
            e("job.add_part.body", "Inhalt", "Body", "", WRITABLE),
            e("job.add_part.insert", "Beilage", "Insert", "", WRITABLE),
            e(
                "job.add_part.jacket",
                "Schutzumschlag",
                "Dust jacket",
                "",
                WRITABLE,
            ),
            e(
                "job.add_part.flat",
                "Planobogen",
                "Flat sheet",
                "",
                WRITABLE,
            ),
        ],
    ),
    s(
        "Neues Layout",
        "New layout",
        &[
            e(
                "job.new_layout.signature",
                "Falzbogen/Signatur",
                "Folded sheet/signature",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.step_repeat",
                "Nutzen/Step & Repeat",
                "Step & repeat",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.cut_stack",
                "Schneiden & Stapeln",
                "Cut & stack",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.nup",
                "N-up fortlaufend",
                "N-up sequential",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.gang",
                "Sammelform",
                "Gang run",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.tiling",
                "Kacheln/Poster",
                "Tiling/poster",
                "",
                WRITABLE,
            ),
            e(
                "job.new_layout.manual",
                "Freie Montage",
                "Free layout",
                "",
                WRITABLE,
            ),
        ],
    ),
    e(
        "job.suggest",
        "Layout-Vorschläge …",
        "Layout suggestions…",
        "Ctrl+L",
        WRITABLE,
    ),
    e(
        "job.apply_template",
        "Vorlage anwenden …",
        "Apply template…",
        "",
        WRITABLE,
    ),
    e(
        "job.duplicate_layout",
        "Layout duplizieren",
        "Duplicate layout",
        "",
        LAYOUT,
    ),
    e(
        "job.delete_layout",
        "Layout löschen",
        "Delete layout",
        "",
        LAYOUT,
    ),
    e(
        "job.distribute_pages",
        "Seiten auf Layouts verteilen …",
        "Distribute pages to layouts…",
        "",
        DOC,
    ),
    s(
        "Variable Daten",
        "Variable data",
        &[
            e(
                "job.data.source",
                "Datenquelle …",
                "Data source…",
                "",
                WRITABLE,
            ),
            e("job.data.fields", "Felder", "Fields", "", DATA),
            e(
                "job.data.preview",
                "Datensatz-Vorschau",
                "Record preview",
                "",
                DATA,
            ),
            e(
                "job.data.check",
                "Datensatzprüfung",
                "Record check",
                "",
                DATA,
            ),
        ],
    ),
    SEP,
    e("job.check", "Prüfen", "Check", "Ctrl+Shift+P", DOC),
    e(
        "job.stats",
        "Statistik & Kosten",
        "Statistics & cost",
        "",
        DOC,
    ),
];

const PAGES: &[Node] = &[
    e(
        "pages.add",
        "Seiten hinzufügen …",
        "Add pages…",
        "",
        WRITABLE,
    ),
    e(
        "pages.insert_blank",
        "Leerseite einfügen",
        "Insert blank page",
        "Ctrl+Shift+B",
        WRITABLE,
    ),
    e(
        "pages.replace",
        "Seite ersetzen durch …",
        "Replace page with…",
        "",
        SEL1_PAGE,
    ),
    e(
        "pages.move_to",
        "Verschieben nach …",
        "Move to…",
        "",
        SEL_PAGE,
    ),
    e("pages.duplicate", "Duplizieren", "Duplicate", "", SEL_PAGE),
    e("pages.delete", "Löschen", "Delete", "", SEL_PAGE),
    e(
        "pages.reverse",
        "Reihenfolge umkehren",
        "Reverse order",
        "",
        DOC,
    ),
    s(
        "Teil zuweisen",
        "Assign part",
        &[
            l(
                "pages.assign_part",
                "Vorhandener Teil",
                "Existing part",
                ListKind::Part,
                SEL_PAGE,
            ),
            e(
                "pages.assign_part.new",
                "Neuer Teil aus Auswahl",
                "New part from selection",
                "",
                SEL_PAGE,
            ),
        ],
    ),
    e(
        "pages.split_spreads",
        "Doppelseiten teilen …",
        "Split spreads…",
        "",
        SEL_PAGE,
    ),
    s(
        "Drehen",
        "Rotate",
        &[
            e(
                "pages.rotate.cw",
                "90° rechts",
                "90° clockwise",
                "Ctrl+R",
                SEL_PAGE,
            ),
            e(
                "pages.rotate.ccw",
                "90° links",
                "90° counter-clockwise",
                "Ctrl+Shift+R",
                SEL_PAGE,
            ),
            e("pages.rotate.r180", "180°", "180°", "", SEL_PAGE),
            e(
                "pages.rotate.auto",
                "Automatisch nach Format",
                "Automatic by format",
                "",
                SEL_PAGE,
            ),
        ],
    ),
    s(
        "Skalieren",
        "Scale",
        &[
            e(
                "pages.scale.none",
                "Originalgröße",
                "Original size",
                "",
                SEL_PAGE,
            ),
            e("pages.scale.fit", "Einpassen", "Fit", "", SEL_PAGE),
            e("pages.scale.fill", "Füllen", "Fill", "", SEL_PAGE),
            e("pages.scale.stretch", "Strecken", "Stretch", "", SEL_PAGE),
            e("pages.scale.percent", "Prozent …", "Percent…", "", SEL_PAGE),
        ],
    ),
    e(
        "pages.edit_boxes",
        "Seitenboxen bearbeiten",
        "Edit page boxes",
        "",
        SEL1_PAGE,
    ),
    s(
        "Anschnitt erzeugen",
        "Create bleed",
        &[
            e("pages.bleed.mirror", "Spiegeln", "Mirror", "", SEL_PAGE),
            e("pages.bleed.stretch", "Strecken", "Stretch", "", SEL_PAGE),
            e("pages.bleed.scale", "Skalieren", "Scale", "", SEL_PAGE),
            e("pages.bleed.remove", "Entfernen", "Remove", "", SEL_PAGE),
        ],
    ),
    e(
        "pages.set_as_back",
        "Als Rückseite aller Nutzen setzen",
        "Set as back of all slots",
        "",
        &[Cond::Sel1Page, Cond::Grid],
    ),
    e(
        "pages.reset_adjust",
        "Seitenanpassungen zurücksetzen",
        "Reset page adjustments",
        "",
        SEL_PAGE,
    ),
    e(
        "pages.open_source",
        "Quelldatei in Standard-Anwendung öffnen",
        "Open source file in default application",
        "",
        SEL1_PAGE,
    ),
];

const SHEET: &[Node] = &[
    e(
        "sheet.press_paper",
        "Presse & Papier …",
        "Press & paper…",
        "",
        LAYOUT,
    ),
    Node::Sub(
        "Bogenformat",
        "Sheet format",
        &[
            l(
                "sheet.format",
                "Format aus Presse",
                "Format from press",
                ListKind::Format,
                LAYOUT,
            ),
            e(
                "sheet.format.from_layout",
                "Aus Layout berechnen",
                "Calculate from layout",
                "",
                LAYOUT,
            ),
        ],
    ),
    e(
        "sheet.orientation",
        "Hoch/Quer",
        "Portrait/landscape",
        "",
        LAYOUT,
    ),
    s(
        "Druckart",
        "Work style",
        &[
            e(
                "sheet.work_style.simplex",
                "Einseitig",
                "Simplex",
                "",
                LAYOUT,
            ),
            e(
                "sheet.work_style.work_and_back",
                "Schön- und Widerdruck",
                "Work and back",
                "",
                LAYOUT,
            ),
            e(
                "sheet.work_style.work_and_turn",
                "Umschlagen",
                "Work and turn",
                "",
                LAYOUT,
            ),
            e(
                "sheet.work_style.work_and_tumble",
                "Umstülpen",
                "Work and tumble",
                "",
                LAYOUT,
            ),
            e(
                "sheet.work_style.perfecting",
                "Perfektor",
                "Perfecting",
                "",
                LAYOUT,
            ),
            e(
                "sheet.work_style.work_and_twist",
                "Umschlagen mit Drehen",
                "Work and twist",
                "",
                LAYOUT,
            ),
        ],
    ),
    e("sheet.plate", "Platte (CTP) …", "Plate (CTP)…", "", LAYOUT),
    s(
        "Nutzen",
        "Slots",
        &[
            e(
                "sheet.slots.insert_row",
                "Zeile einfügen",
                "Insert row",
                "",
                GRID,
            ),
            e(
                "sheet.slots.insert_col",
                "Spalte einfügen",
                "Insert column",
                "",
                GRID,
            ),
            e(
                "sheet.slots.delete_row",
                "Zeile löschen",
                "Delete row",
                "",
                GRID,
            ),
            e(
                "sheet.slots.delete_col",
                "Spalte löschen",
                "Delete column",
                "",
                GRID,
            ),
            e(
                "sheet.slots.duplicate_right",
                "Rechts daneben duplizieren",
                "Duplicate to the right",
                "",
                MANUAL_SLOT,
            ),
            e(
                "sheet.slots.duplicate_below",
                "Darunter duplizieren",
                "Duplicate below",
                "",
                MANUAL_SLOT,
            ),
            e("sheet.slots.rotate", "Drehen …", "Rotate…", "", SEL_SLOT),
            e(
                "sheet.slots.swap",
                "Seiten tauschen",
                "Swap pages",
                "",
                &[Cond::TwoSlots],
            ),
            e(
                "sheet.slots.fit_to_page",
                "Größe an Seite anpassen",
                "Fit size to page",
                "",
                MANUAL_SLOT,
            ),
        ],
    ),
    s(
        "Ausrichten & Verteilen",
        "Align & distribute",
        &[
            e("sheet.align.left", "Links", "Left", "", ALIGN),
            e(
                "sheet.align.center_h",
                "Horizontal mittig",
                "Horizontal centre",
                "",
                ALIGN,
            ),
            e("sheet.align.right", "Rechts", "Right", "", ALIGN),
            e("sheet.align.top", "Oben", "Top", "", ALIGN),
            e(
                "sheet.align.center_v",
                "Vertikal mittig",
                "Vertical centre",
                "",
                ALIGN,
            ),
            e("sheet.align.bottom", "Unten", "Bottom", "", ALIGN),
            e(
                "sheet.align.distribute_h",
                "Horizontal verteilen",
                "Distribute horizontally",
                "",
                ALIGN,
            ),
            e(
                "sheet.align.distribute_v",
                "Vertikal verteilen",
                "Distribute vertically",
                "",
                ALIGN,
            ),
        ],
    ),
    e(
        "sheet.fold_scheme",
        "Falzschema …",
        "Fold scheme…",
        "",
        SIGNATURE,
    ),
    e(
        "sheet.signature_plan",
        "Signaturplan …",
        "Signature plan…",
        "",
        SIGNATURE,
    ),
    e("sheet.creep", "Bundzuwachs …", "Creep…", "", SIGNATURE),
    e(
        "sheet.duplex_registration",
        "Duplex-Passerkorrektur …",
        "Duplex registration…",
        "",
        LAYOUT,
    ),
    e(
        "sheet.reset_overrides",
        "Überschreibungen zurücksetzen",
        "Reset overrides",
        "",
        LAYOUT,
    ),
    SEP,
    e("sheet.next", "Nächster Bogen", "Next sheet", "PgDn", LAYOUT),
    e(
        "sheet.previous",
        "Vorheriger Bogen",
        "Previous sheet",
        "PgUp",
        LAYOUT,
    ),
    e(
        "sheet.first",
        "Erster Bogen",
        "First sheet",
        "Home",
        LAYOUT_NO_TEXT,
    ),
    e(
        "sheet.last",
        "Letzter Bogen",
        "Last sheet",
        "End",
        LAYOUT_NO_TEXT,
    ),
    e(
        "sheet.flip",
        "Vorder/Rück umschalten",
        "Flip front/back",
        "F",
        LAYOUT_NO_TEXT,
    ),
];

const MARKS: &[Node] = &[
    l(
        "marks.apply_set",
        "Markensatz anwenden",
        "Apply mark set",
        ListKind::MarkSet,
        WRITABLE,
    ),
    s(
        "Marke hinzufügen",
        "Add mark",
        &[
            e("marks.add.crop", "Schnittmarke", "Crop mark", "", LAYOUT),
            e(
                "marks.add.bleed",
                "Anschnittmarke",
                "Bleed mark",
                "",
                LAYOUT,
            ),
            e("marks.add.fold", "Falzmarke", "Fold mark", "", LAYOUT),
            e(
                "marks.add.collating",
                "Flattermarke",
                "Collating mark",
                "",
                LAYOUT,
            ),
            e(
                "marks.add.registration",
                "Passermarke",
                "Registration mark",
                "",
                LAYOUT,
            ),
            e("marks.add.center", "Mittenmarke", "Centre mark", "", LAYOUT),
            e(
                "marks.add.side_lay",
                "Seitenanlage",
                "Side lay mark",
                "",
                LAYOUT,
            ),
            e(
                "marks.add.gripper",
                "Greifermarke",
                "Gripper mark",
                "",
                LAYOUT,
            ),
            e(
                "marks.add.color_bar",
                "Farbkontrollstreifen",
                "Colour bar",
                "",
                LAYOUT,
            ),
            e(
                "marks.add.sheet_info",
                "Bogeninfo",
                "Sheet info",
                "",
                LAYOUT,
            ),
            e("marks.add.text", "Text", "Text", "", LAYOUT),
            e(
                "marks.add.numbering",
                "Nummerierung",
                "Numbering",
                "",
                LAYOUT,
            ),
            e("marks.add.barcode", "Barcode", "Barcode", "", LAYOUT),
            e("marks.add.shape", "Form", "Shape", "", LAYOUT),
            e("marks.add.image", "Bild", "Image", "", LAYOUT),
            e("marks.add.pdf", "PDF", "PDF", "", LAYOUT),
            e(
                "marks.add.cutter_registration",
                "Schneidpasser",
                "Cutter registration",
                "",
                LAYOUT,
            ),
        ],
    ),
    e(
        "marks.save_set",
        "Markensatz speichern …",
        "Save mark set…",
        "",
        LAYOUT,
    ),
    e(
        "marks.toggle_all",
        "Alle Marken ein/aus",
        "Toggle all marks",
        "Ctrl+Shift+M",
        DOC,
    ),
    s(
        "Anordnen",
        "Arrange",
        &[
            e(
                "marks.stacking.above",
                "Über dem Seiteninhalt",
                "Above page content",
                "",
                SEL_MARK,
            ),
            e(
                "marks.stacking.below",
                "Unter dem Seiteninhalt",
                "Below page content",
                "",
                SEL_MARK,
            ),
        ],
    ),
    e(
        "marks.library",
        "Marken-Bibliothek",
        "Mark library",
        "",
        ALWAYS,
    ),
];

const VIEW: &[Node] = &[
    s(
        "Zoom",
        "Zoom",
        &[
            e("view.zoom_in", "Vergrößern", "Zoom in", "Ctrl+Plus", DOC),
            e(
                "view.zoom_out",
                "Verkleinern",
                "Zoom out",
                "Ctrl+Minus",
                DOC,
            ),
            e("view.zoom_fit", "Einpassen", "Fit", "Ctrl+0", DOC),
            e("view.zoom_100", "100 %", "100%", "Ctrl+1", DOC),
            e("view.zoom_selection", "Auswahl", "Selection", "Ctrl+2", DOC),
        ],
    ),
    s(
        "Ansichtsmodus",
        "View mode",
        &[
            e("view.mode.sheet", "Bogen", "Sheet", "1", NO_TEXT),
            e("view.mode.overview", "Übersicht", "Overview", "2", NO_TEXT),
            e(
                "view.mode.reader",
                "Leseansicht",
                "Reading view",
                "3",
                NO_TEXT,
            ),
            e(
                "view.mode.scheme",
                "Ausschießmuster",
                "Imposition scheme",
                "4",
                NO_TEXT,
            ),
            e(
                "view.mode.output_preview",
                "Ausgabevorschau",
                "Output preview",
                "5",
                NO_TEXT,
            ),
            e(
                "view.mode.separations",
                "Separationen",
                "Separations",
                "6",
                &[Cond::NoTextFocus, Cond::SepWorker],
            ),
            e("view.mode.3d", "3D", "3D", "7", NO_TEXT),
        ],
    ),
    s(
        "Vorder/Rück",
        "Front/back",
        &[
            e("view.side.front", "Vorder", "Front", "", LAYOUT),
            e("view.side.back", "Rück", "Back", "", LAYOUT),
            e(
                "view.side.side_by_side",
                "Nebeneinander",
                "Side by side",
                "",
                LAYOUT,
            ),
            e(
                "view.side.see_through",
                "Durchscheinend",
                "See-through",
                "",
                LAYOUT,
            ),
        ],
    ),
    s(
        "Anzeigen",
        "Show",
        &[
            e("view.overlay_preset.minimal", "Minimal", "Minimal", "", DOC),
            e(
                "view.overlay_preset.standard",
                "Standard",
                "Standard",
                "",
                DOC,
            ),
            e("view.overlay_preset.all", "Alle", "All", "", DOC),
            SEP,
            e(
                "view.overlay.thumbnails",
                "Seitenbilder",
                "Page images",
                "",
                DOC,
            ),
            e("view.overlay.folios", "Folios", "Folios", "", DOC),
            e("view.overlay.bleed", "Anschnitt", "Bleed", "", DOC),
            e("view.overlay.dimensions", "Maße", "Dimensions", "", DOC),
            e(
                "view.overlay.cut_lines",
                "Schnittlinien",
                "Cut lines",
                "",
                DOC,
            ),
            e(
                "view.overlay.fold_lines",
                "Falzlinien",
                "Fold lines",
                "",
                DOC,
            ),
            e("view.overlay.marks", "Marken", "Marks", "", DOC),
            e(
                "view.overlay.printable",
                "Druckbarer Bereich",
                "Printable area",
                "",
                DOC,
            ),
            e(
                "view.overlay.gripper",
                "Greiferrand",
                "Gripper margin",
                "",
                DOC,
            ),
            e(
                "view.overlay.grain",
                "Laufrichtung",
                "Grain direction",
                "",
                DOC,
            ),
            e("view.overlay.creep", "Bundzuwachs", "Creep", "", DOC),
            e("view.overlay.head", "Kopfmarkierung", "Head marks", "", DOC),
            e("view.overlay.rulers", "Lineale", "Rulers", "", DOC),
            e("view.overlay.guides", "Hilfslinien", "Guides", "", DOC),
            e("view.overlay.grid", "Raster", "Grid", "", DOC),
            e(
                "view.overlay.issues",
                "Prüfmeldungen",
                "Check messages",
                "",
                DOC,
            ),
            e(
                "view.overlay.navigator",
                "Mini-Navigator",
                "Mini navigator",
                "",
                DOC,
            ),
        ],
    ),
    s(
        "Ausrichten an",
        "Snap to",
        &[
            e("view.snap.guides", "Hilfslinien", "Guides", "", DOC),
            e("view.snap.slots", "Nutzen", "Slots", "", DOC),
            e("view.snap.paper", "Papier", "Paper", "", DOC),
            e("view.snap.centres", "Mitten", "Centres", "", DOC),
            e(
                "view.snap.printable",
                "Druckbarer Bereich",
                "Printable area",
                "",
                DOC,
            ),
        ],
    ),
    s(
        "Hilfslinien",
        "Guides",
        &[
            e("view.guides.show", "Anzeigen", "Show", "", LAYOUT),
            e("view.guides.lock", "Sperren", "Lock", "", LAYOUT),
            e("view.guides.clear", "Alle löschen", "Clear all", "", LAYOUT),
        ],
    ),
    s(
        "Lineal-Ursprung",
        "Ruler origin",
        &[
            e(
                "view.ruler_origin.sheet_bottom_left",
                "Bogen, unten links",
                "Sheet, bottom left",
                "",
                ALWAYS,
            ),
            e(
                "view.ruler_origin.sheet_top_left",
                "Bogen, oben links",
                "Sheet, top left",
                "",
                ALWAYS,
            ),
            e(
                "view.ruler_origin.plate_bottom_left",
                "Platte, unten links",
                "Plate, bottom left",
                "",
                ALWAYS,
            ),
            e(
                "view.ruler_origin.plate_top_left",
                "Platte, oben links",
                "Plate, top left",
                "",
                ALWAYS,
            ),
            e(
                "view.ruler_origin.printable_bottom_left",
                "Druckbarer Bereich, unten links",
                "Printable area, bottom left",
                "",
                ALWAYS,
            ),
            e(
                "view.ruler_origin.printable_top_left",
                "Druckbarer Bereich, oben links",
                "Printable area, top left",
                "",
                ALWAYS,
            ),
        ],
    ),
    s(
        "Thema",
        "Theme",
        &[
            e("view.theme.dark", "Dunkel", "Dark", "", ALWAYS),
            e("view.theme.light", "Hell", "Light", "", ALWAYS),
            e("view.theme.system", "System", "System", "", ALWAYS),
            e(
                "view.theme.high_contrast",
                "Hoher Kontrast",
                "High contrast",
                "",
                ALWAYS,
            ),
        ],
    ),
    l(
        "view.ui_scale",
        "UI-Skalierung",
        "UI scale",
        ListKind::UiScale,
        ALWAYS,
    ),
    SEP,
    e(
        "view.focus_mode",
        "Fokusmodus",
        "Focus mode",
        "Shift+Space",
        NO_TEXT,
    ),
    e("view.fullscreen", "Vollbild", "Full screen", "F11", ALWAYS),
];

const WINDOW: &[Node] = &[
    s(
        "Arbeitsbereich",
        "Workspace",
        &[
            l(
                "window.workspace",
                "Arbeitsbereich wählen",
                "Choose workspace",
                ListKind::Workspace,
                ALWAYS,
            ),
            SEP,
            e(
                "window.workspace.save_as",
                "Speichern unter …",
                "Save as…",
                "",
                ALWAYS,
            ),
            e(
                "window.workspace.reset",
                "Zurücksetzen",
                "Reset",
                "",
                ALWAYS,
            ),
            e(
                "window.workspace.manage",
                "Verwalten …",
                "Manage…",
                "",
                ALWAYS,
            ),
        ],
    ),
    l("window.panel", "Panels", "Panels", ListKind::Panel, ALWAYS),
    SEP,
    e(
        "window.new",
        "Neues Fenster",
        "New window",
        "Ctrl+Shift+W",
        DOC,
    ),
    e(
        "window.reset_layout",
        "Layout zurücksetzen",
        "Reset layout",
        "",
        ALWAYS,
    ),
];

const AUTOMATION: &[Node] = &[
    e(
        "automation.hotfolders",
        "Hotfolder verwalten",
        "Manage hotfolders",
        "",
        ALWAYS,
    ),
    e(
        "automation.service_start",
        "Dienst starten",
        "Start service",
        "",
        ALWAYS,
    ),
    e(
        "automation.service_stop",
        "Dienst stoppen",
        "Stop service",
        "",
        SERVICE,
    ),
    e(
        "automation.run_in_app",
        "Im Programm ausführen",
        "Run in the app",
        "",
        ALWAYS,
    ),
    e(
        "automation.queue",
        "Warteschlange & Protokoll",
        "Queue & log",
        "",
        SERVICE,
    ),
    e(
        "automation.copy_cli",
        "CLI-Befehl für diesen Auftrag kopieren",
        "Copy CLI command for this job",
        "",
        SAVED,
    ),
    e(
        "automation.export_job_schema",
        "Job-JSON-Schema exportieren",
        "Export job JSON schema",
        "",
        ALWAYS,
    ),
];

const HELP: &[Node] = &[
    e("help.context", "Kontexthilfe", "Context help", "F1", ALWAYS),
    e("help.manual", "Handbuch", "Manual", "", ALWAYS),
    e(
        "help.shortcuts",
        "Tastenkürzel-Übersicht",
        "Shortcut overview",
        "Ctrl+/",
        ALWAYS,
    ),
    e(
        "help.tour",
        "Einführungstour",
        "Introductory tour",
        "",
        ALWAYS,
    ),
    e(
        "help.examples",
        "Beispielaufträge",
        "Example jobs",
        "",
        ALWAYS,
    ),
    e("help.whats_new", "Was ist neu", "What's new", "", ALWAYS),
    e(
        "help.report_bug",
        "Fehler melden",
        "Report a bug",
        "",
        ALWAYS,
    ),
    e(
        "help.diagnostics",
        "Diagnosepaket erstellen",
        "Create diagnostics package",
        "",
        ALWAYS,
    ),
    e(
        "help.clear_cache",
        "Cache leeren",
        "Clear cache",
        "",
        ALWAYS,
    ),
    e(
        "help.check_updates",
        "Nach Updates suchen",
        "Check for updates",
        "",
        ALWAYS,
    ),
    e(
        "help.licenses",
        "Lizenzen & Drittsoftware",
        "Licences & third-party software",
        "",
        ALWAYS,
    ),
    e(
        "help.about",
        "Über Spork Imposer",
        "About Spork Imposer",
        "",
        ALWAYS,
    ),
];

/// The ten menus in order.
pub const MENUS: [Menu; 10] = [
    Menu {
        de: "Datei",
        en: "File",
        nodes: FILE,
    },
    Menu {
        de: "Bearbeiten",
        en: "Edit",
        nodes: EDIT,
    },
    Menu {
        de: "Auftrag",
        en: "Job",
        nodes: JOB,
    },
    Menu {
        de: "Seiten",
        en: "Pages",
        nodes: PAGES,
    },
    Menu {
        de: "Bogen",
        en: "Sheet",
        nodes: SHEET,
    },
    Menu {
        de: "Marken",
        en: "Marks",
        nodes: MARKS,
    },
    Menu {
        de: "Ansicht",
        en: "View",
        nodes: VIEW,
    },
    Menu {
        de: "Fenster",
        en: "Window",
        nodes: WINDOW,
    },
    Menu {
        de: "Automatisierung",
        en: "Automation",
        nodes: AUTOMATION,
    },
    Menu {
        de: "Hilfe",
        en: "Help",
        nodes: HELP,
    },
];

/// Walks the tree and calls `f` for every command item (list commands included).
pub fn walk(nodes: &'static [Node], f: &mut impl FnMut(&Item)) {
    for node in nodes {
        match node {
            Node::Entry(item) | Node::List(item, _) => f(item),
            Node::Sub(_, _, children) => walk(children, f),
            Node::Sep => {}
        }
    }
}

/// All command ids of the menu tree in menu order.
#[must_use]
pub fn all_ids() -> Vec<&'static str> {
    let mut ids = Vec::new();
    for menu in &MENUS {
        walk(menu.nodes, &mut |item| ids.push(item.id));
    }
    ids
}

/// Looks up an item by id.
#[must_use]
pub fn find(id: &str) -> Option<Item> {
    let mut found = None;
    for menu in &MENUS {
        walk(menu.nodes, &mut |item| {
            if item.id == id {
                found = Some(*item);
            }
        });
    }
    found
}

/// The checkmark state of a command, if it is a toggle or a radio entry.
#[must_use]
pub fn checked(id: &str, st: &State) -> Option<bool> {
    use crate::model::SideView;
    if let Some(name) = id.strip_prefix("view.overlay.") {
        return Overlay::ALL
            .iter()
            .find(|o| o.id() == name)
            .map(|o| st.overlays.contains(*o));
    }
    if let Some(name) = id.strip_prefix("view.overlay_preset.") {
        return Preset::ALL
            .iter()
            .find(|p| p.id() == name)
            .map(|p| st.overlays == Overlays::preset(*p));
    }
    if let Some(name) = id.strip_prefix("view.mode.") {
        return ViewMode::ALL
            .iter()
            .find(|m| m.id() == name)
            .map(|m| st.view_mode == *m);
    }
    match id {
        "marks.toggle_all" => Some(st.overlays.contains(Overlay::Marks)),
        "view.guides.show" => Some(st.overlays.contains(Overlay::Guides)),
        "view.side.front" => Some(st.canvas.side == SideView::Front),
        "view.side.back" => Some(st.canvas.side == SideView::Back),
        "view.side.side_by_side" => Some(st.canvas.side == SideView::SideBySide),
        "view.side.see_through" => Some(st.canvas.side == SideView::SeeThrough),
        "view.theme.dark" => Some(st.theme == Theme::Dark),
        "view.theme.light" => Some(st.theme == Theme::Light),
        "view.focus_mode" => Some(st.focus_mode),
        _ => None,
    }
}

/// Runs a command. Commands without a function in the prototype set a status notice.
pub fn run(st: &mut State, id: &str, arg: usize) {
    use crate::model::SideView;
    if let Some(name) = id.strip_prefix("view.overlay.")
        && let Some(o) = Overlay::ALL.iter().find(|o| o.id() == name)
    {
        st.overlays.toggle(*o);
        return;
    }
    if let Some(name) = id.strip_prefix("view.overlay_preset.")
        && let Some(p) = Preset::ALL.iter().find(|p| p.id() == name)
    {
        st.overlays = Overlays::preset(*p);
        return;
    }
    if let Some(name) = id.strip_prefix("view.mode.")
        && let Some(m) = ViewMode::ALL.iter().find(|m| m.id() == name)
    {
        st.view_mode = *m;
        st.canvas.fit = true;
        if *m == ViewMode::ThreeD {
            st.cmds.push(Cmd::Workspace(Workspace::Folds));
        }
        return;
    }
    match id {
        "marks.toggle_all" => st.overlays.toggle(Overlay::Marks),
        "view.guides.show" => st.overlays.toggle(Overlay::Guides),
        "view.side.front" => st.cmds.push(Cmd::Side(SideView::Front)),
        "view.side.back" => st.cmds.push(Cmd::Side(SideView::Back)),
        "view.side.side_by_side" => st.cmds.push(Cmd::Side(SideView::SideBySide)),
        "view.side.see_through" => st.cmds.push(Cmd::Side(SideView::SeeThrough)),
        "view.theme.dark" => st.theme = Theme::Dark,
        "view.theme.light" => st.theme = Theme::Light,
        "view.ui_scale" => st.ui_scale = UI_SCALES[arg.min(UI_SCALES.len() - 1)],
        "view.focus_mode" => st.focus_mode = !st.focus_mode,
        "view.zoom_fit" => st.cmds.push(Cmd::ZoomFit),
        "view.zoom_in" => st.zoom_step(1.25),
        "view.zoom_out" => st.zoom_step(0.8),
        "view.zoom_100" => st.zoom_step_to(crate::state::ZOOM_100),
        "file.new" => st.cmds.push(Cmd::NewJob),
        "file.export" => st.cmds.push(Cmd::Export),
        "file.settings" => st.settings_open = true,
        "file.quit" => st.quit = true,
        "file.open_recent" => st.cmds.push(Cmd::OpenRecent(arg)),
        "edit.undo" => st.cmds.push(Cmd::Undo),
        "edit.redo" => st.cmds.push(Cmd::Redo),
        "edit.command_palette" => st.cmds.push(Cmd::OpenPalette),
        "edit.select_none" => {
            let sheet = st.selection.sheet;
            st.select_sheet(sheet);
        }
        "sheet.next" => st.cmds.push(Cmd::StepSheet(1)),
        "sheet.previous" => st.cmds.push(Cmd::StepSheet(-1)),
        "sheet.first" => st.cmds.push(Cmd::SelectSheet(0)),
        "sheet.last" => st
            .cmds
            .push(Cmd::SelectSheet(crate::sample::SHEET_COUNT - 1)),
        "sheet.flip" => {
            let side = if st.canvas.side == SideView::Front {
                SideView::Back
            } else {
                SideView::Front
            };
            st.cmds.push(Cmd::Side(side));
        }
        "pages.move_to" => st.cmds.push(Cmd::OpenMoveDialog),
        "window.workspace" => st.cmds.push(Cmd::Workspace(Workspace::ALL[arg.min(6)])),
        "window.workspace.reset" | "window.reset_layout" => st.reset_layout = true,
        "window.panel" => st.cmds.push(Cmd::ShowPanel(
            PanelId::ALL[arg.min(PanelId::ALL.len() - 1)],
        )),
        "automation.hotfolders" => st.cmds.push(Cmd::Workspace(Workspace::Automation)),
        "automation.queue" => {
            st.cmds.push(Cmd::ShowPanel(PanelId::Queue));
        }
        "marks.library" => st.cmds.push(Cmd::ShowPanel(PanelId::Library)),
        "job.check" | "job.stats" => st.cmds.push(Cmd::ShowPanel(if id == "job.check" {
            PanelId::Checks
        } else {
            PanelId::Stats
        })),
        "job.suggest" => st.cmds.push(Cmd::ShowPanel(PanelId::Suggestions)),
        _ => {
            let title = find(id).map_or(id, |i| i.title());
            st.notice = Some(format!(
                "{title}: {}",
                tr(
                    "im Prototyp ohne Funktion.",
                    "no function in the prototype."
                )
            ));
        }
    }
}

fn item_button(ui: &mut Ui, st: &mut State, item: &Item, arg: usize, title: &str) {
    let failing = item.failing(st);
    let mut text = title.to_owned();
    if checked(item.id, st) == Some(true) {
        text = format!("✓ {text}");
    }
    let mut button = egui::Button::new(text);
    if !item.sc.is_empty() {
        button = button.shortcut_text(shortcut(item.sc));
    }
    let response = ui.add_enabled(failing.is_none(), button);
    let response = match failing {
        Some(cond) => response.on_disabled_hover_text(cond.why()),
        None => response,
    };
    if response.clicked() {
        st.cmds.push(Cmd::Menu(item.id, arg));
        ui.close();
    }
}

fn list_titles(kind: ListKind) -> Vec<String> {
    match kind {
        ListKind::Recent => RECENTS.iter().map(|r| r.name.to_owned()).collect(),
        ListKind::ExportProfile => ["PDF/X-4", "PDF/X-1a", "PDF/X-4 (Digitaldruck)"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        ListKind::Format => ["700 × 500 mm", "1000 × 700 mm", "500 × 350 mm"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        ListKind::Workspace => Workspace::ALL
            .iter()
            .map(|w| crate::texts::workspace_name(*w).to_owned())
            .collect(),
        ListKind::Panel => PanelId::ALL
            .iter()
            .map(|p| crate::texts::panel_title(*p).to_owned())
            .collect(),
        ListKind::MarkSet => ["Standard", "Digitaldruck", "Rollenoffset"]
            .iter()
            .map(|s| (*s).to_owned())
            .collect(),
        ListKind::Part => vec![
            tr("Inhalt", "Body").to_owned(),
            tr("Umschlag", "Cover").to_owned(),
        ],
        ListKind::UiScale => UI_SCALES.iter().map(|p| format!("{p} %")).collect(),
    }
}

fn nodes_ui(ui: &mut Ui, st: &mut State, nodes: &'static [Node]) {
    for node in nodes {
        match node {
            Node::Sep => {
                ui.separator();
            }
            Node::Entry(item) => item_button(ui, st, item, 0, item.title()),
            Node::Sub(de, en, children) => {
                ui.menu_button(tr(de, en), |ui| nodes_ui(ui, st, children));
            }
            Node::List(item, kind) => {
                ui.menu_button(item.title(), |ui| {
                    for (i, title) in list_titles(*kind).iter().enumerate() {
                        let mut entry = *item;
                        if *kind == ListKind::UiScale && UI_SCALES[i] == st.ui_scale {
                            entry.sc = "";
                        }
                        let label = if *kind == ListKind::UiScale && UI_SCALES[i] == st.ui_scale {
                            format!("✓ {title}")
                        } else {
                            title.clone()
                        };
                        item_button(ui, st, &entry, i, &label);
                    }
                });
            }
        }
    }
}

/// Draws the ten menus into the menu bar.
pub fn show(ui: &mut Ui, st: &mut State) {
    egui::MenuBar::new().ui(ui, |ui| {
        for menu in &MENUS {
            ui.menu_button(tr(menu.de, menu.en), |ui| nodes_ui(ui, st, menu.nodes));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique() {
        let mut ids = all_ids();
        let n = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), n);
    }

    #[test]
    fn every_disabled_condition_has_a_reason() {
        for id in all_ids() {
            let item = find(id).unwrap();
            for cond in item.cond {
                assert!(*cond == Cond::Always || !cond.why().is_empty(), "{id}");
            }
        }
    }
}
