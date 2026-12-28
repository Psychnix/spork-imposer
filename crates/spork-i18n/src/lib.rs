// SPDX-License-Identifier: GPL-3.0-or-later

//! Translated texts for the Rust side (Fluent, German and English).
//!
//! The message files live in `resources/i18n/<lang>/*.ftl` and are embedded at build time.
//! German is the reference language: a message missing in English falls back to German, a
//! message missing in both gives its id, so a gap never hides a finding.

use std::borrow::Cow;
use std::fmt;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use spork_expr::ExprError;
use spork_model::Issue;
use spork_model::suggest::{ReasonKind, SuggestReason, Suggestions};
use unic_langid::LanguageIdentifier;

/// A user interface language.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Lang {
    /// German.
    #[default]
    De,
    /// English.
    En,
}

impl Lang {
    /// All languages, reference language first.
    pub const ALL: [Lang; 2] = [Lang::De, Lang::En];

    /// The language tag, e.g. `"de"`.
    #[must_use]
    pub fn tag(self) -> &'static str {
        match self {
            Lang::De => "de",
            Lang::En => "en",
        }
    }

    /// The language for a tag such as `"de-AT"` or `"en_US"`; `None` if not supported.
    #[must_use]
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag.split(['-', '_']).next()?.to_ascii_lowercase();
        Lang::ALL.into_iter().find(|l| l.tag() == primary)
    }

    fn langid(self) -> LanguageIdentifier {
        // The tags are constant and valid.
        self.tag().parse().unwrap_or_default()
    }

    fn index(self) -> usize {
        match self {
            Lang::De => 0,
            Lang::En => 1,
        }
    }
}

impl fmt::Display for Lang {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

/// The embedded message files: language, file name, content.
pub const FILES: &[(Lang, &str, &str)] = &[
    (
        Lang::De,
        "issues.ftl",
        include_str!("../../../resources/i18n/de/issues.ftl"),
    ),
    (
        Lang::De,
        "expr.ftl",
        include_str!("../../../resources/i18n/de/expr.ftl"),
    ),
    (
        Lang::De,
        "session.ftl",
        include_str!("../../../resources/i18n/de/session.ftl"),
    ),
    (
        Lang::De,
        "app.ftl",
        include_str!("../../../resources/i18n/de/app.ftl"),
    ),
    (
        Lang::De,
        "suggest.ftl",
        include_str!("../../../resources/i18n/de/suggest.ftl"),
    ),
    (
        Lang::De,
        "cutdata.ftl",
        include_str!("../../../resources/i18n/de/cutdata.ftl"),
    ),
    (
        Lang::De,
        "report.ftl",
        include_str!("../../../resources/i18n/de/report.ftl"),
    ),
    (
        Lang::De,
        "canvas.ftl",
        include_str!("../../../resources/i18n/de/canvas.ftl"),
    ),
    (
        Lang::De,
        "ui.ftl",
        include_str!("../../../resources/i18n/de/ui.ftl"),
    ),
    (
        Lang::De,
        "commands.ftl",
        include_str!("../../../resources/i18n/de/commands.ftl"),
    ),
    (
        Lang::De,
        "inspector.ftl",
        include_str!("../../../resources/i18n/de/inspector.ftl"),
    ),
    (
        Lang::De,
        "panels.ftl",
        include_str!("../../../resources/i18n/de/panels.ftl"),
    ),
    (
        Lang::De,
        "gallery.ftl",
        include_str!("../../../resources/i18n/de/gallery.ftl"),
    ),
    (
        Lang::De,
        "settings.ftl",
        include_str!("../../../resources/i18n/de/settings.ftl"),
    ),
    (
        Lang::De,
        "hotfolder.ftl",
        include_str!("../../../resources/i18n/de/hotfolder.ftl"),
    ),
    (
        Lang::En,
        "issues.ftl",
        include_str!("../../../resources/i18n/en/issues.ftl"),
    ),
    (
        Lang::En,
        "expr.ftl",
        include_str!("../../../resources/i18n/en/expr.ftl"),
    ),
    (
        Lang::En,
        "session.ftl",
        include_str!("../../../resources/i18n/en/session.ftl"),
    ),
    (
        Lang::En,
        "app.ftl",
        include_str!("../../../resources/i18n/en/app.ftl"),
    ),
    (
        Lang::En,
        "suggest.ftl",
        include_str!("../../../resources/i18n/en/suggest.ftl"),
    ),
    (
        Lang::En,
        "cutdata.ftl",
        include_str!("../../../resources/i18n/en/cutdata.ftl"),
    ),
    (
        Lang::En,
        "report.ftl",
        include_str!("../../../resources/i18n/en/report.ftl"),
    ),
    (
        Lang::En,
        "canvas.ftl",
        include_str!("../../../resources/i18n/en/canvas.ftl"),
    ),
    (
        Lang::En,
        "ui.ftl",
        include_str!("../../../resources/i18n/en/ui.ftl"),
    ),
    (
        Lang::En,
        "commands.ftl",
        include_str!("../../../resources/i18n/en/commands.ftl"),
    ),
    (
        Lang::En,
        "inspector.ftl",
        include_str!("../../../resources/i18n/en/inspector.ftl"),
    ),
    (
        Lang::En,
        "panels.ftl",
        include_str!("../../../resources/i18n/en/panels.ftl"),
    ),
    (
        Lang::En,
        "gallery.ftl",
        include_str!("../../../resources/i18n/en/gallery.ftl"),
    ),
    (
        Lang::En,
        "settings.ftl",
        include_str!("../../../resources/i18n/en/settings.ftl"),
    ),
    (
        Lang::En,
        "hotfolder.ftl",
        include_str!("../../../resources/i18n/en/hotfolder.ftl"),
    ),
];

/// The loaded messages of all languages.
pub struct I18n {
    bundles: Vec<FluentBundle<FluentResource>>,
}

impl fmt::Debug for I18n {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("I18n").finish_non_exhaustive()
    }
}

