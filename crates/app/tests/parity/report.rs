//! The page of an analysis, byte for byte but for [`CORRECTED`].
//!
//! `report/` holds a made-up document with what recorded clips do not have, and the page that
//! `tools/parity/report.py` made of it with the previous application.

use std::{
    fs,
    path::{Path, PathBuf},
};

use pt_app::{report, store::AnalysisFolder};
use pt_domain::Analysis;
use pt_phonetics::metrics;
use serde_json::{Value, json};

use crate::local;

const DOCUMENT: &str = include_str!("report/analysis.json");
const PAGE: &str = include_str!("report/report.html");

/// Where ours is not theirs on purpose, and what it says instead.
const CORRECTED: [(&str, &str); 2] = [
    (
        "The espeak engine it tends to hear",
        "The espeak engine tends to hear",
    ),
    // A word in doubt is dimmed, and what is known of it appeared just as dim over other text.
    (
        ".w.lowconf { opacity: .55; }\n",
        ".w.lowconf { opacity: .55; }\n.w.lowconf:hover { opacity: 1; }\n",
    ),
];

fn document() -> Value {
    serde_json::from_str(DOCUMENT).unwrap()
}

/// `None` when that is not a document.
fn page_of(document: Value) -> Option<String> {
    let analysis: Analysis = serde_json::from_value(document).ok()?;
    Some(report::render(&analysis))
}

/// The page of the made-up document after a change.
fn changed(change: impl FnOnce(&mut Value)) -> String {
    let mut document = document();
    change(&mut document);
    page_of(document).unwrap()
}

/// The page that the previous application wrote next to a document. On Windows it ended its lines
/// as the system does.
fn theirs(document: &Path) -> String {
    let page = fs::read_to_string(document.with_file_name("report.html")).unwrap();
    corrected(&page.replace("\r\n", "\n"))
}

fn corrected(page: &str) -> String {
    let apply = |page: String, (theirs, ours)| page.replace(theirs, ours);
    CORRECTED.into_iter().fold(page.to_owned(), apply)
}

fn ours(document: &Path) -> String {
    let folder = AnalysisFolder::new(document.parent().unwrap());
    report::render(&folder.read().unwrap())
}

/// Fails with the place where they part, because the pages are long.
fn assert_same(name: &str, ours: &str, theirs: &str) {
    let mut lines = ours.lines().zip(theirs.lines()).enumerate();
    if let Some((i, (a, b))) = lines.find(|(_, (a, b))| a != b) {
        let same = a.chars().zip(b.chars()).take_while(|(a, b)| a == b);
        let start = same.count().saturating_sub(60);
        let around = |line: &str| line.chars().skip(start).take(200).collect::<String>();
        panic!(
            "{name}, line {}:\n  ours   {}\n  theirs {}",
            i + 1,
            around(a),
            around(b)
        );
    }
    assert!(ours == theirs, "{name}: one goes on after the other ends");
}

/// The documents under a folder, at any depth.
fn documents(folder: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            documents(&path, found);
        } else if path.ends_with("app/analysis.json") {
            found.push(path);
        }
    }
}

#[test]
fn the_reports_of_recorded_clips_are_the_same() {
    let Some(pipeline) = local("parity/pipeline") else {
        return;
    };
    let mut found = Vec::new();
    documents(&pipeline, &mut found);
    assert_eq!(found.len(), 19);
    for document in &found {
        let page = ours(document);
        assert_same(&document.display().to_string(), &page, &theirs(document));
    }
    println!("{} reports compared", found.len());
}

#[test]
fn the_report_of_a_made_up_analysis_is_the_same() {
    for (theirs, _) in CORRECTED {
        assert_eq!(PAGE.matches(theirs).count(), 1, "{theirs}");
    }
    let page = page_of(document()).unwrap();
    assert_same("the made-up one", &page, &corrected(PAGE));
}

/// The JSON pointers of every text in a value.
fn texts(value: &Value, at: &str, found: &mut Vec<String>) {
    match value {
        Value::String(_) => found.push(at.to_owned()),
        Value::Array(items) => {
            for (i, item) in items.iter().enumerate() {
                texts(item, &format!("{at}/{i}"), found);
            }
        }
        Value::Object(fields) => {
            for (key, item) in fields {
                texts(item, &format!("{at}/{key}"), found);
            }
        }
        _ => {}
    }
}

