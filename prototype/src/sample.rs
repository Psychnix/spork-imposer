// SPDX-License-Identifier: GPL-3.0-or-later

//! The sample job (spec section 6) and other example data as constants.

use crate::model::{Ctx, Prov, Severity};

/// Job name.
pub const JOB_NAME: &str = "Broschüre A5";
/// Short job name used in file names.
pub const JOB_FILE_NAME: &str = "Broschuere_A5";
/// Content source file.
pub const SOURCE_CONTENT: &str = "Broschuere_A5_innen.pdf";
/// Cover source file.
pub const SOURCE_COVER: &str = "Umschlag_A5.pdf";
/// Press.
pub const PRESS: &str = "Generische Offset 50 × 70";
/// Paper.
pub const PAPER: &str = "Bilderdruck gestrichen 135 g/m²";
/// Number of source pages of the content part.
pub const PAGE_COUNT: u8 = 32;
/// Trim width of a page in mm.
pub const PAGE_W: f32 = 148.0;
/// Trim height of a page in mm.
pub const PAGE_H: f32 = 210.0;
/// Sheet width in mm.
pub const SHEET_W: f32 = 700.0;
/// Sheet height in mm.
pub const SHEET_H: f32 = 500.0;
/// Number of sheets.
pub const SHEET_COUNT: usize = 2;
/// Columns per sheet side.
pub const COLS: usize = 4;
/// Imposed copies per sheet side.
pub const CELLS: usize = 8;
/// Utilisation shown in the inspector and the status bar.
pub const UTILISATION: &str = "87 %";
/// The page whose source has no bleed.
pub const NO_BLEED_PAGE: u8 = 17;
/// The page that is rotated in the source.
pub const ROTATED_PAGE: u8 = 32;

/// Page numbers of one sheet: `[row][column]`, row 0 is the upper row (rotated by 180°).
#[derive(Debug, Clone, Copy)]
pub struct SheetPages {
    /// Front side ("Vorder").
    pub front: [[u8; 4]; 2],
    /// Back side ("Rück").
    pub back: [[u8; 4]; 2],
}

/// The page assignment, verbatim from the spec table.
pub const SHEETS: [SheetPages; SHEET_COUNT] = [
    SheetPages {
        front: [[5, 28, 25, 8], [4, 29, 32, 1]],
        back: [[7, 26, 27, 6], [2, 31, 30, 3]],
    },
    SheetPages {
        front: [[13, 20, 17, 16], [12, 21, 24, 9]],
        back: [[15, 18, 19, 14], [10, 23, 22, 11]],
    },
];

/// Page number on `sheet` at the front position of imposed copy `cell` (row by row).
#[must_use]
pub fn front_page(sheet: usize, cell: usize) -> u8 {
    SHEETS[sheet].front[cell / COLS][cell % COLS]
}

/// Page number on the back of imposed copy `cell`. The back is turned about the vertical
/// axis, so the page sits in the mirrored column.
#[must_use]
pub fn back_page(sheet: usize, cell: usize) -> u8 {
    SHEETS[sheet].back[cell / COLS][COLS - 1 - cell % COLS]
}

/// The imposed copy whose front or back carries `page` on `sheet`, if any.
#[must_use]
pub fn cell_of_page(sheet: usize, page: u8) -> Option<usize> {
    (0..CELLS).find(|&c| front_page(sheet, c) == page || back_page(sheet, c) == page)
}

/// The sheet that carries `page`.
#[must_use]
pub fn sheet_of_page(page: u8) -> usize {
    usize::from(cell_of_page(0, page).is_none())
}

