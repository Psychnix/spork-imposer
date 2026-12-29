// SPDX-License-Identifier: GPL-3.0-or-later

//! The checks of spec `hotfolder` 3.3, 6.3 and 7.2.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

use globset::Glob;
use regex::Regex;
use spork_geom::Length;

use super::environment::{Environment, TemplateInfo, TemplateParam, TemplateParamKind};
use super::{Action, Config, Done, HotfolderConfig, Mode};
use crate::finding::{Finding, Severity, codes};
use crate::names::{PatternKind, check_pattern};

/// Checks a configuration. Errors stop it from loading, warnings do not.
#[must_use]
pub fn validate(config: &Config, env: &dyn Environment) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for hotfolder in &config.hotfolders {
        let name = hotfolder.name.as_str();
        if !valid_name(name) {
            out.push(
                Finding::new(codes::CONFIG_SYNTAX)
                    .hotfolder(name)
                    .field("name")
                    .arg(
                        "message",
                        format!("invalid hotfolder name `{name}`, expected [a-z0-9_-]{{1,40}}"),
                    )
                    .arg("line", "0")
                    .arg("column", "0"),
            );
        }
        if !seen.insert(name) {
            out.push(
                Finding::new(codes::DUPLICATE_NAME)
                    .hotfolder(name)
                    .field("name")
                    .arg("name", name),
            );
        }
        check_directories(hotfolder, env, &mut out);
        check_mapped_drives(hotfolder, env, &mut out);
        let template = env.template(&hotfolder.template);
        check_template(hotfolder, template.as_ref(), &mut out);
        check_expressions(hotfolder, template.as_ref(), &mut out);
        check_patterns(hotfolder, template.as_ref(), &mut out);
        check_actions(config, hotfolder, env, &mut out);
        check_warnings(hotfolder, env, &mut out);
    }
    check_overlap(config, env, &mut out);
    check_cycles(config, env, &mut out);
    out
}

fn valid_name(name: &str) -> bool {
    (1..=40).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
}

/// The output, done and error folders with their field names.
fn result_dirs(hotfolder: &HotfolderConfig) -> Vec<(&'static str, &Path)> {
    let mut dirs = vec![("output_dir", hotfolder.output_dir.as_path())];
    if let Done::Dir(dir) = &hotfolder.done {
        dirs.push(("done", dir.as_path()));
    }
    dirs.push(("error_dir", hotfolder.error_dir.as_path()));
    dirs
}

/// All actions with their field names.
fn actions(hotfolder: &HotfolderConfig) -> impl Iterator<Item = (String, &Action)> {
    let post = hotfolder.post_actions.iter().enumerate();
    let error = hotfolder.on_error.iter().enumerate();
    post.map(|(i, a)| (format!("post_actions[{i}]"), a))
        .chain(error.map(|(i, a)| (format!("on_error[{i}]"), a)))
}

fn show(path: &Path) -> String {
    path.display().to_string()
}

fn resolve(env: &dyn Environment, path: &Path) -> PathBuf {
    env.canonical(path).unwrap_or_else(|| path.to_path_buf())
}

fn check_directories(hotfolder: &HotfolderConfig, env: &dyn Environment, out: &mut Vec<Finding>) {
    let mut dirs = vec![("input_dir", hotfolder.input_dir.as_path())];
    dirs.extend(result_dirs(hotfolder));
    for (field, path) in dirs {
        if !env.is_dir(path) {
            out.push(
                Finding::new(codes::DIR_MISSING)
                    .hotfolder(&hotfolder.name)
                    .field(field)
                    .arg("path", show(path)),
            );
        }
    }
}

/// Result folders inside an input folder, and shared input folders. Targets of `copy`, `move`
/// and `chain` are chaining and are covered by the cycle check instead.
fn check_overlap(config: &Config, env: &dyn Environment, out: &mut Vec<Finding>) {
    let inputs: Vec<PathBuf> = config
        .hotfolders
        .iter()
        .map(|h| resolve(env, &h.input_dir))
        .collect();
    let overlap = |hotfolder: &HotfolderConfig, field: &str, path: &Path, other: usize| {
        let other = &config.hotfolders[other];
        Finding::new(codes::DIR_OVERLAP)
            .hotfolder(&hotfolder.name)
            .field(field)
            .arg("path", show(path))
            .arg("other", show(&other.input_dir))
            .arg("name", &other.name)
    };
    for (index, hotfolder) in config.hotfolders.iter().enumerate() {
        if let Some(first) = inputs[..index].iter().position(|p| *p == inputs[index]) {
            out.push(overlap(hotfolder, "input_dir", &hotfolder.input_dir, first));
        }
        for (field, path) in result_dirs(hotfolder) {
            let resolved = resolve(env, path);
            if let Some(other) = inputs.iter().position(|i| resolved.starts_with(i)) {
                out.push(overlap(hotfolder, field, path, other));
            }
        }
    }
}

