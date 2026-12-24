//! Runs the model over the speech, one window of half a minute at a time.
//!
//! whisper.cpp has a loop of its own for long audio. It is not used: with word times enabled,
//! that loop ends the whole process (a failed assertion) when what is left to transcribe, or what
//! was understood of a window, is shorter than 160 ms. Here each call gets a single window that
//! is never that short, and [`crate::words::decode`] says where the next one starts.

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
};

use pt_domain::audio::ANALYSIS_RATE;
use whisper_rs::{FullParams, SamplingStrategy, WhisperError, WhisperState, WhisperTokenId};

use crate::{
    speech::Timeline,
    words::{self, TIMESTAMP_STEP, Token, Word},
};

const RATE: usize = ANALYSIS_RATE as usize;
/// What the model hears at a time.
const WINDOW: usize = 30 * RATE;
/// Shorter windows are filled with silence.
const SHORTEST_WINDOW: usize = RATE / 2;
/// Less speech than this, in seconds, is the end of a word already transcribed.
const LEAST_SPEECH: f64 = 0.2;
/// A window that advances less than this, in seconds, is taken as done.
const LEAST_ADVANCE: f64 = 0.1;
/// As faster-whisper.
const BEAM_SIZE: i32 = 5;
/// One less than what whisper.cpp takes as an endless repetition. Reaching that would leave the
/// window unfinished and make it go on alone, which this module exists to avoid.
const MOST_TOKENS: i32 = 218;

pub(crate) struct Decoder {
    pub(crate) state: WhisperState,
    pub(crate) language: String,
    pub(crate) threads: i32,
    /// Tokens from this one on are timestamps.
    pub(crate) first_timestamp: WhisperTokenId,
    /// Tokens before this one are text.
    pub(crate) end_of_text: WhisperTokenId,
    pub(crate) cancelled: Arc<AtomicBool>,
}

impl Decoder {
    /// The phrases of `speech`, with times in it. Sends the fraction done after each window.
    pub(crate) fn run(
        mut self,
        speech: &[f32],
        timeline: &Timeline,
        progress: &Sender<f32>,
    ) -> Result<Vec<Vec<Word>>, WhisperError> {
        let mut phrases: Vec<Vec<Word>> = Vec::new();
        let mut at = 0;
        // What was said so far. Without it the decoder sometimes skips the first sentences of a
        // window, and it cuts phrases where the speech does not. The model reads only the end.
        let mut context: Vec<WhisperTokenId> = Vec::new();
        while let Some(rest) = speech.get(at..)
            && timeline.speech_after(seconds(at)) >= LEAST_SPEECH
        {
            let window = &rest[..rest.len().min(WINDOW)];
            let offset = seconds(at);
            let last_end = phrases
                .last()
                .and_then(|words| words.last())
                .map_or(0.0, |w| w.end);

            let (tokens, ids) = self.window(window, &context)?;
            let decoded = words::decode(&tokens, last_end - offset);
            context.extend(ids.iter().take(decoded.read));
            phrases.extend(decoded.phrases.into_iter().map(|mut words| {
                for word in &mut words {
                    word.start += offset;
                    word.end += offset;
                }
                words
            }));

            at += match decoded.resume {
                Some(resume) if resume >= LEAST_ADVANCE => (resume * RATE as f64) as usize,
                _ => window.len(),
            };
            // Nobody listens after a cancellation.
            let _ = progress.send(at.min(speech.len()) as f32 / speech.len() as f32);
        }
        Ok(phrases)
    }

    /// The tokens of one window, and the numbers the model knows them by.
    fn window(
        &mut self,
        samples: &[f32],
        context: &[WhisperTokenId],
    ) -> Result<(Vec<Token>, Vec<WhisperTokenId>), WhisperError> {
        let mut parameters = FullParams::new(SamplingStrategy::BeamSearch {
            beam_size: BEAM_SIZE,
            patience: -1.0,
        });
        parameters.set_language(Some(&self.language));
        parameters.set_n_threads(self.threads);
        // Only the context given here, not what whisper.cpp remembers: that includes the phrase
        // left for the next window.
        parameters.set_no_context(true);
        parameters.set_tokens(context);
        parameters.set_single_segment(true);
        parameters.set_max_tokens(MOST_TOKENS);
        // No "[Music]", "(laughs)" or notes: only what is said.
        parameters.set_suppress_nst(true);
        parameters.set_print_progress(false);
        let cancelled = Arc::clone(&self.cancelled);
        // The type matters: whisper-rs 0.16 calls the closure through a pointer to this very
        // type, whatever the type it is given.
        let abort: Box<dyn FnMut() -> bool> = Box::new(move || cancelled.load(Ordering::Relaxed));
        parameters.set_abort_callback_safe(abort);

        if samples.len() < SHORTEST_WINDOW {
            let mut filled = samples.to_vec();
            filled.resize(SHORTEST_WINDOW, 0.0);
            self.state.full(parameters, &filled)?;
        } else {
            self.state.full(parameters, samples)?;
        }

        let mut tokens = Vec::new();
        let mut ids = Vec::new();
        for segment in self.state.as_iter() {
            for token in (0..segment.n_tokens()).filter_map(|index| segment.get_token(index)) {
                let data = token.token_data();
                if data.id >= self.first_timestamp {
                    let steps = data.id - self.first_timestamp;
                    tokens.push(Token::Time(f64::from(steps) * TIMESTAMP_STEP));
                    ids.push(data.id);
                } else if data.id < self.end_of_text {
                    tokens.push(Token::Text {
                        bytes: token.to_bytes()?.to_vec(),
                        probability: f64::from(data.p),
                        end: data.t_dtw as f64 / 100.0,
                    });
                    ids.push(data.id);
                }
            }
        }
        Ok((tokens, ids))
    }
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / RATE as f64
}
