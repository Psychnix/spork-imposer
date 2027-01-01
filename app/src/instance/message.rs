// SPDX-License-Identifier: GPL-3.0-or-later

//! The one message a second instance may send, and the answers to it (`files.md` 13.1): the
//! files to open and, from the notification area of the hotfolder service, the workspace to
//! show (spec `hotfolder.md` 11.2).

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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    workspace: Option<String>,
}

/// What a start asks of the running instance. Nothing at all only asks for the window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wish {
    /// The files to open, absolute.
    pub files: Vec<String>,
    /// The workspace to show; only one that needs no job
    /// ([`crate::workspaces::without_doc`]).
    pub workspace: Option<String>,
}

/// Why a message was thrown away. It never names what the message held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reject {
    /// More than [`MAX_LEN`] bytes.
    TooLarge,
    /// Not `{"open":[…]}` (with a `"workspace"` that needs no job at most) and nothing else.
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

/// The message that asks for `wish`, closed by a newline.
#[must_use]
pub fn encode(wish: &Wish) -> Vec<u8> {
    let message = Open {
        open: wish.files.clone(),
        workspace: wish.workspace.clone(),
    };
    // Strings always serialise.
    let mut bytes = serde_json::to_vec(&message).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// What a message asks for. The whole message is refused when a file or the workspace is
/// wrong.
///
/// # Errors
/// With why the message is not taken.
pub fn parse(bytes: &[u8]) -> Result<Wish, Reject> {
    if bytes.len() > MAX_LEN {
        return Err(Reject::TooLarge);
    }
    // A JSON array would be read as the fields in their order, so the object is required.
    if bytes.iter().find(|b| !b.is_ascii_whitespace()) != Some(&b'{') {
        return Err(Reject::NotTheMessage);
    }
    let message: Open = serde_json::from_slice(bytes).map_err(|_| Reject::NotTheMessage)?;
    if message
        .workspace
        .as_deref()
        .is_some_and(|id| !crate::workspaces::without_doc(id))
    {
        return Err(Reject::NotTheMessage);
    }
    for path in &message.open {
        let path = Path::new(path);
        if !path.is_absolute() {
            return Err(Reject::RelativePath);
        }
        if !path.metadata().is_ok_and(|m| m.is_file()) {
            return Err(Reject::NotAFile);
        }
    }
    Ok(Wish {
        files: message.open,
        workspace: message.workspace,
    })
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
        let wish = Wish {
            files: vec![file(dir.path(), "a.spork"), file(dir.path(), "b.pdf")],
            workspace: None,
        };
        assert_eq!(parse(&encode(&wish)), Ok(wish));
        assert_eq!(parse(br#"{"open":[]}"#), Ok(Wish::default()));
    }

    #[test]
    fn a_message_may_ask_for_a_workspace_that_needs_no_job() {
        let wish = Wish {
            files: Vec::new(),
            workspace: Some("automation".to_owned()),
        };
        let bytes = encode(&wish);
        assert_eq!(bytes, b"{\"open\":[],\"workspace\":\"automation\"}\n");
        assert_eq!(parse(&bytes), Ok(wish));
        // Without a workspace the message stays as it was.
        assert_eq!(encode(&Wish::default()), b"{\"open\":[]}\n");
        for text in [
            r#"{"open":[],"workspace":"impose"}"#,
            r#"{"open":[],"workspace":"nowhere"}"#,
            r#"{"open":[],"workspace":7}"#,
        ] {
            assert_eq!(parse(text.as_bytes()), Err(Reject::NotTheMessage), "{text}");
        }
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
        assert_eq!(parse(&bytes), Ok(Wish::default()));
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
            let wish = Wish {
                files: vec![good.clone(), bad],
                workspace: None,
            };
            assert_eq!(parse(&encode(&wish)), Err(why));
        }
    }
}
