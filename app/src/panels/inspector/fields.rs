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
            Entity::Sheet => "layout",
            Entity::Slot | Entity::Override => "slot",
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
