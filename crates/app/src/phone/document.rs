//! The document of an analysis, as a phone may have it.
//!
//! Until version 0.2.0 it said why the dialogue was not separated with the words of whatever had
//! failed, which can have a path of this computer or what a program printed. The document is not
//! rewritten for that: the text is changed on its way out, by another that takes as many bytes, so
//! that the size of the file, its checksum and its parts are those of what the phone receives.

use std::{
    fs::File,
    io::{self, Cursor, Read as _, Seek as _},
};

use pt_domain::ports::phone_library::Content;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::pipeline::is_for_the_document;

const INSTEAD: &str = "the separator failed";

#[derive(Deserialize)]
struct Document<'a> {
    #[serde(borrow)]
    meta: Meta<'a>,
}

#[derive(Deserialize)]
struct Meta<'a> {
    #[serde(borrow, default)]
    dialogue_separation: Option<Separation<'a>>,
}

#[derive(Deserialize)]
struct Separation<'a> {
    #[serde(borrow, default)]
    error: Option<&'a RawValue>,
}

/// What a phone receives of an open document. It fails if it is not one, because then nobody
/// knows what it says.
pub(super) fn cleaned(mut file: File) -> io::Result<Box<dyn Content>> {
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    match clean(&text)? {
        Some(text) => Ok(Box::new(Cursor::new(text.into_bytes()))),
        None => {
            file.rewind()?;
            Ok(Box::new(file))
        }
    }
}

/// The whole text, if something in it had to change.
fn clean(text: &str) -> serde_json::Result<Option<String>> {
    let document: Document<'_> = serde_json::from_str(text)?;
    let separation = document.meta.dialogue_separation;
    let Some(error) = separation.and_then(|separation| separation.error) else {
        return Ok(None);
    };
    let error = error.get();
    if serde_json::from_str::<String>(error).is_ok_and(|error| is_for_the_document(&error)) {
        return Ok(None);
    }
    // It is a part of the text, so where it is comes from where the text is.
    let from = error.as_ptr() as usize - text.as_ptr() as usize;
    let room = error.len().saturating_sub(2);
    let instead = if INSTEAD.len() <= room { INSTEAD } else { "" };
    let (before, after) = (&text[..from], &text[from + error.len()..]);
    Ok(Some(format!("{before}\"{instead:room$}\"{after}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn document(error: &str) -> String {
        format!(
            r#"{{"meta": {{"source": "é.mp4", "dialogue_separation": {{"applied": false, "error": {error}}}}}, "segments": [{{"error": "C:\\kept"}}]}}"#
        )
    }

    #[test]
    fn only_the_text_of_something_that_failed_is_changed() {
        for error in [
            r#""RuntimeError: C:\\folder\\of someone\\model.onnx: \"no\" existe — ü""#,
            r#""[Errno 2] No such file: '/srv/someone/model'""#,
            r#""\u0043:\u005csomeone\u005cmodel.onnx""#,
        ] {
            let before = document(error);
            let after = clean(&before).unwrap().unwrap();
            assert_eq!(after.len(), before.len());
            let expected = format!("\"{INSTEAD:width$}\"", width = error.len() - 2);
            assert_eq!(after, document(&expected));
            assert!(serde_json::from_str::<serde_json::Value>(&after).is_ok());
        }
        // Too short to say anything else in its place.
        let short = clean(&document(r#""C:\\a""#)).unwrap().unwrap();
        assert_eq!(short, document(r#""     ""#));
    }

    #[test]
    fn what_has_nothing_to_hide_stays_as_it_is() {
        for error in [
            "null",
            r#""the separator failed""#,
            r#""something it needs is not installed""#,
            r#""240 min of audio is past the 3 h limit""#,
        ] {
            assert_eq!(clean(&document(error)).unwrap(), None, "{error}");
        }
        assert_eq!(clean(r#"{"meta": {}}"#).unwrap(), None);
        assert!(clean("{}").is_err());
        assert!(clean("").is_err());
    }
}
