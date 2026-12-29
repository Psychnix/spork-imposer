// SPDX-License-Identifier: GPL-3.0-or-later

//! Configuration, checks, sidecar files and name patterns (spec `hotfolder` 3, 4.4, 6.3, 7).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use regex::Regex;
use spork_automation::config::{
    Action, Config, Done, Environment, Mode, RealEnvironment, TemplateInfo, TemplateParam,
    TemplateParamKind, parse, validate,
};
use spork_automation::finding::{Severity, codes, message_id};
use spork_automation::names::{
    JOB_VARIABLES, PatternKind, Vars, argument_uses, check_pattern, expand_argument,
    expand_data_pattern, expand_pattern, filename_params, sanitize_file_name,
};
use spork_automation::sidecar::{MAX_SIDECAR_BYTES, ParamValue, parse_sidecar};
use spork_automation::{Finding, config_schema, sidecar_schema};
use spork_i18n::{I18n, Lang};

/// A machine where the folders in `dirs` exist and one template is known.
#[derive(Default)]
struct Fake {
    dirs: BTreeSet<PathBuf>,
    network: BTreeSet<PathBuf>,
    mapped: bool,
    service: bool,
    windows: bool,
}

impl Environment for Fake {
    fn is_dir(&self, path: &Path) -> bool {
        self.dirs.contains(path)
    }
    fn canonical(&self, path: &Path) -> Option<PathBuf> {
        self.dirs.get(path).cloned()
    }
    fn is_network(&self, path: &Path) -> bool {
        self.network.contains(path)
    }
    fn is_mapped_drive(&self, _: &Path) -> bool {
        self.mapped
    }
    fn as_service(&self) -> bool {
        self.service
    }
    fn windows(&self) -> bool {
        self.windows
    }
    fn template(&self, id: &str) -> Option<TemplateInfo> {
        let param = |name: &str, kind| TemplateParam {
            name: name.to_owned(),
            kind,
            min: None,
            max: None,
        };
        let limited = |name: &str, kind, min, max| TemplateParam {
            min: Some(min),
            max: Some(max),
            ..param(name, kind)
        };
        (id == "template.booklet-saddle").then(|| TemplateInfo {
            parameters: vec![
                param(
                    "sheet",
                    TemplateParamKind::Choice {
                        values: vec!["SRA3".into(), "SRA4".into()],
                        sizes: Vec::new(),
                    },
                ),
                // 0 mm to 50 mm, in pt.
                limited("bleed", TemplateParamKind::Length, 0.0, 50.0 * 72.0 / 25.4),
                limited("qty", TemplateParamKind::Integer, 1.0, 100.0),
                param("product", TemplateParamKind::Text),
                param("ratio", TemplateParamKind::Number),
                param("marks", TemplateParamKind::Bool),
            ],
        })
    }
}

fn fake() -> Fake {
    Fake {
        dirs: [
            "/in/a", "/in/b", "/out/a", "/out/b", "/done/a", "/err/a", "/err/b", "/copy",
        ]
        .iter()
        .map(PathBuf::from)
        .collect(),
        ..Fake::default()
    }
}

/// A hotfolder `a` or `b`, with further lines of TOML.
fn hotfolder(name: &str, extra: &str) -> String {
    let mut text =
        format!("[[hotfolder]]\nname = \"{name}\"\ntemplate = \"template.booklet-saddle\"\n");
    let defaults = [
        ("input_dir", format!("\"/in/{name}\"")),
        ("output_dir", format!("\"/out/{name}\"")),
        ("error_dir", format!("\"/err/{name}\"")),
        ("done", "\"delete\"".to_owned()),
    ];
    for (key, value) in defaults {
        if !extra.lines().any(|l| l.starts_with(&format!("{key} "))) {
            text.push_str(&format!("{key} = {value}\n"));
        }
    }
    text.push_str(extra);
    text.push('\n');
    text
}

