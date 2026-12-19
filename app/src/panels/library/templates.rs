// SPDX-License-Identifier: GPL-3.0-or-later

//! The template gallery and the template parameters without drawing (`panels-core.md` 7.4 and
//! 7.5): the form a template asks for, the values it sends, the id a new template gets, the
//! parameter a shared field of the inspector becomes, and the table of the parameters on the
//! page "Vorlage speichern".

use std::collections::BTreeMap;

use serde_json::Value;
use spork_geom::Length;
use spork_model::library::{ParamKind, TemplateParameter};
use spork_model::{AssetId, EntityPath, PropertyPath};

/// The longest id of an asset (`^[a-z0-9][a-z0-9._-]{0,127}$`).
const ID_MAX: usize = 128;
/// The start of the id of a new template.
const ID_PREFIX: &str = "template.";

/// What a value of the form holds as it is typed.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    /// Text (lengths, numbers, text, asset ids).
    Text(String),
    /// A switch.
    Switch(bool),
    /// The chosen entry of `choices`.
    Choice(usize),
}

/// One value the template asks for.
#[derive(Clone, Debug, PartialEq)]
pub struct FormField {
    /// The name of the parameter.
    pub name: String,
    /// What the field is called.
    pub label: String,
    /// The kind of value.
    pub kind: ParamKind,
    /// What is typed.
    pub input: Input,
    /// The entries of a choice as the session reads them.
    pub choices: Vec<Value>,
    /// The lowest value of a number or length.
    pub min: Option<Value>,
    /// The highest value of a number or length.
    pub max: Option<Value>,
}

/// Why a value cannot be sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// A length such as `3mm` is needed.
    Length,
    /// A number is needed.
    Number,
    /// A whole number is needed.
    Integer,
    /// The value is below the lowest one.
    Below(String),
    /// The value is above the highest one.
    Above(String),
    /// The value is not one of the choices.
    Choice,
    /// The name of a parameter must start with a letter and hold only `a-z`, `0-9` and `_`.
    Name,
    /// Two parameters have the same name.
    Twice,
    /// A parameter has no field to write to.
    Unbound,
}

impl Invalid {
    /// The Fluent key of the reason.
    #[must_use]
    pub fn key(&self) -> &'static str {
        match self {
            Invalid::Length => "template-invalid-length",
            Invalid::Number => "template-invalid-number",
            Invalid::Integer => "template-invalid-integer",
            Invalid::Below(_) => "template-invalid-below",
            Invalid::Above(_) => "template-invalid-above",
            Invalid::Choice => "template-invalid-choice",
            Invalid::Name => "template-invalid-name",
            Invalid::Twice => "template-invalid-twice",
            Invalid::Unbound => "template-invalid-unbound",
        }
    }

    /// The limit a value crossed, for the text of the reason.
    #[must_use]
    pub fn limit(&self) -> &str {
        match self {
            Invalid::Below(limit) | Invalid::Above(limit) => limit,
            _ => "",
        }
    }
}

