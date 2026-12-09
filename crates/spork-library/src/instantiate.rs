// SPDX-License-Identifier: GPL-3.0-or-later

//! Instantiating a job template (spec `cli` 5): copy the job of the template, give every
//! entity a new id, set the parameters and distribute the incoming files and pages to the
//! parts.
//!
//! Parameters write their value into the fields they are bound to. A binding names an entity
//! of the template and a JSON pointer inside it (like `Command::SetProperty` of the session).
//! `spork-session` depends on this crate, so the pointer write is implemented here on the
//! serialized job: set the value, read the job back and validate it. All bindings are applied
//! to the serialized copy, which is read back once, so a failing binding leaves nothing half
//! done.

use std::collections::{BTreeMap, BTreeSet};
use std::str::FromStr;

use serde_json::{Number, Value};
use spork_geom::{Length, Size, formats};
use spork_model::common::EntityPath;
use spork_model::job::{LogicalPage, PageAdjust, PageKind, SourceKind, SourceStatus};
use spork_model::library::{InputMatcher, ParamKind, TemplateParameter};
use spork_model::{
    AssetId, AssetKind, AssetRef, IdGen, Job, JobTemplate, PageId, PartId, Severity, SourceDoc,
    SourceId,
};
use uuid::Uuid;

use crate::Library;

/// An incoming file, analysed by the caller.
#[derive(Clone, Debug, PartialEq)]
pub struct InputFile {
    /// File name with extension, for file name patterns.
    pub name: String,
    /// Path stored in the source of the job.
    pub path: String,
    /// PDF or image.
    pub kind: SourceKind,
    /// SHA-256 of the file, lowercase hex.
    pub sha256: String,
    /// Size of the file in bytes.
    pub size: u64,
    /// Modification time, seconds since 1970.
    pub mtime: Option<i64>,
    /// Trimmed size of each page, in order.
    pub pages: Vec<Size<Length>>,
}

/// Why a template could not be instantiated.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TemplateError {
    /// A value was given for a parameter the template does not have.
    #[error("unknown parameter `{0}`")]
    UnknownParameter(String),
    /// The value cannot be read as the kind of the parameter.
    #[error("parameter `{parameter}`: cannot read `{value}` as {expected}")]
    InvalidValue {
        /// Parameter name.
        parameter: String,
        /// The text given.
        value: String,
        /// What was expected, e.g. "a length such as 3mm".
        expected: &'static str,
    },
    /// A number or length outside its limits.
    #[error("parameter `{parameter}`: {value} is outside the limits {limits}")]
    OutOfRange {
        /// Parameter name.
        parameter: String,
        /// The text given.
        value: String,
        /// The limits as text.
        limits: String,
    },
    /// The value is none of the choices.
    #[error("parameter `{parameter}`: `{value}` is none of the choices {choices}")]
    NotAChoice {
        /// Parameter name.
        parameter: String,
        /// The text given.
        value: String,
        /// The choices as text.
        choices: String,
    },
    /// An asset id that the library does not have.
    #[error("parameter `{parameter}`: the library has no asset `{id}`")]
    UnknownAsset {
        /// Parameter name.
        parameter: String,
        /// The id given.
        id: String,
    },
    /// The template itself is wrong.
    #[error("parameter `{parameter}` of the template: {message}")]
    BadTemplate {
        /// Parameter name.
        parameter: String,
        /// What is wrong.
        message: String,
    },
    /// A binding could not be written.
    #[error("parameter `{parameter}`: cannot set {pointer}: {message}")]
    Binding {
        /// Parameter name.
        parameter: String,
        /// The pointer of the binding.
        pointer: String,
        /// What went wrong.
        message: String,
    },
    /// The template has no part for the incoming pages.
    #[error("the template has no part that could take the input pages")]
    NoPart,
    /// The finished job has errors.
    #[error("the job made from the template is invalid: {0}")]
    Invalid(String),
}

/// Why a pointer could not be written.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PointerError(pub String);

