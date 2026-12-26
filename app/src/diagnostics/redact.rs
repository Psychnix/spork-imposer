// SPDX-License-Identifier: GPL-3.0-or-later

//! Removing what must not leave the computer (`docs/specs/ui/files.md` 9.3): absolute paths
//! become `<datei-n>.<ext>` or `<ordner-n>` with one number per path, the names of the user and
//! of the computer become `<user>` and `<host>`, and what looks like a key becomes
//! `<entfernt>`. The functions are pure; a [`Redactor`] only keeps the numbers it gave out.
//!
//! In doubt more is removed: a path that may go on behind a space is taken up to the part that
//! looks like the rest of it.

use std::collections::HashMap;

/// What stands for a string that looks like a key.
pub const REMOVED: &str = "<entfernt>";

/// Least length of a run that looks like a key.
const KEY_LENGTH: usize = 32;
/// How many words behind a space are looked at to see whether a path goes on.
const LOOK_AHEAD: usize = 6;

/// Numbers and names of one package or one report.
#[derive(Debug, Default)]
pub struct Redactor {
    names: Vec<(Vec<char>, &'static str)>,
    paths: HashMap<String, usize>,
    replaced: usize,
}

/// A piece of the text: still to be looked at, or already a replacement.
enum Piece {
    Text(Vec<char>),
    Done(String),
}

impl Redactor {
    /// Numbers start at 1; names shorter than two characters are left alone.
    #[must_use]
    pub fn new(user: &str, host: &str) -> Self {
        let mut names = Vec::new();
        for (name, mark) in [(user, "<user>"), (host, "<host>")] {
            let chars: Vec<char> = name.chars().collect();
            if chars.len() >= 2 {
                names.push((chars, mark));
            }
        }
        // The longer name first, in case one holds the other.
        names.sort_by_key(|(n, _)| std::cmp::Reverse(n.len()));
        Self {
            names,
            ..Self::default()
        }
    }

    /// How many replacements were made so far.
    #[must_use]
    pub fn replaced(&self) -> usize {
        self.replaced
    }

    /// `text` with paths, names and keys replaced.
    #[must_use]
    pub fn redact(&mut self, text: &str) -> String {
        let pieces = self.paths_of(&text.chars().collect::<Vec<_>>());
        let pieces = self.each(pieces, Self::keys_of);
        let pieces = self.each(pieces, Self::names_of);
        pieces
            .into_iter()
            .map(|p| match p {
                Piece::Text(t) => t.into_iter().collect(),
                Piece::Done(d) => d,
            })
            .collect()
    }

    fn each(
        &mut self,
        pieces: Vec<Piece>,
        act: fn(&mut Self, &[char]) -> Vec<Piece>,
    ) -> Vec<Piece> {
        let mut out = Vec::new();
        for piece in pieces {
            match piece {
                Piece::Text(t) => out.extend(act(self, &t)),
                done @ Piece::Done(_) => out.push(done),
            }
        }
        out
    }

    fn paths_of(&mut self, text: &[char]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut kept = 0;
        let mut at = 0;
        while at < text.len() {
            if let Some(body) = path_start(text, at) {
                let end = path_end(text, at, body);
                if is_path(&text[at..end]) {
                    pieces.push(Piece::Text(text[kept..at].to_vec()));
                    pieces.push(Piece::Done(self.number(&text[at..end])));
                    kept = end;
                    at = end;
                    continue;
                }
                at = end.max(at + 1);
                continue;
            }
            at += 1;
        }
        pieces.push(Piece::Text(text[kept..].to_vec()));
        pieces
    }

    /// The placeholder of a path; the same path gets the same number.
    fn number(&mut self, path: &[char]) -> String {
        let key = normal(path);
        let next = self.paths.len() + 1;
        let number = *self.paths.entry(key.clone()).or_insert(next);
        self.replaced += 1;
        match extension(&key) {
            Some(ext) => format!("<datei-{number}>.{ext}"),
            None => format!("<ordner-{number}>"),
        }
    }

    fn keys_of(&mut self, text: &[char]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut kept = 0;
        let mut at = 0;
        while at < text.len() {
            if !is_key_char(text[at]) {
                at += 1;
                continue;
            }
            let end = text[at..]
                .iter()
                .position(|c| !is_key_char(*c))
                .map_or(text.len(), |n| at + n);
            if looks_like_key(&text[at..end]) {
                pieces.push(Piece::Text(text[kept..at].to_vec()));
                pieces.push(Piece::Done(REMOVED.to_owned()));
                self.replaced += 1;
                kept = end;
            }
            at = end;
        }
        pieces.push(Piece::Text(text[kept..].to_vec()));
        pieces
    }

