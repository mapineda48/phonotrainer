//! A phrase of the transcript: what its words should sound like, and what was heard in it.

use pt_domain::{
    Audio, Emissions, TimedPhone,
    transcript::{TranscriptSegment, TranscriptWord},
};
use pt_dsp::TimeSpan;
use pt_phonetics::{
    align::{Alignment, WordToAlign, align_words},
    canonical::{Pronouncer, Pronunciation, canonical_source},
    numerals::expand_tokens,
    timit::{Vocabulary, WrongVocabulary},
};

/// Seconds of context on each side of a phrase, so that the recognizer hears its edges whole.
const PADDING: f64 = 0.15;

#[derive(Debug)]
pub(super) struct Phrase {
    pub span: TimeSpan,
    pub text: String,
    pub words: Vec<Word>,
}

#[derive(Debug)]
pub(super) struct Word {
    pub transcribed: TranscriptWord,
    /// How it is said, when it was written with digits or symbols ("9" ".30." → "nine" "thirty").
    pub spoken: Option<String>,
    pub citation: Pronunciation,
}

/// What the recognizer gave for a phrase.
#[derive(Debug)]
pub(super) struct Acoustics {
    pub alignment: Alignment,
    /// Everything decoded in the window of the phrase, its context included.
    pub phones: Vec<TimedPhone>,
}

/// A piece of the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Excerpt<'a> {
    pub samples: &'a [f32],
    /// Where it starts, in seconds of the recording.
    pub offset: f64,
}

impl Phrase {
    pub(super) fn new(segment: TranscriptSegment, pronouncer: &Pronouncer) -> Self {
        let texts: Vec<&str> = segment.words.iter().map(|w| w.word.as_str()).collect();
        let spoken = expand_tokens(&texts);
        let words = segment
            .words
            .into_iter()
            .zip(spoken)
            .map(|(transcribed, spoken)| Word {
                citation: pronouncer
                    .pronounce(&canonical_source(&transcribed.word, spoken.as_deref())),
                transcribed,
                spoken,
            })
            .collect();
        Self {
            span: TimeSpan::new(segment.start, segment.end),
            text: segment.text,
            words,
        }
    }

    /// What the recognizer has to hear of the recording. Empty when the phrase lies past its end.
    pub(super) fn excerpt<'a>(&self, audio: &'a Audio) -> Excerpt<'a> {
        let rate = f64::from(audio.sample_rate);
        // A time before the start is sample 0.
        let sample_at = |seconds: f64| (seconds * rate) as usize;
        let end = sample_at(self.span.end + PADDING).min(audio.samples.len());
        let start = sample_at(self.span.start - PADDING).min(end);
        Excerpt {
            samples: &audio.samples[start..end],
            offset: start as f64 / rate,
        }
    }

    /// Reads the emissions of the phrase's [`Excerpt`], which starts at `offset`.
    pub(super) fn listen(
        &self,
        vocabulary: &Vocabulary,
        emissions: &Emissions,
        offset: f64,
    ) -> Result<Acoustics, WrongVocabulary> {
        let words: Vec<_> = self
            .words
            .iter()
            .map(|word| WordToAlign {
                phones: &word.citation.phones,
                start: word.transcribed.start,
                end: word.transcribed.end,
            })
            .collect();
        Ok(Acoustics {
            alignment: align_words(vocabulary, emissions, &words, offset)?,
            phones: vocabulary.decode(emissions, offset)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phrase(start: f64, end: f64) -> Phrase {
        Phrase {
            span: TimeSpan::new(start, end),
            text: String::new(),
            words: Vec::new(),
        }
    }

    #[test]
    fn a_phrase_is_heard_with_context_as_far_as_the_recording_goes() {
        let audio = Audio {
            samples: (0..200).map(|i| i as f32).collect(),
            sample_rate: 100,
        };
        let inside = phrase(0.65, 1.1);
        let excerpt = inside.excerpt(&audio);
        assert_eq!(excerpt.samples, &audio.samples[50..125]);
        assert_eq!(excerpt.offset, 0.5);

        let whole = phrase(0.1, 1.9);
        assert_eq!(whole.excerpt(&audio).samples.len(), 200);
        assert_eq!(whole.excerpt(&audio).offset, 0.0);

        assert!(phrase(3.0, 4.0).excerpt(&audio).samples.is_empty());
    }
}