/// A value as the session reads it from the command line: text as it is, anything else as JSON.
#[must_use]
pub fn raw(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// A choice as the session reads it: a text as it is, anything else as JSON (`null` too).
#[must_use]
pub fn choice_raw(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// What a choice is called in a list: the `kind` of an object, else the value.
#[must_use]
pub fn choice_text(value: &Value) -> String {
    value
        .get("kind")
        .and_then(Value::as_str)
        .map_or_else(|| raw(value), str::to_owned)
}

/// The entry of `choices` that `value` is: the same value, else the one of the same `kind`.
fn choice_of(choices: &[Value], value: &Value) -> Option<usize> {
    choices.iter().position(|c| c == value).or_else(|| {
        let kind = value.get("kind")?;
        choices.iter().position(|c| c.get("kind") == Some(kind))
    })
}

/// The form of a template: one field for each parameter, holding its default.
#[must_use]
pub fn form(parameters: &[TemplateParameter]) -> Vec<FormField> {
    parameters
        .iter()
        .map(|p| {
            let input = match p.kind {
                ParamKind::Bool => Input::Switch(p.default.as_bool().unwrap_or(false)),
                ParamKind::Choice => Input::Choice(choice_of(&p.choices, &p.default).unwrap_or(0)),
                _ => Input::Text(raw(&p.default)),
            };
            FormField {
                name: p.name.clone(),
                label: p.label.clone(),
                kind: p.kind,
                input,
                choices: p.choices.clone(),
                min: p.min.clone(),
                max: p.max.clone(),
            }
        })
        .collect()
}

/// A number as typed: a decimal comma counts as a point.
fn number_text(text: &str) -> String {
    text.trim().replace(',', ".")
}

/// The points of a length limit, if it is one.
fn length_pt(value: &Value) -> Option<f64> {
    match value {
        Value::String(s) => Length::parse(s).ok().map(Length::to_pt),
        Value::Number(n) => n.as_f64(),
        _ => None,
    }
}

/// Whether `x` lies between the limits; the reason when it does not.
fn within(
    x: f64,
    min: Option<&Value>,
    max: Option<&Value>,
    of: fn(&Value) -> Option<f64>,
) -> Result<(), Invalid> {
    let eps = 1e-6;
    if let Some(min) = min
        && of(min).is_some_and(|m| x < m - eps)
    {
        return Err(Invalid::Below(raw(min)));
    }
    if let Some(max) = max
        && of(max).is_some_and(|m| x > m + eps)
    {
        return Err(Invalid::Above(raw(max)));
    }
    Ok(())
}

/// The text a typed value is sent as, checked against its kind and limits.
///
/// # Errors
///
/// Why the value cannot be sent.
pub fn checked(
    kind: ParamKind,
    text: &str,
    min: Option<&Value>,
    max: Option<&Value>,
) -> Result<String, Invalid> {
    match kind {
        ParamKind::Length => {
            let text = number_text(text);
            let length = Length::parse(&text).map_err(|_| Invalid::Length)?;
            within(length.to_pt(), min, max, length_pt)?;
            Ok(text)
        }
        ParamKind::Number => {
            let text = number_text(text);
            let x: f64 = text.parse().map_err(|_| Invalid::Number)?;
            if !x.is_finite() {
                return Err(Invalid::Number);
            }
            within(x, min, max, Value::as_f64)?;
            Ok(text)
        }
        ParamKind::Integer => {
            let text = text.trim().to_owned();
            let x: i64 = text.parse().map_err(|_| Invalid::Integer)?;
            within(x as f64, min, max, Value::as_f64)?;
            Ok(text)
        }
        ParamKind::Asset => Ok(text.trim().to_owned()),
        ParamKind::Text | ParamKind::Bool | ParamKind::Choice => Ok(text.to_owned()),
    }
}

/// The values of the form as `new_from_template` and `instantiate_template` take them: name →
/// value as text.
///
/// # Errors
///
/// The name of the first field that cannot be sent, with the reason.
pub fn values(form: &[FormField]) -> Result<BTreeMap<String, String>, (String, Invalid)> {
    let mut out = BTreeMap::new();
    for field in form {
        let text = match &field.input {
            Input::Switch(on) => on.to_string(),
            Input::Choice(at) => field
                .choices
                .get(*at)
                .map(choice_raw)
                .ok_or_else(|| (field.name.clone(), Invalid::Choice))?,
            Input::Text(text) => checked(field.kind, text, field.min.as_ref(), field.max.as_ref())
                .map_err(|why| (field.name.clone(), why))?,
        };
        out.insert(field.name.clone(), text);
    }
    Ok(out)
}

/// The name of a job as a part of an id: small letters, digits and `-`.
#[must_use]
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars().flat_map(char::to_lowercase) {
        let piece = match c {
            'ä' => "ae",
            'ö' => "oe",
            'ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                out.push(c);
                continue;
            }
            _ => "-",
        };
        if piece == "-" {
            if !out.is_empty() && !out.ends_with('-') {
                out.push('-');
            }
        } else {
            out.push_str(piece);
        }
    }
    out.truncate(ID_MAX - ID_PREFIX.len());
    out.trim_end_matches('-').to_owned()
}

/// The id a template saved from a job is offered: `template.<name of the job as slug>`.
#[must_use]
/// A new number for an action of the gallery or the page "Vorlage speichern": both put their
/// answers in one map, so they draw from one counter (from 1).
pub fn ticket() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Whether the field at `path` can be bound by a template parameter: a saved template has no
/// sources and no pages, so a binding to one of them would find nothing when it is used; and the
/// manual change of a slot (`/override/<slot>/…`) is a path of the inspector, not of the model.
pub fn kept_in_template(path: &PropertyPath) -> bool {
    !matches!(
        path.target,
        EntityPath::Source { .. } | EntityPath::Page { .. }
    ) && path.pointer != "/override"
        && !path.pointer.starts_with("/override/")
}

