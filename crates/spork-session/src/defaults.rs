// SPDX-License-Identifier: GPL-3.0-or-later

//! What new things start from. The marks (`docs/specs/ui/panels-domain.md` 2.4.1): the kinds that
//! have a mark in the library point to it, the others get a definition inside the job. The
//! canvas tools and the panels add marks the same way, so the definitions live here. Layouts,
//! parts and products (`docs/specs/ui/panels-core.md` 5.5) are in [`layouts`].

use serde_json::json;
use spork_expr::Template;
use spork_model::AssetId;
use spork_model::marks::{MarkDef, MarkDefRef, MarkKind};

mod layouts;

pub use layouts::{LayoutDefaults, LayoutKind, layout, part, part_name_key, product};

/// A kind of mark that can be added without a file: image, PDF and cutter marks need a choice
/// first and are not listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Art {
    /// Crop marks.
    Crop,
    /// Bleed marks.
    Bleed,
    /// Fold marks.
    Fold,
    /// Collating marks.
    Collating,
    /// Registration marks (a pair: left and right).
    Registration,
    /// Centre marks.
    Center,
    /// Side lay marks.
    SideLay,
    /// Gripper marks.
    Gripper,
    /// The colour bar.
    ColorBar,
    /// The line with the job data.
    SheetInfo,
    /// A text.
    Text,
    /// A numbering.
    Numbering,
    /// A barcode or QR code.
    Barcode,
    /// A line, rectangle or ellipse.
    Shape,
}

impl Art {
    /// All kinds in the order of the menu.
    pub const ALL: [Self; 14] = [
        Self::Crop,
        Self::Bleed,
        Self::Fold,
        Self::Collating,
        Self::Registration,
        Self::Center,
        Self::SideLay,
        Self::Gripper,
        Self::ColorBar,
        Self::SheetInfo,
        Self::Text,
        Self::Numbering,
        Self::Barcode,
        Self::Shape,
    ];

    /// The id the commands (`marks.add.<id>`) and the texts (`mark-kind-<id>`) use.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Crop => "crop",
            Self::Bleed => "bleed",
            Self::Fold => "fold",
            Self::Collating => "collating",
            Self::Registration => "registration",
            Self::Center => "center",
            Self::SideLay => "side_lay",
            Self::Gripper => "gripper",
            Self::ColorBar => "color_bar",
            Self::SheetInfo => "sheet_info",
            Self::Text => "text",
            Self::Numbering => "numbering",
            Self::Barcode => "barcode",
            Self::Shape => "shape",
        }
    }

    /// The kind with this id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|art| art.id() == id)
    }

    /// The marks of the library the kind stands for; empty for the kinds with a definition of
    /// their own.
    fn library(self) -> &'static [&'static str] {
        match self {
            Self::Crop => &["mark.crop"],
            Self::Bleed => &["mark.bleed"],
            Self::Fold => &["mark.fold"],
            Self::Collating => &["mark.collating"],
            Self::Registration => &["mark.registration-left", "mark.registration-right"],
            Self::Center => &["mark.center"],
            Self::SideLay => &["mark.side-lay"],
            Self::Gripper => &["mark.gripper"],
            Self::ColorBar => &["mark.color-bar"],
            Self::SheetInfo => &["mark.info-text"],
            Self::Text | Self::Numbering | Self::Barcode | Self::Shape => &[],
        }
    }

    /// Whether the definition counts once per slot: its anchor is a point of the slot.
    #[must_use]
    pub fn per_slot(self) -> bool {
        self == Self::Numbering
    }

    /// Whether a mark of this kind can hang on a box of the sheet (paper, plate, printable
    /// area, block), which is all a click on the sheet can give it. The others hang on
    /// something else, and the engine reports a mark on a box as invalid: the corners of a slot
    /// (crop, bleed), a fold line (fold), the spine of a signature (collating) or the counter
    /// of a slot (numbering). They are added from the panel with their own anchor.
    #[must_use]
    pub fn on_a_box(self) -> bool {
        !matches!(
            self,
            Self::Crop | Self::Bleed | Self::Fold | Self::Collating | Self::Numbering
        )
    }
}

/// The definitions a new instance of `art` starts from, one per instance: two for the
/// registration marks, one for every other kind.
#[must_use]
pub fn marks(art: Art) -> Vec<MarkDefRef> {
    let library = art.library();
    if library.is_empty() {
        return vec![inline(art)];
    }
    library
        .iter()
        .filter_map(|id| AssetId::new(*id).ok())
        .map(|id| MarkDefRef::Library { id })
        .collect()
}

/// The first definition of `art` (`defaults::mark(kind)` of the spec).
#[must_use]
pub fn mark(art: Art) -> MarkDefRef {
    marks(art).into_iter().next().unwrap_or_else(|| inline(art))
}

/// A text mark with `template` in `size_pt` points; `None` when the template does not parse.
#[must_use]
pub fn text(template: &str, size_pt: f64) -> Option<MarkDefRef> {
    Template::parse(template).ok()?;
    let MarkDefRef::Inline { mut def } = inline(Art::Text) else {
        return None;
    };
    if let MarkKind::Text {
        template: t,
        size: s,
        ..
    } = &mut def.kind
    {
        *t = Template::parse(template).ok()?;
        *s = spork_geom::Length::pt(size_pt);
    }
    Some(MarkDefRef::Inline { def })
}