impl Default for I18n {
    fn default() -> Self {
        Self::new()
    }
}

impl I18n {
    /// Loads the embedded message files.
    ///
    /// # Panics
    /// When an embedded file has a syntax error or a duplicate id; the tests rule that out.
    #[must_use]
    pub fn new() -> Self {
        let bundles = Lang::ALL
            .into_iter()
            .map(|lang| {
                let mut bundle = FluentBundle::new_concurrent(vec![lang.langid()]);
                // Only left-to-right languages; isolation marks would end up in logs and files.
                bundle.set_use_isolating(false);
                for &(l, name, text) in FILES {
                    if l != lang {
                        continue;
                    }
                    let resource = FluentResource::try_new(text.to_owned())
                        .unwrap_or_else(|(_, e)| panic!("{lang}/{name}: {e:?}"));
                    bundle
                        .add_resource(resource)
                        .unwrap_or_else(|e| panic!("{lang}/{name}: {e:?}"));
                }
                bundle
            })
            .collect();
        Self { bundles }
    }

    /// Whether a language has a message.
    #[must_use]
    pub fn has(&self, lang: Lang, id: &str) -> bool {
        self.bundles[lang.index()].has_message(id)
    }

    /// The text of a message. Missing messages fall back to German, then to the id.
    #[must_use]
    pub fn message(&self, lang: Lang, id: &str, args: &[(&str, &str)]) -> String {
        let mut fluent_args = FluentArgs::new();
        for &(name, value) in args {
            fluent_args.set(name.to_owned(), arg_value(value));
        }
        for l in [lang, Lang::De] {
            if let Some(text) = self.format(l, id, &fluent_args) {
                return text;
            }
        }
        id.to_owned()
    }

