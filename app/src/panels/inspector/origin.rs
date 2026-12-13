// SPDX-License-Identifier: GPL-3.0-or-later

//! Where the value of a field of a job, a product or a part comes from (`panels-core.md` 5.2):
//! `✎` set by hand over the automatic value, `ƒ` computed, `⬡` equal to a preset and `↳`
//! inherited. The first rule that applies wins; without one the column stays empty. What a click
//! on `✎` sends is part of the answer.

use serde_json::Value;
use spork_geom::{Length, Size};

use super::fields::Entity;

/// What a click on `✎` sets, and what the tooltip names as the target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reset {
    /// The pointer that is written, inside the object of the field.
    pub pointer: &'static str,
    /// The JSON that is written.
    pub json: &'static str,
    /// What the value goes back to, for the tooltip.
    pub goal: Goal,
}

impl Reset {
    /// The value to write.
    #[must_use]
    pub fn value(&self) -> Value {
        serde_json::from_str(self.json).unwrap_or(Value::Null)
    }
}

/// The value a reset goes back to, named in the tooltip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goal {
    /// Computed by the program.
    Automatic,
    /// Taken from the trim boxes of the pages.
    FromPages,
}

/// What the program computed, for `ƒ`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Computed {
    /// The spine width from the leaves and the paper (`signature_plan.spines[].computed`).
    SpineWidth(Option<Length>),
    /// The finished size of the first page of the product (L8).
    FinishedSize(Option<Size<Length>>),
}

/// The origin of one field.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    /// Nothing to say.
    None,
    /// `✎`: set by hand; a click resets.
    Manual(Reset),
    /// `ƒ`: computed.
    Computed(Computed),
    /// `⬡`: the value of a library asset of that name.
    Preset {
        /// The name of the asset.
        name: String,
    },
    /// `↳`: from the layout of that name.
    FromLayout {
        /// The name of the layout.
        name: String,
    },
}

/// What the rules need besides the value of the field.
#[derive(Clone, Debug, Default)]
pub struct Extra {
    /// The spine width the program computed for the product, from the papers (what `ƒ` shows).
    pub spine: Option<Length>,
    /// The spine width the cover is built with: the computed one plus the allowance, or the
    /// fixed one. A spine that goes to "fixed" keeps this one.
    pub spine_width: Option<Length>,
    /// The finished size of the first page of the product.
    pub size_from_pages: Option<Size<Length>>,
    /// The size is not known yet: the first page or its analysis is still on its way.
    pub size_pending: bool,
    /// The name of the fold scheme the product points to, when the library knows it.
    pub fold_name: Option<String>,
    /// The first layout of the part: its name, and the paper of its sheet.
    pub layout_of_part: Option<LayoutPaper>,
}

/// A layout that holds a part, and the paper of its sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutPaper {
    /// The name of the layout.
    pub name: String,
    /// The id of the paper in `/sheet/paper`.
    pub paper: Option<String>,
}

fn kind_of<'a>(value: &'a Value, pointer: &str) -> Option<&'a str> {
    value.pointer(pointer)?.get("kind")?.as_str()
}