/// Muted, well distinguishable page colours (RGB).
const PAGE_COLORS: [[u8; 3]; 16] = [
    [0x6f, 0x93, 0xc4],
    [0xc4, 0x8a, 0x6f],
    [0x7f, 0xb0, 0x8a],
    [0xb9, 0x7f, 0xb5],
    [0xc8, 0xb4, 0x6a],
    [0x6f, 0xb4, 0xb8],
    [0xc2, 0x7a, 0x84],
    [0x9a, 0x9f, 0xd2],
    [0x93, 0x7a, 0x5c],
    [0x8b, 0xa8, 0x5f],
    [0x5f, 0x7f, 0xa6],
    [0xd0, 0x9a, 0x5c],
    [0x5f, 0xa0, 0x8f],
    [0xa7, 0x6f, 0x9d],
    [0xb8, 0xb8, 0x8a],
    [0x7a, 0x86, 0xb0],
];

/// Flat colour of a page (stand-in for the page image).
#[must_use]
pub fn page_color(page: u8) -> [u8; 3] {
    PAGE_COLORS[usize::from(page.saturating_sub(1)) % PAGE_COLORS.len()]
}

/// A source file (spec section 4.2).
#[derive(Debug, Clone, Copy)]
pub struct Source {
    /// File name.
    pub name: &'static str,
    /// Page count.
    pub pages: u8,
    /// Format.
    pub format: &'static str,
    /// Colours.
    pub colors: &'static str,
}

/// The two sources.
pub const SOURCES: [Source; 2] = [
    Source {
        name: SOURCE_CONTENT,
        pages: 32,
        format: "148 × 210 mm, Anschnitt 3 mm",
        colors: "CMYK + 1 Sonderfarbe",
    },
    Source {
        name: SOURCE_COVER,
        pages: 4,
        format: "148 × 210 mm, Anschnitt 3 mm",
        colors: "CMYK",
    },
];

/// A check message.
#[derive(Debug, Clone, Copy)]
pub struct Check {
    /// Severity.
    pub severity: Severity,
    /// Message.
    pub text: &'static str,
    /// Where the message points to.
    pub target: CheckTarget,
}

/// The place a check message jumps to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckTarget {
    /// The imposed copy with page 17 on sheet 2.
    Page17,
    /// The utilisation of sheet 2.
    Sheet2Usage,
    /// The job (spot colour).
    SpotColor,
}

/// The three checks of the sample job.
pub const CHECKS: [Check; 3] = [
    Check {
        severity: Severity::Warning,
        text: "Seite 17: Anschnitt fehlt (Quelle ohne BleedBox)",
        target: CheckTarget::Page17,
    },
    Check {
        severity: Severity::Warning,
        text: "Bogen 2: Nutzung unter 90 %",
        target: CheckTarget::Sheet2Usage,
    },
    Check {
        severity: Severity::Info,
        text: "Sonderfarbe ‚HKS 43 K‘ wird als Sonderfarbe ausgegeben",
        target: CheckTarget::SpotColor,
    },
];

/// A recently opened file.
#[derive(Debug, Clone, Copy)]
pub struct Recent {
    /// File name.
    pub name: &'static str,
    /// Date shown on the card.
    pub date: &'static str,
    /// Colour index of the thumbnail.
    pub tint: u8,
}

/// The three recent files.
pub const RECENTS: [Recent; 3] = [
    Recent {
        name: "Broschüre_A5.spork",
        date: "heute, 09:14",
        tint: 0,
    },
    Recent {
        name: "Visitenkarten.spork",
        date: "gestern, 16:40",
        tint: 4,
    },
    Recent {
        name: "Falzflyer_DIN_lang.spork",
        date: "28.11.2026",
        tint: 6,
    },
];

/// Product kinds of the quick start (spec section 4.1 step 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Product {
    /// Saddle stitched brochure.
    Brochure,
    /// Perfect bound book.
    Book,
    /// Folded flyer.
    Flyer,
    /// Business cards.
    Cards,
    /// Labels.
    Labels,
    /// Numbered tickets.
    Tickets,
    /// Poster tiles.
    Poster,
    /// Calendar.
    Calendar,
    /// Combined form.
    Combined,
    /// Free montage.
    Free,
    /// Template.
    Template,
}

