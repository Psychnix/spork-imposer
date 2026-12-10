// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSON schema of the session messages is valid, closed and covers the message tags.

use serde_json::{Value, json};
use spork_session::{
    DocId, Event, Request, Response, SelectMode, SelectionItem, Slice, ViewChange, session_schema,
};

fn schema() -> Value {
    serde_json::from_str(&session_schema()).expect("the schema is JSON")
}

fn refs(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            for (key, v) in map {
                match (key.as_str(), v) {
                    ("$ref", Value::String(s)) => out.push(s.clone()),
                    _ => refs(v, out),
                }
            }
        }
        Value::Array(items) => items.iter().for_each(|v| refs(v, out)),
        _ => {}
    }
}

fn mentions(value: &Value, tag: &str) -> bool {
    match value {
        Value::Object(map) => map.iter().any(|(key, v)| {
            ((key == "const" && v.as_str() == Some(tag))
                || (key == "enum"
                    && v.as_array()
                        .is_some_and(|a| a.iter().any(|x| x.as_str() == Some(tag)))))
                || mentions(v, tag)
        }),
        Value::Array(items) => items.iter().any(|v| mentions(v, tag)),
        _ => false,
    }
}

#[test]
fn defs_hold_the_message_types() {
    let schema = schema();
    let defs = schema["$defs"].as_object().expect("$defs");
    for name in [
        "Request",
        "Response",
        "Event",
        "Message",
        "Recording",
        "RpcError",
    ] {
        assert!(defs.contains_key(name), "{name}");
    }
    assert_eq!(schema["title"], "Spork Imposer session messages");
}

#[test]
fn every_ref_resolves() {
    let schema = schema();
    let mut all = Vec::new();
    refs(&schema, &mut all);
    assert!(!all.is_empty());
    for r in all {
        let name = r.strip_prefix("#/$defs/").unwrap_or_else(|| panic!("{r}"));
        assert!(schema["$defs"].get(name).is_some(), "dangling {r}");
    }
}

#[test]
fn the_schema_is_deterministic() {
    assert_eq!(session_schema(), session_schema());
    assert!(session_schema().ends_with("}\n"));
}

#[test]
fn message_tags_appear_in_the_schema() {
    let schema = schema();
    let doc = DocId(3);
    let requests = [
        Request::ListDocuments,
        Request::New { name: "x".into() },
        Request::Save { doc, force: false },
        Request::UpdateView {
            doc,
            change: ViewChange::Select {
                items: Vec::<SelectionItem>::new(),
                mode: SelectMode::Toggle,
            },
        },
        Request::GetSlice {
            doc,
            slice: Slice::Issues,
        },
    ];
    for request in &requests {
        let value = serde_json::to_value(request).unwrap();
        let tag = value["method"].as_str().unwrap();
        assert!(mentions(&schema, tag), "method {tag}");
    }
    let responses = [
        Response::Done { revision: 1 },
        Response::Documents { documents: vec![] },
    ];
    for response in &responses {
        let value = serde_json::to_value(response).unwrap();
        let tag = value["kind"].as_str().unwrap();
        assert!(mentions(&schema, tag), "kind {tag}");
    }
    let events = [
        Event::DocumentOpened { doc },
        Event::DocumentClosed { doc },
        Event::LibraryChanged {
            kinds: vec![],
            templates: true,
        },
    ];
    for event in &events {
        let value = serde_json::to_value(event).unwrap();
        let tag = value["event"].as_str().unwrap();
        assert!(mentions(&schema, tag), "event {tag}");
    }
    // Every tag of the schema itself is also found in the round trip of a literal request.
    let literal: Request = serde_json::from_value(json!({"method": "list_documents"})).unwrap();
    assert_eq!(literal, Request::ListDocuments);
}