fn config(hotfolders: &[String]) -> Config {
    parse(&format!("schema_version = 1\n{}", hotfolders.concat())).expect("parses")
}

fn check(extra: &str) -> Vec<Finding> {
    validate(&config(&[hotfolder("a", extra)]), &fake())
}

fn codes_of(findings: &[Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.code.as_str()).collect()
}

#[track_caller]
fn one(findings: &[Finding], code: &str) -> Finding {
    assert_eq!(codes_of(findings), [code], "{findings:?}");
    findings[0].clone()
}

const EXAMPLE: &str = r#"
schema_version = 1

[service]
state_dir = "/state"
max_parallel = 2
poll_seconds = 5
retention_days = 30
language = "de"
cli = ""
library_dirs = []
password_file = ""

[[hotfolder]]
name = "broschueren"
enabled = true
input_dir = "/in/a"
template = "template.booklet-saddle"
params = { sheet = "SRA3", bleed = "3mm" }
profile = ""
output_dir = "/out/a"
output_pattern = "{name}_{param.qty}x.pdf"
done = { dir = "/done/a" }
error_dir = "/err/a"
mode = "per_file"
stability = { interval_seconds = 2, checks = 3, max_wait_minutes = 60 }
filter = { glob = ["*.pdf", "*.PDF"], regex = "" }
filename_vars = "(?P<qty>\\d+)x_(?P<product>\\w+)_.*\\.pdf"
sidecar = true
data = { pattern = "{name}.csv" }
concurrency = 1
timeout_minutes = 10
memory_mb = 4096
max_file_mb = 2048
polling_only = false
post_actions = [ { copy = { to = "/copy" } } ]
on_error = [ { webhook = { url = "https://mis.example/hook", header = "Authorization", header_env = "SPORK_HOOK_TOKEN" } } ]
"#;

#[test]
fn the_example_of_the_spec_parses_and_is_clean() {
    let config = parse(EXAMPLE).expect("parses");
    assert_eq!(validate(&config, &fake()), []);
    let hotfolder = &config.hotfolders[0];
    assert_eq!(hotfolder.done, Done::Dir("/done/a".into()));
    assert_eq!(hotfolder.mode, Mode::PerFile);
    assert_eq!(hotfolder.params["bleed"], "3mm");
    assert!(matches!(
        hotfolder.on_error[0],
        Action::Webhook {
            timeout_seconds: 10,
            ..
        }
    ));
}

#[test]
fn defaults() {
    let config = config(&[hotfolder(
        "a",
        "mode = { batch = { quiet_seconds = 30, group = \"(?P<group>.+)\\\\.pdf\" } }\n\
         post_actions = [ { run = { program = \"/bin/true\" } } ]",
    )]);
    let h = &config.hotfolders[0];
    assert!(h.enabled && h.sidecar && !h.polling_only);
    assert_eq!(
        (
            h.concurrency,
            h.memory_mb,
            h.max_file_mb,
            h.stability.checks
        ),
        (1, 4096, 2048, 3)
    );
    assert!((h.timeout_minutes - 10.0).abs() < 1e-9);
    assert!((h.stability.interval_seconds - 2.0).abs() < 1e-9);
    assert!((h.stability.max_wait_minutes - 60.0).abs() < 1e-9);
    assert_eq!(h.filter.glob, ["*.pdf", "*.PDF"]);
    assert!(matches!(
        h.post_actions[0],
        Action::Run {
            timeout_seconds: 60,
            ..
        }
    ));
    assert!(matches!(&h.mode, Mode::Batch { group: Some(_), .. }));
    let service = &config.service;
    assert!((service.poll_seconds - 5.0).abs() < 1e-9);
    assert_eq!(service.retention_days, 30);
    for (cores, expected) in [(1, 1), (2, 1), (4, 2), (64, 4)] {
        assert_eq!(service.effective_max_parallel(cores), expected, "{cores}");
    }
}

