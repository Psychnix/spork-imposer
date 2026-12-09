// SPDX-License-Identifier: GPL-3.0-or-later

//! A small XML writer: declaration, two-space indent, attributes in the given order.
//!
//! Output rules: UTF-8, LF line ends, `<?xml version="1.0" encoding="UTF-8"?>` first, one
//! element per line, attributes in insertion order, empty elements self-closed, final newline.
//! `& < > " '` are escaped; tab, line feed and carriage return in attribute values are written as
//! character references so they survive attribute value normalization; other control
//! characters (not allowed in XML 1.0) are replaced by U+FFFD.

/// Builds an XML document in memory.
#[derive(Debug)]
pub(crate) struct XmlWriter {
    out: String,
    /// Names of the open elements.
    stack: Vec<String>,
    /// The start tag of the innermost element is written without its closing `>`.
    pending: bool,
}

impl XmlWriter {
    /// A writer with the XML declaration already written.
    pub(crate) fn new() -> Self {
        Self {
            out: String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"),
            stack: Vec::new(),
            pending: false,
        }
    }

    /// Opens an element. Attributes follow with [`Self::attr`].
    pub(crate) fn open(&mut self, name: &str) {
        if self.pending {
            self.out.push_str(">\n");
            self.pending = false;
        }
        self.indent(self.stack.len());
        self.out.push('<');
        self.out.push_str(name);
        self.stack.push(name.to_owned());
        self.pending = true;
    }

    /// Adds an attribute to the element opened last. Must come before any child element.
    pub(crate) fn attr(&mut self, name: &str, value: &str) -> &mut Self {
        debug_assert!(self.pending, "attribute {name} outside of a start tag");
        self.out.push(' ');
        self.out.push_str(name);
        self.out.push_str("=\"");
        escape_into(&mut self.out, value);
        self.out.push('"');
        self
    }

    /// Adds an attribute only if `value` is `Some`.
    pub(crate) fn attr_opt(&mut self, name: &str, value: Option<&str>) -> &mut Self {
        if let Some(v) = value {
            self.attr(name, v);
        }
        self
    }

    /// Closes the element opened last: self-closed if it has no children.
    pub(crate) fn close(&mut self) {
        let name = self.stack.pop().expect("close without open");
        if self.pending {
            self.out.push_str("/>\n");
            self.pending = false;
        } else {
            self.indent(self.stack.len());
            self.out.push_str("</");
            self.out.push_str(&name);
            self.out.push_str(">\n");
        }
    }

    /// Finishes the document.
    pub(crate) fn finish(self) -> Vec<u8> {
        assert!(self.stack.is_empty(), "unclosed elements: {:?}", self.stack);
        self.out.into_bytes()
    }

    fn indent(&mut self, depth: usize) {
        for _ in 0..depth {
            self.out.push_str("  ");
        }
    }
}

fn escape_into(out: &mut String, value: &str) {
    for c in value.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            '\t' => out.push_str("&#9;"),
            '\n' => out.push_str("&#10;"),
            '\r' => out.push_str("&#13;"),
            c if (c as u32) < 0x20 || c == '\u{FFFE}' || c == '\u{FFFF}' => out.push('\u{FFFD}'),
            c => out.push(c),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_nested_elements_with_indent() {
        let mut w = XmlWriter::new();
        w.open("A");
        w.attr("x", "1").attr("y", "b");
        w.open("B");
        w.close();
        w.open("C");
        w.open("D");
        w.attr("z", "2");
        w.close();
        w.close();
        w.close();
        let text = String::from_utf8(w.finish()).expect("utf-8");
        assert_eq!(
            text,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<A x=\"1\" y=\"b\">\n  <B/>\n  <C>\n    <D z=\"2\"/>\n  </C>\n</A>\n"
        );
    }

    #[test]
    fn escapes_and_replaces() {
        let mut w = XmlWriter::new();
        w.open("A");
        w.attr("t", "a&b<c>\"d'\te\nf\u{1}g");
        w.close();
        let text = String::from_utf8(w.finish()).expect("utf-8");
        assert!(
            text.ends_with("<A t=\"a&amp;b&lt;c&gt;&quot;d&apos;&#9;e&#10;f\u{FFFD}g\"/>\n"),
            "{text}"
        );
    }
}