fn has_drive_letter(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let mut chars = text.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic()) && chars.next() == Some(':')
}

fn check_mapped_drives(hotfolder: &HotfolderConfig, env: &dyn Environment, out: &mut Vec<Finding>) {
    let mut paths: Vec<(String, PathBuf)> =
        vec![("input_dir".to_owned(), hotfolder.input_dir.clone())];
    paths.extend(
        result_dirs(hotfolder)
            .into_iter()
            .map(|(f, p)| (f.to_owned(), p.to_path_buf())),
    );
    if hotfolder.template.ends_with(".spork-template") {
        paths.push(("template".to_owned(), PathBuf::from(&hotfolder.template)));
    }
    for (field, action) in actions(hotfolder) {
        match action {
            Action::Copy { to, .. } | Action::Move { to } => paths.push((field, to.clone())),
            Action::Run { program, .. } => paths.push((field, program.clone())),
            Action::Webhook { .. } | Action::Chain { .. } => {}
        }
    }
    let severity = if env.as_service() && env.windows() {
        Severity::Error
    } else {
        Severity::Warning
    };
    for (field, path) in paths {
        if has_drive_letter(&path) && env.is_mapped_drive(&path) {
            out.push(
                Finding::new(codes::MAPPED_DRIVE)
                    .severity(severity)
                    .hotfolder(&hotfolder.name)
                    .field(field)
                    .arg("path", show(&path)),
            );
        }
    }
}

fn template_finding(hotfolder: &HotfolderConfig, field: String, problem: &str) -> Finding {
    Finding::new(codes::TEMPLATE)
        .hotfolder(&hotfolder.name)
        .field(field)
        .arg("problem", problem)
        .arg("template", &hotfolder.template)
}

/// A size in pt as `spork_library::instantiate` reads one for a choice: a format name,
/// `W x H` with units, or a JSON object with `w` and `h`.
fn size_of(raw: &str) -> Option<[f64; 2]> {
    if let Some(format) = spork_geom::formats::catalog().get(raw) {
        let size = format.size();
        return Some([size.w.to_pt(), size.h.to_pt()]);
    }
    if let Some((w, h)) = raw.split_once(['x', 'X', '\u{d7}']) {
        let h = Length::parse(h.trim()).ok()?;
        let w = Length::parse_input(w, spork_geom::DecimalStyle::Point, Some(h.unit())).ok()?;
        return Some([w.to_pt(), h.to_pt()]);
    }
    let value: serde_json::Value = serde_json::from_str(raw).ok()?;
    let side = |key: &str| {
        value
            .get(key)
            .and_then(serde_json::Value::as_str)
            .and_then(|text| Length::parse(text).ok())
            .map(Length::to_pt)
    };
    Some([side("w")?, side("h")?])
}

/// Whether a value fits a parameter, read as `spork_library::instantiate` reads it.
fn value_fits(param: &TemplateParam, value: &str) -> bool {
    // Lengths are compared in pt with the tolerance the templates use.
    let within = |x: f64, eps: f64| {
        param.min.is_none_or(|m| x >= m - eps) && param.max.is_none_or(|m| x <= m + eps)
    };
    let raw = value.trim();
    match &param.kind {
        TemplateParamKind::Text => true,
        TemplateParamKind::Number => raw
            .parse::<f64>()
            .is_ok_and(|x| x.is_finite() && within(x, 0.0)),
        #[allow(clippy::cast_precision_loss)]
        TemplateParamKind::Integer => raw.parse::<i64>().is_ok_and(|x| within(x as f64, 0.0)),
        TemplateParamKind::Length => {
            Length::parse(value).is_ok_and(|length| within(length.to_pt(), 1e-6))
        }
        TemplateParamKind::Choice { values, sizes } => {
            values.iter().any(|v| v == raw)
                || size_of(raw).is_some_and(|[w, h]| {
                    sizes
                        .iter()
                        .any(|[cw, ch]| (w - cw).abs() < 1e-3 && (h - ch).abs() < 1e-3)
                })
        }
        // The spellings `spork_library::instantiate` takes for a yes/no parameter.
        TemplateParamKind::Bool => [
            "true", "false", "ja", "nein", "1", "0", "yes", "no", "on", "off",
        ]
        .iter()
        .any(|v| raw.eq_ignore_ascii_case(v)),
    }
}

