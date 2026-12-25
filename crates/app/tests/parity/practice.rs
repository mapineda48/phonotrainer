use std::{path::Path, thread};

use pt_app::{
    practice::{self, PracticeError},
    store::AnalysisFolder,
};
use pt_domain::Audio;
use pt_dsp::TimeSpan;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Export, answers::differences};

#[derive(Deserialize)]
struct Answers {
    contours: Vec<Asked>,
    comparisons: Vec<Asked>,
}

/// A stretch of the clip of an analysis, the recording to compare with it, and the answer.
#[derive(Deserialize)]
struct Asked {
    folder: String,
    span: (f64, f64),
    take: Option<String>,
    status: u16,
    answer: Value,
}

fn wav(path: &Path) -> Audio {
    let mut reader = hound::WavReader::open(path).unwrap();
    let samples = reader.samples::<i16>();
    Audio {
        samples: samples.map(|v| f32::from(v.unwrap()) / 32_768.0).collect(),
        sample_rate: reader.spec().sample_rate,
    }
}

/// Whether it was measured, or refused with the code and the words of the previous application.
fn same<T: Serialize>(ours: Result<T, PracticeError>, asked: &Asked) -> bool {
    let found = match &ours {
        Ok(ours) if asked.status == 200 => {
            let mut found = differences(ours, &asked.answer, &[]);
            // A ratio that could not be measured was sometimes `null` and sometimes missing: here
            // it is always missing.
            found.retain(|found| {
                let at = found.strip_suffix(": only theirs");
                !at.is_some_and(|at| {
                    at.ends_with("/ratio") && asked.answer.pointer(at) == Some(&Value::Null)
                })
            });
            found
        }
        Err(error) if asked.status != 200 => {
            let ours = serde_json::json!({"code": error.code(), "detail": error.to_string()});
            differences(&ours, &asked.answer, &[])
        }
        Ok(_) => vec!["measured".to_owned()],
        Err(error) => vec![error.to_string()],
    };
    let (folder, span, take) = (&asked.folder, asked.span, &asked.take);
    assert!(found.is_empty(), "{folder} {span:?} {take:?}: {found:#?}");
    ours.is_ok()
}

#[test]
fn contours_and_comparisons_are_the_same_over_recorded_clips() {
    let Some(export) = Export::recorded() else {
        return;
    };
    let theirs: Answers = export.read("practice.json");
    let ask = |asked: &Asked| {
        let folder = AnalysisFolder::new(export.root.join(&asked.folder));
        let span = TimeSpan::new(asked.span.0, asked.span.1);
        match &asked.take {
            None => same(practice::contour(&folder, span), asked),
            Some(take) => {
                let take = wav(&export.root.join(take));
                same(practice::compare(&folder, span, &take), asked)
            }
        }
    };
    for (what, all) in [
        ("contours", &theirs.contours),
        ("comparisons", &theirs.comparisons),
    ] {
        // Without optimizations each one takes a quarter of a second.
        let threads = thread::available_parallelism().map_or(1, usize::from);
        let measured: usize = thread::scope(|scope| {
            let parts = all.chunks(all.len().div_ceil(threads));
            let count = |part: &[Asked]| part.iter().filter(|asked| ask(asked)).count();
            let counts: Vec<_> = parts.map(|part| scope.spawn(move || count(part))).collect();
            counts.into_iter().map(|count| count.join().unwrap()).sum()
        });
        println!("{} {what} compared, {measured} of them measured", all.len());
    }
}