    fn format(&self, lang: Lang, id: &str, args: &FluentArgs<'_>) -> Option<String> {
        let bundle = &self.bundles[lang.index()];
        let pattern = bundle.get_message(id)?.value()?;
        let mut errors = Vec::new();
        let text = bundle.format_pattern(pattern, Some(args), &mut errors);
        Some(text.into_owned())
    }

    /// The text of a finding.
    #[must_use]
    pub fn issue(&self, lang: Lang, issue: &Issue) -> String {
        let args: Vec<(&str, &str)> = issue
            .args
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        self.message(lang, &issue.code.message_id(), &args)
    }

    /// The text of an error in an expression, text template or page range.
    #[must_use]
    pub fn expr_error(&self, lang: Lang, error: &ExprError) -> String {
        let args = error.kind.args();
        let args: Vec<(&str, &str)> = args.iter().map(|(k, v)| (*k, v.as_str())).collect();
        self.message(lang, &expr_message_id(error), &args)
    }
}

impl I18n {
    /// Why a layout suggestion is shown, with its value and the best of the others: counts as
    /// whole numbers, the sheet utilisation in percent with one decimal.
    #[must_use]
    pub fn suggest_reason(&self, lang: Lang, reason: &SuggestReason) -> String {
        let write = |v: f64| match reason.kind {
            ReasonKind::Utilization => {
                let text = format!("{:.1}", 100.0 * v);
                match lang {
                    Lang::De => text.replace('.', ","),
                    Lang::En => text,
                }
            }
            _ => format!("{v:.0}"),
        };
        let (value, other) = (write(reason.value), write(reason.other));
        self.message(
            lang,
            &reason.kind.message_id(),
            &[("value", &value), ("other", &other)],
        )
    }

    /// The state of a run of the auto-planning, with the number of candidates.
    #[must_use]
    pub fn suggest_status(&self, lang: Lang, suggestions: &Suggestions) -> String {
        let (valid, candidates) = (
            suggestions.valid.to_string(),
            suggestions.candidates.to_string(),
        );
        self.message(
            lang,
            &suggestions.status.message_id(),
            &[("valid", &valid), ("candidates", &candidates)],
        )
    }
}

/// Fluent id of an expression error.
#[must_use]
pub fn expr_message_id(error: &ExprError) -> String {
    format!("expr-{}", error.kind.code())
}