/// A kind of mark that needs a file first: the system dialog asks for it before the mark is
/// made (`panels-domain.md` 2.4.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FileArt {
    /// A raster image.
    Image,
    /// A page of a PDF file.
    Pdf,
}

impl FileArt {
    /// The id the commands (`marks.add.<id>`) and the texts (`mark-kind-<id>`) use.
    #[must_use]
    pub fn id(self) -> &'static str {
        match self {
            Self::Image => "image",
            Self::Pdf => "pdf",
        }
    }

    /// The kind with this id.
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        [Self::Image, Self::Pdf]
            .into_iter()
            .find(|art| art.id() == id)
    }
}

/// An image or PDF mark of `path`, in the top right corner of the printable area. A PDF mark
/// shows page 1; both show the same on the back.
#[must_use]
pub fn file_mark(art: FileArt, path: &str) -> MarkDefRef {
    let kind = match art {
        FileArt::Image => json!({ "kind": "image", "path": path, "back": "same" }),
        FileArt::Pdf => json!({ "kind": "pdf_mark", "source": path, "page": 1, "back": "same" }),
    };
    let anchor = json!({
        "kind": "printable_area", "anchor": "top_right",
        "offset": { "x": "5mm", "y": "5mm" },
    });
    let mut value = shared(art.id(), false, &kind, &anchor);
    value["color"] = json!({ "kind": "registration" });
    definition(art.id(), value)
}

/// A mark for the registration marks of a cutting system: the generic profile of the library, in
/// the middle of the sheet.
#[must_use]
pub fn cutter_registration() -> MarkDefRef {
    let kind = json!({ "kind": "cutter_registration", "profile": "markset.cutter.generic" });
    let anchor = json!({
        "kind": "sheet", "anchor": "center",
        "offset": { "x": "0mm", "y": "0mm" },
    });
    let mut value = shared("cutter_registration", false, &kind, &anchor);
    value["color"] = json!({ "kind": "registration" });
    definition("cutter_registration", value)
}

fn definition(id: &str, value: serde_json::Value) -> MarkDefRef {
    match serde_json::from_value::<MarkDef>(value) {
        Ok(def) => MarkDefRef::Inline { def: Box::new(def) },
        // The values are fixed; the tests keep them valid.
        Err(error) => unreachable!("default mark of {id}: {error}"),
    }
}

/// The shared members of the definitions inside the job.
fn shared(
    id: &str,
    per_slot: bool,
    kind: &serde_json::Value,
    anchor: &serde_json::Value,
) -> serde_json::Value {
    json!({
        "id": format!("inline.{id}"),
        "name": format!("mark-kind-{id}"),
        "kind": kind,
        "anchor": anchor,
        "repeat": { "kind": if per_slot { "per_slot" } else { "per_side" } },
        "visibility": { "sides": "both", "sheets": "all", "parts": [] },
        "rotation": 0,
        "stacking": "above",
        "overprint": false,
    })
}

/// The shared members of the definitions inside the job.
fn base(art: Art, kind: &serde_json::Value, anchor: &serde_json::Value) -> serde_json::Value {
    shared(art.id(), art.per_slot(), kind, anchor)
}

fn inline(art: Art) -> MarkDefRef {
    let corner = |anchor: &str, mm: &str| {
        json!({
            "kind": "printable_area",
            "anchor": anchor,
            "offset": { "x": mm, "y": mm },
        })
    };
    let registration = json!({ "kind": "registration" });
    let black = json!({ "kind": "process", "c": 0, "m": 0, "y": 0, "k": 1 });
    let (kind, anchor, color) = match art {
        Art::Numbering => (
            json!({
                "kind": "numbering", "start": 1, "step": 1, "digits": 4,
                "prefix": "", "suffix": "", "font": "Inter", "size": "10pt",
            }),
            json!({
                "kind": "slot",
                "at": { "kind": "point", "anchor": "top_right" },
                "offset": { "x": "3mm", "y": "3mm" },
            }),
            black,
        ),
        Art::Barcode => (
            json!({
                "kind": "barcode", "symbology": { "kind": "qr" }, "data": "{job.number}",
                "size": { "w": "15mm", "h": "15mm" }, "quiet_zone": "1mm",
            }),
            corner("bottom_right", "5mm"),
            black,
        ),
        Art::Shape => (
            json!({
                "kind": "shape",
                "geom": { "kind": "rect", "size": { "w": "10mm", "h": "10mm" } },
                "stroke": "0.25pt", "fill": false,
            }),
            json!({
                "kind": "printable_area", "anchor": "center",
                "offset": { "x": "0mm", "y": "0mm" },
            }),
            registration,
        ),
        _ => (
            json!({
                "kind": "text", "template": "{job.name}", "font": "Inter", "size": "8pt",
                "align": "left", "wrap": false, "fit": "none",
            }),
            corner("top_left", "5mm"),
            registration,
        ),
    };
    let mut value = base(art, &kind, &anchor);
    value["color"] = color;
    definition(art.id(), value)
}