#[test]
fn syntax_errors() {
    for text in [
        "schema_version = ",
        "schema_version = 1\nunknown = 2",
        "schema_version = 1\n[service]\nmax_paralel = 2",
        "schema_version = 1\n[service]\nmax_parallel = \"two\"",
        "schema_version = 1\n[service]\npoll_seconds = 0",
        "schema_version = 2",
    ] {
        let finding = parse(text).expect_err(text);
        assert_eq!(finding.code, codes::CONFIG_SYNTAX, "{text}");
        assert_eq!(finding.severity, Severity::Error);
    }
    let finding = parse("schema_version = 1\nunknown = 2").expect_err("unknown key");
    assert_eq!(finding.args["line"], "2");
    assert_eq!(finding.args["column"], "1");
    for extra in [
        "colour = 1",
        "post_actions = [ { copy = { to = \"/copy\", from = 1 } } ]",
    ] {
        let text = format!("schema_version = 1\n{}", hotfolder("a", extra));
        assert!(parse(&text).is_err(), "{extra}");
    }
    let bad_name = config(&[hotfolder("a", "").replace("name = \"a\"", "name = \"A b\"")]);
    one(&validate(&bad_name, &fake()), codes::CONFIG_SYNTAX);
}

#[test]
fn duplicate_names_and_shared_inputs() {
    let second = hotfolder("b", "").replace("name = \"b\"", "name = \"a\"");
    let findings = validate(&config(&[hotfolder("a", ""), second]), &fake());
    one(&findings, codes::DUPLICATE_NAME);

    let shared = hotfolder("b", "input_dir = \"/in/a\"");
    let findings = validate(&config(&[hotfolder("a", ""), shared]), &fake());
    let finding = one(&findings, codes::DIR_OVERLAP);
    assert_eq!(finding.field.as_deref(), Some("input_dir"));
}

#[test]
fn missing_and_overlapping_folders() {
    let finding = one(&check("output_dir = \"/nowhere\""), codes::DIR_MISSING);
    assert_eq!(finding.field.as_deref(), Some("output_dir"));

    let mut env = fake();
    env.dirs.insert("/in/b/x".into());
    let other = config(&[
        hotfolder("a", "output_dir = \"/in/b/x\""),
        hotfolder("b", ""),
    ]);
    let finding = one(&validate(&other, &env), codes::DIR_OVERLAP);
    assert_eq!(finding.args["name"], "b");
    let own = one(&check("done = { dir = \"/in/a\" }"), codes::DIR_OVERLAP);
    assert_eq!(own.field.as_deref(), Some("done"));
}

#[test]
fn template_and_parameters() {
    let missing = hotfolder("a", "").replace("booklet-saddle", "nothing");
    one(&validate(&config(&[missing]), &fake()), codes::TEMPLATE);
    for params in [
        "params = { colour = \"red\" }",
        "params = { sheet = \"A0\" }",
        "params = { bleed = \"3\" }",
        "params = { qty = \"1.5\" }",
        "params = { ratio = \"nan\" }",
        "params = { marks = \"maybe\" }",
        "params = { bleed = \"100mm\" }",
        "params = { bleed = \"-1mm\" }",
        "params = { qty = \"0\" }",
        "params = { qty = \"101\" }",
    ] {
        one(&check(params), codes::TEMPLATE);
    }
    let fine = "params = { sheet = \"SRA4\", bleed = \"0.125in\", qty = \"5\", ratio = \"1.5\", \
                marks = \"ja\", product = \"x\" }";
    assert_eq!(check(fine), []);
    // The limits themselves are allowed.
    assert_eq!(check("params = { bleed = \"50mm\", qty = \"100\" }"), []);
    assert_eq!(check("params = { bleed = \"0mm\", qty = \"1\" }"), []);
    // Every spelling the templates take for yes and no.
    for yes_no in ["yes", "No", "on", "OFF", "true", "nein", "1"] {
        assert_eq!(
            check(&format!("params = {{ marks = \"{yes_no}\" }}")),
            [],
            "{yes_no}"
        );
    }
}

