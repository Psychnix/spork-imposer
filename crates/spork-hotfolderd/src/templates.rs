// SPDX-License-Identifier: GPL-3.0-or-later

//! The templates for the checks of spec `hotfolder` 3.3: by asset id from the library or by
//! path, as `spork impose --template` finds them.

use std::fs;
use std::path::Path;

use serde_json::Value;
use spork_automation::config::{TemplateInfo, TemplateParam, TemplateParamKind};
use spork_geom::Length;
use spork_library::Library;
use spork_model::library::{JobTemplate, ParamKind, TemplateParameter};
use spork_model::{AssetId, load_template};

/// A bound as the template gives it: lengths as text with unit or as a number in pt.
fn bound(kind: ParamKind, value: Option<&Value>) -> Option<f64> {
    match (kind, value?) {
        (ParamKind::Length, Value::String(text)) => Length::parse(text).ok().map(Length::to_pt),
        (_, value) => value.as_f64(),
    }
}

fn choice_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// A choice that is a size (`{"w": …, "h": …}`), in pt.
fn choice_size(value: &Value) -> Option<[f64; 2]> {
    let side = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .and_then(|text| Length::parse(text).ok())
            .map(Length::to_pt)
    };
    Some([side("w")?, side("h")?])
}

fn parameter(parameter: &TemplateParameter) -> TemplateParam {
    let kind = match parameter.kind {
        ParamKind::Length => TemplateParamKind::Length,
        ParamKind::Number => TemplateParamKind::Number,
        ParamKind::Integer => TemplateParamKind::Integer,
        ParamKind::Text | ParamKind::Asset => TemplateParamKind::Text,
        ParamKind::Bool => TemplateParamKind::Bool,
        ParamKind::Choice => TemplateParamKind::Choice {
            values: parameter.choices.iter().map(choice_text).collect(),
            sizes: parameter.choices.iter().filter_map(choice_size).collect(),
        },
    };
    TemplateParam {
        name: parameter.name.clone(),
        kind,
        min: bound(parameter.kind, parameter.min.as_ref()),
        max: bound(parameter.kind, parameter.max.as_ref()),
    }
}

/// What the checks use of a template.
#[must_use]
pub fn template_info(template: &JobTemplate) -> TemplateInfo {
    TemplateInfo {
        parameters: template.parameters.iter().map(parameter).collect(),
    }
}

/// The template for an asset id or a path; `None` if there is none or it cannot be read.
pub(crate) fn lookup(library: &Library, reference: &str) -> Option<TemplateInfo> {
    let as_path = Path::new(reference);
    let is_path = as_path.is_file()
        || reference.ends_with(".spork-template")
        || reference.contains(['/', '\\']);
    if is_path {
        let text = fs::read_to_string(as_path).ok()?;
        return load_template(&text)
            .ok()
            .map(|loaded| template_info(&loaded.doc));
    }
    let id = AssetId::new(reference).ok()?;
    library.template(&id).map(|t| template_info(t.doc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use spork_library::LibraryDirs;

    #[test]
    fn built_in_templates_are_found_with_their_parameters() {
        let library = Library::load(&LibraryDirs::default());
        let info = lookup(&library, "template.flat-nup").expect("built-in template");
        assert!(!info.parameters.is_empty());
        assert!(lookup(&library, "template.does-not-exist").is_none());
        assert!(lookup(&library, "missing/x.spork-template").is_none());
    }

    #[test]
    fn length_bounds_are_points() {
        let value = serde_json::json!("10mm");
        let pt = bound(ParamKind::Length, Some(&value)).expect("length");
        assert!((pt - 28.346_456_692_913_385).abs() < 1e-9);
        assert_eq!(
            bound(ParamKind::Length, Some(&serde_json::json!(12))),
            Some(12.0)
        );
        assert_eq!(bound(ParamKind::Number, None), None);
    }
}
