// SPDX-License-Identifier: GPL-3.0-or-later

//! Variables from file names and name patterns (spec `hotfolder` 4.4 and 6.3).

use std::collections::BTreeMap;

use regex::Regex;
use spork_expr::{DateTime, Template};

use crate::finding::{Finding, codes};

/// Variables of the job that the command line fills in (spec `cli` 6 and the engine). They
/// stay in an output pattern as written, with any format such as `{sheet.index:02}`.
pub const JOB_VARIABLES: [&str; 13] = [
    "job.name",
    "job.number",
    "customer",
    "layout",
    "layout.name",
    "part.name",
    "sheet.index",
    "side",
    "date",
    "time",
    "user",
    "counter",
    "content",
];

/// Longest file name in characters.
pub const MAX_NAME_CHARS: usize = 200;

/// Longest file name in bytes of UTF-8: most file systems allow 255 bytes per name.
pub const MAX_NAME_BYTES: usize = 255;

/// Values of the hotfolder variables.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Vars {
    /// Name of the first input without its extension.
    pub name: String,
    /// Extension of the first input, without the dot.
    pub ext: String,
    /// Name of the hotfolder.
    pub hotfolder: String,
    /// Id of the job; `{job}` gives the first 8 characters.
    pub job_id: String,
    /// Time the job became stable, in seconds since 1970 (UTC).
    pub now: i64,
    /// Resolved parameters for `{param.<name>}`.
    pub params: BTreeMap<String, String>,
    /// Value of the group of a batch; empty without one.
    pub group: String,
    /// The output file, for `{output}` in program arguments.
    pub output: Option<String>,
    /// The folder of the outputs, for `{outputs_dir}` in program arguments.
    pub outputs_dir: Option<String>,
}

/// What a pattern is used for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PatternKind {
    /// `output_pattern`: a file name template that the command line renders further.
    FileName,
    /// An argument of a `run` action.
    Argument,
    /// `data.pattern`: the name of a file in the input folder, before a job exists.
    DataSource,
}

/// [`filename_params`] for a regular expression given as text (the live test of the rule
/// editor, spec 12.2).
///
/// # Errors
/// The message of the regular expression that cannot be read.
pub fn sample_params(regex: &str, file_name: &str) -> Result<BTreeMap<String, String>, String> {
    let regex = Regex::new(regex).map_err(|e| e.to_string())?;
    Ok(filename_params(&regex, file_name))
}

/// The named groups of `regex` that matched in `file_name`.
#[must_use]
pub fn filename_params(regex: &Regex, file_name: &str) -> BTreeMap<String, String> {
    let Some(captures) = regex.captures(file_name) else {
        return BTreeMap::new();
    };
    regex
        .capture_names()
        .flatten()
        .filter_map(|name| {
            captures
                .name(name)
                .map(|m| (name.to_owned(), m.as_str().to_owned()))
        })
        .collect()
}

enum Token {
    /// A literal character (`{{` and `}}` give a brace).
    Char(char),
    /// The content between the braces of a placeholder.
    Placeholder(String),
}

fn error(problem: &str, variable: &str) -> Finding {
    Finding::new(codes::PATTERN)
        .arg("problem", problem)
        .arg("variable", variable)
}

fn tokens(pattern: &str) -> Result<Vec<Token>, Finding> {
    let mut out = Vec::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' | '}' if chars.peek() == Some(&c) => {
                chars.next();
                out.push(Token::Char(c));
            }
            '}' => return Err(error("syntax", "}")),
            '{' => {
                // Quotes and escapes as `spork_expr::Template` reads them.
                let mut content = String::new();
                let mut quote: Option<char> = None;
                let mut escaped = false;
                loop {
                    let Some(c) = chars.next() else {
                        return Err(error("syntax", &content));
                    };
                    match quote {
                        Some(q) => {
                            if escaped {
                                escaped = false;
                            } else if c == '\\' {
                                escaped = true;
                            } else if c == q {
                                quote = None;
                            }
                        }
                        None => match c {
                            '\'' | '"' => quote = Some(c),
                            '}' => break,
                            _ => {}
                        },
                    }
                    content.push(c);
                }
                out.push(Token::Placeholder(content));
            }
            c => out.push(Token::Char(c)),
        }
    }
    Ok(out)
}

/// The value of a hotfolder variable; `None` if the pattern kind has no such variable.
fn value(vars: &Vars, kind: PatternKind, variable: &str) -> Option<Option<String>> {
    let before_job = kind == PatternKind::DataSource;
    let time = |format: &str| {
        DateTime::from_unix(vars.now, 0)
            .format(format)
            .unwrap_or_default()
    };
    Some(match variable {
        "name" => Some(vars.name.clone()),
        "ext" => Some(vars.ext.clone()),
        "hotfolder" => Some(vars.hotfolder.clone()),
        "group" => Some(vars.group.clone()),
        "job" if !before_job => Some(vars.job_id.chars().take(8).collect()),
        "date" if !before_job => Some(time("%Y-%m-%d")),
        "time" if !before_job => Some(time("%H%M%S")),
        "output" if kind == PatternKind::Argument => vars.output.clone(),
        "outputs_dir" if kind == PatternKind::Argument => vars.outputs_dir.clone(),
        _ => {
            let name = variable.strip_prefix("param.").filter(|_| !before_job)?;
            vars.params.get(name).cloned()
        }
    })
}