#[test]
fn regular_expressions() {
    for extra in [
        "filter = { regex = \"(\" }",
        "filter = { glob = [\"[\"] }",
        "filename_vars = \"(?P<qty>\"",
        "filename_vars = \"(?P<colour>\\\\d)\"",
        "mode = { batch = { quiet_seconds = 1, group = \"(.+)\" } }",
        "mode = { batch = { quiet_seconds = 1, group = \"(\" } }",
    ] {
        one(&check(extra), codes::REGEX);
    }
    assert_eq!(check("filename_vars = \"(?P<qty>\\\\d+)x\""), []);
}

#[test]
fn cycles_name_the_chain() {
    let a = hotfolder("a", "post_actions = [ { chain = { hotfolder = \"b\" } } ]");
    let b = hotfolder("b", "on_error = [ { move = { to = \"/in/a\" } } ]");
    let finding = one(&validate(&config(&[a.clone(), b]), &fake()), codes::CYCLE);
    assert_eq!(finding.args["chain"], "a → b → a");

    let own = one(
        &check("post_actions = [ { copy = { to = \"/in/a\" } } ]"),
        codes::CYCLE,
    );
    assert_eq!(own.args["chain"], "a → a");

    // A chain without a way back, and a copy into a subfolder, are no circles.
    assert_eq!(validate(&config(&[a, hotfolder("b", "")]), &fake()), []);
    let sub = "post_actions = [ { copy = { to = \"/in/a\", subdir = \"x\" } } ]";
    assert_eq!(check(sub), []);
}

#[test]
fn actions() {
    for extra in [
        "post_actions = [ { run = { program = \"tool\" } } ]",
        "post_actions = [ { webhook = { url = \"ftp://x/y\" } } ]",
        "post_actions = [ { webhook = { url = \"https://\" } } ]",
        "post_actions = [ { webhook = { url = \"https://x\", header = \"A\" } } ]",
        "post_actions = [ { chain = { hotfolder = \"nobody\" } } ]",
        "post_actions = [ { copy = { to = \"\" } } ]",
        "post_actions = [ { copy = { to = \"/copy\", subdir = \"../x\" } } ]",
        "on_error = [ { move = { to = \"\" } } ]",
    ] {
        one(&check(extra), codes::ACTION);
    }
    let windows = Fake {
        windows: true,
        ..fake()
    };
    let run = "post_actions = [ { run = { program = 'C:\\tools\\x.exe' } } ]";
    assert_eq!(validate(&config(&[hotfolder("a", run)]), &windows), []);
}

#[test]
fn mapped_drives() {
    let extra = "post_actions = [ { copy = { to = 'P:\\out' } } ]";
    let config = config(&[hotfolder("a", extra)]);
    for (service, windows, severity) in [
        (true, true, Severity::Error),
        (false, true, Severity::Warning),
        (true, false, Severity::Warning),
    ] {
        let env = Fake {
            mapped: true,
            service,
            windows,
            ..fake()
        };
        let finding = one(&validate(&config, &env), codes::MAPPED_DRIVE);
        assert_eq!(finding.severity, severity);
    }
    assert_eq!(validate(&config, &fake()), []);
}