/// Product kinds with their names, in card order.
pub const PRODUCTS: [(Product, &str); 11] = [
    (Product::Brochure, "Broschüre (Rückstich)"),
    (Product::Book, "Buch/Katalog (Klebebindung)"),
    (Product::Flyer, "Falzflyer"),
    (Product::Cards, "Visitenkarten/Nutzen"),
    (Product::Labels, "Etiketten/Sticker"),
    (Product::Tickets, "Tickets nummeriert"),
    (Product::Poster, "Poster/Kacheln"),
    (Product::Calendar, "Kalender"),
    (Product::Combined, "Sammelform"),
    (Product::Free, "Freie Montage"),
    (Product::Template, "Vorlage …"),
];

/// A layout proposal card (spec section 4.1 step 3).
#[derive(Debug, Clone, Copy)]
pub struct Proposal {
    /// Headline.
    pub title: &'static str,
    /// Utilisation in percent.
    pub utilisation: &'static str,
    /// Number of forms.
    pub forms: &'static str,
    /// Cost relative to the cheapest standard layout.
    pub cost: &'static str,
    /// One sentence of explanation.
    pub reason: &'static str,
    /// Whether the proposal needs a bigger press than chosen.
    pub warns: bool,
    /// Sheets drawn on the card: (columns, rows).
    pub grid: (u8, u8),
    /// Number of sheets.
    pub sheets: u8,
}

/// The three proposals.
pub const PROPOSALS: [Proposal; 3] = [
    Proposal {
        title: "2 Bögen zu 16 Seiten, Schön- und Widerdruck (50 × 70)",
        utilisation: "87 %",
        forms: "4 Formen",
        cost: "100 %",
        reason: "Passt auf die gewählte Presse; zwei ineinandergesteckte 16-Seiten-Bögen.",
        warns: false,
        grid: (4, 2),
        sheets: 2,
    },
    Proposal {
        title: "4 Bögen zu 8 Seiten, Umschlagen (50 × 70)",
        utilisation: "87 %",
        forms: "4 Formen",
        cost: "108 %",
        reason: "Gleich viele Formen, aber vier Falzbogen statt zwei: mehr Aufwand beim Falzen und Heften.",
        warns: false,
        grid: (2, 2),
        sheets: 4,
    },
    Proposal {
        title: "1 Bogen zu 16 Seiten und 2 Bögen zu 8 Seiten (50 × 70)",
        utilisation: "87 %",
        forms: "4 Formen",
        cost: "104 %",
        reason: "Ein 16-Seiten-Bogen im Schön- und Widerdruck, zwei 8-Seiten-Bögen im Umschlagen: drei Falzbogen.",
        warns: false,
        grid: (4, 2),
        sheets: 3,
    },
];

/// Presses: favourites first.
pub const PRESSES: [&str; 4] = [
    PRESS,
    "Generische Offset 70 × 100",
    "Digitaldruck 32 × 45",
    "Digitaldruck 33 × 48",
];
/// Papers: favourites first.
pub const PAPERS: [&str; 4] = [
    PAPER,
    "Bilderdruck matt 115 g/m²",
    "Offset ungestrichen 90 g/m²",
    "Naturpapier 120 g/m²",
];
/// Number of favourites at the top of presses and papers.
pub const FAVOURITES: usize = 1;

/// Kind of an inspector field.
#[derive(Debug, Clone, Copy)]
pub enum Kind {
    /// Length with unit expressions.
    Length,
    /// One of several values.
    Choice(&'static [&'static str]),
    /// Value that is shown but not edited here.
    Readout,
}

/// One stateful inspector field.
#[derive(Debug, Clone, Copy)]
pub struct FieldSpec {
    /// Context the field belongs to.
    pub ctx: Ctx,
    /// Section title.
    pub section: &'static str,
    /// Label, unique within the context.
    pub label: &'static str,
    /// Kind.
    pub kind: Kind,
    /// Start value.
    pub value: &'static str,
    /// Computed value that the pencil resets to.
    pub calc: &'static str,
    /// Provenance at the start (also the one restored by a reset).
    pub prov: Prov,
    /// Where the value comes from, in words.
    pub source: &'static str,
}