/// Whether the content of a placeholder is for the command line: a job variable, possibly
/// with a format, a condition of the template language or an expression of job variables.
fn is_job_placeholder(content: &str) -> bool {
    let name = content.split(':').next().unwrap_or("").trim();
    if JOB_VARIABLES.contains(&name) || matches!(content.trim(), "else" | "end") {
        return true;
    }
    let expression = content
        .strip_prefix("if ")
        .or_else(|| content.strip_prefix("elif "))
        .unwrap_or(content);
    Template::parse(&format!("{{{expression}}}")).is_ok_and(|t| {
        t.variables()
            .iter()
            .all(|path| JOB_VARIABLES.contains(&path.join(".").as_str()))
    })
}

/// Checks the variables of a pattern. `params` are the parameter names of the template, if it
/// is known.
///
/// # Errors
/// `E_HF_PATTERN` for an unknown variable or a brace that is not closed or opened.
pub fn check_pattern(
    pattern: &str,
    kind: PatternKind,
    params: Option<&[&str]>,
) -> Result<(), Finding> {
    let vars = Vars {
        output: Some(String::new()),
        outputs_dir: Some(String::new()),
        ..Vars::default()
    };
    for token in tokens(pattern)? {
        let Token::Placeholder(content) = token else {
            if let Token::Char(c @ ('/' | '\\')) = token
                && kind == PatternKind::DataSource
            {
                return Err(error("syntax", &c.to_string()));
            }
            continue;
        };
        let parameter = content
            .strip_prefix("param.")
            .filter(|_| kind != PatternKind::DataSource);
        let known = match parameter {
            Some(name) => !name.contains(':') && params.is_none_or(|p| p.contains(&name)),
            None => {
                value(&vars, kind, &content).is_some()
                    || (kind == PatternKind::FileName && is_job_placeholder(&content))
            }
        };
        if !known {
            return Err(error("unknown", &content));
        }
    }
    if kind == PatternKind::FileName {
        check_conditions(pattern)?;
    }
    Ok(())
}

/// Checks that the conditions of the template language in a file name pattern are complete:
/// every `{if …}` has its `{end}`, no `{else}` or `{end}` stands alone. Values of the hotfolder
/// stand in as plain text.
fn check_conditions(pattern: &str) -> Result<(), Finding> {
    let vars = Vars::default();
    let mut skeleton = String::new();
    for token in tokens(pattern)? {
        match token {
            Token::Char('{') => skeleton.push_str("{{"),
            Token::Char('}') => skeleton.push_str("}}"),
            Token::Char(c) => skeleton.push(c),
            // As in `expand_pattern`: a hotfolder value first, else a placeholder of the job.
            Token::Placeholder(content)
                if value(&vars, PatternKind::FileName, &content).is_none()
                    && !content.starts_with("param.")
                    && is_job_placeholder(&content) =>
            {
                skeleton.push('{');
                skeleton.push_str(&content);
                skeleton.push('}');
            }
            Token::Placeholder(_) => skeleton.push('x'),
        }
    }
    Template::parse(&skeleton)
        .map(|_| ())
        .map_err(|_| error("syntax", pattern))
}

/// Whether a unit of an expanded pattern is a condition of the template language.
fn is_control(unit: &str) -> bool {
    unit.starts_with("{if ") || unit.starts_with("{elif ") || matches!(unit, "{else}" | "{end}")
}

fn is_forbidden(c: char) -> bool {
    matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control()
}

fn clean(c: char) -> char {
    if is_forbidden(c) { '_' } else { c }
}

/// Makes a name usable on Windows, macOS and Linux, given as pieces that must not be split:
/// at most [`MAX_NAME_CHARS`] characters (the extension is kept), no trailing dot or space, no
/// reserved device name.
fn finish(mut units: Vec<String>) -> String {
    let length = |units: &[String]| units.iter().map(|u| u.chars().count()).sum::<usize>();
    let bytes = |units: &[String]| units.iter().map(String::len).sum::<usize>();
    let too_long = |units: &[String], extension: &[String]| {
        length(units) + length(extension) > MAX_NAME_CHARS
            || bytes(units) + bytes(extension) > MAX_NAME_BYTES
    };
    if too_long(&units, &[]) {
        // A short extension of plain characters stays.
        let dot = units
            .iter()
            .rposition(|u| u == ".")
            .filter(|&at| units.len() - at <= 11 && units[at..].iter().all(|u| u.len() <= 4));
        let extension = dot.map_or_else(Vec::new, |at| units.split_off(at));
        // Conditions of the job stay, so the pattern stays balanced: only text and values go.
        while too_long(&units, &extension) {
            let Some(at) = units.iter().rposition(|u| !is_control(u)) else {
                break;
            };
            units.remove(at);
        }
        units.extend(extension);
    }
    let mut name = units.concat();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    let stem = name.split('.').next().unwrap_or("").trim_end();
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|r| stem.eq_ignore_ascii_case(r))
        || (stem.len() == 4
            && stem.is_ascii()
            && (stem[..3].eq_ignore_ascii_case("COM") || stem[..3].eq_ignore_ascii_case("LPT"))
            && stem.ends_with(|c: char| c.is_ascii_digit()));
    if reserved {
        name.insert(0, '_');
        if name.chars().count() > MAX_NAME_CHARS || name.len() > MAX_NAME_BYTES {
            name.pop();
        }
    }
    if name.is_empty() {
        name.push('_');
    }
    name
}