pub fn template_id(job_name: &str) -> String {
    let slug = slug(job_name);
    let slug = if slug.is_empty() { "job" } else { &slug };
    format!("{ID_PREFIX}{slug}")
}

/// Whether `id` can name a template (`^[a-z0-9][a-z0-9._-]{0,127}$`).
#[must_use]
pub fn valid_id(id: &str) -> bool {
    AssetId::new(id).is_ok()
}

/// Whether `name` can name a parameter (`^[a-z][a-z0-9_]*$`).
#[must_use]
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A field of the inspector that is shared as a parameter.
#[derive(Clone, Debug, PartialEq)]
pub struct Shared {
    /// The field.
    pub path: PropertyPath,
    /// Its label.
    pub label: String,
    /// The kind of its value.
    pub kind: ParamKind,
    /// Its value now.
    pub value: Value,
    /// The entries of a choice.
    pub choices: Vec<Value>,
}

/// The name a shared field gets: the last segment of its pointer as a name, with a number when a
/// parameter has it already.
#[must_use]
pub fn name_for(existing: &[TemplateParameter], pointer: &str) -> String {
    let segment = pointer
        .rsplit('/')
        .find(|s| s.chars().any(|c| c.is_ascii_alphabetic()))
        .unwrap_or_default();
    let mut base: String = segment
        .to_ascii_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    let start = base
        .find(|c: char| c.is_ascii_lowercase())
        .unwrap_or(base.len());
    base.drain(..start);
    if base.is_empty() {
        base = "parameter".to_owned();
    }
    let taken = |name: &str| existing.iter().any(|p| p.name == name);
    if !taken(&base) {
        return base;
    }
    (2..)
        .map(|n| format!("{base}_{n}"))
        .find(|name| !taken(name))
        .expect("a free name")
}

/// The parameter a shared field becomes (7.5).
#[must_use]
pub fn share(existing: &[TemplateParameter], shared: Shared) -> TemplateParameter {
    let mut choices = shared.choices;
    if shared.kind == ParamKind::Choice {
        // The current value is one of the choices: it takes the place of the entry of its kind.
        match choice_of(&choices, &shared.value) {
            Some(at) => choices[at] = shared.value.clone(),
            None => choices.push(shared.value.clone()),
        }
    }
    TemplateParameter {
        name: name_for(existing, &shared.path.pointer),
        label: shared.label,
        kind: shared.kind,
        default: shared.value,
        min: None,
        max: None,
        choices,
        bindings: vec![shared.path],
    }
}

/// The parameter that writes to `path`, if one does.
#[must_use]
pub fn parameter_of<'a>(
    existing: &'a [TemplateParameter],
    path: &PropertyPath,
) -> Option<&'a TemplateParameter> {
    existing.iter().find(|p| p.bindings.contains(path))
}

/// The parameters a field of this kind can be added to.
#[must_use]
pub fn joinable<'a>(
    existing: &'a [TemplateParameter],
    kind: ParamKind,
    choices: &[Value],
    path: &PropertyPath,
) -> Vec<&'a TemplateParameter> {
    // One value is written into every field a parameter is bound to, so each field must take
    // it: a choice joins only a parameter with the same entries, an asset only one of the same
    // kind of asset.
    let category = asset_category(&path.pointer);
    existing
        .iter()
        .filter(|p| p.kind == kind)
        .filter(|p| kind != ParamKind::Choice || p.choices == choices)
        .filter(|p| {
            kind != ParamKind::Asset
                || (category.is_some()
                    && p.bindings
                        .iter()
                        .all(|b| asset_category(&b.pointer) == category))
        })
        .collect()
}

/// The kind of asset a binding at `pointer` holds, as the session reads it from the last key of
/// the pointer when it checks the value of an asset parameter.
fn asset_category(pointer: &str) -> Option<&'static str> {
    let key = pointer
        .rsplit('/')
        .find(|t| t.parse::<usize>().is_err() && *t != "-")?;
    match key {
        "mark_sets" => Some("mark_set"),
        "press" => Some("press"),
        "paper" => Some("paper"),
        "profile" => Some("output_profile"),
        "scheme" | "fold" | "schemes" => Some("fold_scheme"),
        _ => None,
    }
}

/// Adds `path` to the bindings of the parameter `name`; `false` when there is none.
pub fn join(existing: &mut [TemplateParameter], name: &str, path: &PropertyPath) -> bool {
    let Some(parameter) = existing.iter_mut().find(|p| p.name == name) else {
        return false;
    };
    if !parameter.bindings.contains(path) {
        parameter.bindings.push(path.clone());
    }
    true
}