    fn names_of(&mut self, text: &[char]) -> Vec<Piece> {
        let mut pieces = Vec::new();
        let mut kept = 0;
        let mut at = 0;
        while at < text.len() {
            let before_ok = at == 0 || !is_word(text[at - 1]);
            let found = before_ok
                .then(|| {
                    self.names.iter().find_map(|(name, mark)| {
                        let end = at + name.len();
                        (end <= text.len()
                            && same_ignoring_case(&text[at..end], name)
                            && (end == text.len() || !is_word(text[end])))
                        .then_some((end, *mark))
                    })
                })
                .flatten();
            if let Some((end, mark)) = found {
                pieces.push(Piece::Text(text[kept..at].to_vec()));
                pieces.push(Piece::Done(mark.to_owned()));
                self.replaced += 1;
                kept = end;
                at = end;
            } else {
                at += 1;
            }
        }
        pieces.push(Piece::Text(text[kept..].to_vec()));
        pieces
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric()
}

fn same_ignoring_case(a: &[char], b: &[char]) -> bool {
    a.iter()
        .zip(b)
        .all(|(x, y)| x.to_lowercase().eq(y.to_lowercase()))
}

fn is_key_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=' | '_' | '-')
}

fn looks_like_key(run: &[char]) -> bool {
    // A relative path of a backtrace or a log, all in lower case: each part counts by itself.
    // Random base64 of this length has capitals.
    if run.contains(&'/') && !run.iter().any(char::is_ascii_uppercase) {
        return run.split(|c| *c == '/').any(looks_like_key);
    }
    if run.len() < KEY_LENGTH {
        return false;
    }
    let digits = run.iter().any(char::is_ascii_digit);
    let letters = run.iter().any(char::is_ascii_alphabetic);
    (digits && letters) || run.iter().all(char::is_ascii_hexdigit)
}

fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

/// Whether the character before a path lets one begin here.
fn starts_word(text: &[char], at: usize) -> bool {
    at.checked_sub(1).is_none_or(|p| {
        let c = text[p];
        !(c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '~' | '<' | '\\'))
    })
}

/// Where the body of a path begins if one starts at `at`.
fn path_start(text: &[char], at: usize) -> Option<usize> {
    let c = text[at];
    let next = |n: usize| text.get(at + n).copied();
    if !starts_word(text, at) {
        return None;
    }
    match c {
        '/' => {
            let body = at + text[at..].iter().take_while(|c| **c == '/').count();
            text.get(body)
                .is_some_and(|c| !c.is_whitespace() && !is_stop(*c))
                .then_some(body)
        }
        '~' if next(1) == Some('/') => Some(at + 2),
        '\\' if next(1) == Some('\\') => {
            // `\\server\share`, also escaped as in debug output.
            let mut body = at + text[at..].iter().take_while(|c| **c == '\\').count();
            // The long path prefix `\\?\`.
            if text.get(body) == Some(&'?') {
                body += 1;
                body += text[body..].iter().take_while(|c| **c == '\\').count();
            }
            let name = text[body..]
                .iter()
                .take_while(|c| !is_separator(**c) && !c.is_whitespace() && !is_stop(**c))
                .count();
            (name > 0).then_some(body)
        }
        c if c.is_ascii_alphabetic()
            && next(1) == Some(':')
            && next(2).is_some_and(is_separator) =>
        {
            Some(at + 3)
        }
        _ => None,
    }
}

/// Characters no path is assumed to contain.
fn is_stop(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\t' | '"' | '<' | '>' | '|' | '*' | '?')
}

/// The end of the path that starts at `at` with its body at `body`.
fn path_end(text: &[char], at: usize, body: usize) -> usize {
    let quote = at
        .checked_sub(1)
        .map(|p| text[p])
        .filter(|c| matches!(c, '"' | '\'' | '`'));
    let end = match quote {
        Some(q) => quoted_end(text, body, q),
        None => free_end(text, at, body),
    };
    trimmed(text, at, end)
}

fn quoted_end(text: &[char], body: usize, quote: char) -> usize {
    let mut at = body;
    while at < text.len() {
        let c = text[at];
        if c == '\n' || c == '\r' {
            break;
        }
        if c == quote {
            let escapes = text[..at].iter().rev().take_while(|c| **c == '\\').count();
            // An apostrophe inside a name does not end it.
            let ends = text.get(at + 1).is_none_or(|n| !n.is_alphanumeric());
            if escapes % 2 == 0 && (quote != '\'' || ends) {
                break;
            }
        }
        at += 1;
    }
    at
}