/// Makes a job from `template`.
///
/// * every id of the job gets a new value from `ids`, in the order of the old ids, so the same
///   template and `ids` give the same job;
/// * `values` (parameter name to text) override the defaults of the parameters; a parameter
///   without a value takes its default. Every value is checked by the kind of its parameter
///   (limits, choices, `library` for asset ids) and written into all its bindings;
/// * `inputs` become sources and pages. Pages go to the part of the first input rule they
///   match, otherwise to the first part of the template.
///
/// # Errors
/// An unknown parameter, a value that does not fit, a binding that cannot be written, or a
/// result that fails validation.
pub fn instantiate(
    template: &JobTemplate,
    values: &BTreeMap<String, String>,
    inputs: &[InputFile],
    ids: &mut dyn IdGen,
    library: &Library,
) -> Result<Job, TemplateError> {
    for name in values.keys() {
        if !template.parameters.iter().any(|p| &p.name == name) {
            return Err(TemplateError::UnknownParameter(name.clone()));
        }
    }
    // The values first: nothing is written when one is wrong.
    let mut chosen: Vec<(&TemplateParameter, Value)> = Vec::new();
    for parameter in &template.parameters {
        let raw = values
            .get(&parameter.name)
            .cloned()
            .unwrap_or_else(|| raw_of(&parameter.default));
        let value = if values.contains_key(&parameter.name) {
            parse_value(parameter, &raw, library)?
        } else {
            parse_value(parameter, &raw, library).map_err(|e| TemplateError::BadTemplate {
                parameter: parameter.name.clone(),
                message: format!("default: {e}"),
            })?
        };
        chosen.push((parameter, value));
    }

    let mut doc =
        serde_json::to_value(&template.job).map_err(|e| TemplateError::Invalid(e.to_string()))?;
    let map = new_ids(&doc, ids);
    rename(&mut doc, &map);

    for (parameter, value) in &chosen {
        for binding in &parameter.bindings {
            let fail = |message: String| TemplateError::Binding {
                parameter: parameter.name.clone(),
                pointer: binding.pointer.clone(),
                message,
            };
            let target = renamed_target(&binding.target, &map);
            let node = locate(&mut doc, &target)
                .ok_or_else(|| fail("the entity does not exist in the template".to_owned()))?;
            set_at(node, &binding.pointer, value.clone()).map_err(|e| fail(e.0))?;
        }
    }
    let mut job: Job =
        serde_json::from_value(doc).map_err(|e| TemplateError::Invalid(e.to_string()))?;

    add_inputs(template, &mut job, inputs, &map, ids)?;

    let errors: Vec<String> = spork_model::validate(&job)
        .into_iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| i.code.to_string())
        .collect();
    if !errors.is_empty() {
        return Err(TemplateError::Invalid(errors.join(", ")));
    }
    Ok(job)
}

/// Sets the field at the JSON pointer `pointer` of `job`, like `--set` without a template.
/// The pointer must lead to a field the job has (or can have: optional fields that are not
/// written yet); the result must still be a valid job.
///
/// # Errors
/// A pointer that does not exist, an id, or a value the field cannot take.
pub fn set_pointer(job: &mut Job, pointer: &str, value: Value) -> Result<(), PointerError> {
    if pointer.is_empty() {
        return Err(PointerError("the pointer must name a field".to_owned()));
    }
    if tokens(pointer)?
        .first()
        .is_some_and(|t| t == "id" || t == "schema_version")
    {
        return Err(PointerError(format!("{pointer} cannot be changed")));
    }
    let mut doc = serde_json::to_value(&*job).map_err(|e| PointerError(e.to_string()))?;
    set_at(&mut doc, pointer, value)?;
    *job = serde_json::from_value(doc).map_err(|e| {
        PointerError(format!(
            "{pointer}: not a field of the job or wrong value: {e}"
        ))
    })?;
    Ok(())
}

/// A size from a standard format name (`A5`, `SRA3`) or measures (`148x210mm`,
/// `148mm x 210mm`).
#[must_use]
pub fn parse_size(text: &str) -> Option<Size<Length>> {
    let text = text.trim();
    if let Some(format) = formats::catalog().get(text) {
        return Some(format.size());
    }
    let (w, h) = text.split_once(['x', 'X', '×'])?;
    let h = Length::parse(h.trim()).ok()?;
    let w = Length::parse_input(w, spork_geom::DecimalStyle::Point, Some(h.unit())).ok()?;
    Some(Size::new(w, h))
}

// ---------------------------------------------------------------------------------------------
// Values