fn check_template(
    hotfolder: &HotfolderConfig,
    template: Option<&TemplateInfo>,
    out: &mut Vec<Finding>,
) {
    let Some(template) = template else {
        out.push(template_finding(
            hotfolder,
            "template".to_owned(),
            "missing",
        ));
        return;
    };
    for (name, value) in &hotfolder.params {
        let field = format!("params.{name}");
        let problem = match template.parameters.iter().find(|p| p.name == *name) {
            None => "unknown",
            Some(p) if !value_fits(p, value) => "value",
            Some(_) => continue,
        };
        out.push(
            template_finding(hotfolder, field, problem)
                .arg("param", name)
                .arg("value", value),
        );
    }
}

fn regex_finding(hotfolder: &HotfolderConfig, field: &str, problem: &str) -> Finding {
    Finding::new(codes::REGEX)
        .hotfolder(&hotfolder.name)
        .field(field)
        .arg("problem", problem)
}

fn compile(
    hotfolder: &HotfolderConfig,
    field: &str,
    source: &str,
    out: &mut Vec<Finding>,
) -> Option<Regex> {
    match Regex::new(source) {
        Ok(regex) => Some(regex),
        Err(e) => {
            out.push(regex_finding(hotfolder, field, "syntax").arg("detail", e.to_string()));
            None
        }
    }
}

fn check_expressions(
    hotfolder: &HotfolderConfig,
    template: Option<&TemplateInfo>,
    out: &mut Vec<Finding>,
) {
    for glob in &hotfolder.filter.glob {
        if let Err(e) = Glob::new(glob) {
            out.push(
                regex_finding(hotfolder, "filter.glob", "syntax").arg("detail", e.to_string()),
            );
        }
    }
    if !hotfolder.filter.regex.is_empty() {
        compile(hotfolder, "filter.regex", &hotfolder.filter.regex, out);
    }
    if !hotfolder.filename_vars.is_empty()
        && let Some(regex) = compile(hotfolder, "filename_vars", &hotfolder.filename_vars, out)
        && let Some(template) = template
    {
        for group in regex.capture_names().flatten() {
            if !template.parameters.iter().any(|p| p.name == group) {
                out.push(
                    regex_finding(hotfolder, "filename_vars", "unknown-group").arg("group", group),
                );
            }
        }
    }
    if let Mode::Batch {
        group: Some(source),
        ..
    } = &hotfolder.mode
        && let Some(regex) = compile(hotfolder, "mode.group", source, out)
        && !regex.capture_names().flatten().any(|n| n == "group")
    {
        out.push(regex_finding(hotfolder, "mode.group", "no-group"));
    }
}

fn check_patterns(
    hotfolder: &HotfolderConfig,
    template: Option<&TemplateInfo>,
    out: &mut Vec<Finding>,
) {
    let params: Option<Vec<&str>> =
        template.map(|t| t.parameters.iter().map(|p| p.name.as_str()).collect());
    let mut check = |field: String, pattern: &str, kind: PatternKind| {
        if let Err(finding) = check_pattern(pattern, kind, params.as_deref()) {
            out.push(finding.hotfolder(&hotfolder.name).field(field));
        }
    };
    if !hotfolder.output_pattern.is_empty() {
        check(
            "output_pattern".to_owned(),
            &hotfolder.output_pattern,
            PatternKind::FileName,
        );
    }
    if let Some(data) = &hotfolder.data {
        check(
            "data.pattern".to_owned(),
            &data.pattern,
            PatternKind::DataSource,
        );
    }
    for (field, action) in actions(hotfolder) {
        if let Action::Run { args, .. } = action {
            for arg in args {
                check(field.clone(), arg, PatternKind::Argument);
            }
        }
    }
}

fn action_finding(hotfolder: &HotfolderConfig, field: &str, problem: &str) -> Finding {
    Finding::new(codes::ACTION)
        .hotfolder(&hotfolder.name)
        .field(field)
        .arg("problem", problem)
}

/// Whether `path` is absolute on the system the configuration is for.
fn is_absolute(env: &dyn Environment, path: &Path) -> bool {
    let text = path.to_string_lossy();
    if env.windows() {
        text.starts_with(r"\\")
            || (has_drive_letter(path) && matches!(text.as_bytes().get(2), Some(b'\\' | b'/')))
    } else {
        text.starts_with('/')
    }
}

/// Scheme and host of an `http` or `https` address.
fn web_address(url: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = url.split_once("://")?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split_once(']')?.0,
        None => authority.split(':').next().unwrap_or(""),
    };
    let known = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
    (known && !host.is_empty() && !url.chars().any(char::is_whitespace)).then_some((scheme, host))
}

fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost") || host == "::1" || {
        host.parse::<std::net::Ipv4Addr>()
            .is_ok_and(|a| a.is_loopback())
    }
}

