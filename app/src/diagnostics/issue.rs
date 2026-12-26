// SPDX-License-Identifier: GPL-3.0-or-later

//! The text of a bug report and the address that opens the issue page with it
//! (`docs/specs/ui/files.md` 9.2, 9.3). Nothing is sent: the app only hands the address to the
//! browser when the user clicks.

use std::fmt::Write as _;

use super::redact::Redactor;

/// The issue page of the project.
pub const DEFAULT_URL: &str = "https://github.com/Psychnix/spork-imposer/issues/new";
/// Most characters of the whole address.
pub const MAX_URL: usize = 6000;
/// Most characters of the title.
const TITLE: usize = 80;
/// What marks a text that was cut.
const CUT: &str = "\n…";

/// The issue page: `SPORK_ISSUES_URL` at the time of the build, else the one of the project.
#[must_use]
pub fn base_url() -> &'static str {
    option_env!("SPORK_ISSUES_URL")
        .filter(|url| !url.is_empty())
        .unwrap_or(DEFAULT_URL)
}

/// The report as it is sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    /// Title of the issue.
    pub title: String,
    /// Text of the issue.
    pub body: String,
    /// The whole address.
    pub url: String,
    /// How many parts were replaced.
    pub replaced: usize,
    /// The text was cut to keep the address short enough.
    pub truncated: bool,
}

/// What the user wrote and what the app filled in, redacted and put into an address of `base`.
#[must_use]
pub fn prepare(
    what: &str,
    details: &str,
    user: &str,
    host: &str,
    base: &str,
    fallback_title: &str,
) -> Prepared {
    let mut redactor = Redactor::new(user, host);
    let what = redactor.redact(what.trim());
    let details = redactor.redact(details.trim());
    let title: String = what
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or(fallback_title)
        .chars()
        .take(TITLE)
        .collect();
    let body = [what.as_str(), details.as_str()]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join("\n\n");
    let replaced = redactor.replaced();

    let full = address(base, &title, &body);
    if full.len() <= MAX_URL {
        return Prepared {
            title,
            body,
            url: full,
            replaced,
            truncated: false,
        };
    }
    // The longest beginning whose address fits, with the mark.
    let ends: Vec<usize> = body.char_indices().map(|(at, _)| at).collect();
    let fits =
        |end: &usize| address(base, &title, &format!("{}{CUT}", &body[..*end])).len() <= MAX_URL;
    let keep = ends.partition_point(fits);
    let end = keep.checked_sub(1).map_or(0, |i| ends[i]);
    let body = format!("{}{CUT}", &body[..end]);
    let url = address(base, &title, &body);
    Prepared {
        title,
        body,
        url,
        replaced,
        truncated: true,
    }
}

fn address(base: &str, title: &str, body: &str) -> String {
    let join = if base.contains('?') { '&' } else { '?' };
    format!("{base}{join}title={}&body={}", encode(title), encode(body))
}

/// Percent encoding of everything but the unreserved characters of an address.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(char::from(byte));
        } else {
            // Writing into a string does not fail.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(what: &str, details: &str) -> Prepared {
        prepare(what, details, "maria", "press-pc", DEFAULT_URL, "Report")
    }

    #[test]
    fn title_and_text_are_percent_encoded() {
        let p = make("Cut & fold fail\nmore", "Version: 1");
        assert_eq!(p.title, "Cut & fold fail");
        assert_eq!(p.body, "Cut & fold fail\nmore\n\nVersion: 1");
        assert_eq!(
            p.url,
            format!(
                "{DEFAULT_URL}?title=Cut%20%26%20fold%20fail&body=Cut%20%26%20fold%20fail%0Amore%0A%0AVersion%3A%201"
            )
        );
        assert!(!p.truncated);
        assert_eq!(p.replaced, 0);
    }

    #[test]
    fn the_text_is_redacted_and_counted() {
        let p = make(
            "maria cannot open /home/maria/kunde.pdf",
            "token AbCd1234EfGh5678IjKl9012MnOp3456",
        );
        assert_eq!(p.title, "<user> cannot open <datei-1>.pdf");
        assert!(p.body.ends_with("token <entfernt>"));
        assert_eq!(p.replaced, 3);
        assert!(!p.url.contains("kunde"));
    }

    #[test]
    fn a_long_text_is_cut_to_fit() {
        let p = make(&"ä ".repeat(5000), "x");
        assert!(p.truncated);
        assert!(p.url.len() <= MAX_URL);
        assert!(p.url.len() > MAX_URL - 40, "{}", p.url.len());
        assert!(p.body.ends_with(CUT));
    }

    #[test]
    fn an_empty_report_has_the_fallback_title_and_a_base_with_a_query_is_joined() {
        let p = prepare("", "", "", "", "https://example.org/n?x=1", "Report");
        assert_eq!(p.url, "https://example.org/n?x=1&title=Report&body=");
    }
}
