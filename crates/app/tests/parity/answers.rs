//! Comparing two answers as the interface sees them.

use serde::Serialize;
use serde_json::{Value, json};

/// Every difference between an answer and that of the previous application. Fields it had and we
/// do not are only allowed when listed: nothing in the interface reads them.
pub(crate) fn differences(ours: &impl Serialize, theirs: &Value, dropped: &[&str]) -> Vec<String> {
    let mut found = Vec::new();
    let ours = serde_json::to_value(ours).unwrap();
    collect(&ours, theirs, dropped, "", &mut found);
    found
}

fn collect(ours: &Value, theirs: &Value, dropped: &[&str], at: &str, found: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                collect(a, b, dropped, &format!("{at}/{i}"), found);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            for (key, value) in a {
                match b.get(key) {
                    Some(theirs) => collect(value, theirs, dropped, &format!("{at}/{key}"), found),
                    None => found.push(format!("{at}/{key}: only ours")),
                }
            }
            let lost = b.keys().filter(|key| !a.contains_key(*key));
            for key in lost.filter(|key| !dropped.contains(&key.as_str())) {
                found.push(format!("{at}/{key}: only theirs"));
            }
        }
        // JavaScript has one kind of number.
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        _ if ours == theirs => {}
        _ => found.push(format!("{at}: {ours} against {theirs}")),
    }
}

#[test]
fn a_difference_of_any_kind_is_found() {
    let theirs = json!({"a": 1.0, "b": [1, {"c": null}], "gone": 1});
    assert!(differences(&json!({"b": [1, {"c": null}], "a": 1}), &theirs, &["gone"]).is_empty());
    for ours in [
        json!({"a": 1, "b": [1, {"c": null}]}),
        json!({"a": 2, "b": [1, {"c": null}], "gone": 1}),
        json!({"a": 1, "b": [1, {}], "gone": 1}),
        json!({"a": 1, "b": [1], "gone": 1}),
        json!({"a": 1, "b": [1, {"c": null}], "gone": 1, "new": 1}),
    ] {
        assert_eq!(differences(&ours, &theirs, &[]).len(), 1, "{ours}");
    }
}
