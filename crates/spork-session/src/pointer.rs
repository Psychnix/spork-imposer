// SPDX-License-Identifier: GPL-3.0-or-later

//! JSON pointers (RFC 6901) for `SetProperty`.

use serde_json::Value;

/// Splits a pointer into unescaped tokens; `""` is the whole document.
pub(crate) fn tokens(pointer: &str) -> Result<Vec<String>, String> {
    if pointer.is_empty() {
        return Ok(Vec::new());
    }
    let rest = pointer
        .strip_prefix('/')
        .ok_or_else(|| format!("pointer {pointer:?} must start with '/'"))?;
    Ok(rest
        .split('/')
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect())
}

/// Sets the value at `pointer`. The parent must exist. In objects a missing key is added; in
/// arrays the index must exist, or be `-` to append.
pub(crate) fn set(doc: &mut Value, pointer: &str, value: Value) -> Result<(), String> {
    let tokens = tokens(pointer)?;
    let Some((last, parents)) = tokens.split_last() else {
        *doc = value;
        return Ok(());
    };
    let mut node = doc;
    for (depth, token) in parents.iter().enumerate() {
        node = child(node, token).ok_or_else(|| {
            let path: Vec<&str> = parents[..=depth].iter().map(String::as_str).collect();
            format!("/{} does not exist", path.join("/"))
        })?;
    }
    match node {
        Value::Object(map) => {
            map.insert(last.clone(), value);
            Ok(())
        }
        Value::Array(items) => {
            if last == "-" {
                items.push(value);
                return Ok(());
            }
            let slot = index(last)
                .and_then(|i| items.get_mut(i))
                .ok_or_else(|| format!("index {last} is out of range"))?;
            *slot = value;
            Ok(())
        }
        _ => Err(format!("{pointer} has no parent object or array")),
    }
}

fn index(token: &str) -> Option<usize> {
    // RFC 6901: no leading zeros, no sign.
    if token.is_empty() || (token.len() > 1 && token.starts_with('0')) {
        return None;
    }
    token.parse().ok()
}

fn child<'a>(node: &'a mut Value, token: &str) -> Option<&'a mut Value> {
    match node {
        Value::Object(map) => map.get_mut(token),
        Value::Array(items) => index(token).and_then(|i| items.get_mut(i)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn set_values() {
        let mut doc = json!({"a": {"b": [1, 2]}, "c~/": 0});
        set(&mut doc, "/a/b/1", json!(5)).unwrap();
        set(&mut doc, "/a/b/-", json!(6)).unwrap();
        set(&mut doc, "/a/new", json!("x")).unwrap();
        set(&mut doc, "/c~0~1", json!(1)).unwrap();
        assert_eq!(doc, json!({"a": {"b": [1, 5, 6], "new": "x"}, "c~/": 1}));
        assert!(set(&mut doc, "/a/b/3", json!(0)).is_err());
        assert!(set(&mut doc, "/a/b/01", json!(0)).is_err());
        assert!(set(&mut doc, "/x/y", json!(0)).is_err());
        assert!(set(&mut doc, "a", json!(0)).is_err());
        set(&mut doc, "", json!(null)).unwrap();
        assert_eq!(doc, Value::Null);
    }
}
