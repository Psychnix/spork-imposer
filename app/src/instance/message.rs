// SPDX-License-Identifier: GPL-3.0-or-later

//! The one message a second instance may send, and the answers to it (`files.md` 13.1).

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// The most bytes a message may have, its closing newline included.
pub const MAX_LEN: usize = 64 * 1024;

/// The answer to a message that was taken.
pub const ACCEPTED: &[u8] = b"{\"ok\":true}\n";
/// The answer to a message that was thrown away.
pub const REFUSED: &[u8] = b"{\"ok\":false}\n";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Open {
    open: Vec<String>,
}

/// Why a message was thrown away. It never names what the message held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// More than [`MAX_LEN`] bytes.
    TooLarge,
    /// Not `{"open":[…]}` and nothing else.
    NotTheMessage,
    /// A path that is not absolute.
    RelativePath,
    /// A path that is not an existing regular file.
    NotAFile,
}

impl fmt::Display for Reject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "the list of files is longer than 64 KiB",
            Self::NotTheMessage => "not a message of this program",
            Self::RelativePath => "a path is not absolute",
            Self::NotAFile => "a file does not exist or is not a regular file",
        })
    }
}

/// The message that asks to open `paths`, closed by a newline.
#[must_use]
pub fn encode(paths: &[String]) -> Vec<u8> {
    let message = Open {
        open: paths.to_vec(),
    };
    // A list of strings always serialises.
    let mut bytes = serde_json::to_vec(&message).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// The files a message asks to open. The whole message is refused when one of them is wrong.
///
/// # Errors
/// With why the message is not taken.
pub fn parse(bytes: &[u8]) -> Result<Vec<String>, Reject> {
    if bytes.len() > MAX_LEN {
        return Err(Reject::TooLarge);
    }
    // A JSON array would be read as the fields in their order, so the object is required.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(Reject::NotTheMessage);
    }
    let message: Open = serde_json::from_slice(bytes).map_err(|_| Reject::NotTheMessage)?;
    for path in &message.open {
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(Reject::RelativePath);
        }
        if !path.metadata().is_ok_and(|m| m.is_file()) {
            return Err(Reject::NotAFile);
        }
    }
    Ok(message.open)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(dir: &Path, name: &str) -> String {
        let path = dir.join(name);
        std::fs::write(&path, "x").expect("written");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn an_encoded_list_of_existing_files_is_read_back() {
        let dir = tempfile::tempdir().expect("a folder");
        let paths = vec![file(dir.path(), "a.spork"), file(dir.path(), "b.pdf")];
        assert_eq!(parse(&encode(&paths)), Ok(paths));
        assert_eq!(parse(br#"{"open":[]}"#), Ok(Vec::new()));
    }

    #[test]
    fn anything_but_the_message_is_refused() {
        for text in [
            r#"{"open":[],"run":"x"}"#,
            r#"{"open":[],"open":[]}"#,
            r#"{"open":"a"}"#,
            r#"[[]]"#,
            r#"{}"#,
            r#"{"open":[]}{"open":[]}"#,
            "",
        ] {
            assert_eq!(parse(text.as_bytes()), Err(Reject::NotTheMessage), "{text}");
        }
    }

    #[test]
    fn a_message_over_the_limit_is_refused() {
        let mut bytes = br#"{"open":[]}"#.to_vec();
        bytes.resize(MAX_LEN, b' ');
        assert_eq!(parse(&bytes), Ok(Vec::new()));
        bytes.push(b' ');
        assert_eq!(parse(&bytes), Err(Reject::TooLarge));
    }

    #[test]
    fn one_wrong_path_refuses_the_whole_message() {
        let dir = tempfile::tempdir().expect("a folder");
        let good = file(dir.path(), "a.spork");
        let missing = dir.path().join("missing.spork");
        let cases = [
            ("a.spork".to_owned(), Reject::RelativePath),
            (missing.to_string_lossy().into_owned(), Reject::NotAFile),
            (dir.path().to_string_lossy().into_owned(), Reject::NotAFile),
        ];
        for (bad, why) in cases {
            assert_eq!(parse(&encode(&[good.clone(), bad])), Err(why));
        }
    }
}