/// The origin of the field at `pointer` of an object of `entity` whose JSON is `value`.
#[must_use]
pub fn source(entity: Entity, pointer: &str, value: &Value, extra: &Extra) -> Source {
    match (entity, pointer) {
        (Entity::Product, "/spine") => match kind_of(value, "/spine") {
            Some("fixed") => Source::Manual(Reset {
                pointer: "/spine",
                json: r#"{"kind":"auto","allowance":"0mm"}"#,
                goal: Goal::Automatic,
            }),
            Some("auto") => Source::Computed(Computed::SpineWidth(extra.spine)),
            _ => Source::None,
        },
        (Entity::Product, "/finished_size") => match kind_of(value, "/finished_size") {
            Some("fixed") => Source::Manual(Reset {
                pointer: "/finished_size",
                json: r#"{"kind":"from_pages"}"#,
                goal: Goal::FromPages,
            }),
            Some("from_pages") => Source::Computed(Computed::FinishedSize(extra.size_from_pages)),
            _ => Source::None,
        },
        (Entity::Product, "/kind/fold") => extra
            .fold_name
            .clone()
            .map_or(Source::None, |name| Source::Preset { name }),
        (Entity::Part, "/paper") if value.get("paper").is_none_or(Value::is_null) => extra
            .layout_of_part
            .as_ref()
            .map_or(Source::None, |layout| Source::FromLayout {
                name: layout.name.clone(),
            }),
        _ => Source::None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_fixed_spine_is_manual_and_goes_back_to_auto_with_no_allowance() {
        let value = json!({ "spine": { "kind": "fixed", "width": "5mm" } });
        let Source::Manual(reset) = source(Entity::Product, "/spine", &value, &Extra::default())
        else {
            panic!("not manual");
        };
        assert_eq!(reset.value(), json!({ "kind": "auto", "allowance": "0mm" }));
        assert_eq!(reset.goal, Goal::Automatic);
    }

    #[test]
    fn an_automatic_spine_is_computed_and_names_the_width() {
        let value = json!({ "spine": { "kind": "auto", "allowance": "0mm" } });
        let extra = Extra {
            spine: Some(Length::mm(7.0)),
            ..Extra::default()
        };
        assert_eq!(
            source(Entity::Product, "/spine", &value, &extra),
            Source::Computed(Computed::SpineWidth(Some(Length::mm(7.0))))
        );
    }

    #[test]
    fn a_fixed_finished_size_is_manual_and_goes_back_to_the_pages() {
        let value =
            json!({ "finished_size": { "kind": "fixed", "size": { "w": "1mm", "h": "1mm" } } });
        let Source::Manual(reset) =
            source(Entity::Product, "/finished_size", &value, &Extra::default())
        else {
            panic!("not manual");
        };
        assert_eq!(reset.value(), json!({ "kind": "from_pages" }));
        assert_eq!(reset.goal, Goal::FromPages);
    }

    #[test]
    fn a_size_from_the_pages_is_computed() {
        let value = json!({ "finished_size": { "kind": "from_pages" } });
        let size = Size::new(Length::mm(148.0), Length::mm(210.0));
        let extra = Extra {
            size_from_pages: Some(size),
            ..Extra::default()
        };
        assert_eq!(
            source(Entity::Product, "/finished_size", &value, &extra),
            Source::Computed(Computed::FinishedSize(Some(size)))
        );
    }

    #[test]
    fn a_fold_scheme_the_library_knows_is_a_preset() {
        let value = json!({ "kind": { "kind": "folded", "fold": "fold.roll-6" } });
        let extra = Extra {
            fold_name: Some("Roll fold 6".to_owned()),
            ..Extra::default()
        };
        assert_eq!(
            source(Entity::Product, "/kind/fold", &value, &extra),
            Source::Preset {
                name: "Roll fold 6".to_owned()
            }
        );
        assert_eq!(
            source(Entity::Product, "/kind/fold", &value, &Extra::default()),
            Source::None
        );
    }

    #[test]
    fn the_paper_of_a_part_without_one_comes_from_the_layout_that_holds_it() {
        let extra = Extra {
            layout_of_part: Some(LayoutPaper {
                name: "Layout A".to_owned(),
                paper: Some("paper.coated-135".to_owned()),
            }),
            ..Extra::default()
        };
        let none = json!({ "paper": null });
        assert_eq!(
            source(Entity::Part, "/paper", &none, &extra),
            Source::FromLayout {
                name: "Layout A".to_owned()
            }
        );
        let absent = json!({});
        assert!(matches!(
            source(Entity::Part, "/paper", &absent, &extra),
            Source::FromLayout { .. }
        ));
        let own = json!({ "paper": "paper.coated-135" });
        assert_eq!(source(Entity::Part, "/paper", &own, &extra), Source::None);
    }

    #[test]
    fn other_fields_have_no_origin() {
        let value = json!({ "name": "x" });
        assert_eq!(
            source(Entity::Product, "/name", &value, &Extra::default()),
            Source::None
        );
        assert_eq!(
            source(Entity::Job, "/meta/name", &value, &Extra::default()),
            Source::None
        );
    }
}
