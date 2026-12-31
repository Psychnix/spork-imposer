// SPDX-License-Identifier: GPL-3.0-or-later

//! The command line generator (spec `hotfolder.md` 12.5): a template with its parameters, input
//! files and an output folder as real paths or placeholders give the call of `spork impose`
//! to copy. Paths are quoted the same way as in `automation.copy_cli`.

use std::collections::BTreeMap;

/// What the generator is filled in with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CliForm {
    /// Id of the template.
    pub template: String,
    /// Parameters of the template that differ from its defaults.
    pub params: BTreeMap<String, String>,
    /// Input files as typed or chosen; none gives a placeholder.
    pub inputs: Vec<String>,
    /// Output folder; empty gives a placeholder.
    pub output: String,
    /// `--json`.
    pub json: bool,
    /// `--now` with this time.
    pub now: Option<String>,
    /// `--profile` with this output profile.
    pub profile: Option<String>,
}

/// The words that stand where the form is still empty, in the language of the program.
#[derive(Clone, Copy, Debug)]
pub struct Placeholders<'a> {
    /// For the template.
    pub template: &'a str,
    /// For the input files.
    pub input: &'a str,
    /// For the output folder.
    pub output: &'a str,
}

impl CliForm {
    /// The call of `spork impose` for this form; `windows` quotes for the Windows command line.
    #[must_use]
    pub fn command(&self, empty: Placeholders<'_>, windows: bool) -> String {
        let mut words = vec!["spork".to_owned(), "impose".to_owned()];
        words.push("--template".to_owned());
        words.push(word(non_empty(&self.template, empty.template), windows));
        for (name, value) in &self.params {
            words.push("--set".to_owned());
            words.push(word(&format!("{name}={value}"), windows));
        }
        let inputs: Vec<&str> = self
            .inputs
            .iter()
            .map(|i| i.trim())
            .filter(|i| !i.is_empty())
            .collect();
        if inputs.is_empty() {
            words.push(quote(empty.input, windows));
        }
        words.extend(inputs.into_iter().map(|i| quote(i, windows)));
        words.push("-o".to_owned());
        words.push(quote(non_empty(self.output.trim(), empty.output), windows));
        if let Some(profile) = self.profile.as_deref().filter(|p| !p.trim().is_empty()) {
            words.push("--profile".to_owned());
            words.push(word(profile.trim(), windows));
        }
        if self.json {
            words.push("--json".to_owned());
        }
        if let Some(now) = self.now.as_deref().filter(|n| !n.trim().is_empty()) {
            words.push("--now".to_owned());
            words.push(word(now.trim(), windows));
        }
        words.join(" ")
    }
}

fn non_empty<'a>(text: &'a str, otherwise: &'a str) -> &'a str {
    if text.is_empty() { otherwise } else { text }
}

/// A word left as it is when the command line reads it unchanged, else quoted.
fn word(text: &str, windows: bool) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-+:=,/@".contains(c));
    if plain {
        text.to_owned()
    } else {
        quote(text, windows)
    }
}

/// A path in double quotes for the command line of the system.
#[must_use]
pub fn quote(path: &str, windows: bool) -> String {
    if windows {
        // The rules of the Windows command line: backslashes stay as they are unless a quote
        // follows; before a quote of the text they are doubled and the quote escaped, before
        // the closing quote they are doubled (`C:\`).
        let mut out = String::from("\"");
        let mut slashes = 0;
        for c in path.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.push_str(&"\\".repeat(slashes * 2 + 1));
                    out.push('"');
                    slashes = 0;
                }
                _ => {
                    out.push_str(&"\\".repeat(slashes));
                    out.push(c);
                    slashes = 0;
                }
            }
        }
        out.push_str(&"\\".repeat(slashes * 2));
        out.push('"');
        out
    } else {
        let mut out = String::from("\"");
        for c in path.chars() {
            if matches!(c, '"' | '\\' | '$' | '`') {
                out.push('\\');
            }
            out.push(c);
        }
        out.push('"');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: Placeholders<'static> = Placeholders {
        template: "<template>",
        input: "<input.pdf>",
        output: "<output folder>",
    };

    #[test]
    fn an_empty_form_gives_placeholders_that_the_shell_does_not_redirect() {
        assert_eq!(
            CliForm::default().command(EMPTY, false),
            r#"spork impose --template "<template>" "<input.pdf>" -o "<output folder>""#
        );
    }

    #[test]
    fn a_filled_form_gives_the_whole_call() {
        let form = CliForm {
            template: "template.flat-nup".to_owned(),
            params: BTreeMap::from([
                ("bleed".to_owned(), "3mm".to_owned()),
                ("title".to_owned(), "Spring sale".to_owned()),
            ]),
            inputs: vec![
                "/in/a.pdf".to_owned(),
                "  ".to_owned(),
                "/in/b c.pdf".to_owned(),
            ],
            output: "/out".to_owned(),
            json: true,
            now: Some("2026-12-30T12:00:00Z".to_owned()),
            profile: Some("profile.offset".to_owned()),
        };
        assert_eq!(
            form.command(EMPTY, false),
            "spork impose --template template.flat-nup --set bleed=3mm \
             --set \"title=Spring sale\" \"/in/a.pdf\" \"/in/b c.pdf\" -o \"/out\" \
             --profile profile.offset --json --now 2026-12-30T12:00:00Z"
        );
    }

    #[test]
    fn switches_without_a_value_stay_out() {
        let form = CliForm {
            template: "t".to_owned(),
            inputs: vec!["a.pdf".to_owned()],
            output: "out".to_owned(),
            now: Some(String::new()),
            profile: Some(" ".to_owned()),
            ..CliForm::default()
        };
        assert_eq!(
            form.command(EMPTY, false),
            r#"spork impose --template t "a.pdf" -o "out""#
        );
    }

    #[test]
    fn a_parameter_with_quotes_keeps_them_on_windows() {
        let form = CliForm {
            template: "t".to_owned(),
            params: BTreeMap::from([("title".to_owned(), r#"Say "Hello""#.to_owned())]),
            ..CliForm::default()
        };
        let call = form.command(EMPTY, true);
        assert!(call.contains(r#"--set "title=Say \"Hello\"""#), "{call}");
    }

    #[test]
    fn paths_are_quoted_for_the_system() {
        assert_eq!(quote(r"C:\out\", true), r#""C:\out\\""#);
        // A quote of the text is escaped, and so are the backslashes before it.
        assert_eq!(quote(r#"a\"b"#, true), r#""a\\\"b""#);
        assert_eq!(quote(r#"/a "b" $c"#, false), r#""/a \"b\" \$c""#);
        let form = CliForm {
            template: "t".to_owned(),
            inputs: vec![r"\\server\hot\a.pdf".to_owned()],
            output: r"\\server\out\".to_owned(),
            ..CliForm::default()
        };
        assert_eq!(
            form.command(EMPTY, true),
            r#"spork impose --template t "\\server\hot\a.pdf" -o "\\server\out\\""#
        );
    }
}