#[test]
fn warnings() {
    let http =
        "post_actions = [ { webhook = { url = \"http://u:secret@mis.example:80/h?t=1\" } } ]";
    let finding = one(&check(http), codes::HTTP);
    assert_eq!(finding.severity, Severity::Warning);
    assert_eq!(finding.args["host"], "mis.example");
    assert!(!format!("{finding:?}").contains("secret"));
    for url in [
        "http://localhost:8080/h",
        "http://127.0.0.1/h",
        "http://[::1]/h",
    ] {
        let local = format!("post_actions = [ {{ webhook = {{ url = \"{url}\" }} }} ]");
        assert_eq!(check(&local), [], "{url}");
    }

    let env = Fake {
        network: ["/in/a".into()].into(),
        ..fake()
    };
    let findings = validate(&config(&[hotfolder("a", "")]), &env);
    one(&findings, codes::NETWORK_EVENTS);
    assert_eq!(
        validate(&config(&[hotfolder("a", "polling_only = true")]), &env),
        []
    );

    let mut env = fake();
    env.dirs.insert("/in/errors".into());
    let sibling = "error_dir = \"/in/errors\"";
    let findings = validate(&config(&[hotfolder("a", sibling)]), &env);
    one(&findings, codes::NO_ERROR_ACTION);
    let handled = format!("{sibling}\non_error = [ {{ copy = {{ to = \"/copy\" }} }} ]");
    assert_eq!(validate(&config(&[hotfolder("a", &handled)]), &env), []);
}

#[test]
fn unknown_pattern_variables() {
    for extra in [
        "output_pattern = \"{nme}.pdf\"",
        "output_pattern = \"{param.colour}.pdf\"",
        "output_pattern = \"{name.pdf\"",
        "post_actions = [ { run = { program = \"/x\", args = [\"{sheet.index}\"] } } ]",
        "data = { pattern = \"{job}.csv\" }",
        "data = { pattern = \"sub/{name}.csv\" }",
    ] {
        one(&check(extra), codes::PATTERN);
    }
    let fine = "output_pattern = \"{name}-{sheet.index:02}{if side}_{side}{end}.pdf\"\n\
                post_actions = [ { run = { program = \"/x\", args = [\"{output}\", \
                \"{outputs_dir}\", \"{{\\\"a\\\":1}}\"] } } ]";
    assert_eq!(check(fine), []);
}

#[test]
fn every_code_has_a_text() {
    let i18n = I18n::new();
    for code in codes::ALL {
        for lang in Lang::ALL {
            assert!(i18n.has(lang, &message_id(code)), "{lang}: {code}");
        }
    }
    let finding = parse("x = ").expect_err("syntax");
    let args: Vec<(&str, &str)> = finding
        .args
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    let text = i18n.message(Lang::De, &finding.message_id(), &args);
    assert!(text.contains("Zeile 1") && !text.contains('$'), "{text}");
}

#[test]
fn sidecar_files() {
    let ok = br#"{"schema_version":1,"template":"template.flat-nup","params":{"qty":500,"a":"b"},
        "profile":"p.x","pages":{"a.pdf":"1-8, 13"},"output_subdir":"kunde/2026"}"#;
    let sidecar = parse_sidecar(ok).expect("valid");
    assert_eq!(sidecar.params["qty"].to_string(), "500");
    assert_eq!(sidecar.params["a"], ParamValue::Text("b".into()));

    let invalid = |text: &str| {
        let finding = parse_sidecar(text.as_bytes()).expect_err(text);
        assert_eq!(finding.code, codes::SIDECAR_INVALID, "{text}");
    };
    for field in [
        r#""output_subdir":"../x""#,
        r#""output_subdir":"/x""#,
        r#""output_subdir":"\\x""#,
        r#""output_subdir":"C:x""#,
        r#""output_subdir":"a//b""#,
        r#""output_subdir":"""#,
        r#""post_actions":[]"#,
        r#""template":"a/b""#,
        r#""template":"a\\b""#,
        r#""template":"x.spork-template""#,
        r#""profile":"../p""#,
        r#""params":{"/output/split":"x"}"#,
        r#""pages":{"../a.pdf":"1"}"#,
    ] {
        invalid(&format!("{{\"schema_version\":1,{field}}}"));
    }
    invalid(r#"{"schema_version":2}"#);
    invalid("{}");

    let mut bytes = br#"{"schema_version":1}"#.to_vec();
    bytes.resize(MAX_SIDECAR_BYTES, b' ');
    assert!(parse_sidecar(&bytes).is_ok());
    bytes.push(b' ');
    assert_eq!(
        parse_sidecar(&bytes).expect_err("too large").code,
        codes::SIDECAR_INVALID
    );
}

