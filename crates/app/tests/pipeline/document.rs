//! Comparing a document with the one the previous application wrote for the same input.

use serde_json::Value;

/// Fields that are not compared, because they name the program and not the recording: its
/// version, the author of the alignment, and how long the separation took (its clock was stopped
/// for the reference).
const NOT_COMPARED: [&str; 4] = [
    "/meta/phonotrainer_version",
    "/meta/models/alignment",
    "/meta/dialogue_separation/seconds",
    // Theirs is what the engine said, which may name a folder. Ours is a sentence for anybody.
    "/meta/dialogue_separation/error",
];

/// `ours` with the fields that are not compared taken from `theirs`, where both have them.
pub(crate) fn comparable(mut ours: Value, theirs: &Value) -> Value {
    for field in NOT_COMPARED {
        if let (Some(ours), Some(theirs)) = (ours.pointer_mut(field), theirs.pointer(field)) {
            *ours = theirs.clone();
        }
    }
    ours
}

/// Every difference: values, the order of the keys, and whether a number is an integer.
pub(crate) fn differences(ours: &Value, theirs: &Value) -> Vec<String> {
    let mut found = Vec::new();
    collect(ours, theirs, "", &mut found);
    found
}

fn collect(ours: &Value, theirs: &Value, at: &str, found: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                collect(a, b, &format!("{at}/{i}"), found);
            }
        }
        (Value::Object(a), Value::Object(b)) if a.keys().eq(b.keys()) => {
            for (key, value) in a {
                collect(value, &b[key], &format!("{at}/{key}"), found);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let keys = |object: &serde_json::Map<String, Value>| {
                object.keys().cloned().collect::<Vec<_>>().join(" ")
            };
            found.push(format!("{at}: keys {} against {}", keys(a), keys(b)));
        }
        _ if ours == theirs => {}
        _ => found.push(format!("{at}: {ours} against {theirs}")),
    }
}

#[test]
fn a_difference_of_any_kind_is_found() {
    let parse = |json: &str| serde_json::from_str::<Value>(json).unwrap();
    let theirs = parse(r#"{"a": 1.0, "b": [1, {"c": null}]}"#);
    assert!(differences(&theirs, &theirs).is_empty());
    for ours in [
        r#"{"a": 1, "b": [1, {"c": null}]}"#,
        r#"{"b": [1, {"c": null}], "a": 1.0}"#,
        r#"{"a": 1.0, "b": [1, {}]}"#,
        r#"{"a": 1.0, "b": [1]}"#,
    ] {
        assert_eq!(differences(&parse(ours), &theirs).len(), 1, "{ours}");
    }
}