#[cfg(test)]
mod tests {
    use super::*;

    use spork_library::Library;
    use spork_model::library::{Asset, AssetKind, AssetRef};

    #[test]
    fn every_default_parses_and_names_its_kind() {
        for art in Art::ALL {
            let all = marks(art);
            assert_eq!(all.len(), if art == Art::Registration { 2 } else { 1 });
            assert_eq!(Art::from_id(art.id()), Some(art));
            for def in all {
                // The definition survives the trip through the wire format.
                let value = serde_json::to_value(&def).unwrap();
                assert_eq!(serde_json::from_value::<MarkDefRef>(value).unwrap(), def);
            }
        }
    }

    #[test]
    fn library_marks_exist_in_the_library() {
        let library = Library::builtin();
        for art in Art::ALL {
            for def in marks(art) {
                if let MarkDefRef::Library { id } = def {
                    let found = library
                        .get(&AssetRef::new(AssetKind::MarkDef, id.clone()))
                        .is_some();
                    assert!(found, "{} is not in the library", id.as_str());
                }
            }
        }
    }

    #[test]
    fn the_inline_marks_follow_the_spec() {
        let MarkDefRef::Inline { def } = mark(Art::Text) else {
            panic!("text is inline");
        };
        assert_eq!(def.id.as_str(), "inline.text");
        assert_eq!(def.name, "mark-kind-text");
        match &def.kind {
            MarkKind::Text { template, size, .. } => {
                assert_eq!(template.source(), "{job.name}");
                assert_eq!(size.to_pt(), 8.0);
            }
            other => panic!("{other:?}"),
        }
        let MarkDefRef::Inline { def } = mark(Art::Numbering) else {
            panic!("numbering is inline");
        };
        assert!(matches!(
            def.repeat,
            spork_model::marks::RepeatRule::PerSlot
        ));
    }

    #[test]
    fn the_kinds_on_a_box_are_those_whose_definition_hangs_on_one() {
        use spork_model::marks::MarkAnchor;
        let library = Library::builtin();
        for art in Art::ALL {
            for def in marks(art) {
                let anchor = match def {
                    MarkDefRef::Inline { def } => def.anchor,
                    MarkDefRef::Library { id } => {
                        let found = library.get(&AssetRef::new(AssetKind::MarkDef, id.clone()));
                        let Some(Asset::MarkDef(def)) = found else {
                            panic!("{} is a mark of the library", id.as_str());
                        };
                        def.anchor
                    }
                };
                let boxed = matches!(
                    anchor,
                    MarkAnchor::Sheet(_)
                        | MarkAnchor::Plate(_)
                        | MarkAnchor::PrintableArea(_)
                        | MarkAnchor::LayoutBlock(_)
                );
                assert_eq!(art.on_a_box(), boxed, "{}", art.id());
            }
        }
    }

    #[test]
    fn a_text_with_a_broken_template_is_not_made() {
        assert!(text("{job.name", 8.0).is_none());
        let Some(MarkDefRef::Inline { def }) = text("Proof {sheet.index}", 11.0) else {
            panic!("the template is valid");
        };
        match def.kind {
            MarkKind::Text { template, size, .. } => {
                assert_eq!(template.source(), "Proof {sheet.index}");
                assert_eq!(size.to_pt(), 11.0);
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_marks_that_need_a_file_follow_the_spec() {
        let MarkDefRef::Inline { def } = file_mark(FileArt::Image, "/logos/a.png") else {
            panic!("inline");
        };
        assert_eq!(def.id.as_str(), "inline.image");
        assert_eq!(def.name, "mark-kind-image");
        match &def.kind {
            MarkKind::Image { path, back } => {
                assert_eq!(path, "/logos/a.png");
                assert_eq!(*back, spork_model::marks::BackMode::Same);
            }
            other => panic!("{other:?}"),
        }
        let MarkDefRef::Inline { def } = file_mark(FileArt::Pdf, "/logos/a.pdf") else {
            panic!("inline");
        };
        match &def.kind {
            MarkKind::PdfMark { source, page, .. } => {
                assert_eq!((source.as_str(), *page), ("/logos/a.pdf", 1));
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(FileArt::from_id("pdf"), Some(FileArt::Pdf));
        assert_eq!(FileArt::from_id("text"), None);
        let MarkDefRef::Inline { def } = cutter_registration() else {
            panic!("inline");
        };
        assert!(matches!(
            &def.kind,
            MarkKind::CutterRegistration { profile } if profile.as_str() == "markset.cutter.generic"
        ));
        assert!(matches!(
            def.anchor,
            spork_model::marks::MarkAnchor::Sheet(_)
        ));
    }

    #[test]
    fn the_cutter_profile_of_the_default_is_in_the_library() {
        let reference = AssetRef::new(
            AssetKind::MarkSet,
            AssetId::new("markset.cutter.generic").unwrap(),
        );
        assert!(Library::builtin().get(&reference).is_some());
    }
}