/// The text a JSON default stands for.
fn raw_of(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

fn limit_length(parameter: &str, value: &Value, what: &str) -> Result<f64, TemplateError> {
    let bad = |message: &str| TemplateError::BadTemplate {
        parameter: parameter.to_owned(),
        message: format!("{what}: {message}"),
    };
    match value {
        Value::String(s) => Length::parse(s)
            .map(Length::to_pt)
            .map_err(|e| bad(&e.to_string())),
        Value::Number(n) => n.as_f64().ok_or_else(|| bad("not a number")),
        _ => Err(bad("not a length")),
    }
}

fn limit_number(parameter: &str, value: &Value, what: &str) -> Result<f64, TemplateError> {
    value.as_f64().ok_or_else(|| TemplateError::BadTemplate {
        parameter: parameter.to_owned(),
        message: format!("{what}: not a number"),
    })
}

fn parse_bool(text: &str) -> Option<bool> {
    match text.trim().to_lowercase().as_str() {
        "true" | "ja" | "1" | "yes" | "on" => Some(true),
        "false" | "nein" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn number_value(x: f64) -> Value {
    if x.fract() == 0.0 && x.abs() < 9.0e15 {
        // Integral values stay integers so that they fit whole-number fields as well.
        Value::from(x as i64)
    } else {
        Number::from_f64(x).map_or(Value::Null, Value::Number)
    }
}

fn parse_value(
    parameter: &TemplateParameter,
    raw: &str,
    library: &Library,
) -> Result<Value, TemplateError> {
    let name = &parameter.name;
    let invalid = |expected: &'static str| TemplateError::InvalidValue {
        parameter: name.clone(),
        value: raw.to_owned(),
        expected,
    };
    let out_of_range = |min: Option<String>, max: Option<String>| TemplateError::OutOfRange {
        parameter: name.clone(),
        value: raw.to_owned(),
        limits: format!(
            "{} to {}",
            min.unwrap_or_else(|| "-".to_owned()),
            max.unwrap_or_else(|| "-".to_owned())
        ),
    };
    match parameter.kind {
        ParamKind::Length => {
            let length = Length::parse(raw).map_err(|_| invalid("a length such as 3mm"))?;
            let pt = length.to_pt();
            let min = parameter
                .min
                .as_ref()
                .map(|v| limit_length(name, v, "min"))
                .transpose()?;
            let max = parameter
                .max
                .as_ref()
                .map(|v| limit_length(name, v, "max"))
                .transpose()?;
            let eps = 1e-6;
            if min.is_some_and(|m| pt < m - eps) || max.is_some_and(|m| pt > m + eps) {
                return Err(out_of_range(
                    parameter.min.as_ref().map(raw_of),
                    parameter.max.as_ref().map(raw_of),
                ));
            }
            serde_json::to_value(length).map_err(|_| invalid("a length such as 3mm"))
        }
        ParamKind::Number | ParamKind::Integer => {
            let integer = parameter.kind == ParamKind::Integer;
            let expected = if integer {
                "a whole number"
            } else {
                "a number"
            };
            let x: f64 = if integer {
                i64::from_str(raw.trim()).map_err(|_| invalid(expected))? as f64
            } else {
                let x = f64::from_str(raw.trim()).map_err(|_| invalid(expected))?;
                if !x.is_finite() {
                    return Err(invalid(expected));
                }
                x
            };
            let min = parameter
                .min
                .as_ref()
                .map(|v| limit_number(name, v, "min"))
                .transpose()?;
            let max = parameter
                .max
                .as_ref()
                .map(|v| limit_number(name, v, "max"))
                .transpose()?;
            if min.is_some_and(|m| x < m) || max.is_some_and(|m| x > m) {
                return Err(out_of_range(
                    parameter.min.as_ref().map(raw_of),
                    parameter.max.as_ref().map(raw_of),
                ));
            }
            Ok(number_value(x))
        }
        ParamKind::Text => Ok(Value::String(raw.to_owned())),
        ParamKind::Bool => parse_bool(raw)
            .map(Value::Bool)
            .ok_or_else(|| invalid("true, false, ja, nein, 1 or 0")),
        ParamKind::Choice => {
            let chosen = parameter.choices.iter().find(|c| choice_matches(c, raw));
            chosen.cloned().ok_or_else(|| TemplateError::NotAChoice {
                parameter: name.clone(),
                value: raw.to_owned(),
                choices: parameter
                    .choices
                    .iter()
                    .map(describe_choice)
                    .collect::<Vec<_>>()
                    .join(", "),
            })
        }
        ParamKind::Asset => {
            let id = AssetId::new(raw.trim()).map_err(|_| invalid("a library asset id"))?;
            let wanted = wanted_kind(parameter);
            let exists = match wanted {
                Some(kind) => library.get(&AssetRef::new(kind, id.clone())).is_some(),
                None => [
                    AssetKind::Press,
                    AssetKind::Paper,
                    AssetKind::SheetFormat,
                    AssetKind::FoldScheme,
                    AssetKind::MarkDef,
                    AssetKind::MarkSet,
                    AssetKind::OutputProfile,
                ]
                .into_iter()
                .any(|kind| library.get(&AssetRef::new(kind, id.clone())).is_some()),
            };
            if !exists {
                return Err(TemplateError::UnknownAsset {
                    parameter: name.clone(),
                    id: id.to_string(),
                });
            }
            Ok(Value::String(id.to_string()))
        }
    }
}

/// The kind of library asset a parameter takes, from the fields it is bound to.
fn wanted_kind(parameter: &TemplateParameter) -> Option<AssetKind> {
    let mut kinds = parameter.bindings.iter().filter_map(|b| {
        let last = tokens(&b.pointer).ok()?;
        let key = last
            .iter()
            .rev()
            .find(|t| t.parse::<usize>().is_err() && *t != "-")?;
        match key.as_str() {
            "mark_sets" => Some(AssetKind::MarkSet),
            "press" => Some(AssetKind::Press),
            "paper" => Some(AssetKind::Paper),
            "profile" => Some(AssetKind::OutputProfile),
            "scheme" | "fold" | "schemes" => Some(AssetKind::FoldScheme),
            _ => None,
        }
    });
    kinds.next()
}

fn choice_matches(choice: &Value, raw: &str) -> bool {
    let raw = raw.trim();
    match choice {
        Value::String(s) => s == raw,
        Value::Object(map) => {
            if serde_json::from_str::<Value>(raw).is_ok_and(|v| v.as_object() == Some(map)) {
                return true;
            }
            let (Some(w), Some(h)) = (
                map.get("w")
                    .and_then(Value::as_str)
                    .and_then(|s| Length::parse(s).ok()),
                map.get("h")
                    .and_then(Value::as_str)
                    .and_then(|s| Length::parse(s).ok()),
            ) else {
                return false;
            };
            parse_size(raw).is_some_and(|s| {
                (s.w.to_pt() - w.to_pt()).abs() < 1e-3 && (s.h.to_pt() - h.to_pt()).abs() < 1e-3
            })
        }
        other => {
            // Numbers and booleans are written as JSON; `raw` is already trimmed JSON text.
            serde_json::from_str::<Value>(raw).is_ok_and(|parsed| &parsed == other)
        }
    }
}

/// A choice as short text: sizes as `148mm x 210mm`, the rest as JSON or plain text.
#[must_use]
pub fn describe_choice(choice: &Value) -> String {
    if let Value::Object(map) = choice
        && let (Some(w), Some(h)) = (
            map.get("w").and_then(Value::as_str),
            map.get("h").and_then(Value::as_str),
        )
        && map.len() == 2
    {
        return format!("{w} x {h}");
    }
    raw_of(choice)
}

// ---------------------------------------------------------------------------------------------
// Ids

/// The new id of every UUID in the document, in the order of the old ones.
fn new_ids(doc: &Value, ids: &mut dyn IdGen) -> BTreeMap<String, String> {
    let mut found = BTreeSet::new();
    collect_ids(doc, &mut found);
    found
        .into_iter()
        .map(|old| (old, ids.next_uuid().to_string()))
        .collect()
}

fn is_id(text: &str) -> bool {
    text.len() == 36 && Uuid::parse_str(text).is_ok_and(|u| u.hyphenated().to_string() == text)
}

fn collect_ids(value: &Value, out: &mut BTreeSet<String>) {
    match value {
        Value::String(s) if is_id(s) => {
            out.insert(s.clone());
        }
        Value::Array(items) => items.iter().for_each(|v| collect_ids(v, out)),
        Value::Object(map) => map.values().for_each(|v| collect_ids(v, out)),
        _ => {}
    }
}

fn rename(value: &mut Value, map: &BTreeMap<String, String>) {
    match value {
        Value::String(s) => {
            if let Some(new) = map.get(s.as_str()) {
                s.clone_from(new);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|v| rename(v, map)),
        Value::Object(fields) => fields.values_mut().for_each(|v| rename(v, map)),
        _ => {}
    }
}

fn renamed_target(target: &EntityPath, map: &BTreeMap<String, String>) -> EntityPath {
    let mut json = serde_json::to_value(target).unwrap_or(Value::Null);
    rename(&mut json, map);
    serde_json::from_value(json).unwrap_or_else(|_| target.clone())
}

// ---------------------------------------------------------------------------------------------
// Pointers

fn tokens(pointer: &str) -> Result<Vec<String>, PointerError> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let rest = pointer
        .strip_prefix('/')
        .ok_or_else(|| PointerError(format!("pointer {pointer:?} must start with '/'")))?;
    Ok(rest
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect())
}

fn index(token: &str) -> Option<usize> {
    if token.is_empty() || (token.len() > 1 && token.starts_with('0')) {
        return None;
    }
    token.parse().ok()
}

/// Sets the value at `pointer` inside `doc`. The parent must exist. In objects a missing key
/// is added; in arrays the index must exist, or be `-` to append.
fn set_at(doc: &mut Value, pointer: &str, value: Value) -> Result<(), PointerError> {
    let tokens = tokens(pointer)?;
    let Some((last, parents)) = tokens.split_last() else {
        *doc = value;
        return Ok(());
    };
    let mut node = doc;
    for (depth, token) in parents.iter().enumerate() {
        node = match node {
            Value::Object(map) => map.get_mut(token),
            Value::Array(items) => index(token).and_then(|i| items.get_mut(i)),
            _ => None,
        }
        .ok_or_else(|| {
            let path: Vec<&str> = parents[..=depth].iter().map(String::as_str).collect();
            PointerError(format!("/{} does not exist", path.join("/")))
        })?;
    }
    match node {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            if last == "-" {
                items.push(value);
                return Ok(());
            }
            let slot = index(last)
                .and_then(|i| items.get_mut(i))
                .ok_or_else(|| PointerError(format!("index {last} is out of range")))?;
            *slot = value;
            Ok(())
        }
        _ => Err(PointerError(format!(
            "{pointer} has no parent object or array"
        ))),
    }
}

/// The part of the serialized job an entity path names.
fn locate<'a>(doc: &'a mut Value, target: &EntityPath) -> Option<&'a mut Value> {
    fn by_id<'a>(list: &'a mut Value, id: &str) -> Option<&'a mut Value> {
        list.as_array_mut()?
            .iter_mut()
            .find(|e| e.get("id").and_then(Value::as_str) == Some(id))
    }
    match target {
        EntityPath::Job => Some(doc),
        EntityPath::Source { id } => by_id(doc.get_mut("sources")?, &id.to_string()),
        EntityPath::Page { id } => by_id(doc.get_mut("pages")?, &id.to_string()),
        EntityPath::Product { id } => by_id(doc.get_mut("products")?, &id.to_string()),
        EntityPath::Part { id } => {
            let id = id.to_string();
            doc.get_mut("products")?
                .as_array_mut()?
                .iter_mut()
                .find_map(|p| by_id(p.get_mut("parts")?, &id))
        }
        EntityPath::Layout { id } => by_id(doc.get_mut("layouts")?, &id.to_string()),
        EntityPath::Mark { layout, id } => {
            let layout = by_id(doc.get_mut("layouts")?, &layout.to_string())?;
            by_id(layout.get_mut("marks")?, &id.to_string())
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Inputs

fn pattern_matches(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let n: Vec<char> = name.to_ascii_lowercase().chars().collect();
    fn go(p: &[char], n: &[char]) -> bool {
        match p.split_first() {
            None => n.is_empty(),
            Some((&'*', rest)) => (0..=n.len()).any(|skip| go(rest, &n[skip..])),
            Some((&'?', rest)) => !n.is_empty() && go(rest, &n[1..]),
            Some((c, rest)) => n.first() == Some(c) && go(rest, &n[1..]),
        }
    }
    go(&p, &n)
}

fn add_inputs(
    template: &JobTemplate,
    job: &mut Job,
    inputs: &[InputFile],
    map: &BTreeMap<String, String>,
    ids: &mut dyn IdGen,
) -> Result<(), TemplateError> {
    if inputs.is_empty() {
        return Ok(());
    }
    let first_part = job
        .products
        .iter()
        .flat_map(|p| p.parts.iter())
        .map(|p| p.id)
        .next()
        .ok_or(TemplateError::NoPart)?;
    let renamed_part = |old: PartId| -> PartId {
        map.get(&old.to_string())
            .and_then(|s| Uuid::parse_str(s).ok())
            .map_or(old, PartId)
    };
    let rules: Vec<(PartId, &InputMatcher, Option<Vec<u32>>)> = template
        .input_mapping
        .rules
        .iter()
        .map(|r| {
            let total = u32::try_from(inputs.iter().map(|f| f.pages.len()).sum::<usize>())
                .unwrap_or(u32::MAX);
            let selected = match &r.matcher {
                InputMatcher::PageRange { range } => range.resolve(total).ok(),
                _ => None,
            };
            (renamed_part(r.part), &r.matcher, selected)
        })
        .collect();

    let mut target: BTreeMap<PartId, Vec<PageId>> = BTreeMap::new();
    let mut number = 0u32;
    for file in inputs {
        let source = SourceId(ids.next_uuid());
        job.sources.push_back(SourceDoc {
            id: source,
            kind: file.kind,
            path_abs: file.path.clone(),
            path_rel: None,
            sha256: file.sha256.clone(),
            size: file.size,
            mtime: file.mtime,
            page_count: u32::try_from(file.pages.len()).unwrap_or(u32::MAX),
            fallback_dpi: None,
            password: None,
            color_info_cache_key: None,
            status: SourceStatus::Ok,
        });
        for (page_index, size) in file.pages.iter().enumerate() {
            number += 1;
            let page = PageId(ids.next_uuid());
            job.pages.push_back(LogicalPage {
                id: page,
                kind: PageKind::Content {
                    source,
                    page_index: u32::try_from(page_index).unwrap_or(u32::MAX),
                },
                label: None,
                adjust: PageAdjust::default(),
            });
            let part = rules
                .iter()
                .find(|(_, matcher, selected)| match matcher {
                    InputMatcher::FilePattern { pattern } => pattern_matches(pattern, &file.name),
                    InputMatcher::PageRange { .. } => {
                        selected.as_ref().is_some_and(|s| s.contains(&number))
                    }
                    InputMatcher::PageSize {
                        size: wanted,
                        tolerance,
                    } => {
                        let tol = tolerance.to_pt();
                        let close =
                            |a: Length, b: Length| (a.to_pt() - b.to_pt()).abs() <= tol + 1e-6;
                        (close(wanted.w, size.w) && close(wanted.h, size.h))
                            || (close(wanted.w, size.h) && close(wanted.h, size.w))
                    }
                })
                .map_or(first_part, |(part, _, _)| *part);
            target.entry(part).or_default().push(page);
        }
    }
    for product in &mut job.products {
        for part in &mut product.parts {
            if let Some(pages) = target.remove(&part.id) {
                for page in pages {
                    part.pages.push_back(page);
                }
            }
        }
    }
    if target.is_empty() {
        Ok(())
    } else {
        Err(TemplateError::NoPart)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use spork_expr::PageRange;
    use spork_model::SeededIdGen;
    use spork_model::common::PropertyPath;
    use spork_model::job::{Product, ProductKind, ProductPart, SizeSpec};
    use spork_model::library::{InputMapping, InputRule, TemplateParameter};
    use spork_model::{JobId, ProductId};

    use super::*;

    fn id(n: u128) -> Uuid {
        Uuid::from_u128(n)
    }

    /// A template with a flat product of two parts and one layout.
    fn template(parameters: Vec<TemplateParameter>) -> JobTemplate {
        let mut job = Job::new(JobId(id(1)));
        let mut product = Product::new(ProductId(id(2)), "Flyer", ProductKind::Flat);
        for (n, name) in [(3u128, "Vorne"), (4, "Hinten")] {
            product
                .parts
                .push_back(ProductPart::new(PartId(id(n)), name, Default::default()));
        }
        job.products.push_back(product);
        JobTemplate {
            schema_version: 1,
            id: AssetId::new("template.test").unwrap(),
            name: "Test".into(),
            job,
            parameters,
            input_mapping: InputMapping::default(),
            auto_layout: false,
            preview_png: None,
        }
    }

    fn param(name: &str, kind: ParamKind, default: Value, pointer: &str) -> TemplateParameter {
        TemplateParameter {
            name: name.into(),
            label: name.into(),
            kind,
            default,
            min: None,
            max: None,
            choices: Vec::new(),
            bindings: vec![PropertyPath {
                target: EntityPath::Job,
                pointer: pointer.into(),
            }],
        }
    }

    fn run(t: &JobTemplate, values: &[(&str, &str)]) -> Result<Job, TemplateError> {
        let values = values
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        instantiate(
            t,
            &values,
            &[],
            &mut SeededIdGen::new("template.test", b"x"),
            &Library::builtin(),
        )
    }

    #[test]
    fn ids_are_new_and_repeat() {
        let t = template(vec![]);
        let a = run(&t, &[]).unwrap();
        let b = run(&t, &[]).unwrap();
        assert_eq!(a, b);
        assert_ne!(a.id, t.job.id);
        assert_ne!(a.products[0].id, t.job.products[0].id);
        assert_ne!(a.products[0].parts[0].id, a.products[0].parts[1].id);
    }

    #[test]
    fn lengths_numbers_text_and_bools() {
        let mut length = param("rand", ParamKind::Length, json!("3mm"), "/meta/notes");
        length.min = Some(json!("1mm"));
        length.max = Some(json!("5mm"));
        let mut number = param("zahl", ParamKind::Number, json!(2), "/quantity");
        number.bindings[0].target = EntityPath::Product {
            id: ProductId(id(2)),
        };
        number.min = Some(json!(1));
        number.max = Some(json!(3));
        let text = param("text", ParamKind::Text, json!("a"), "/meta/name");
        let flag = param("an", ParamKind::Bool, json!(false), "/output/marks_layer");
        let t = template(vec![length, number, text, flag]);

        let job = run(&t, &[]).unwrap();
        assert_eq!(job.meta.notes, "3mm");
        assert_eq!(job.meta.name, "a");
        assert!(!job.output.marks_layer);

        let job = run(&t, &[("rand", "0.125in"), ("text", "Neu"), ("an", "ja")]).unwrap();
        assert_eq!(job.meta.notes, "0.125in");
        assert_eq!(job.meta.name, "Neu");
        assert!(job.output.marks_layer);
        for yes in ["true", "TRUE", "ja", "1"] {
            assert!(run(&t, &[("an", yes)]).unwrap().output.marks_layer, "{yes}");
        }
        for no in ["false", "nein", "0"] {
            assert!(!run(&t, &[("an", no)]).unwrap().output.marks_layer, "{no}");
        }
        assert!(matches!(
            run(&t, &[("an", "vielleicht")]),
            Err(TemplateError::InvalidValue { .. })
        ));
        assert!(matches!(
            run(&t, &[("rand", "9mm")]),
            Err(TemplateError::OutOfRange { .. })
        ));
        assert!(matches!(
            run(&t, &[("rand", "0.5mm")]),
            Err(TemplateError::OutOfRange { .. })
        ));
        assert!(matches!(
            run(&t, &[("rand", "drei")]),
            Err(TemplateError::InvalidValue { .. })
        ));
        assert_eq!(run(&t, &[]).unwrap().products[0].quantity, Some(2));
        assert_eq!(
            run(&t, &[("zahl", "3")]).unwrap().products[0].quantity,
            Some(3)
        );
        assert!(matches!(
            run(&t, &[("zahl", "3.5")]),
            Err(TemplateError::OutOfRange { .. })
        ));
        assert!(matches!(
            run(&t, &[("zahl", "x")]),
            Err(TemplateError::InvalidValue { .. })
        ));
    }

    #[test]
    fn integers_choices_and_assets() {
        let mut quantity = param("auflage", ParamKind::Integer, json!(500), "/quantity");
        quantity.bindings[0].target = EntityPath::Product {
            id: ProductId(id(2)),
        };
        quantity.min = Some(json!(1));
        quantity.max = Some(json!(100_000));
        let mut split = param(
            "teilung",
            ParamKind::Choice,
            json!("single"),
            "/output/split",
        );
        split.choices = vec![json!("single"), json!("per_sheet")];
        let marks = param(
            "marken",
            ParamKind::Asset,
            json!("markset.standard"),
            "/mark_sets/-",
        );
        let t = template(vec![quantity, split, marks]);

        let job = run(&t, &[("teilung", "per_sheet"), ("auflage", "2500")]).unwrap();
        assert_eq!(job.output.split, spork_model::output::SplitMode::PerSheet);
        assert_eq!(job.products[0].quantity, Some(2500));
        assert_eq!(
            job.mark_sets,
            vec![AssetId::new("markset.standard").unwrap()]
        );
        assert_eq!(run(&t, &[]).unwrap().products[0].quantity, Some(500));
        assert!(matches!(
            run(&t, &[("teilung", "per_side_x")]),
            Err(TemplateError::NotAChoice { .. })
        ));
        assert!(matches!(
            run(&t, &[("marken", "markset.gibt-es-nicht")]),
            Err(TemplateError::UnknownAsset { .. })
        ));
        assert!(matches!(
            run(&t, &[("marken", "Kein Id!")]),
            Err(TemplateError::InvalidValue { .. })
        ));
        for bad in ["2.5", "x", ""] {
            assert!(
                matches!(
                    run(&t, &[("auflage", bad)]),
                    Err(TemplateError::InvalidValue { .. })
                ),
                "{bad}"
            );
        }
        for bad in ["0", "100001"] {
            assert!(
                matches!(
                    run(&t, &[("auflage", bad)]),
                    Err(TemplateError::OutOfRange { .. })
                ),
                "{bad}"
            );
        }
    }

    #[test]
    fn size_choices_take_names_and_measures() {
        let mut finished = param(
            "format",
            ParamKind::Choice,
            json!({"w":"148mm","h":"210mm"}),
            "/size",
        );
        finished.bindings[0].target = EntityPath::Product {
            id: ProductId(id(2)),
        };
        finished.bindings[0].pointer = "/finished_size/size".into();
        finished.choices = vec![
            json!({"w": "148mm", "h": "210mm"}),
            json!({"w": "105mm", "h": "148mm"}),
        ];
        let mut t = template(vec![finished]);
        t.job.products[0].finished_size = SizeSpec::Fixed {
            size: Size::new(Length::mm(1.0), Length::mm(1.0)),
        };
        let size_of = |job: &Job| match job.products[0].finished_size {
            SizeSpec::Fixed { size } => (size.w.to_pt().round(), size.h.to_pt().round()),
            SizeSpec::FromPages => panic!("fixed size expected"),
        };
        assert_eq!(size_of(&run(&t, &[]).unwrap()), (420.0, 595.0));
        for same in [
            "A6",
            "105x148mm",
            "105mm x 148mm",
            r#"{"w":"105mm","h":"148mm"}"#,
        ] {
            assert_eq!(
                size_of(&run(&t, &[("format", same)]).unwrap()),
                (298.0, 420.0),
                "{same}"
            );
        }
        assert!(matches!(
            run(&t, &[("format", "A4")]),
            Err(TemplateError::NotAChoice { .. })
        ));
        assert_eq!(parse_size("A5").unwrap().w.to_pt().round(), 420.0);
        assert!(parse_size("148x").is_none());
        assert_eq!(describe_choice(&json!({"w":"1mm","h":"2mm"})), "1mm x 2mm");
    }

    #[test]
    fn errors_name_the_parameter() {
        let t = template(vec![param("a", ParamKind::Text, json!("x"), "/meta/name")]);
        assert_eq!(
            run(&t, &[("b", "1")]),
            Err(TemplateError::UnknownParameter("b".into()))
        );
        // A binding to a field the job does not have.
        let t = template(vec![param(
            "a",
            ParamKind::Text,
            json!("x"),
            "/nirgends/hin",
        )]);
        let Err(TemplateError::Binding { parameter, .. }) = run(&t, &[]) else {
            panic!("binding error expected");
        };
        assert_eq!(parameter, "a");
        // A binding to an entity that the template lacks.
        let mut lost = param("a", ParamKind::Text, json!("x"), "/name");
        lost.bindings[0].target = EntityPath::Product {
            id: ProductId(id(99)),
        };
        assert!(matches!(
            run(&template(vec![lost]), &[]),
            Err(TemplateError::Binding { .. })
        ));
        // A value of the wrong type for the field.
        let t = template(vec![param(
            "a",
            ParamKind::Text,
            json!("x"),
            "/output/split",
        )]);
        assert!(matches!(run(&t, &[]), Err(TemplateError::Invalid(_))));
        // A bad default is the template's fault.
        let t = template(vec![param(
            "a",
            ParamKind::Bool,
            json!("kaputt"),
            "/output/marks_layer",
        )]);
        assert!(matches!(
            run(&t, &[]),
            Err(TemplateError::BadTemplate { .. })
        ));
    }

    #[test]
    fn bindings_follow_the_new_ids() {
        let mut p = param("name", ParamKind::Text, json!("Prospekt"), "/name");
        p.bindings = vec![
            PropertyPath {
                target: EntityPath::Product {
                    id: ProductId(id(2)),
                },
                pointer: "/name".into(),
            },
            PropertyPath {
                target: EntityPath::Part { id: PartId(id(4)) },
                pointer: "/name".into(),
            },
        ];
        let job = run(&template(vec![p]), &[("name", "Heft")]).unwrap();
        assert_eq!(job.products[0].name, "Heft");
        assert_eq!(job.products[0].parts[1].name, "Heft");
        assert_eq!(job.products[0].parts[0].name, "Vorne");
    }

    fn input(name: &str, pages: &[(f64, f64)]) -> InputFile {
        InputFile {
            name: name.into(),
            path: format!("/in/{name}"),
            kind: SourceKind::Pdf,
            sha256: "0".repeat(64),
            size: 1,
            mtime: None,
            pages: pages
                .iter()
                .map(|&(w, h)| Size::new(Length::mm(w), Length::mm(h)))
                .collect(),
        }
    }

    fn pages_of(job: &Job, part: usize) -> Vec<(String, u32)> {
        job.products[0].parts[part]
            .pages
            .iter()
            .map(|id| match &job.page(*id).unwrap().kind {
                PageKind::Content { source, page_index } => {
                    (job.source(*source).unwrap().path_abs.clone(), *page_index)
                }
                _ => panic!("content page expected"),
            })
            .collect()
    }

    #[test]
    fn inputs_go_to_the_first_part_without_rules() {
        let t = template(vec![]);
        let files = [
            input("a.pdf", &[(148.0, 210.0); 2]),
            input("b.pdf", &[(148.0, 210.0)]),
        ];
        let job = instantiate(
            &t,
            &BTreeMap::new(),
            &files,
            &mut SeededIdGen::new("t", b""),
            &Library::builtin(),
        )
        .unwrap();
        assert_eq!(job.sources.len(), 2);
        assert_eq!(job.pages.len(), 3);
        assert_eq!(pages_of(&job, 0).len(), 3);
        assert!(pages_of(&job, 1).is_empty());
    }

    #[test]
    fn input_rules_match_files_ranges_and_sizes() {
        let mut t = template(vec![]);
        let second = PartId(id(4));
        let rule = |matcher| InputRule {
            part: second,
            matcher,
        };
        t.input_mapping.rules = vec![
            rule(InputMatcher::FilePattern {
                pattern: "*_UMSCHLAG.pdf".into(),
            }),
            rule(InputMatcher::PageSize {
                size: Size::new(Length::mm(297.0), Length::mm(210.0)),
                tolerance: Length::mm(1.0),
            }),
            rule(InputMatcher::PageRange {
                range: PageRange::parse("n").unwrap(),
            }),
        ];
        let files = [
            input(
                "buch.pdf",
                &[
                    (148.0, 210.0),
                    (148.0, 210.0),
                    (210.0, 297.0),
                    (148.0, 210.0),
                ],
            ),
            input("heft_umschlag.pdf", &[(148.0, 210.0)]),
        ];
        let job = instantiate(
            &t,
            &BTreeMap::new(),
            &files,
            &mut SeededIdGen::new("t", b""),
            &Library::builtin(),
        )
        .unwrap();
        // Page 3 is A4 portrait: it matches the landscape A4 size rotated. The last page of all
        // pages and the whole cover file go to the second part.
        let first = pages_of(&job, 0);
        let second = pages_of(&job, 1);
        assert_eq!(
            first,
            [
                ("/in/buch.pdf".to_owned(), 0),
                ("/in/buch.pdf".to_owned(), 1),
                ("/in/buch.pdf".to_owned(), 3)
            ]
        );
        assert_eq!(
            second,
            [
                ("/in/buch.pdf".to_owned(), 2),
                ("/in/heft_umschlag.pdf".to_owned(), 0)
            ]
        );
    }

    #[test]
    fn patterns_ignore_case_and_know_wildcards() {
        assert!(pattern_matches("*_cover.pdf", "Buch_COVER.PDF"));
        assert!(pattern_matches("a?c*", "abcdef"));
        assert!(!pattern_matches("a?c", "ac"));
        assert!(!pattern_matches("*.pdf", "x.png"));
    }

    #[test]
    fn set_pointer_writes_fields_and_refuses_unknown_ones() {
        let mut job = Job::new(JobId(id(1)));
        set_pointer(&mut job, "/output/split", json!("per_sheet")).unwrap();
        assert_eq!(job.output.split, spork_model::output::SplitMode::PerSheet);
        set_pointer(&mut job, "/output/on_conflict", json!("number")).unwrap();
        assert!(set_pointer(&mut job, "/output/nope", json!(1)).is_err());
        assert!(set_pointer(&mut job, "/nope/deeper", json!(1)).is_err());
        assert!(set_pointer(&mut job, "/output/split", json!("zerrissen")).is_err());
        assert!(set_pointer(&mut job, "/id", json!("x")).is_err());
        assert!(set_pointer(&mut job, "output", json!(1)).is_err());
        assert_eq!(job.output.split, spork_model::output::SplitMode::PerSheet);
    }
}
