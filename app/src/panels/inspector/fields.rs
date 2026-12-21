// SPDX-License-Identifier: GPL-3.0-or-later

//! The fields of the contexts job, product and part as data (`docs/specs/ui/panels-core.md`
//! 5.3.1 to 5.3.3): the pointer inside the object, the component, the section, whether the
//! section is "Erweitert" and when the field shows at all. The test
//! `inspector_fields_match_spec` reads the tables of the spec and compares them with this list.

use serde_json::Value;
use spork_model::AssetKind;

/// The kind of object a field belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Entity {
    /// The job.
    Job,
    /// A product.
    Product,
    /// A part of a product.
    Part,
    /// A logical page of the pool (5.3.7).
    Page,
    /// The sheet settings of a layout (5.3.5, the group `/sheet`).
    Sheet,
    /// A slot of a free montage (5.3.6): the slot definition of the layout.
    Slot,
    /// The manual change of a slot of any other generator (5.3.6).
    Override,
    /// The layout itself (5.3.4): its name, generator, gutters, alignment and creep.
    Layout,
    /// A mark instance with its effective definition (`panels-domain.md` 2.3.2).
    Mark,
}

impl Entity {
    /// The word in the Fluent keys of the fields (`field-<entity>-<pointer>`).
    #[must_use]
    pub fn word(self) -> &'static str {
        match self {
            Entity::Job => "job",
            Entity::Product => "product",
            Entity::Part => "part",
            Entity::Page => "page",
            Entity::Sheet | Entity::Layout => "layout",
            Entity::Slot | Entity::Override => "slot",
            Entity::Mark => "mark",
        }
    }
}

/// One entry of a choice: the id that names it in Fluent and what it sends.
#[derive(Clone, Copy, Debug)]
pub struct Opt {
    /// Suffix of the Fluent key and, for a tagged choice, the value of `kind`.
    pub id: &'static str,
    /// The JSON the field sends when the entry is chosen (what the spec lists as default).
    pub json: &'static str,
}

impl Opt {
    /// The value to send.
    #[must_use]
    pub fn value(&self) -> Value {
        serde_json::from_str(self.json).unwrap_or(Value::Null)
    }
}

/// The kind of template parameter a field of this component becomes when it is shared
/// (`panels-core.md` 7.5), with the entries of a choice; `None` for a component that cannot be
/// shared.
#[must_use]
pub fn parameter_kind(kind: &Kind) -> Option<(spork_model::library::ParamKind, Vec<Value>)> {
    use spork_model::library::ParamKind;
    let plain = |kind| Some((kind, Vec::new()));
    match kind {
        Kind::Text | Kind::TextArea | Kind::OptionalText => plain(ParamKind::Text),
        Kind::Length | Kind::OptionalLength => plain(ParamKind::Length),
        Kind::Integer { .. } => plain(ParamKind::Integer),
        Kind::Decimal(_) => plain(ParamKind::Number),
        // A switch writes an object or nothing (`/cover/flaps`), not a truth value: it is not
        // shared.
        Kind::Flag => plain(ParamKind::Bool),
        // An entry that names only the `kind` of an object (`Match::Tag`) is filled in by the
        // inspector when it is picked; a template would write it as it is, so such a choice is
        // not shared.
        Kind::Segmented(options, how) | Kind::Select(options, how) if *how != Match::Tag => {
            Some((ParamKind::Choice, options.iter().map(Opt::value).collect()))
        }
        Kind::Asset { .. } => plain(ParamKind::Asset),
        _ => None,
    }
}

/// How a choice finds its current entry in the value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Match {
    /// The value is an object whose `kind` is the id (`{"kind":"bound"}`).
    Tag,
    /// The value is the id itself (`"ltr"`).
    Plain,
    /// The value is a number that the id spells (`90`).
    Number,
}