fn vars() -> Vars {
    Vars {
        name: "flyer{1}".into(),
        ext: "pdf".into(),
        hotfolder: "a".into(),
        job_id: "0192f0c1-2222-7000-8000-000000000000".into(),
        // 2026-12-07 12:30:05 UTC.
        now: 1_796_646_605,
        params: BTreeMap::from([("qty".to_owned(), "5/6".to_owned())]),
        group: "g:1".into(),
        output: Some("/out/a b.pdf".into()),
        outputs_dir: Some("/out".into()),
    }
}

#[test]
fn file_name_patterns() {
    let out = expand_pattern(
        "{name}_{ext}_{hotfolder}_{job}_{date}_{time}_{param.qty}_{group}.pdf",
        &vars(),
    )
    .expect("expands");
    assert_eq!(
        out,
        "flyer{{1}}_pdf_a_0192f0c1_2026-12-07_123005_5_6_g_1.pdf"
    );
    for variable in JOB_VARIABLES {
        if variable == "date" || variable == "time" {
            continue;
        }
        let pattern = format!("{{{variable}}}.pdf");
        assert_eq!(expand_pattern(&pattern, &vars()).expect(variable), pattern);
    }
    let kept = "{sheet.index:02}{date:%d.%m}{if side}-{side}{else}{{x}}{end}{upper(job.name)}.pdf";
    assert_eq!(expand_pattern(kept, &vars()).expect("job"), kept);
    assert_eq!(
        expand_pattern("a:b?*.pdf", &vars()).expect("clean"),
        "a_b__.pdf"
    );
    for bad in [
        "{nothing}",
        "{param.none}",
        "{name:02}",
        "{upper(name)}",
        "}",
        "{",
    ] {
        assert_eq!(
            expand_pattern(bad, &vars()).expect_err(bad).code,
            codes::PATTERN
        );
    }
    assert!(check_pattern("{param.x}", PatternKind::FileName, None).is_ok());
}

#[test]
fn long_and_reserved_names() {
    let long = "ä".repeat(300);
    let out = expand_pattern(&format!("{}.pdf", "a".repeat(300)), &vars()).expect("cut");
    assert_eq!(out.chars().count(), 200);
    assert!(out.ends_with("a.pdf"));
    // A job placeholder is never split.
    let pattern = format!("{}{{sheet.index:02}}", "x".repeat(195));
    assert_eq!(
        expand_pattern(&pattern, &vars()).expect("cut"),
        "x".repeat(195)
    );
    // A condition of the job loses its text, never its `{end}`: the pattern stays valid.
    let pattern = format!("{}{{if side}}-{{side}}{{end}}.pdf", "y".repeat(195));
    let out = expand_pattern(&pattern, &vars()).expect("cut");
    assert!(
        out.contains("{if side}") && out.ends_with("{end}.pdf"),
        "{out}"
    );
    assert!(spork_expr::Template::parse(&out).is_ok(), "{out}");
    // Names stay within 255 bytes of UTF-8, also with many wide characters.
    let wide = expand_pattern(&format!("{}.pdf", "ä".repeat(190)), &vars()).expect("cut");
    assert!(
        wide.len() <= 255 && wide.ends_with("ä.pdf"),
        "{}",
        wide.len()
    );
    // Incomplete conditions are refused by the check and by the expansion.
    for bad in ["{if side}front.pdf", "a{end}.pdf", "a{else}b.pdf"] {
        assert_eq!(
            check_pattern(bad, PatternKind::FileName, None)
                .expect_err(bad)
                .code,
            codes::PATTERN,
            "{bad}"
        );
        assert!(expand_pattern(bad, &vars()).is_err(), "{bad}");
    }
    for fine in [
        "{name}{if side}-{side}{end}_{date}.pdf",
        // Quotes and escapes inside a placeholder, as the template language reads them.
        "{if side == \"O'Reilly\"}a{else}b{end}.pdf",
        "{if side == 'x}y'}a{end}.pdf",
        "{if side == 'it\\'s'}a{end}.pdf",
    ] {
        assert!(
            check_pattern(fine, PatternKind::FileName, None).is_ok(),
            "{fine}"
        );
        assert!(expand_pattern(fine, &vars()).is_ok(), "{fine}");
    }
    assert_eq!(sanitize_file_name(&"b".repeat(300)).chars().count(), 200);
    assert!(sanitize_file_name(&long).len() <= 255);
    assert_eq!(sanitize_file_name("con.pdf"), "_con.pdf");
    assert_eq!(sanitize_file_name("COM1"), "_COM1");
    assert_eq!(sanitize_file_name("a."), "a_");
    assert_eq!(sanitize_file_name(".."), "._");
    assert_eq!(sanitize_file_name("a\tb/c"), "a_b_c");
}