fn check_actions(
    config: &Config,
    hotfolder: &HotfolderConfig,
    env: &dyn Environment,
    out: &mut Vec<Finding>,
) {
    for (field, action) in actions(hotfolder) {
        let problem = match action {
            Action::Copy { to, subdir } => {
                if to.as_os_str().is_empty() {
                    Some("target")
                } else {
                    subdir
                        .as_deref()
                        .filter(|s| !crate::sidecar::is_safe_subdir(s))
                        .map(|_| "subdir")
                }
            }
            Action::Move { to } => to.as_os_str().is_empty().then_some("target"),
            Action::Run { program, .. } => (!is_absolute(env, program)).then_some("program"),
            Action::Webhook {
                url,
                header,
                header_env,
                ..
            } => match web_address(url) {
                None => Some("url"),
                Some(_) if header.is_some() != header_env.is_some() => Some("header"),
                Some((scheme, host)) => {
                    if scheme.eq_ignore_ascii_case("http") && !is_local_host(host) {
                        out.push(
                            Finding::new(codes::HTTP)
                                .hotfolder(&hotfolder.name)
                                .field(field.clone())
                                .arg("host", host),
                        );
                    }
                    None
                }
            },
            Action::Chain { hotfolder: target } => {
                (!config.hotfolders.iter().any(|h| h.name == *target)).then_some("chain")
            }
        };
        if let Some(problem) = problem {
            out.push(action_finding(hotfolder, &field, problem));
        }
    }
}

fn check_warnings(hotfolder: &HotfolderConfig, env: &dyn Environment, out: &mut Vec<Finding>) {
    if !hotfolder.polling_only && env.is_network(&hotfolder.input_dir) {
        out.push(
            Finding::new(codes::NETWORK_EVENTS)
                .hotfolder(&hotfolder.name)
                .field("polling_only")
                .arg("path", show(&hotfolder.input_dir)),
        );
    }
    // "In the same folder": the error folder is a sibling of the input folder.
    let input = resolve(env, &hotfolder.input_dir);
    let error = resolve(env, &hotfolder.error_dir);
    if hotfolder.on_error.is_empty() && input != error && input.parent() == error.parent() {
        out.push(
            Finding::new(codes::NO_ERROR_ACTION)
                .hotfolder(&hotfolder.name)
                .field("on_error")
                .arg("path", show(&hotfolder.error_dir)),
        );
    }
}

/// The hotfolders (by index) that the actions of `hotfolder` feed.
fn targets(config: &Config, hotfolder: &HotfolderConfig, env: &dyn Environment) -> BTreeSet<usize> {
    let inputs: Vec<PathBuf> = config
        .hotfolders
        .iter()
        .map(|h| resolve(env, &h.input_dir))
        .collect();
    let mut out = BTreeSet::new();
    for (_, action) in actions(hotfolder) {
        let folder = match action {
            Action::Chain { hotfolder: name } => {
                out.extend(config.hotfolders.iter().position(|h| h.name == *name));
                continue;
            }
            // A subfolder of an input folder is not watched.
            Action::Copy { to, subdir } => match subdir.as_deref() {
                Some(sub) if !sub.is_empty() => to.join(sub),
                _ => to.clone(),
            },
            Action::Move { to } => to.clone(),
            Action::Run { .. } | Action::Webhook { .. } => continue,
        };
        let folder = resolve(env, &folder);
        out.extend(
            inputs
                .iter()
                .enumerate()
                .filter(|(_, input)| **input == folder)
                .map(|(i, _)| i),
        );
    }
    out
}

/// One finding per circle: for every hotfolder the shortest way back to itself.
fn check_cycles(config: &Config, env: &dyn Environment, out: &mut Vec<Finding>) {
    let edges: Vec<BTreeSet<usize>> = config
        .hotfolders
        .iter()
        .map(|h| targets(config, h, env))
        .collect();
    let mut reported = BTreeSet::new();
    for start in 0..edges.len() {
        let mut previous = BTreeMap::new();
        let mut queue = VecDeque::from([start]);
        while let Some(node) = queue.pop_front() {
            if edges[node].contains(&start) {
                let mut path = vec![node];
                while let Some(&before) = previous.get(path.last().unwrap_or(&start)) {
                    path.push(before);
                }
                path.reverse();
                let members: BTreeSet<usize> = path.iter().copied().collect();
                if reported.insert(members) {
                    path.push(start);
                    let chain: Vec<&str> = path
                        .iter()
                        .map(|&i| config.hotfolders[i].name.as_str())
                        .collect();
                    out.push(
                        Finding::new(codes::CYCLE)
                            .hotfolder(&config.hotfolders[start].name)
                            .field("post_actions")
                            .arg("chain", chain.join(" → ")),
                    );
                }
                break;
            }
            for &next in &edges[node] {
                if next != start && !previous.contains_key(&next) {
                    previous.insert(next, node);
                    queue.push_back(next);
                }
            }
        }
    }
}