/// A file name that all supported systems accept.
#[must_use]
pub fn sanitize_file_name(name: &str) -> String {
    finish(name.chars().map(|c| clean(c).to_string()).collect())
}

/// Fills the hotfolder variables into an `output_pattern`. The result is again a template for
/// the command line: job variables stay as written, and braces of the text and of the values
/// are doubled. Forbidden characters become `_`, and the name has at most
/// [`MAX_NAME_CHARS`] characters and [`MAX_NAME_BYTES`] bytes. Conditions of the template
/// language must be complete.
///
/// # Errors
/// `E_HF_PATTERN` for an unknown variable, a missing parameter value or a brace that does not
/// match.
pub fn expand_pattern(pattern: &str, vars: &Vars) -> Result<String, Finding> {
    check_conditions(pattern)?;
    let escape = |c: char| match clean(c) {
        '{' => "{{".to_owned(),
        '}' => "}}".to_owned(),
        c => c.to_string(),
    };
    let mut units = Vec::new();
    for token in tokens(pattern)? {
        match token {
            Token::Char(c) => units.push(escape(c)),
            Token::Placeholder(content) => {
                // `{date}` and `{time}` belong to the hotfolder, `{date:…}` to the job.
                match value(vars, PatternKind::FileName, &content) {
                    Some(Some(text)) => units.extend(text.chars().map(escape)),
                    Some(None) => return Err(error("unknown", &content)),
                    None if !content.starts_with("param.") && is_job_placeholder(&content) => {
                        units.push(format!("{{{content}}}"));
                    }
                    None => return Err(error("unknown", &content)),
                }
            }
        }
    }
    Ok(finish(units))
}

fn expand_plain(pattern: &str, vars: &Vars, kind: PatternKind) -> Result<String, Finding> {
    let mut out = String::new();
    for token in tokens(pattern)? {
        match token {
            Token::Char(c) => out.push(c),
            Token::Placeholder(content) => match value(vars, kind, &content).flatten() {
                Some(text) => out.push_str(&text),
                None => return Err(error("unknown", &content)),
            },
        }
    }
    Ok(out)
}

/// Fills the variables into an argument of a `run` action; nothing is replaced or cut, and no
/// shell sees the result.
///
/// # Errors
/// `E_HF_PATTERN` for an unknown variable, a missing value or a brace that does not match.
pub fn expand_argument(argument: &str, vars: &Vars) -> Result<String, Finding> {
    expand_plain(argument, vars, PatternKind::Argument)
}

/// Whether a `run` argument holds the placeholder `{variable}`, by the rules of
/// [`expand_argument`]: an escaped `{{output}}` is literal text and does not count.
#[must_use]
pub fn argument_uses(argument: &str, variable: &str) -> bool {
    tokens(argument).is_ok_and(|tokens| {
        tokens
            .iter()
            .any(|token| matches!(token, Token::Placeholder(content) if content == variable))
    })
}

/// The name of the data source for an input (`data.pattern`): `{name}`, `{ext}`,
/// `{hotfolder}` and `{group}`.
///
/// # Errors
/// `E_HF_PATTERN` for another variable, a folder in the name or a brace that does not match.
pub fn expand_data_pattern(pattern: &str, vars: &Vars) -> Result<String, Finding> {
    check_pattern(pattern, PatternKind::DataSource, None)?;
    let name = expand_plain(pattern, vars, PatternKind::DataSource)?;
    if name.contains(['/', '\\']) || matches!(name.as_str(), "" | "." | "..") {
        return Err(error("syntax", &name));
    }
    Ok(name)
}

#[cfg(test)]
mod sample_tests {
    use super::sample_params;

    #[test]
    fn a_sample_name_gives_the_named_groups_and_a_bad_expression_its_message() {
        let params = sample_params(r"^(?P<paper>A\d)_(?P<copies>\d+)", "A4_100.pdf").expect("ok");
        assert_eq!(params["paper"], "A4");
        assert_eq!(params["copies"], "100");
        assert!(sample_params(r"(?P<x>", "a").is_err());
        assert!(sample_params(r"^(?P<x>b)", "a").expect("ok").is_empty());
    }
}