#[test]
fn arguments_data_patterns_and_file_name_variables() {
    assert_eq!(
        expand_argument("--f={output}:{{{param.qty}}}", &vars()).expect("argument"),
        "--f=/out/a b.pdf:{5/6}"
    );
    // An escaped `{{output}}` is text: the program then runs once, not once per file.
    assert!(argument_uses("--f={output}", "output"));
    assert!(!argument_uses("--f={{output}}", "output"));
    assert!(argument_uses("{{{output}}}", "output"));
    assert!(!argument_uses("{outputs_dir}", "output"));
    assert_eq!(
        expand_data_pattern("{name}.csv", &vars()).expect("data"),
        "flyer{1}.csv"
    );
    assert!(expand_data_pattern("{date}.csv", &vars()).is_err());

    let regex = Regex::new(r"(?P<qty>\d+)x_(?P<product>\w+?)(?P<rest>_v\d)?\.pdf").expect("regex");
    assert_eq!(
        filename_params(&regex, "500x_flyer.pdf"),
        BTreeMap::from([
            ("product".to_owned(), "flyer".to_owned()),
            ("qty".to_owned(), "500".to_owned())
        ])
    );
    assert!(filename_params(&regex, "other.pdf").is_empty());
}

#[test]
fn schemas_are_json_and_closed() {
    for text in [config_schema(), sidecar_schema()] {
        let value: serde_json::Value = serde_json::from_str(&text).expect("json");
        assert!(
            value["title"]
                .as_str()
                .is_some_and(|t| t.contains("format version"))
        );
        assert_eq!(value["additionalProperties"], false);
    }
}

#[test]
fn the_real_environment_sees_the_file_system() {
    let root = tempfile::tempdir().expect("temp dir");
    for name in ["in", "out", "err"] {
        std::fs::create_dir(root.path().join(name)).expect("create");
    }
    let env = RealEnvironment::new(false, |id| fake().template(id));
    let dir = |name: &str| root.path().join(name);
    let text = |output: &Path| {
        format!(
            "schema_version = 1\n[[hotfolder]]\nname = \"a\"\ntemplate = \"template.booklet-saddle\"\n\
             input_dir = '{}'\noutput_dir = '{}'\nerror_dir = '{}'\ndone = \"delete\"\n\
             on_error = [ {{ move = {{ to = '{}' }} }} ]\n",
            dir("in").display(),
            output.display(),
            dir("err").display(),
            dir("out").display(),
        )
    };
    let config = parse(&text(&dir("out"))).expect("parses");
    assert_eq!(validate(&config, &env), []);
    // `..` does not hide that the folder is the input folder.
    let config = parse(&text(&dir("out").join("..").join("in"))).expect("parses");
    one(&validate(&config, &env), codes::DIR_OVERLAP);
}