/// Whole numbers become Fluent numbers so that plural selectors work; everything else stays
/// text, written as given.
fn arg_value(value: &str) -> FluentValue<'static> {
    let is_integer = !value.is_empty()
        && value
            .trim_start_matches('-')
            .chars()
            .all(|c| c.is_ascii_digit())
        && value != "-";
    match value.parse::<i64>() {
        Ok(n) if is_integer => FluentValue::from(n),
        _ => FluentValue::String(Cow::Owned(value.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use spork_expr::{ErrorKind, Span};
    use spork_model::{IssueCode, IssueLoc};

    use super::*;

    /// Message ids and the variables each one uses, from the raw file text.
    fn variables(lang: Lang) -> Vec<(String, BTreeSet<String>)> {
        let mut out: Vec<(String, BTreeSet<String>)> = Vec::new();
        for &(l, _, text) in FILES {
            if l != lang {
                continue;
            }
            for line in text.lines() {
                if line.starts_with('#') || line.trim().is_empty() {
                    continue;
                }
                if !line.starts_with(' ')
                    && let Some((id, _)) = line.split_once(" =")
                {
                    out.push((id.to_owned(), BTreeSet::new()));
                }
                let Some((_, vars)) = out.last_mut().map(|(id, v)| (id.clone(), v)) else {
                    continue;
                };
                let mut rest = line;
                while let Some(pos) = rest.find('$') {
                    rest = &rest[pos + 1..];
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
                        .collect();
                    vars.insert(name);
                }
            }
        }
        out.sort();
        out
    }

    #[test]
    fn languages_have_the_same_messages_and_variables() {
        let de = variables(Lang::De);
        let en = variables(Lang::En);
        assert_eq!(de, en);
        let ids: BTreeSet<&String> = de.iter().map(|(id, _)| id).collect();
        assert_eq!(ids.len(), de.len(), "duplicate ids");
    }

    #[test]
    fn every_issue_code_has_a_text() {
        let i18n = I18n::new();
        for &code in IssueCode::ALL {
            for lang in Lang::ALL {
                assert!(
                    i18n.has(lang, &code.message_id()),
                    "{lang}: {}",
                    code.message_id()
                );
            }
        }
        // And no text without a code.
        let ids: BTreeSet<String> = IssueCode::ALL.iter().map(|c| c.message_id()).collect();
        for (id, _) in variables(Lang::De) {
            if id.starts_with("issue-") {
                assert!(ids.contains(&id), "{id} has no issue code");
            }
        }
    }

    #[test]
    fn suggestions_have_texts_with_their_figures() {
        use spork_model::suggest::{CostBasis, SuggestStatus};
        let i18n = I18n::new();
        let mut ids: BTreeSet<String> = ReasonKind::ALL.iter().map(|k| k.message_id()).collect();
        ids.extend(SuggestStatus::ALL.iter().map(|s| s.message_id()));
        ids.extend([CostBasis::Money, CostBasis::Points].map(|b| b.message_id().to_owned()));
        for id in &ids {
            for lang in Lang::ALL {
                assert!(i18n.has(lang, id), "{lang}: {id}");
            }
        }
        // And no text without a reason, state or basis.
        for (id, _) in variables(Lang::De) {
            if id.starts_with("suggest-") {
                assert!(ids.contains(&id), "{id} names nothing");
            }
        }
        let folds = SuggestReason {
            kind: ReasonKind::Folds,
            value: 20_000.0,
            other: 40_000.0,
        };
        assert_eq!(
            i18n.suggest_reason(Lang::De, &folds),
            "Weniger Falzbogen: 20000 statt 40000"
        );
        let use_ = SuggestReason {
            kind: ReasonKind::Utilization,
            value: 0.8633,
            other: 0.71,
        };
        assert_eq!(
            i18n.suggest_reason(Lang::De, &use_),
            "Bessere Bogenausnutzung: 86,3 % statt 71,0 %"
        );
        assert_eq!(
            i18n.suggest_reason(Lang::En, &use_),
            "Better sheet utilisation: 86.3% instead of 71.0%"
        );
        let none = Suggestions {
            status: SuggestStatus::NoneValid,
            list: Vec::new(),
            basis: CostBasis::Points,
            candidates: 24,
            valid: 0,
        };
        assert_eq!(
            i18n.suggest_status(Lang::De, &none),
            "Kein Kandidat hält die harten Regeln ein (24 geprüft)."
        );
        assert_eq!(
            i18n.suggest_status(Lang::En, &none),
            "No candidate keeps the hard rules (24 checked)."
        );
    }

    fn all_expr_errors() -> Vec<ErrorKind> {
        vec![
            ErrorKind::UnexpectedChar('§'),
            ErrorKind::BadNumber,
            ErrorKind::UnknownUnit("km".into()),
            ErrorKind::UnterminatedString,
            ErrorKind::BadEscape('q'),
            ErrorKind::UnexpectedToken("')'".into()),
            ErrorKind::UnexpectedEnd,
            ErrorKind::UnclosedPlaceholder,
            ErrorKind::UnbalancedIf,
            ErrorKind::UnknownVariable("sheet.foo".into()),
            ErrorKind::UnknownFunction("sqrt".into()),
            ErrorKind::WrongArgumentCount {
                function: "min".into(),
                expected: "2".into(),
            },
            ErrorKind::TypeMismatch("text + bool".into()),
            ErrorKind::DivisionByZero,
            ErrorKind::BadFormat("%Q".into()),
            ErrorKind::PageOutOfRange {
                page: 13,
                count: 12,
            },
            ErrorKind::BadStep,
        ]
    }

    #[test]
    fn every_expression_error_has_a_text_with_its_values() {
        let i18n = I18n::new();
        let expr_ids: BTreeSet<String> = variables(Lang::De)
            .into_iter()
            .map(|(id, _)| id)
            // The descriptions of variables and functions (`expr-var-…`, `expr-fn-…`) share the
            // file; they are not errors.
            .filter(|id| {
                id.starts_with("expr-")
                    && !id.starts_with("expr-var-")
                    && !id.starts_with("expr-fn-")
            })
            .collect();
        let mut seen = BTreeSet::new();
        for kind in all_expr_errors() {
            let error = ExprError::new(kind, Span { start: 0, end: 1 });
            let id = expr_message_id(&error);
            seen.insert(id.clone());
            for lang in Lang::ALL {
                assert!(i18n.has(lang, &id), "{lang}: {id}");
                let text = i18n.expr_error(lang, &error);
                for (_, value) in error.kind.args() {
                    assert!(
                        text.contains(&value),
                        "{lang}: {id}: {text:?} lacks {value:?}"
                    );
                }
                assert!(!text.contains('{') || id == "expr-unbalanced-if", "{text}");
            }
        }
        assert_eq!(seen, expr_ids);
    }

    #[test]
    fn findings_are_formatted_with_their_arguments() {
        let i18n = I18n::new();
        let issue = Issue::new(IssueCode::PageIndexOutOfRange, IssueLoc::Job)
            .arg("page", 13)
            .arg("count", 12);
        assert_eq!(
            i18n.issue(Lang::De, &issue),
            "Seite 13 gibt es nicht; die Quelle hat 12 Seiten."
        );
        assert_eq!(
            i18n.issue(Lang::En, &issue),
            "There is no page 13; the source has 12 pages."
        );
        let issue = Issue::new(IssueCode::PdfxNotLabeled, IssueLoc::Job)
            .arg("standard", "PDF/X-4")
            .arg("reason", "font")
            .arg("font", "Arial");
        assert_eq!(
            i18n.issue(Lang::De, &issue),
            "Die Ausgabe wird nicht als PDF/X-4 gekennzeichnet: Die Schrift Arial ist nicht \
             eingebettet."
        );
        assert_eq!(
            i18n.issue(Lang::En, &issue),
            "The output is not labelled PDF/X-4: The font Arial is not embedded."
        );
        let issue = Issue::new(IssueCode::UnknownReference, IssueLoc::Job)
            .arg("kind", "part")
            .arg("id", "abc");
        assert_eq!(
            i18n.issue(Lang::De, &issue),
            "Den Produktteil abc gibt es nicht."
        );
        let error = ExprError::new(ErrorKind::UnbalancedIf, Span { start: 0, end: 1 });
        assert_eq!(
            i18n.expr_error(Lang::De, &error),
            "„{if}“ und „{end}“ passen nicht zusammen."
        );
    }

    #[test]
    fn fallbacks_and_tags() {
        let i18n = I18n::new();
        assert_eq!(
            i18n.message(Lang::En, "no-such-message", &[]),
            "no-such-message"
        );
        assert_eq!(Lang::from_tag("de-AT"), Some(Lang::De));
        assert_eq!(Lang::from_tag("en_US"), Some(Lang::En));
        assert_eq!(Lang::from_tag("fr"), None);
        assert!(matches!(arg_value("12"), FluentValue::Number(_)));
        assert!(matches!(arg_value("-3"), FluentValue::Number(_)));
        assert!(matches!(arg_value("1.5"), FluentValue::String(_)));
        assert!(matches!(arg_value("-"), FluentValue::String(_)));
    }

    #[test]
    fn bundles_can_be_shared_between_threads() {
        fn shareable<T: Send + Sync>() {}
        shareable::<I18n>();
    }
}