/// Takes `path` out of the parameters; a parameter that writes nowhere then goes.
pub fn unshare(existing: &mut Vec<TemplateParameter>, path: &PropertyPath) {
    for parameter in existing.iter_mut() {
        parameter.bindings.retain(|b| b != path);
    }
    existing.retain(|p| !p.bindings.is_empty());
}

/// A row of the table of parameters as it is typed.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The name.
    pub name: String,
    /// The label.
    pub label: String,
    /// The kind.
    pub kind: ParamKind,
    /// The default as text.
    pub default: String,
    /// The lowest value as text, empty for none.
    pub min: String,
    /// The highest value as text, empty for none.
    pub max: String,
    /// The entries of a choice.
    pub choices: Vec<Value>,
    /// The fields the value goes to.
    pub bindings: Vec<PropertyPath>,
}

/// The rows of the table.
#[must_use]
pub fn rows(parameters: &[TemplateParameter]) -> Vec<Row> {
    parameters
        .iter()
        .map(|p| Row {
            name: p.name.clone(),
            label: p.label.clone(),
            kind: p.kind,
            default: raw(&p.default),
            min: p.min.as_ref().map(raw).unwrap_or_default(),
            max: p.max.as_ref().map(raw).unwrap_or_default(),
            choices: p.choices.clone(),
            bindings: p.bindings.clone(),
        })
        .collect()
}

/// A typed value as the JSON of the template.
fn value_of(kind: ParamKind, text: &str, choices: &[Value]) -> Result<Value, Invalid> {
    Ok(match kind {
        ParamKind::Length | ParamKind::Asset => Value::String(checked(kind, text, None, None)?),
        ParamKind::Number => checked(kind, text, None, None)?
            .parse::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map_or(Value::Null, Value::Number),
        ParamKind::Integer => Value::from(
            checked(kind, text, None, None)?
                .parse::<i64>()
                .map_err(|_| Invalid::Integer)?,
        ),
        ParamKind::Text => Value::String(text.to_owned()),
        ParamKind::Bool => Value::Bool(matches!(
            text.trim().to_lowercase().as_str(),
            "true" | "ja" | "1" | "yes" | "on"
        )),
        ParamKind::Choice => choices
            .iter()
            .find(|c| raw(c) == text || choice_text(c) == text)
            .cloned()
            .ok_or(Invalid::Choice)?,
    })
}

/// A limit as typed: `None` when empty; only numbers and lengths have limits.
fn limit_of(kind: ParamKind, text: &str) -> Result<Option<Value>, Invalid> {
    if text.trim().is_empty()
        || !matches!(
            kind,
            ParamKind::Length | ParamKind::Number | ParamKind::Integer
        )
    {
        return Ok(None);
    }
    value_of(kind, text, &[]).map(Some)
}

/// The parameters of the table, as `save_template` takes them.
///
/// # Errors
///
/// The row that cannot be saved, with the reason.
pub fn parameters(rows: &[Row]) -> Result<Vec<TemplateParameter>, (usize, Invalid)> {
    let mut out: Vec<TemplateParameter> = Vec::with_capacity(rows.len());
    for (at, row) in rows.iter().enumerate() {
        let fail = |why| (at, why);
        if !valid_name(&row.name) {
            return Err(fail(Invalid::Name));
        }
        if out.iter().any(|p| p.name == row.name) {
            return Err(fail(Invalid::Twice));
        }
        if row.bindings.is_empty() {
            return Err(fail(Invalid::Unbound));
        }
        let min = limit_of(row.kind, &row.min).map_err(fail)?;
        let max = limit_of(row.kind, &row.max).map_err(fail)?;
        let default = value_of(row.kind, &row.default, &row.choices).map_err(fail)?;
        if matches!(
            row.kind,
            ParamKind::Length | ParamKind::Number | ParamKind::Integer
        ) {
            checked(row.kind, &row.default, min.as_ref(), max.as_ref()).map_err(fail)?;
        }
        out.push(TemplateParameter {
            name: row.name.clone(),
            label: row.label.clone(),
            kind: row.kind,
            default,
            min,
            max,
            choices: if row.kind == ParamKind::Choice {
                row.choices.clone()
            } else {
                Vec::new()
            },
            bindings: row.bindings.clone(),
        });
    }
    Ok(out)
}

#[cfg(test)]
#[path = "templates_tests.rs"]
mod tests;