fn free_end(text: &[char], at: usize, body: usize) -> usize {
    let mut pos = body;
    while pos < text.len() {
        let c = text[pos];
        if is_stop(c) || ends_here(text, pos) {
            break;
        }
        if c == ' ' {
            match goes_on(text, at, pos) {
                Some(more) => {
                    pos = more;
                    continue;
                }
                None => break,
            }
        }
        pos += 1;
    }
    pos
}

/// A `:`, `,`, `;` or `'` that belongs to the sentence and not to the path.
fn ends_here(text: &[char], pos: usize) -> bool {
    let next = text.get(pos + 1);
    match text[pos] {
        ':' => next.is_none_or(|c| c.is_whitespace() || c.is_ascii_digit()),
        ',' | ';' => next.is_none_or(|c| c.is_whitespace()),
        '\'' => next.is_none_or(|c| !c.is_alphanumeric()),
        _ => false,
    }
}

/// Whether the path `text[at..space]` goes on behind the space: the new end if it does.
fn goes_on(text: &[char], at: usize, space: usize) -> Option<usize> {
    let named = extension(&normal(&text[at..space])).is_some();
    let mut pos = space;
    for word in 0..LOOK_AHEAD {
        let start = pos + text[pos..].iter().take_while(|c| **c == ' ').count();
        let len = text[start..]
            .iter()
            .take_while(|c| !c.is_whitespace() && !is_stop(**c))
            .count();
        if len == 0 {
            return None;
        }
        let end = start + len;
        let token = &text[start..end];
        // A new path, a field of the log or a quote starts: stop looking.
        if token.first().copied().is_some_and(is_separator)
            || token.contains(&'=')
            || token.contains(&'\'')
            || (token.len() > 1 && token[1] == ':')
        {
            return None;
        }
        let ended = matches!(token.last(), Some(':' | ',' | ';'));
        let bare = if ended {
            &token[..token.len() - 1]
        } else {
            token
        };
        let slashed = bare.iter().skip(1).any(|c| is_separator(*c));
        let file = extension(&normal(bare)).is_some();
        // A name that looks complete may still go on (`acme.inc customer.pdf`): when in
        // doubt, more is removed.
        if slashed || file {
            return Some(end - usize::from(ended));
        }
        if named || ended || word + 1 == LOOK_AHEAD {
            return None;
        }
        pos = end;
    }
    None
}

/// `end` without the punctuation of the sentence.
fn trimmed(text: &[char], at: usize, mut end: usize) -> usize {
    while end > at + 1 {
        let c = text[end - 1];
        let unbalanced = |open: char| {
            let part = &text[at..end];
            part.iter().filter(|x| **x == c).count() > part.iter().filter(|x| **x == open).count()
        };
        let drop = matches!(c, '.' | ',' | ':' | ';' | ' ')
            || (c == ')' && unbalanced('('))
            || (c == ']' && unbalanced('['))
            || (c == '}' && unbalanced('{'));
        if !drop {
            break;
        }
        end -= 1;
    }
    end
}

/// Whether the text a start was found in is a path: Unix paths need a second part or a name
/// with an extension, so `a / b` and `/s` are left.
fn is_path(path: &[char]) -> bool {
    if path.first() != Some(&'/') {
        return true;
    }
    let text = normal(path);
    let parts = text.split('/').filter(|p| !p.is_empty()).count();
    parts >= 2 || extension(&text).is_some()
}