const fn field(
    ctx: Ctx,
    section: &'static str,
    label: &'static str,
    kind: Kind,
    value: &'static str,
    prov: Prov,
    source: &'static str,
) -> FieldSpec {
    FieldSpec {
        ctx,
        section,
        label,
        kind,
        value,
        calc: value,
        prov,
        source,
    }
}

/// Label of the section that starts collapsed.
pub const ADVANCED: &str = "Erweitert";
/// Presses: source text for fields from the press.
pub const SRC_PRESS: &str = "Presse: Generische Offset 50 × 70";
/// Source text for the binding.
pub const SRC_BINDING: &str = "der Bindung „Rückstich“";
/// Source text for the mark set.
pub const SRC_MARKSET: &str = "Markensatz: Standard";

/// Print type choices.
pub const PRINT_TYPES: &[&str] = &["Schön- und Widerdruck", "Umschlagen", "Umstülpen"];
/// Alignment choices.
pub const ALIGNMENTS: &[&str] = &["Mitte", "Oben links"];

/// All stateful fields of all contexts except the derived ones (imposed copy, page).
pub const FIELDS: &[FieldSpec] = &[
    // Job
    field(
        Ctx::Job,
        "Auftrag",
        "Name",
        Kind::Readout,
        JOB_NAME,
        Prov::None,
        "",
    ),
    field(
        Ctx::Job,
        "Auftrag",
        "Endformat",
        Kind::Readout,
        "148 × 210 mm",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Job,
        "Auftrag",
        "Seitenzahl",
        Kind::Readout,
        "32",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Job,
        "Auftrag",
        "Anschnitt",
        Kind::Length,
        "3 mm",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Job,
        "Material",
        "Presse",
        Kind::Readout,
        PRESS,
        Prov::Preset,
        "Bibliothek: Pressen",
    ),
    field(
        Ctx::Job,
        "Material",
        "Papier",
        Kind::Readout,
        PAPER,
        Prov::Preset,
        "Bibliothek: Papiere",
    ),
    // Part
    field(
        Ctx::Part,
        "Teil",
        "Name",
        Kind::Readout,
        "Inhalt",
        Prov::None,
        "",
    ),
    field(
        Ctx::Part,
        "Teil",
        "Quelle",
        Kind::Readout,
        SOURCE_CONTENT,
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Part,
        "Teil",
        "Seiten",
        Kind::Readout,
        "32",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Part,
        "Bindung",
        "Bindung",
        Kind::Readout,
        "Rückstich",
        Prov::Preset,
        "Vorlage: Broschüre (Rückstich)",
    ),
    field(
        Ctx::Part,
        "Bindung",
        "Seitenfolge",
        Kind::Readout,
        "Links nach rechts",
        Prov::Inherited,
        "dem Auftrag",
    ),
    // Layout
    field(
        Ctx::Layout,
        "Layout",
        "Name",
        Kind::Readout,
        "Layout 1",
        Prov::None,
        "",
    ),
    field(
        Ctx::Layout,
        "Layout",
        "Typ",
        Kind::Readout,
        "16-Seiten-Bogen",
        Prov::Preset,
        "Vorlage: Broschüre (Rückstich)",
    ),
    field(
        Ctx::Layout,
        "Layout",
        "Nutzen je Bogenseite",
        Kind::Readout,
        "8 (4 × 2)",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Layout,
        "Layout",
        "Drehung obere Reihe",
        Kind::Readout,
        "180° (Köpfe zur Mitte)",
        Prov::Preset,
        "Vorlage: Broschüre (Rückstich)",
    ),
    field(
        Ctx::Layout,
        "Layout",
        "Bögen",
        Kind::Readout,
        "2 (ineinandergesteckt)",
        Prov::Computed,
        "",
    ),
    // Sheet
    field(
        Ctx::Sheet,
        "Bogen",
        "Bogenformat",
        Kind::Readout,
        "700 × 500 mm",
        Prov::Preset,
        SRC_PRESS,
    ),
    FieldSpec {
        ctx: Ctx::Sheet,
        section: "Bogen",
        label: "Druckart",
        kind: Kind::Choice(PRINT_TYPES),
        value: "Schön- und Widerdruck",
        calc: "Schön- und Widerdruck",
        prov: Prov::Computed,
        source: "",
    },
    field(
        Ctx::Sheet,
        "Bogen",
        "Greiferrand",
        Kind::Length,
        "10 mm",
        Prov::Preset,
        SRC_PRESS,
    ),
    FieldSpec {
        ctx: Ctx::Sheet,
        section: "Anordnung",
        label: "Ausrichtung",
        kind: Kind::Choice(ALIGNMENTS),
        value: "Mitte",
        calc: "Mitte",
        prov: Prov::Computed,
        source: "",
    },
    FieldSpec {
        ctx: Ctx::Sheet,
        section: "Anordnung",
        label: "Kopfsteg",
        kind: Kind::Length,
        value: "12 mm",
        calc: "10 mm",
        prov: Prov::Manual,
        source: "",
    },
    field(
        Ctx::Sheet,
        "Anordnung",
        "Seitensteg",
        Kind::Length,
        "6 mm",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Sheet,
        "Anordnung",
        "Bundsteg",
        Kind::Length,
        "0 mm",
        Prov::Inherited,
        SRC_BINDING,
    ),
    field(
        Ctx::Sheet,
        "Anordnung",
        "Vorfalz",
        Kind::Length,
        "10 mm",
        Prov::Inherited,
        SRC_BINDING,
    ),
    field(
        Ctx::Sheet,
        "Kennzahlen",
        "Formen",
        Kind::Readout,
        "4",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Sheet,
        ADVANCED,
        "Bogenrotation",
        Kind::Readout,
        "0°",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Sheet,
        ADVANCED,
        "Passermarken",
        Kind::Readout,
        "Standard",
        Prov::Preset,
        SRC_MARKSET,
    ),
    // Mark
    field(
        Ctx::Mark,
        "Marke",
        "Typ",
        Kind::Readout,
        "Schneidmarke",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Mark,
        "Marke",
        "Länge",
        Kind::Length,
        "5 mm",
        Prov::Preset,
        SRC_MARKSET,
    ),
    field(
        Ctx::Mark,
        "Marke",
        "Abstand zum Anschnitt",
        Kind::Length,
        "0 mm",
        Prov::Preset,
        SRC_MARKSET,
    ),
    field(
        Ctx::Mark,
        "Marke",
        "Strichstärke",
        Kind::Readout,
        "0,25 pt",
        Prov::Preset,
        SRC_MARKSET,
    ),
    field(
        Ctx::Mark,
        "Marke",
        "Farbe",
        Kind::Readout,
        "Register",
        Prov::Preset,
        SRC_MARKSET,
    ),
    // Output
    field(
        Ctx::Output,
        "Ausgabe",
        "Profil",
        Kind::Readout,
        "PDF/X-4",
        Prov::Preset,
        "Bibliothek: Ausgabeprofile",
    ),
    field(
        Ctx::Output,
        "Ausgabe",
        "Aufteilung",
        Kind::Readout,
        "Eine Datei je Bogenseite",
        Prov::Computed,
        "",
    ),
    field(
        Ctx::Output,
        "Ausgabe",
        "Zielordner",
        Kind::Readout,
        OUTPUT_DIR,
        Prov::Inherited,
        "dem Auftrag",
    ),
];

/// Default target folder.
pub const OUTPUT_DIR: &str = "~/Aufträge/Broschüre_A5/Ausgabe";
/// Default file name pattern.
pub const FILE_PATTERN: &str = "{auftrag}_{bogen:02}_{seite}.pdf";