/// The component of a field (`panels-core.md` 5.3).
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    /// One line of text.
    Text,
    /// Several lines.
    TextArea,
    /// `YYYY-MM-DD`, empty sends `null`.
    Date,
    /// Short words.
    Tags,
    /// A length with the unit of the program.
    Length,
    /// A length that can be left out: a button next to the field sends `null`, as the number
    /// field has no empty input.
    OptionalLength,
    /// A whole number from `min` up; with `optional` an empty field sends `null`.
    Integer {
        /// The smallest value.
        min: i64,
        /// Empty means `null`.
        optional: bool,
    },
    /// Options side by side.
    Segmented(&'static [Opt], Match),
    /// A list to pick from.
    Select(&'static [Opt], Match),
    /// A pick from the assets of the library, empty means `null` when `optional`.
    Asset {
        /// The kind of asset.
        kind: AssetKind,
        /// Empty means `null`.
        optional: bool,
    },
    /// The colours of a part: a list of the usual ones and a way to type them.
    Colors,
    /// A switch.
    Switch,
    /// A page of the job, `null` when `optional` and empty.
    PageRef {
        /// Empty means `null`.
        optional: bool,
    },
    /// The range of the pages of a part over the pool (sends `set_part_pages`).
    PageRange,
    /// A summary that cannot be edited here.
    Summary,
    /// A plain yes or no.
    Flag,
    /// One line of text, empty sends `null`.
    OptionalText,
    /// A position: x and y.
    Point,
    /// The nine points of a box.
    Anchor9,
    /// A rectangle: four lengths (`x0`, `y0`, `x1`, `y1`).
    Rect,
    /// A text of the program that cannot be edited (the value as it is).
    Info,
    /// A switch whose "on" is the given value (JSON) and whose "off" is `null`.
    Toggle(&'static str),
    /// Width and height.
    Size,
    /// Four distances from the edges, as `{left, right, top, bottom}`; `null` when `optional`
    /// and not set.
    Insets {
        /// A missing value means "from the press".
        optional: bool,
    },
    /// A plain number with this many places.
    Decimal(u8),
    /// A whole number from `min` up or the word "auto" (`Count` of the model).
    Count {
        /// The smallest number.
        min: i64,
    },
    /// The rules that send pages to a layout (5.4): a list of `page_range`, `page_size` and
    /// `sheet_count` rules, written as a whole.
    Rules,
    /// A text with `{variable}` placeholders (`TemplateField`); with `optional` an empty field
    /// sends `null`.
    Template {
        /// Empty means `null`.
        optional: bool,
    },
    /// An expression of `spork-expr` (`ExpressionField`); empty sends `null`.
    Expression,
    /// The colour of a mark (`ColorField`).
    MarkColor,
    /// A rotation: 0/90/180/270 or free with a field for the degrees; with `optional` a switch
    /// in front, whose "off" is `null`.
    Rotation {
        /// The switch "differs on the back".
        optional: bool,
    },
    /// The font of a mark: the fonts of the program.
    Font,
    /// The patches of a colour bar: from the analysis or a list of colours.
    Patches,
    /// Percentages typed as `25; 50; 75`.
    TintSteps,
    /// The parts of the job to pick from; none means all.
    Parts,
    /// The symbology of a barcode, `other` with the number of Zint.
    Symbology,
    /// A file to pick (a PDF with `pdf`, otherwise an image).
    File {
        /// A PDF file.
        pdf: bool,
    },
    /// A mark set of a cutting system (`markset.cutter.*`).
    Profile,
    /// A whole number that may be negative; with `optional` an empty field sends `null`.
    Signed {
        /// Empty means `null`.
        optional: bool,
    },
    /// The rules of repetition the anchor allows (`engine-marken.md` 3).
    Repeat,
    /// The anchor on a slot: a point of the nine or every corner.
    SlotAt,
    /// Width and height that can be left out: a switch in front, whose "off" is `null`.
    OptionalSize(&'static str),
}

/// When a field shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shown {
    /// Always.
    Always,
    /// The product is bound.
    Bound,
    /// The product is folded.
    Folded,
    /// The binding is saddle stitching.
    SaddleStitch,
    /// The binding is perfect binding.
    PerfectBound,
    /// The binding is a spiral or Wire-O (a head binding has an optional hole margin of its own).
    HoleMargin,
    /// The binding is a head binding.
    HeadBind,
    /// The spine width is computed.
    SpineAuto,
    /// The spine width is fixed.
    SpineFixed,
    /// The part is a cover or a dust jacket.
    Cover,
    /// The cover is one spread.
    CoverSpread,
    /// The cover has flaps.
    CoverFlaps,
    /// The page takes its trim from a rectangle of its own.
    TrimCustom,
    /// The layout has a plate.
    PlateOn,
    /// The sheet is as large as the block of slots with margins.
    SheetFromLayout,
    /// The bleed of a slot is fixed per edge.
    BleedFixed,
    /// The slot of a free montage shows a given page.
    ContentPage,
    /// The slot of a free montage takes the n-th page assigned to the layout.
    ContentAssigned,
    /// The tagged object at the pointer has this `kind`.
    Tag(&'static str, &'static str),
    /// The tagged object at the pointer has none of these `kind`s.
    NotTag(&'static str, &'static [&'static str]),
    /// The tagged object at the pointer has one of these `kind`s.
    TagIn(&'static str, &'static [&'static str]),
    /// The mark can show another piece than the first: a layout with variable data or more
    /// pieces per slot (`vdp.md` 4). Known only to the panel; the table shows the field.
    Pieces,
}

/// A field of an object.
#[derive(Clone, Copy, Debug)]
pub struct Field {
    /// The pointer inside the object (`""` for none, as the list of parts).
    pub pointer: &'static str,
    /// The section the field is in (the id in the Fluent key of its title).
    pub section: &'static str,
    /// The component.
    pub kind: Kind,
    /// In the section "Erweitert".
    pub advanced: bool,
    /// When it shows.
    pub shown: Shown,
}

const fn f(pointer: &'static str, section: &'static str, kind: Kind) -> Field {
    Field {
        pointer,
        section,
        kind,
        advanced: false,
        shown: Shown::Always,
    }
}

impl Field {
    const fn when(mut self, shown: Shown) -> Self {
        self.shown = shown;
        self
    }

    const fn advanced(mut self) -> Self {
        self.advanced = true;
        self
    }

    /// The Fluent key of the label (`field-<entity>-<pointer>`, `/` as `-`).
    #[must_use]
    pub fn label_key(&self, entity: Entity) -> String {
        format!("field-{}{}", entity.word(), self.pointer.replace('/', "-"))
    }

    /// The Fluent key of an entry of a choice.
    #[must_use]
    pub fn option_key(&self, entity: Entity, option: &Opt) -> String {
        format!("{}-{}", self.label_key(entity), option.id)
    }
}

// ---------------------------------------------------------------------------------------------
// The tables
// ---------------------------------------------------------------------------------------------

/// The fields of the job (5.3.1). The product, the parts and the layouts are sections of the tab
/// with fields of their own.
pub const JOB: &[Field] = &[
    f("/meta/name", "meta", Kind::Text),
    f("/meta/customer", "meta", Kind::Text),
    f("/meta/order_number", "meta", Kind::Text),
    f("/meta/due_date", "meta", Kind::Date),
    f("/meta/tags", "meta", Kind::Tags),
    f("/meta/notes", "meta", Kind::TextArea),
    f("/data", "data", Kind::Summary),
];

const PRODUCT_KIND: &[Opt] = &[
    Opt {
        id: "bound",
        json: r#"{"kind":"bound"}"#,
    },
    Opt {
        id: "flat",
        json: r#"{"kind":"flat"}"#,
    },
    Opt {
        id: "folded",
        json: r#"{"kind":"folded","fold":"fold.zigzag-6"}"#,
    },
];

const FINISHED_SIZE: &[Opt] = &[
    Opt {
        id: "from_pages",
        json: r#"{"kind":"from_pages"}"#,
    },
    Opt {
        id: "fixed",
        json: r#"{"kind":"fixed","size":{"w":"210mm","h":"297mm"}}"#,
    },
];

const BINDING: &[Opt] = &[
    Opt {
        id: "none",
        json: r#"{"kind":"none"}"#,
    },
    Opt {
        id: "saddle_stitch",
        json: r#"{"kind":"saddle_stitch","lip":"0mm"}"#,
    },
    Opt {
        id: "perfect_bound",
        json: r#"{"kind":"perfect_bound","milling":"3mm"}"#,
    },
    Opt {
        id: "section_sewn",
        json: r#"{"kind":"section_sewn"}"#,
    },
    Opt {
        id: "spiral",
        json: r#"{"kind":"spiral","hole_margin":"8mm"}"#,
    },
    Opt {
        id: "wire_o",
        json: r#"{"kind":"wire_o","hole_margin":"8mm"}"#,
    },
    Opt {
        id: "lay_flat",
        json: r#"{"kind":"lay_flat"}"#,
    },
    Opt {
        id: "head_bind",
        json: r#"{"kind":"head_bind","back":"rotated180"}"#,
    },
];

const HEAD_BACK: &[Opt] = &[
    Opt {
        id: "rotated180",
        json: r#""rotated180""#,
    },
    Opt {
        id: "reversed",
        json: r#""reversed""#,
    },
];

const READING: &[Opt] = &[
    Opt {
        id: "ltr",
        json: r#""ltr""#,
    },
    Opt {
        id: "rtl",
        json: r#""rtl""#,
    },
];

const SPINE: &[Opt] = &[
    Opt {
        id: "auto",
        json: r#"{"kind":"auto","allowance":"0mm"}"#,
    },
    Opt {
        id: "fixed",
        json: r#"{"kind":"fixed","width":"5mm"}"#,
    },
];

/// The fields of a product (5.3.2).
pub const PRODUCT: &[Field] = &[
    f("/name", "product", Kind::Text),
    f(
        "/kind",
        "product",
        Kind::Segmented(PRODUCT_KIND, Match::Tag),
    ),
    f(
        "/kind/fold",
        "product",
        Kind::Asset {
            kind: AssetKind::FoldScheme,
            optional: false,
        },
    )
    .when(Shown::Folded),
    f(
        "/finished_size",
        "product",
        Kind::Segmented(FINISHED_SIZE, Match::Tag),
    ),
    f(
        "/quantity",
        "product",
        Kind::Integer {
            min: 1,
            optional: true,
        },
    ),
    f("/binding", "binding", Kind::Segmented(BINDING, Match::Tag)).when(Shown::Bound),
    f("/binding/lip", "binding", Kind::Length).when(Shown::SaddleStitch),
    f("/binding/milling", "binding", Kind::Length).when(Shown::PerfectBound),
    f("/binding/hole_margin", "binding", Kind::Length).when(Shown::HoleMargin),
    f("/binding/hole_margin", "binding", Kind::OptionalLength).when(Shown::HeadBind),
    f(
        "/binding/back",
        "binding",
        Kind::Segmented(HEAD_BACK, Match::Plain),
    )
    .when(Shown::HeadBind),
    f(
        "/reading_direction",
        "binding",
        Kind::Segmented(READING, Match::Plain),
    )
    .when(Shown::Bound),
    f("/spine", "binding", Kind::Segmented(SPINE, Match::Tag)).when(Shown::Bound),
    f("/spine/allowance", "binding", Kind::Length)
        .when(Shown::SpineAuto)
        .advanced(),
    f("/spine/width", "binding", Kind::Length).when(Shown::SpineFixed),
];

const PART_KIND: &[Opt] = &[
    Opt {
        id: "cover",
        json: r#""cover""#,
    },
    Opt {
        id: "body",
        json: r#""body""#,
    },
    Opt {
        id: "insert",
        json: r#""insert""#,
    },
    Opt {
        id: "jacket",
        json: r#""jacket""#,
    },
    Opt {
        id: "flat",
        json: r#""flat""#,
    },
    Opt {
        id: "custom",
        json: r#""custom""#,
    },
];

/// The usual colours, as `front/back`; the entry after them lets the user type them.
pub const COLORS: &[(u8, u8)] = &[(4, 4), (4, 0), (1, 1), (1, 0), (5, 5)];

const COVER_SOURCE: &[Opt] = &[
    Opt {
        id: "single_pages",
        json: r#"{"kind":"single_pages"}"#,
    },
    Opt {
        id: "spread",
        json: r#"{"kind":"spread","outside":null}"#,
    },
];

/// The fields of a part (5.3.3).
pub const PART: &[Field] = &[
    f("/name", "part", Kind::Text),
    f("/kind", "part", Kind::Select(PART_KIND, Match::Plain)),
    f(
        "/paper",
        "part",
        Kind::Asset {
            kind: AssetKind::Paper,
            optional: true,
        },
    ),
    f("/colors", "part", Kind::Colors),
    f("/pages", "part", Kind::PageRange),
    f(
        "/cover/source",
        "cover",
        Kind::Segmented(COVER_SOURCE, Match::Tag),
    )
    .when(Shown::Cover),
    f(
        "/cover/source/outside",
        "cover",
        Kind::PageRef { optional: false },
    )
    .when(Shown::CoverSpread),
    f(
        "/cover/source/inside",
        "cover",
        Kind::PageRef { optional: true },
    )
    .when(Shown::CoverSpread),
    f("/cover/flaps", "cover", Kind::Switch).when(Shown::Cover),
    f("/cover/flaps/front", "cover", Kind::Length).when(Shown::CoverFlaps),
    f("/cover/flaps/back", "cover", Kind::Length).when(Shown::CoverFlaps),
];

const PAGE_KIND: &[Opt] = &[
    Opt {
        id: "content",
        json: r#"{"kind":"content","source":null,"page_index":0}"#,
    },
    Opt {
        id: "blank",
        json: r#"{"kind":"blank"}"#,
    },
    Opt {
        id: "placeholder",
        json: r#"{"kind":"placeholder","size":{"w":"210mm","h":"297mm"}}"#,
    },
];

const TRIM_SOURCE: &[Opt] = &[
    Opt {
        id: "trim",
        json: r#"{"kind":"trim"}"#,
    },
    Opt {
        id: "crop",
        json: r#"{"kind":"crop"}"#,
    },
    Opt {
        id: "media",
        json: r#"{"kind":"media"}"#,
    },
    Opt {
        id: "art",
        json: r#"{"kind":"art"}"#,
    },
    Opt {
        id: "custom",
        json: r#"{"kind":"custom","rect":{"x0":"0mm","y0":"0mm","x1":"210mm","y1":"297mm"}}"#,
    },
];

const ROTATE: &[Opt] = &[
    Opt { id: "0", json: "0" },
    Opt {
        id: "90",
        json: "90",
    },
    Opt {
        id: "180",
        json: "180",
    },
    Opt {
        id: "270",
        json: "270",
    },
];

const SCALE: &[Opt] = &[
    Opt {
        id: "none",
        json: r#"{"kind":"none"}"#,
    },
    Opt {
        id: "fit",
        json: r#"{"kind":"fit"}"#,
    },
    Opt {
        id: "fill",
        json: r#"{"kind":"fill"}"#,
    },
    Opt {
        id: "stretch",
        json: r#"{"kind":"stretch"}"#,
    },
    Opt {
        id: "percent",
        json: r#"{"kind":"percent","x":100.0,"y":100.0}"#,
    },
];

const BLEED_SOURCE: &[Opt] = &[
    Opt {
        id: "from_bleed_box",
        json: r#"{"kind":"from_bleed_box"}"#,
    },
    Opt {
        id: "generate",
        json: r#"{"kind":"generate","mode":"mirror","width":"3mm"}"#,
    },
    Opt {
        id: "none",
        json: r#"{"kind":"none"}"#,
    },
];

const GRAIN: &[Opt] = &[
    Opt {
        id: "long",
        json: r#""long""#,
    },
    Opt {
        id: "short",
        json: r#""short""#,
    },
];

const ORIENTATION: &[Opt] = &[
    Opt {
        id: "portrait",
        json: r#""portrait""#,
    },
    Opt {
        id: "landscape",
        json: r#""landscape""#,
    },
];

const SIDE_LAY: &[Opt] = &[
    Opt {
        id: "left",
        json: r#""left""#,
    },
    Opt {
        id: "right",
        json: r#""right""#,
    },
];

const WORK_STYLE: &[Opt] = &[
    Opt {
        id: "simplex",
        json: r#""simplex""#,
    },
    Opt {
        id: "work_and_back",
        json: r#""work_and_back""#,
    },
    Opt {
        id: "work_and_turn",
        json: r#""work_and_turn""#,
    },
    Opt {
        id: "work_and_tumble",
        json: r#""work_and_tumble""#,
    },
    Opt {
        id: "perfecting",
        json: r#""perfecting""#,
    },
    Opt {
        id: "work_and_twist",
        json: r#""work_and_twist""#,
    },
];

const SHEET_SIZE: &[Opt] = &[
    Opt {
        id: "fixed",
        json: r#"{"kind":"fixed","size":{"w":"720mm","h":"1020mm"}}"#,
    },
    Opt {
        id: "from_layout",
        json: r#"{"kind":"from_layout","margins":{"left":"0mm","right":"0mm","top":"0mm","bottom":"0mm"}}"#,
    },
];

/// The plate when it is switched on: the size of a common offset plate and the plate edge at
/// the sheet edge (the values of the press follow when the press is applied).
const PLATE_ON: &str = r#"{"size":{"w":"740mm","h":"605mm"},"sheet_offset":"0mm"}"#;

/// The fields of the sheet settings of a layout (5.3.5).
pub const SHEET: &[Field] = &[
    f(
        "/sheet/press",
        "press",
        Kind::Asset {
            kind: AssetKind::Press,
            optional: true,
        },
    ),
    f("/sheet/gripper", "press", Kind::Length),
    f("/sheet/plate", "press", Kind::Toggle(PLATE_ON)).advanced(),
    f("/sheet/plate/size", "press", Kind::Size)
        .when(Shown::PlateOn)
        .advanced(),
    f("/sheet/plate/sheet_offset", "press", Kind::Length)
        .when(Shown::PlateOn)
        .advanced(),
    f(
        "/sheet/non_printable",
        "press",
        Kind::Insets { optional: true },
    )
    .advanced(),
    f("/sheet/back_registration/dx", "press", Kind::Length).advanced(),
    f("/sheet/back_registration/dy", "press", Kind::Length).advanced(),
    f(
        "/sheet/back_registration/rotation",
        "press",
        Kind::Decimal(3),
    )
    .advanced(),
    f(
        "/sheet/back_registration/scale_x",
        "press",
        Kind::Decimal(4),
    )
    .advanced(),
    f(
        "/sheet/back_registration/scale_y",
        "press",
        Kind::Decimal(4),
    )
    .advanced(),
    f("/sheet/back_registration/shear", "press", Kind::Decimal(4)).advanced(),
    f(
        "/sheet/paper",
        "paper",
        Kind::Asset {
            kind: AssetKind::Paper,
            optional: true,
        },
    ),
    f(
        "/sheet/grain",
        "paper",
        Kind::Segmented(GRAIN, Match::Plain),
    ),
    f(
        "/sheet/sheet_size",
        "sheet",
        Kind::Segmented(SHEET_SIZE, Match::Tag),
    ),
    f(
        "/sheet/sheet_size/margins",
        "sheet",
        Kind::Insets { optional: false },
    )
    .when(Shown::SheetFromLayout),
    f(
        "/sheet/orientation",
        "sheet",
        Kind::Segmented(ORIENTATION, Match::Plain),
    ),
    f(
        "/sheet/work_style",
        "sheet",
        Kind::Select(WORK_STYLE, Match::Plain),
    ),
    f(
        "/sheet/side_lay",
        "sheet",
        Kind::Segmented(SIDE_LAY, Match::Plain),
    ),
];

const SLOT_BLEED_SOURCE: &[Opt] = &[
    Opt {
        id: "from_page",
        json: r#"{"kind":"from_page"}"#,
    },
    Opt {
        id: "fixed",
        json: r#"{"kind":"fixed","insets":{"left":"3mm","right":"3mm","top":"3mm","bottom":"3mm"}}"#,
    },
];

/// What goes into a slot of a free montage. A given page needs a page: the pick of a page
/// follows from the field under the choice, so "page" first names no page and is refused until
/// one is dropped on the slot (as for the content of a page).
const SLOT_CONTENT: &[Opt] = &[
    Opt {
        id: "empty",
        json: r#"{"kind":"empty"}"#,
    },
    Opt {
        id: "page",
        json: r#"{"kind":"empty"}"#,
    },
    Opt {
        id: "assigned",
        json: r#"{"kind":"assigned","index":0}"#,
    },
];

/// The rotation a manual change gives a slot: none (the layout's own) or a quarter turn.
const OVERRIDE_ROTATION: &[Opt] = &[
    Opt {
        id: "auto",
        json: "null",
    },
    Opt { id: "0", json: "0" },
    Opt {
        id: "90",
        json: "90",
    },
    Opt {
        id: "180",
        json: "180",
    },
    Opt {
        id: "270",
        json: "270",
    },
];

/// The fields of a slot of a free montage (5.3.6). The pointers lie inside the slot
/// definition; each change writes the whole slot.
pub const SLOT: &[Field] = &[
    f("/trim_rect", "manual", Kind::Rect),
    f("/rotation", "manual", Kind::Decimal(1)),
    f(
        "/bleed/source",
        "manual",
        Kind::Segmented(SLOT_BLEED_SOURCE, Match::Tag),
    ),
    f(
        "/bleed/source/insets",
        "manual",
        Kind::Insets { optional: false },
    )
    .when(Shown::BleedFixed),
    f("/bleed/max", "manual", Kind::Insets { optional: true }).advanced(),
    f(
        "/content",
        "manual",
        Kind::Segmented(SLOT_CONTENT, Match::Tag),
    ),
    f("/content/page", "manual", Kind::PageRef { optional: false }).when(Shown::ContentPage),
    f(
        "/content/index",
        "manual",
        Kind::Integer {
            min: 0,
            optional: false,
        },
    )
    .when(Shown::ContentAssigned),
    f("/crop_marks/top_left", "manual", Kind::Flag),
    f("/crop_marks/top_right", "manual", Kind::Flag),
    f("/crop_marks/bottom_left", "manual", Kind::Flag),
    f("/crop_marks/bottom_right", "manual", Kind::Flag),
    f("/label", "manual", Kind::OptionalText).advanced(),
];

/// The manual change of a slot (5.3.6): the pointers lie inside `{ "override": … }`.
pub const OVERRIDE: &[Field] = &[
    f("/override/offset", "override", Kind::Point),
    f(
        "/override/rotation",
        "override",
        Kind::Select(OVERRIDE_ROTATION, Match::Number),
    ),
    f("/override/hidden", "override", Kind::Flag),
];

/// The fields of a logical page (5.3.7).
pub const PAGE: &[Field] = &[
    f("/kind", "source", Kind::Segmented(PAGE_KIND, Match::Tag)),
    f("/label", "source", Kind::OptionalText).advanced(),
    f(
        "/adjust/trim_source",
        "boxes",
        Kind::Select(TRIM_SOURCE, Match::Tag),
    ),
    f("/adjust/trim_source/rect", "boxes", Kind::Rect).when(Shown::TrimCustom),
    f(
        "/adjust/rotate",
        "position",
        Kind::Segmented(ROTATE, Match::Number),
    ),
    f("/adjust/scale", "position", Kind::Select(SCALE, Match::Tag)),
    f("/adjust/offset", "position", Kind::Point),
    f("/adjust/anchor", "position", Kind::Anchor9),
    f(
        "/adjust/bleed_source",
        "bleed",
        Kind::Segmented(BLEED_SOURCE, Match::Tag),
    ),
    f("/adjust/skip_output", "output", Kind::Flag),
    f(
        "/adjust/copies",
        "output",
        Kind::Integer {
            min: 1,
            optional: true,
        },
    )
    .advanced(),
    f("/adjust/mirror", "output", Kind::Flag).advanced(),
    f("/adjust/spread_half", "output", Kind::Info).advanced(),
];

const fn o(id: &'static str, json: &'static str) -> Opt {
    Opt { id, json }
}

const BLOCK_CONTENT: &[Opt] = &[
    o("successive", r#""successive""#),
    o("repeat", r#""repeat""#),
    o("come_and_go", r#""come_and_go""#),
];

const COLLECT: &[Opt] = &[
    o("gathering", r#""gathering""#),
    o("inserting", r#""inserting""#),
];

/// Switching to a hand-made plan starts from the scheme of the layout (the panel fills it in).
const SIGNATURE_PLAN: &[Opt] = &[
    o("auto", r#"{"kind":"auto"}"#),
    o("manual", r#"{"kind":"manual","schemes":[]}"#),
];

const SMALL_SIGNATURES: &[Opt] = &[
    o("auto", r#""auto""#),
    o("end", r#""end""#),
    o("middle", r#""middle""#),
    o("start", r#""start""#),
];

const BLANKS: &[Opt] = &[
    o("end", r#"{"kind":"end"}"#),
    o("before_last", r#"{"kind":"before_last"}"#),
    o("at", r#"{"kind":"at","positions":[]}"#),
];

const LIP_SIDE: &[Opt] = &[o("front", r#""front""#), o("back", r#""back""#)];

const ORIENTATION_POLICY: &[Opt] = &[
    o("head_to_head", r#""head_to_head""#),
    o("head_to_foot", r#""head_to_foot""#),
    o("auto", r#""auto""#),
];

const SLOT_ROTATION: &[Opt] = &[
    o("fixed", r#"{"kind":"fixed","rotation":0}"#),
    o("auto_best", r#"{"kind":"auto_best"}"#),
];

const QUADRANTS: &[Opt] = &[o("0", "0"), o("90", "90"), o("180", "180"), o("270", "270")];

/// Switching to a pitch starts from the size of the slot and the gutters (the panel fills it in).
const SPACING: &[Opt] = &[
    o("gutters", r#"{"kind":"gutters","h":"6mm","v":"6mm"}"#),
    o(
        "pitch",
        r#"{"kind":"pitch","x":"100mm","y":"100mm","origin":{"x":"0mm","y":"0mm"}}"#,
    ),
];

const FRONT_PATTERN: &[Opt] = &[
    o("same_page", r#"{"kind":"same_page"}"#),
    o("per_row", r#"{"kind":"per_row"}"#),
    o("per_col", r#"{"kind":"per_col"}"#),
    o("sequence", r#"{"kind":"sequence","copies_per_page":1}"#),
];

const BACK_PATTERN: &[Opt] = &[
    o("duplex_pairs", r#"{"kind":"duplex_pairs"}"#),
    o("none", r#"{"kind":"none"}"#),
];

const FILL_LAST_SHEET: &[Opt] = &[o("blank", r#""blank""#), o("cycle", r#""cycle""#)];

const STACK_ORDER: &[Opt] = &[
    o("row_major", r#""row_major""#),
    o("col_major", r#""col_major""#),
    o("snake", r#""snake""#),
];

const BLANK_SLOTS: &[Opt] = &[o("at_end", r#""at_end""#), o("spread", r#""spread""#)];

const LANE_AXIS: &[Opt] = &[o("rows", r#""rows""#), o("cols", r#""cols""#)];

const NUP_ORDER: &[Opt] = &[
    o("z_row", r#"{"kind":"z_row"}"#),
    o("n_col", r#"{"kind":"n_col"}"#),
];

const DUPLEX_MODE: &[Opt] = &[o("off", r#""off""#), o("duplex_pairs", r#""duplex_pairs""#)];

const GANG_STRATEGY: &[Opt] = &[
    o("min_sheets", r#""min_sheets""#),
    o("min_waste", r#""min_waste""#),
];

const ALIGNMENT: &[Opt] = &[
    o("center", r#"{"kind":"center"}"#),
    o("gripper", r#"{"kind":"gripper"}"#),
    o("side_lay", r#"{"kind":"side_lay"}"#),
    o(
        "offset",
        r#"{"kind":"offset","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
];

const GENERATOR: &[Opt] = &[
    o("signature", r#"{"kind":"signature"}"#),
    o("step_repeat", r#"{"kind":"step_repeat"}"#),
    o("cut_stack", r#"{"kind":"cut_stack"}"#),
    o("n_up_sequential", r#"{"kind":"n_up_sequential"}"#),
    o("gang", r#"{"kind":"gang"}"#),
    o("tiling", r#"{"kind":"tiling"}"#),
    o("manual", r#"{"kind":"manual"}"#),
];

const CREEP_METHOD: &[Opt] = &[
    o("off", r#"{"kind":"off"}"#),
    o(
        "shift",
        r#"{"kind":"shift","zero_leaf":{"from":"outside","index":0}}"#,
    ),
    o("scale", r#"{"kind":"scale"}"#),
];

const LEAF_FROM: &[Opt] = &[o("outside", r#""outside""#), o("inside", r#""inside""#)];

const CREEP_MODEL: &[Opt] = &[o("linear", r#""linear""#), o("half_pi", r#""half_pi""#)];

const SIGNATURE: Shown = Shown::Tag("/generator", "signature");
const STEP_REPEAT: Shown = Shown::Tag("/generator", "step_repeat");
const CUT_STACK: Shown = Shown::Tag("/generator", "cut_stack");
const N_UP: Shown = Shown::Tag("/generator", "n_up_sequential");
const GANG: Shown = Shown::Tag("/generator", "gang");
const MANUAL: Shown = Shown::Tag("/generator", "manual");

const fn count(min: i64) -> Kind {
    Kind::Count { min }
}

const fn whole(min: i64) -> Kind {
    Kind::Integer {
        min,
        optional: false,
    }
}

/// The fields of a layout (5.3.4): what is not the sheet (5.3.5) and not a slot (5.3.6).
pub const LAYOUT: &[Field] = &[
    f("/name", "general", Kind::Text),
    // Choosing another kind replaces the whole generator by the defaults of that kind (5.5.2).
    f(
        "/generator",
        "general",
        Kind::Segmented(GENERATOR, Match::Tag),
    ),
    // Falzbogen
    f(
        "/generator/scheme",
        "signature",
        Kind::Asset {
            kind: AssetKind::FoldScheme,
            optional: false,
        },
    )
    .when(SIGNATURE),
    f("/generator/n_up/cols", "signature", whole(1)).when(SIGNATURE),
    f("/generator/n_up/rows", "signature", whole(1)).when(SIGNATURE),
    f(
        "/generator/block_content",
        "signature",
        Kind::Segmented(BLOCK_CONTENT, Match::Plain),
    )
    .when(SIGNATURE),
    f(
        "/generator/collect",
        "signature",
        Kind::Segmented(COLLECT, Match::Plain),
    )
    .when(SIGNATURE),
    f("/generator/sheets_per_section", "signature", count(1)).when(SIGNATURE),
    f(
        "/generator/signature_plan",
        "signature",
        Kind::Segmented(SIGNATURE_PLAN, Match::Tag),
    )
    .when(SIGNATURE),
    f(
        "/generator/signature_plan/small",
        "signature",
        Kind::Segmented(SMALL_SIGNATURES, Match::Plain),
    )
    .when(Shown::Tag("/generator/signature_plan", "auto"))
    .advanced(),
    f(
        "/generator/blanks",
        "signature",
        Kind::Segmented(BLANKS, Match::Tag),
    )
    .when(SIGNATURE),
    // Zelle
    f("/generator/cell/trim_head", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/trim_foot", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/trim_face", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/spine", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/milling", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/lip", "cell", Kind::Length).when(SIGNATURE),
    f(
        "/generator/cell/lip_side",
        "cell",
        Kind::Segmented(LIP_SIDE, Match::Plain),
    )
    .when(SIGNATURE)
    .advanced(),
    f("/generator/cell/cut_gutter_h", "cell", Kind::Length).when(SIGNATURE),
    f("/generator/cell/cut_gutter_v", "cell", Kind::Length).when(SIGNATURE),
    f(
        "/generator/cell/orientation_policy",
        "cell",
        Kind::Segmented(ORIENTATION_POLICY, Match::Plain),
    )
    .when(SIGNATURE),
    f(
        "/generator/cell/bleed/source",
        "cell",
        Kind::Segmented(SLOT_BLEED_SOURCE, Match::Tag),
    )
    .when(SIGNATURE),
    f(
        "/generator/cell/bleed/source/insets",
        "cell",
        Kind::Insets { optional: false },
    )
    .when(Shown::Tag("/generator/cell/bleed/source", "fixed")),
    f(
        "/generator/cell/bleed/max",
        "cell",
        Kind::Insets { optional: true },
    )
    .when(SIGNATURE)
    .advanced(),
    // Raster
    f("/generator/rows", "grid", count(1)).when(STEP_REPEAT),
    f("/generator/cols", "grid", count(1)).when(STEP_REPEAT),
    f("/generator/slot_size", "grid", Kind::Size).when(STEP_REPEAT),
    f(
        "/generator/rotation",
        "grid",
        Kind::Segmented(SLOT_ROTATION, Match::Tag),
    )
    .when(STEP_REPEAT),
    f(
        "/generator/rotation/rotation",
        "grid",
        Kind::Segmented(QUADRANTS, Match::Number),
    )
    .when(Shown::Tag("/generator/rotation", "fixed")),
    f(
        "/generator/spacing",
        "grid",
        Kind::Segmented(SPACING, Match::Tag),
    )
    .when(STEP_REPEAT),
    f("/generator/spacing/h", "grid", Kind::Length)
        .when(Shown::Tag("/generator/spacing", "gutters")),
    f("/generator/spacing/v", "grid", Kind::Length)
        .when(Shown::Tag("/generator/spacing", "gutters")),
    f("/generator/spacing/x", "grid", Kind::Length).when(Shown::Tag("/generator/spacing", "pitch")),
    f("/generator/spacing/y", "grid", Kind::Length).when(Shown::Tag("/generator/spacing", "pitch")),
    f("/generator/spacing/origin", "grid", Kind::Point)
        .when(Shown::Tag("/generator/spacing", "pitch")),
    f(
        "/generator/front",
        "grid",
        Kind::Select(FRONT_PATTERN, Match::Tag),
    )
    .when(STEP_REPEAT),
    f(
        "/generator/back",
        "grid",
        Kind::Select(BACK_PATTERN, Match::Tag),
    )
    .when(STEP_REPEAT),
    f(
        "/generator/fill_last_sheet",
        "grid",
        Kind::Segmented(FILL_LAST_SHEET, Match::Plain),
    )
    .when(STEP_REPEAT),
    // Schneiden & Stapeln
    f("/generator/rows", "cutstack", whole(1)).when(CUT_STACK),
    f("/generator/cols", "cutstack", whole(1)).when(CUT_STACK),
    f("/generator/slot_size", "cutstack", Kind::Size).when(CUT_STACK),
    f(
        "/generator/stack_order",
        "cutstack",
        Kind::Segmented(STACK_ORDER, Match::Plain),
    )
    .when(CUT_STACK),
    f(
        "/generator/max_stack",
        "cutstack",
        Kind::Integer {
            min: 1,
            optional: true,
        },
    )
    .when(CUT_STACK),
    f(
        "/generator/blank_slots",
        "cutstack",
        Kind::Segmented(BLANK_SLOTS, Match::Plain),
    )
    .when(CUT_STACK),
    f("/generator/duplex", "cutstack", Kind::Flag).when(CUT_STACK),
    f("/generator/copies", "cutstack", whole(1)).when(CUT_STACK),
    f("/generator/items_per_slot", "cutstack", whole(1))
        .when(CUT_STACK)
        .advanced(),
    f("/generator/sequential_lanes", "cutstack", whole(0))
        .when(CUT_STACK)
        .advanced(),
    f(
        "/generator/lane_axis",
        "cutstack",
        Kind::Segmented(LANE_AXIS, Match::Plain),
    )
    .when(CUT_STACK)
    .advanced(),
    // N-up
    f("/generator/rows", "nup", whole(1)).when(N_UP),
    f("/generator/cols", "nup", whole(1)).when(N_UP),
    f("/generator/slot_size", "nup", Kind::Size).when(N_UP),
    f(
        "/generator/order",
        "nup",
        Kind::Segmented(NUP_ORDER, Match::Tag),
    )
    .when(N_UP),
    f("/generator/copies_per_page", "nup", whole(1)).when(N_UP),
    f(
        "/generator/fill_last_sheet",
        "nup",
        Kind::Segmented(FILL_LAST_SHEET, Match::Plain),
    )
    .when(N_UP),
    f(
        "/generator/duplex_mode",
        "nup",
        Kind::Segmented(DUPLEX_MODE, Match::Plain),
    )
    .when(N_UP),
    // Sammelform
    f(
        "/generator/strategy",
        "gang",
        Kind::Segmented(GANG_STRATEGY, Match::Plain),
    )
    .when(GANG),
    f("/generator/guillotine_only", "gang", Kind::Flag).when(GANG),
    f("/generator/blocks", "gang", Kind::Flag).when(GANG),
    f("/generator/spacing", "gang", Kind::Length).when(GANG),
    f(
        "/generator/max_forms",
        "gang",
        Kind::Integer {
            min: 1,
            optional: true,
        },
    )
    .when(GANG)
    .advanced(),
    f("/generator/form_cost", "gang", Kind::Decimal(2))
        .when(GANG)
        .advanced(),
    // Freie Montage
    f("/generator/slots", "manual", Kind::Info).when(MANUAL),
    // Stege
    f("/gutters/between_columns", "gutters", Kind::Length)
        .when(Shown::NotTag("/generator", &["step_repeat", "manual"])),
    f("/gutters/between_rows", "gutters", Kind::Length)
        .when(Shown::NotTag("/generator", &["step_repeat", "manual"])),
    // Blockausrichtung
    f(
        "/alignment",
        "alignment",
        Kind::Segmented(ALIGNMENT, Match::Tag),
    ),
    f("/alignment/offset", "alignment", Kind::Point).when(Shown::Tag("/alignment", "offset")),
    // Bundzuwachs
    f(
        "/creep/method",
        "creep",
        Kind::Segmented(CREEP_METHOD, Match::Tag),
    )
    .when(SIGNATURE),
    f(
        "/creep/method/zero_leaf/from",
        "creep",
        Kind::Segmented(LEAF_FROM, Match::Plain),
    )
    .when(Shown::Tag("/creep/method", "shift"))
    .advanced(),
    f("/creep/method/zero_leaf/index", "creep", whole(0))
        .when(Shown::Tag("/creep/method", "shift"))
        .advanced(),
    f("/creep/amount/factor", "creep", Kind::Decimal(2))
        .when(Shown::Tag("/creep/amount", "from_paper"))
        .advanced(),
    f(
        "/creep/amount/model",
        "creep",
        Kind::Segmented(CREEP_MODEL, Match::Plain),
    )
    .when(Shown::Tag("/creep/amount", "from_paper"))
    .advanced(),
    // The page assignment is shown in the section Layouts of the tab Job, not in the tab Layout.
    f("/assignment/rules", "assignment", Kind::Rules),
];

const AREA: &[&str] = &["sheet", "plate", "printable_area", "layout_block"];

/// The anchors of a mark with what a choice writes (the offset stays, see `mark.rs`).
const ANCHORS: &[Opt] = &[
    o(
        "sheet",
        r#"{"kind":"sheet","anchor":"bottom_left","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "plate",
        r#"{"kind":"plate","anchor":"bottom_left","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "printable_area",
        r#"{"kind":"printable_area","anchor":"bottom_left","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "layout_block",
        r#"{"kind":"layout_block","anchor":"bottom_left","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "slot",
        r#"{"kind":"slot","at":{"kind":"corner_each"},"offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "signature_spine",
        r#"{"kind":"signature_spine","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "fold_line",
        r#"{"kind":"fold_line","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
    o(
        "cut_line",
        r#"{"kind":"cut_line","offset":{"x":"0mm","y":"0mm"}}"#,
    ),
];

/// The rules of repetition with what a choice writes; the field offers those the anchor allows.
pub const REPEATS: &[Opt] = &[
    o("per_sheet", r#"{"kind":"per_sheet"}"#),
    o("per_side", r#"{"kind":"per_side"}"#),
    o(
        "along_edge",
        r#"{"kind":"along_edge","edge":"bottom","spacing":"50mm"}"#,
    ),
    o("per_slot", r#"{"kind":"per_slot"}"#),
    o("per_signature", r#"{"kind":"per_signature"}"#),
    o("per_fold_line", r#"{"kind":"per_fold_line"}"#),
    o("per_cut_line", r#"{"kind":"per_cut_line"}"#),
];

const EDGES: &[Opt] = &[
    o("top", r#""top""#),
    o("bottom", r#""bottom""#),
    o("left", r#""left""#),
    o("right", r#""right""#),
];

const STYLES: &[Opt] = &[
    o("cross_circle", r#""cross_circle""#),
    o("cross", r#""cross""#),
    o("circle", r#""circle""#),
    o("star", r#""star""#),
];

const ALIGN: &[Opt] = &[
    o("left", r#""left""#),
    o("center", r#""center""#),
    o("right", r#""right""#),
];

const FIT: &[Opt] = &[o("none", r#""none""#), o("shrink", r#""shrink""#)];

const BACK: &[Opt] = &[o("same", r#""same""#), o("mirrored", r#""mirrored""#)];

const GEOMS: &[Opt] = &[
    o("line", r#"{"kind":"line","to":{"x":"20mm","y":"0mm"}}"#),
    o("rect", r#"{"kind":"rect","size":{"w":"10mm","h":"5mm"}}"#),
    o(
        "ellipse",
        r#"{"kind":"ellipse","size":{"w":"10mm","h":"10mm"}}"#,
    ),
    o(
        "strip",
        r#"{"kind":"strip","edge":"bottom","thickness":"3mm"}"#,
    ),
];

const SIDES: &[Opt] = &[
    o("both", r#""both""#),
    o("front", r#""front""#),
    o("back", r#""back""#),
];

const SHEETS: &[Opt] = &[
    o("all", r#""all""#),
    o("first", r#""first""#),
    o("last", r#""last""#),
];

const STACKING: &[Opt] = &[o("above", r#""above""#), o("below", r#""below""#)];

const fn kind_in(kinds: &'static [&'static str]) -> Shown {
    Shown::TagIn("/kind", kinds)
}

/// The fields of a mark (`panels-domain.md` 2.3.2, the content per kind 2.3.3). The pointers
/// are those of the effective definition; `/instance/…` are the fields of the instance.
const MARK: &[Field] = &[
    f("/name", "head", Kind::Text),
    f("/kind/kind", "head", Kind::Info),
    f("/instance/enabled", "head", Kind::Flag),
    f("/instance/def", "head", Kind::Info),
    f("/anchor", "place", Kind::Select(ANCHORS, Match::Tag)),
    f("/anchor/anchor", "place", Kind::Anchor9).when(Shown::TagIn("/anchor", AREA)),
    f("/anchor/at", "place", Kind::SlotAt).when(Shown::Tag("/anchor", "slot")),
    f("/anchor/offset/x", "place", Kind::Length),
    f("/anchor/offset/y", "place", Kind::Length),
    f("/repeat", "place", Kind::Repeat),
    f("/repeat/edge", "place", Kind::Select(EDGES, Match::Plain))
        .when(Shown::Tag("/repeat", "along_edge")),
    f("/repeat/spacing", "place", Kind::Length).when(Shown::Tag("/repeat", "along_edge")),
    f("/rotation", "place", Kind::Rotation { optional: false }),
    f("/rotation_back", "place", Kind::Rotation { optional: true }),
    // The content of each kind.
    f("/kind/length", "content", Kind::Length).when(kind_in(&["crop", "bleed", "fold"])),
    f("/kind/offset", "content", Kind::Length).when(kind_in(&["crop", "bleed"])),
    f("/kind/width", "content", Kind::Length).when(kind_in(&["crop", "bleed", "fold"])),
    f("/kind/dash", "content", Kind::OptionalLength).when(kind_in(&["fold"])),
    f("/kind/w", "content", Kind::Length).when(kind_in(&["collating"])),
    f("/kind/h", "content", Kind::Length).when(kind_in(&["collating"])),
    f("/kind/step", "content", Kind::Length).when(kind_in(&["collating"])),
    f("/kind/text", "content", Kind::Template { optional: true }).when(kind_in(&["collating"])),
    f(
        "/kind/style",
        "content",
        Kind::Segmented(STYLES, Match::Plain),
    )
    .when(kind_in(&["registration"])),
    f("/kind/size", "content", Kind::Length).when(kind_in(&[
        "registration",
        "center_mark",
        "side_lay",
        "gripper",
        "text",
        "numbering",
    ])),
    f("/kind/patches", "content", Kind::Patches).when(kind_in(&["color_bar"])),
    f("/kind/patch_size", "content", Kind::Size).when(kind_in(&["color_bar"])),
    f("/kind/tint_steps", "content", Kind::TintSteps).when(kind_in(&["color_bar"])),
    f("/kind/gray_balance", "content", Kind::Flag).when(kind_in(&["color_bar"])),
    f(
        "/kind/template",
        "content",
        Kind::Template { optional: false },
    )
    .when(kind_in(&["text"])),
    f("/kind/start", "content", Kind::Signed { optional: false }).when(kind_in(&["numbering"])),
    f("/kind/end", "content", Kind::Signed { optional: true }).when(kind_in(&["numbering"])),
    f("/kind/step", "content", Kind::Signed { optional: false }).when(kind_in(&["numbering"])),
    f("/kind/digits", "content", whole(0)).when(kind_in(&["numbering"])),
    f("/kind/prefix", "content", Kind::Text).when(kind_in(&["numbering"])),
    f("/kind/suffix", "content", Kind::Text).when(kind_in(&["numbering"])),
    f("/kind/font", "content", Kind::Font).when(kind_in(&["text", "numbering"])),
    f(
        "/kind/align",
        "content",
        Kind::Segmented(ALIGN, Match::Plain),
    )
    .when(kind_in(&["text"])),
    f(
        "/kind/frame",
        "content",
        Kind::OptionalSize(r#"{"w":"60mm","h":"20mm"}"#),
    )
    .when(kind_in(&["text"])),
    f("/kind/wrap", "content", Kind::Flag).when(kind_in(&["text"])),
    f("/kind/fit", "content", Kind::Segmented(FIT, Match::Plain)).when(kind_in(&["text"])),
    f("/kind/symbology", "content", Kind::Symbology).when(kind_in(&["barcode"])),
    f("/kind/data", "content", Kind::Template { optional: false }).when(kind_in(&["barcode"])),
    f("/kind/size", "content", Kind::Size).when(kind_in(&["barcode"])),
    f("/kind/quiet_zone", "content", Kind::Length).when(kind_in(&["barcode"])),
    f("/kind/geom", "content", Kind::Select(GEOMS, Match::Tag)).when(kind_in(&["shape"])),
    f("/kind/geom/to", "content", Kind::Point).when(Shown::Tag("/kind/geom", "line")),
    f("/kind/geom/size", "content", Kind::Size)
        .when(Shown::TagIn("/kind/geom", &["rect", "ellipse"])),
    f(
        "/kind/geom/edge",
        "content",
        Kind::Select(EDGES, Match::Plain),
    )
    .when(Shown::Tag("/kind/geom", "strip")),
    f("/kind/geom/thickness", "content", Kind::Length).when(Shown::Tag("/kind/geom", "strip")),
    f("/kind/stroke", "content", Kind::OptionalLength).when(kind_in(&["shape"])),
    f("/kind/fill", "content", Kind::Flag).when(kind_in(&["shape"])),
    f("/kind/path", "content", Kind::File { pdf: false }).when(kind_in(&["image"])),
    f("/kind/source", "content", Kind::File { pdf: true }).when(kind_in(&["pdf_mark"])),
    f("/kind/page", "content", whole(1)).when(kind_in(&["pdf_mark"])),
    f("/kind/back", "content", Kind::Segmented(BACK, Match::Plain))
        .when(kind_in(&["image", "pdf_mark"])),
    f("/kind/profile", "content", Kind::Profile).when(kind_in(&["cutter_registration"])),
    f("/color", "color", Kind::MarkColor),
    f("/overprint", "color", Kind::Flag),
    f(
        "/visibility/sides",
        "visibility",
        Kind::Segmented(SIDES, Match::Plain),
    ),
    f(
        "/visibility/sheets",
        "visibility",
        Kind::Segmented(SHEETS, Match::Plain),
    ),
    f("/visibility/parts", "visibility", Kind::Parts),
    f("/visibility/condition", "visibility", Kind::Expression),
    // "Erweitert": a section of its own that starts closed.
    f("/shift/x", "advanced", Kind::Expression),
    f("/shift/y", "advanced", Kind::Expression),
    f("/layer", "advanced", Kind::OptionalText),
    f(
        "/stacking",
        "advanced",
        Kind::Segmented(STACKING, Match::Plain),
    ),
    f("/knockout", "advanced", Kind::OptionalLength),
    f("/instance/piece", "advanced", whole(1)).when(Shown::Pieces),
];

/// The fields of an entity.
#[must_use]
pub fn of(entity: Entity) -> &'static [Field] {
    match entity {
        Entity::Job => JOB,
        Entity::Product => PRODUCT,
        Entity::Part => PART,
        Entity::Page => PAGE,
        Entity::Sheet => SHEET,
        Entity::Slot => SLOT,
        Entity::Override => OVERRIDE,
        Entity::Layout => LAYOUT,
        Entity::Mark => MARK,
    }
}

/// The `kind` of an object value, when it is a tagged one.
fn tag(value: &Value, pointer: &str) -> Option<String> {
    value
        .pointer(pointer)?
        .get("kind")?
        .as_str()
        .map(str::to_owned)
}

/// Whether `field` shows for the object whose JSON is `value`.
#[must_use]
pub fn is_shown(field: &Field, value: &Value) -> bool {
    let binding = tag(value, "/binding");
    let spine = tag(value, "/spine");
    let cover_source = tag(value, "/cover/source");
    let part_cover = matches!(
        value.get("kind").and_then(Value::as_str),
        Some("cover" | "jacket")
    );
    match field.shown {
        Shown::Always => true,
        Shown::Bound => tag(value, "/kind").as_deref() == Some("bound"),
        Shown::Folded => tag(value, "/kind").as_deref() == Some("folded"),
        Shown::SaddleStitch => binding.as_deref() == Some("saddle_stitch"),
        Shown::PerfectBound => binding.as_deref() == Some("perfect_bound"),
        Shown::HoleMargin => matches!(binding.as_deref(), Some("spiral" | "wire_o")),
        Shown::HeadBind => binding.as_deref() == Some("head_bind"),
        Shown::SpineAuto => spine.as_deref() == Some("auto"),
        Shown::SpineFixed => spine.as_deref() == Some("fixed"),
        Shown::Cover => part_cover,
        Shown::CoverSpread => part_cover && cover_source.as_deref() == Some("spread"),
        Shown::TrimCustom => tag(value, "/adjust/trim_source").as_deref() == Some("custom"),
        Shown::PlateOn => value
            .pointer("/sheet/plate")
            .is_some_and(|plate| !plate.is_null()),
        Shown::SheetFromLayout => tag(value, "/sheet/sheet_size").as_deref() == Some("from_layout"),
        Shown::BleedFixed => tag(value, "/bleed/source").as_deref() == Some("fixed"),
        Shown::ContentPage => tag(value, "/content").as_deref() == Some("page"),
        Shown::ContentAssigned => tag(value, "/content").as_deref() == Some("assigned"),
        Shown::Tag(pointer, kind) => tag(value, pointer).as_deref() == Some(kind),
        Shown::TagIn(pointer, kinds) => {
            tag(value, pointer).is_some_and(|own| kinds.contains(&own.as_str()))
        }
        Shown::Pieces => value
            .pointer("/instance/pieces")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        Shown::NotTag(pointer, kinds) => {
            tag(value, pointer).is_some_and(|own| !kinds.contains(&own.as_str()))
        }
        Shown::CoverFlaps => {
            part_cover
                && value
                    .pointer("/cover/flaps")
                    .is_some_and(|flaps| !flaps.is_null())
        }
    }
}

/// Whether `colors` is `{ front, back }` with these numbers.
#[must_use]
pub fn colors_are(colors: &Value, front: u8, back: u8) -> bool {
    colors.get("front").and_then(Value::as_u64) == Some(u64::from(front))
        && colors.get("back").and_then(Value::as_u64) == Some(u64::from(back))
}