/// The path with one kind of separator, single, and none at the end.
fn normal(path: &[char]) -> String {
    let mut out = String::new();
    for c in path {
        let c = if *c == '\\' { '/' } else { *c };
        if c == '/' && out.ends_with('/') {
            continue;
        }
        out.push(c);
    }
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// The extension of the last part of a path, if it looks like one.
fn extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let (stem, ext) = name.rsplit_once('.')?;
    let known = matches!(ext, "spork-template" | "spork-settings");
    let looks = !ext.is_empty()
        && ext.len() <= 10
        && ext.chars().all(|c| c.is_ascii_alphanumeric())
        && ext.chars().any(|c| c.is_ascii_alphabetic());
    (!stem.is_empty() && (looks || known)).then(|| ext.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clean(text: &str) -> String {
        Redactor::new("maria", "press-pc").redact(text)
    }

    #[test]
    fn a_spaced_name_after_a_dotted_part_goes_with_the_path() {
        let out = clean("open /home/a/acme.inc customer.pdf now");
        assert!(!out.contains("customer"), "{out}");
        assert!(!out.contains("acme"), "{out}");
        assert!(out.contains("<datei-1>.pdf"), "{out}");
    }

    #[test]
    fn unix_paths_become_numbered_placeholders() {
        assert_eq!(
            clean("open /home/maria/jobs/kunde-geheim.pdf: not found"),
            "open <datei-1>.pdf: not found"
        );
        assert_eq!(clean("folder /var/tmp/x"), "folder <ordner-1>");
        assert_eq!(clean("at /kunde.pdf."), "at <datei-1>.pdf.");
        assert_eq!(clean("file:///home/maria/a.pdf"), "file:<datei-1>.pdf");
        assert_eq!(clean("~/jobs/a.spork"), "<datei-1>.spork");
    }

    #[test]
    fn text_with_slashes_that_is_no_path_stays() {
        for text in [
            "1/2 and/or text/plain",
            "</tag> a / b",
            "the /s switch",
            "https: x",
        ] {
            assert_eq!(clean(text), text);
        }
    }

    #[test]
    fn windows_and_unc_paths_are_found() {
        assert_eq!(
            clean(r"C:\Users\maria\Kunde.pdf done"),
            "<datei-1>.pdf done"
        );
        assert_eq!(clean("D:/jobs/a/b.pdf"), "<datei-1>.pdf");
        assert_eq!(clean(r"\\server\share\kunde\a.pdf"), "<datei-1>.pdf");
        assert_eq!(
            clean(r#"path="C:\\Users\\maria\\a.pdf""#),
            r#"path="<datei-1>.pdf""#
        );
        assert_eq!(clean(r#"path="\\\\srv\\share\\x""#), r#"path="<ordner-1>""#);
        assert_eq!(clean(r"\\?\C:\a\b.pdf"), "<datei-1>.pdf");
    }

    #[test]
    fn paths_with_spaces_are_taken_whole() {
        assert_eq!(
            clean("read /home/a/Kunden Daten/kunde geheim.pdf: broken"),
            "read <datei-1>.pdf: broken"
        );
        assert_eq!(clean("read /home/a/kunde geheim.pdf"), "read <datei-1>.pdf");
        assert_eq!(
            clean(r#"file "/srv/x/My Customer" gone"#),
            r#"file "<ordner-1>" gone"#
        );
        assert_eq!(
            clean("file '/srv/x/Tom's file.pdf' gone"),
            "file '<datei-1>.pdf' gone"
        );
        assert_eq!(
            clean("/a/b.pdf and /c/d.pdf"),
            "<datei-1>.pdf and <datei-2>.pdf"
        );
    }

    #[test]
    fn the_same_path_gets_the_same_number() {
        let mut r = Redactor::new("maria", "press-pc");
        let a = r.redact("/x/a.pdf /x/b.pdf");
        let b = r.redact("again /x/a.pdf and /x/b.pdf");
        assert_eq!(a, "<datei-1>.pdf <datei-2>.pdf");
        assert_eq!(b, "again <datei-1>.pdf and <datei-2>.pdf");
        assert_eq!(r.replaced(), 4);
    }

    #[test]
    fn names_are_replaced_as_whole_words_in_any_case() {
        assert_eq!(
            clean("user MARIA on Press-PC, mariana stays"),
            "user <user> on <host>, mariana stays"
        );
        let mut short = Redactor::new("a", "b");
        assert_eq!(short.redact("a b c"), "a b c");
    }

    #[test]
    fn long_runs_that_look_like_keys_go() {
        let base64 = "AbCd1234EfGh5678IjKl9012MnOp3456+/=";
        let hex = "0123456789abcdef0123456789abcdef";
        let digits = "12345678901234567890123456789012";
        let mut r = Redactor::new("", "");
        assert_eq!(
            r.redact(&format!("key {base64} sha {hex} n {digits}")),
            format!("key {REMOVED} sha {REMOVED} n {REMOVED}")
        );
        assert_eq!(r.replaced(), 3);
        let words = "a-long-hyphenated-name-without-any-number";
        assert_eq!(clean(words), words);
        assert_eq!(clean("abc123"), "abc123");
        let source = "./misc/../sysdeps/unix/sysv/linux/x86_64/clone3.S";
        assert_eq!(clean(source), source);
        assert_eq!(clean(&format!("at src/{hex}/x")), format!("at {REMOVED}"));
    }
}
