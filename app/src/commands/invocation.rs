// SPDX-License-Identifier: GPL-3.0-or-later

//! A command call: the command id and, for list and parameter commands, its arguments. Pinned
//! commands and keymap entries store it as text: `<id>` or `<id>?<json>`.

use serde_json::Value;

/// A command with the arguments it is called with.
#[derive(Clone, Debug, PartialEq)]
pub struct Invocation {
    /// The command id.
    pub id: String,
    /// Arguments as a JSON object, for list items and parameters.
    pub args: Option<Value>,
}

impl Invocation {
    /// A call without arguments.
    #[must_use]
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            args: None,
        }
    }

    /// A call with arguments.
    #[must_use]
    pub fn with(id: &str, args: Value) -> Self {
        Self {
            id: id.to_owned(),
            args: Some(args),
        }
    }

    /// The text form, as stored in the settings.
    #[must_use]
    pub fn to_text(&self) -> String {
        match &self.args {
            Some(args) => format!("{}?{args}", self.id),
            None => self.id.clone(),
        }
    }

    /// Reads the text form. `None` for an empty id or arguments that are no JSON object.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let (id, args) = match text.split_once('?') {
            Some((id, json)) => {
                let value: Value = serde_json::from_str(json).ok()?;
                if !value.is_object() {
                    return None;
                }
                (id, Some(value))
            }
            None => (text, None),
        };
        if id.is_empty() {
            return None;
        }
        Some(Self {
            id: id.to_owned(),
            args,
        })
    }

    /// A string argument.
    #[must_use]
    pub fn str_arg(&self, name: &str) -> Option<&str> {
        self.args.as_ref()?.get(name)?.as_str()
    }

    /// A number argument.
    #[must_use]
    pub fn num_arg(&self, name: &str) -> Option<f64> {
        self.args.as_ref()?.get(name)?.as_f64()
    }
}

/// One item of a list command (a recent file, a format, a panel …).
#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    /// Text shown; the palette puts the title of the command before it.
    pub label: String,
    /// Arguments of the call.
    pub args: Value,
    /// The item is the current one (check mark).
    pub checked: bool,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn text_form_round_trips() {
        for inv in [
            Invocation::new("file.save"),
            Invocation::with("file.open_recent", json!({"path": "/a b/c?d.json"})),
            Invocation::with("pages.scale.percent", json!({"percent": 87.5})),
        ] {
            assert_eq!(Invocation::parse(&inv.to_text()), Some(inv));
        }
    }

    #[test]
    fn broken_text_is_refused() {
        assert_eq!(Invocation::parse(""), None);
        assert_eq!(Invocation::parse("?{}"), None);
        assert_eq!(Invocation::parse("file.open?{"), None);
        assert_eq!(Invocation::parse("file.open?[1]"), None);
    }

    #[test]
    fn arguments_are_read_by_name() {
        let inv = Invocation::with("x", json!({"a": "s", "n": 2.5}));
        assert_eq!(inv.str_arg("a"), Some("s"));
        assert_eq!(inv.num_arg("n"), Some(2.5));
        assert_eq!(inv.str_arg("n"), None);
        assert_eq!(Invocation::new("x").str_arg("a"), None);
    }
}