/// One text at a time becomes one that would change the page if it got there as it is.
#[test]
fn no_text_of_the_document_is_taken_for_html() {
    const HOSTILE: &str = r#"</span><img src=x title="a" alt='b' onerror=alert(1)>&lt;"#;
    const ESCAPED: &str = "&lt;/span&gt;&lt;img src=x title=&quot;a&quot; alt=&#x27;b&#x27; \
                           onerror=alert(1)&gt;&amp;lt;";
    let document = document();
    let mut places = Vec::new();
    texts(&document, "", &mut places);
    let mut shown = 0;
    for place in &places {
        let with = |said: &str| {
            let mut document = document.clone();
            *document.pointer_mut(place).unwrap() = said.into();
            page_of(document)
        };
        // Those of a closed list, such as a phenomenon, cannot be anything.
        let Some(page) = with(HOSTILE) else { continue };
        assert_same(
            place,
            &page.replace(ESCAPED, "harmless"),
            &with("harmless").unwrap(),
        );
        shown += usize::from(page.contains(ESCAPED));
    }
    // Of them, those that are on the page. If they are fewer, this looks at less than it did.
    assert!(shown > 100, "{shown} of {}", places.len());
}

#[test]
fn the_report_needs_nothing_but_itself() {
    let page = page_of(document()).unwrap();
    for elsewhere in [
        "src=", "href=", "url(", "@import", "http:", "https:", "fetch(",
    ] {
        assert!(!page.contains(elsewhere), "{elsewhere}");
    }
}

/// Theirs showed the figures as they were, whatever version had computed them.
#[test]
fn metrics_of_an_earlier_version_are_computed_again() {
    let without = changed(|document| document["summary"]["metrics"] = Value::Null);
    let old = changed(|document| {
        let metrics = &mut document["summary"]["metrics"];
        metrics["version"] = json!(metrics::METRICS_VERSION - 1);
    });
    assert!(old == without);
    assert_ne!(old, page_of(document()).unwrap());
    assert!(old.contains("words compared · 7.7 % low confidence · engine espeak"));
}

/// Theirs failed.
#[test]
fn an_analysis_without_words_has_a_report() {
    let page = changed(|document| {
        document["segments"] = json!([]);
        document["summary"] = json!({"phenomena_counts": {}});
    });
    assert!(page.contains("0 of 0 words compared · 0.0 % low confidence"));
    assert!(page.contains("No phenomena detected."));
}

/// Theirs did not say it of the documents older than the field, which were all made with it.
#[test]
fn the_oldest_documents_were_made_with_attraction() {
    let page = changed(|document| {
        let meta = document["meta"].as_object_mut().unwrap();
        for field in ["attraction", "phone_engine", "dialogue_separation"] {
            meta.remove(field);
        }
    });
    assert!(page.contains("Phonetic attraction on"));
    assert!(page.contains("Phone engine espeak: recognizer trained on espeak-ng"));
    assert!(!page.contains("Dialogue sep"));
}

#[test]
fn the_page_says_what_was_heard() {
    let said = |separation: Value| {
        let page = changed(|document| {
            document["meta"]["dialogue_separation"] = separation;
            document["meta"]["phone_engine"] = json!("another");
        });
        let after = page.split(r#"<div class="prov">"#).nth(1).unwrap();
        after.split("</div></div>").next().unwrap().to_owned()
    };
    let failed = said(json!({"applied": false, "error": "no <model>"}));
    assert!(failed.starts_with("<div>Phone engine another</div>"));
    assert!(
        failed.contains(
            "Dialogue separation failed (no &lt;model&gt;): the original mix was analyzed."
        )
    );
    let off = said(json!({"applied": false}));
    assert!(off.contains("Dialogue separation off: the original mix was analyzed."));
    let applied = said(json!({"applied": true}));
    assert!(applied.contains("before the analysis (htdemucs); playback"));
}
