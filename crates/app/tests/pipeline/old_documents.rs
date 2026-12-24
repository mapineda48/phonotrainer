//! Documents of earlier versions, with the fields each of them wrote. The words are made up.

use std::fs;

use pt_app::store::{AnalysisFolder, StoreError};
use pt_domain::{Analysis, LinkType, Phenomenon};
use pt_phonetics::metrics;

fn read(document: &str) -> Result<Analysis, StoreError> {
    let folder = tempfile::tempdir().unwrap();
    let folder = AnalysisFolder::new(folder.path());
    fs::write(folder.document(), document).unwrap();
    folder.read()
}

/// The first version: no rules version, no engine, no prominence, no metrics, and phones outside
/// today's inventory.
#[test]
fn the_oldest_documents_are_read() {
    let analysis = read(include_str!("fixtures/oldest.json")).unwrap();
    assert_eq!(analysis.meta.phone_engine, None);
    assert_eq!(analysis.meta.dialogue_separation, None);
    assert_eq!(analysis.summary.metrics, None);
    let segment = &analysis.segments[0];
    assert!(segment.prominence.is_empty() && segment.rhythm.is_none());
    let word = &segment.words[0];
    assert_eq!(word.realized_aligned[1].0, "ɨ");
    assert_eq!(word.lexical_form.as_deref(), Some("want to"));
    assert_eq!(word.boundary_link_type, None::<LinkType>);
    assert_eq!(
        metrics::compute(&analysis).engine.as_deref(),
        Some("espeak")
    );
}

/// The engine that was not ported, with its scoring of strong and weak forms.
#[test]
fn documents_of_the_espeak_engine_are_read_whole() {
    let document = include_str!("fixtures/espeak.json");
    let analysis = read(document).unwrap();
    assert!(analysis.meta.form_scoring.is_some());
    let word = &analysis.segments[0].words[0];
    let form = word.form.as_ref().unwrap();
    assert_eq!(form.scores["hɜː"], -3.5);
    assert_eq!(form.h_drop_margin, Some(5.0));
    assert_eq!(word.variant_labels, [Phenomenon::HDropping]);
    assert_eq!(
        analysis.summary.metrics.unwrap().weak_forms.variant,
        metrics::compute(&read(document).unwrap())
            .weak_forms
            .variant
    );
}

#[test]
fn what_is_not_an_analysis_is_refused() {
    assert!(matches!(
        read("{\"segments\": []}"),
        Err(StoreError::NotAnAnalysis { .. })
    ));
    let nowhere = AnalysisFolder::new("no/such/folder");
    assert!(matches!(nowhere.read(), Err(StoreError::Read { .. })));
}
