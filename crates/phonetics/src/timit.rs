//! The 61 labels of TIMIT, which the phone recognizer writes, and the phones they stand for.
//!
//! The recognizer learned from TIMIT's hand-made *narrow* transcriptions, and its labels keep
//! what connected speech does: flaps (dx), nasal flaps (nx), glottal stops (q), reduced vowels
//! (ax, ix, axr), syllabic consonants (en, el, em, eng), and stop closures (bcl … kcl) apart from
//! their bursts. A /t/ that closes and never releases, the [t̚] of "that", is therefore visible as
//! a closure with no burst after it.
//!
//! The citation form is spelled in the same labels ([`Vocabulary::spell`]) and forced onto the
//! same emissions, so what was said and what the dictionary says share an alphabet.

use std::{collections::HashMap, fmt};

use pt_domain::{Emissions, Phone, TimedPhone, num::round_ms};

use crate::{
    arpabet::{ArpabetPhone, ArpabetSymbol, Stress},
    ctc::Span,
};

/// What a label is to the phones.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Phone(Phone),
    /// The mouth closes for a stop. Holds the phone it is if no burst follows.
    Closure(Phone),
    Silence,
}

macro_rules! labels {
    ($($variant:ident $text:literal $kind:ident $(($phone:ident))?,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum TimitLabel {
            $(#[doc = $text] $variant,)+
        }

        impl TimitLabel {
            pub const ALL: &'static [TimitLabel] = &[$(TimitLabel::$variant,)+];

            pub const fn text(self) -> &'static str {
                match self { $(TimitLabel::$variant => $text,)+ }
            }

            const fn kind(self) -> Kind {
                match self { $(TimitLabel::$variant => Kind::$kind $((Phone::$phone))?,)+ }
            }
        }
    };
}

// Vowels follow the convention of the dictionary (i, u, ɑ, ɔ without length marks), so both rows
// of a word spell the same sound alike.
labels! {
    Aa "aa" Phone(Ah),
    Ae "ae" Phone(Ae),
    Ah "ah" Phone(Uh),
    Ao "ao" Phone(Aw),
    Aw "aw" Phone(Au),
    Ax "ax" Phone(Schwa),
    // devoiced: the "po" of "potato"
    AxH "ax-h" Phone(Schwa),
    Axr "axr" Phone(RhoticSchwa),
    Ay "ay" Phone(Ai),
    Eh "eh" Phone(Eh),
    Er "er" Phone(RhoticEr),
    Ey "ey" Phone(Ei),
    Ih "ih" Phone(Ih),
    // The reduced high vowel of "roses" and of a weak "it". As ɪ it would leave the schwas and
    // read as the full vowel of "bit".
    Ix "ix" Phone(HighSchwa),
    Iy "iy" Phone(I),
    Ow "ow" Phone(Ou),
    Oy "oy" Phone(Oi),
    Uh "uh" Phone(Oo),
    Uw "uw" Phone(U),
    // the fronted u of "dude": not a phenomenon anyone is taught
    Ux "ux" Phone(U),
    B "b" Phone(B),
    D "d" Phone(D),
    G "g" Phone(G),
    P "p" Phone(P),
    T "t" Phone(T),
    K "k" Phone(K),
    Ch "ch" Phone(Ch),
    Jh "jh" Phone(Jh),
    Dh "dh" Phone(Dh),
    Th "th" Phone(Th),
    F "f" Phone(F),
    V "v" Phone(V),
    S "s" Phone(S),
    Z "z" Phone(Z),
    Sh "sh" Phone(Sh),
    Zh "zh" Phone(Zh),
    Hh "hh" Phone(H),
    // voiced
    Hv "hv" Phone(H),
    M "m" Phone(M),
    N "n" Phone(N),
    Ng "ng" Phone(Ng),
    L "l" Phone(L),
    R "r" Phone(R),
    W "w" Phone(W),
    Y "y" Phone(J),
    Dx "dx" Phone(Flap),
    Nx "nx" Phone(NasalFlap),
    Q "q" Phone(GlottalStop),
    Em "em" Phone(SyllabicM),
    En "en" Phone(SyllabicN),
    El "el" Phone(SyllabicL),
    Eng "eng" Phone(SyllabicNg),
    Bcl "bcl" Closure(UnreleasedB),
    Dcl "dcl" Closure(UnreleasedD),
    Gcl "gcl" Closure(UnreleasedG),
    Pcl "pcl" Closure(UnreleasedP),
    Tcl "tcl" Closure(UnreleasedT),
    Kcl "kcl" Closure(UnreleasedK),
    Pause "pau" Silence,
    Epenthetic "epi" Silence,
    Edge "h#" Silence,
    // not TIMIT's: the tokenizer of the model separates words with it
    WordDelimiter "|" Silence,
}

impl fmt::Display for TimitLabel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.text())
    }
}

impl TimitLabel {
    fn is_silence(self) -> bool {
        self.kind() == Kind::Silence
    }

    /// The stop or affricate made of this closure and `burst`, if they go together.
    fn released_as(self, burst: TimitLabel) -> Option<Phone> {
        use TimitLabel::*;
        Some(match (self, burst) {
            (Bcl, B) => Phone::B,
            (Dcl, D) => Phone::D,
            (Dcl, Jh) => Phone::Jh,
            (Gcl, G) => Phone::G,
            (Pcl, P) => Phone::P,
            (Tcl, T) => Phone::T,
            (Tcl, Ch) => Phone::Ch,
            (Kcl, K) => Phone::K,
            _ => return None,
        })
    }

    /// A vowel or an approximant. A stop cannot run into one without releasing.
    fn needs_release_before(self) -> bool {
        use TimitLabel::*;
        match self.kind() {
            Kind::Phone(phone) => phone.is_vowel() || matches!(self, W | Y | R | L),
            _ => false,
        }
    }
}

/// How the labels spell a sound of the dictionary. The reduced vowels are the ones TIMIT's own
/// lexicon uses, and every stop carries its closure, as the model writes a released stop: a bare
/// burst would squeeze the frames of the closure into the neighbors.
const fn spelling(phone: ArpabetPhone) -> &'static [TimitLabel] {
    use ArpabetSymbol as A;
    use TimitLabel::*;
    match (phone.symbol, phone.stress) {
        (A::Ah, Some(Stress::Unstressed)) => &[Ax],
        (A::Ih, Some(Stress::Unstressed)) => &[Ix],
        (A::Er, Some(Stress::Unstressed)) => &[Axr],
        (A::Aa, _) => &[Aa],
        (A::Ae, _) => &[Ae],
        (A::Ah, _) => &[Ah],
        (A::Ao, _) => &[Ao],
        (A::Aw, _) => &[Aw],
        (A::Ay, _) => &[Ay],
        (A::Eh, _) => &[Eh],
        (A::Er, _) => &[Er],
        (A::Ey, _) => &[Ey],
        (A::Ih, _) => &[Ih],
        (A::Iy, _) => &[Iy],
        (A::Ow, _) => &[Ow],
        (A::Oy, _) => &[Oy],
        (A::Uh, _) => &[Uh],
        (A::Uw, _) => &[Uw],
        (A::B, _) => &[Bcl, B],
        (A::D, _) => &[Dcl, D],
        (A::G, _) => &[Gcl, G],
        (A::P, _) => &[Pcl, P],
        (A::T, _) => &[Tcl, T],
        (A::K, _) => &[Kcl, K],
        (A::Ch, _) => &[Tcl, Ch],
        (A::Jh, _) => &[Dcl, Jh],
        (A::Dh, _) => &[Dh],
        (A::Th, _) => &[Th],
        (A::F, _) => &[F],
        (A::V, _) => &[V],
        (A::S, _) => &[S],
        (A::Z, _) => &[Z],
        (A::Sh, _) => &[Sh],
        (A::Zh, _) => &[Zh],
        (A::Hh, _) => &[Hh],
        (A::M, _) => &[M],
        (A::N, _) => &[N],
        (A::Ng, _) => &[Ng],
        (A::L, _) => &[L],
        (A::R, _) => &[R],
        (A::W, _) => &[W],
        (A::Y, _) => &[Y],
    }
}

/// A burst this many seconds after its closure, with only silence between them, still belongs to
/// the same stop, held a little longer (tcl pau t): it is not a [t̚] and then a [t].
const BURST_MAX_GAP: f64 = 0.06;

/// A label placed in time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Unit {
    /// `None` for a label that is not of TIMIT (`[UNK]`).
    pub label: Option<TimitLabel>,
    pub start: f64,
    pub end: f64,
    pub score: f64,
}

/// Labels in order of time → phones.
///
/// A closure and its burst are *one* stop that spans both. A closure alone is an unreleased
/// stop, unless a vowel or an approximant comes right after it: then there was a burst and the
/// model missed it, so the stop is an ordinary one (got [ɡɑt], not [ɡ̚ɑt]). Silences are dropped.
pub fn merge_units(units: &[Unit]) -> Vec<TimedPhone> {
    let mut phones = Vec::with_capacity(units.len());
    let mut rest = units;
    while let Some((unit, tail)) = rest.split_first() {
        rest = tail;
        let Some(label) = unit.label else {
            continue;
        };
        let (phone, end, score) = match label.kind() {
            Kind::Silence => continue,
            Kind::Phone(phone) => (phone, unit.end, unit.score),
            Kind::Closure(unreleased) => {
                rest = skip_short_silence(unit, label, rest);
                let next = rest.first().and_then(|next| Some((next, next.label?)));
                if let Some((burst, burst_label)) = next
                    && let Some(stop) = label.released_as(burst_label)
                {
                    rest = &rest[1..];
                    (stop, burst.end, round_ms((unit.score + burst.score) / 2.0))
                } else if next.is_some_and(|(_, label)| label.needs_release_before()) {
                    let stop = unreleased.released().unwrap_or(unreleased);
                    (stop, unit.end, unit.score)
                } else {
                    (unreleased, unit.end, unit.score)
                }
            }
        };
        phones.push(TimedPhone {
            phone,
            start: unit.start,
            end,
            score,
        });
    }
    phones
}

/// What follows a closure, from its burst on when only a short silence stands between them.
fn skip_short_silence<'a>(closure: &Unit, label: TimitLabel, rest: &'a [Unit]) -> &'a [Unit] {
    let is_near = |unit: &Unit| unit.start - closure.end <= BURST_MAX_GAP;
    let silences = rest
        .iter()
        .take_while(|unit| unit.label.is_some_and(TimitLabel::is_silence) && is_near(unit))
        .count();
    let is_burst = |unit: &Unit| unit.label.is_some_and(|l| label.released_as(l).is_some());
    match rest[silences..].first() {
        Some(unit) if is_near(unit) && is_burst(unit) => &rest[silences..],
        _ => rest,
    }
}

/// The columns of the recognizer's emissions.
#[derive(Clone, Debug)]
pub struct Vocabulary {
    /// The label of each column; `None` for the blank and for labels outside TIMIT.
    labels: Vec<Option<TimitLabel>>,
    /// The column of each label, in the order of [`TimitLabel::ALL`].
    columns: Vec<usize>,
    blank: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum VocabularyError {
    #[error("the phone recognizer has no blank label ({BLANK})")]
    NoBlank,
    #[error("the phone recognizer has no label {0:?}")]
    Missing(&'static str),
    #[error("the phone recognizer has the label {0:?} twice")]
    Repeated(String),
}

/// The emissions do not come from the recognizer this vocabulary describes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("emissions of {emissions} labels for a vocabulary of {vocabulary}")]
pub struct WrongVocabulary {
    pub emissions: usize,
    pub vocabulary: usize,
}

const BLANK: &str = "[PAD]";

impl Vocabulary {
    /// `labels` as [`pt_domain::ports::PhoneRecognizer::labels`] lists them. All of TIMIT must be
    /// there: without one of its labels, the phone it stands for would go missing in silence.
    pub fn new(labels: &[impl AsRef<str>]) -> Result<Self, VocabularyError> {
        let mut column_of = HashMap::with_capacity(labels.len());
        for (column, label) in labels.iter().enumerate() {
            if column_of.insert(label.as_ref(), column).is_some() {
                return Err(VocabularyError::Repeated(label.as_ref().to_owned()));
            }
        }
        let blank = *column_of.get(BLANK).ok_or(VocabularyError::NoBlank)?;
        let mut typed = vec![None; labels.len()];
        let mut columns = Vec::with_capacity(TimitLabel::ALL.len());
        for &label in TimitLabel::ALL {
            let column = *column_of
                .get(label.text())
                .ok_or(VocabularyError::Missing(label.text()))?;
            typed[column] = Some(label);
            columns.push(column);
        }
        Ok(Self {
            labels: typed,
            columns,
            blank,
        })
    }

    pub(crate) fn check(&self, emissions: &Emissions) -> Result<(), WrongVocabulary> {
        if emissions.labels() == self.labels.len() {
            Ok(())
        } else {
            Err(WrongVocabulary {
                emissions: emissions.labels(),
                vocabulary: self.labels.len(),
            })
        }
    }

    fn column(&self, label: TimitLabel) -> usize {
        self.columns[label as usize]
    }

    /// A citation form as columns: `T UW1` → tcl t uw.
    pub(crate) fn spell(&self, phones: &[ArpabetPhone]) -> Vec<usize> {
        phones
            .iter()
            .flat_map(|&phone| spelling(phone))
            .map(|&label| self.column(label))
            .collect()
    }

    /// The blank of each frame, with the probability of silence added to it.
    ///
    /// The model writes silence as a label of its own, which no citation form contains. Left
    /// alone, the aligner stretched the first phone of a segment over the silence before it: the
    /// /ð/ of "The" began 180 ms before it was said, and the word read as elided.
    pub(crate) fn blank_or_silence(&self, emissions: &Emissions) -> Vec<f32> {
        let silences = TimitLabel::ALL.iter().filter(|label| label.is_silence());
        let columns: Vec<usize> = std::iter::once(self.blank)
            .chain(silences.map(|&label| self.column(label)))
            .collect();
        emissions
            .rows()
            .map(|row| log_sum_exp(columns.iter().map(|&column| row[column])))
            .collect()
    }

    /// The phones the recognizer heard: the best label of each frame, repeats collapsed, blanks
    /// removed. `offset` is where the emissions start in the recording, in seconds.
    pub fn decode(
        &self,
        emissions: &Emissions,
        offset: f64,
    ) -> Result<Vec<TimedPhone>, WrongVocabulary> {
        self.check(emissions)?;
        let mut spans: Vec<Span> = Vec::new();
        let mut last = self.blank;
        for (frame, row) in emissions.rows().enumerate() {
            let (column, score) = best(row);
            if column != self.blank {
                match spans.last_mut() {
                    Some(span) if column == last => {
                        span.end = frame + 1;
                        span.score += score;
                    }
                    _ => spans.push(Span {
                        column,
                        start: frame,
                        end: frame + 1,
                        score,
                    }),
                }
            }
            last = column;
        }
        for span in &mut spans {
            span.score = (span.score / (span.end - span.start) as f64).exp();
        }
        Ok(self.phones(&spans, offset, emissions.frame_duration()))
    }

    /// Spans → phones, each frame `step` seconds long.
    pub(crate) fn phones(&self, spans: &[Span], offset: f64, step: f64) -> Vec<TimedPhone> {
        let units: Vec<Unit> = spans
            .iter()
            .map(|span| Unit {
                label: self.labels[span.column],
                start: round_ms(offset + span.start as f64 * step),
                end: round_ms(offset + span.end as f64 * step),
                score: round_ms(span.score),
            })
            .collect();
        merge_units(&units)
    }
}

/// The first of the highest values, and where it is.
fn best(row: &[f32]) -> (usize, f64) {
    let mut best = (0, f32::NEG_INFINITY);
    for (column, &score) in row.iter().enumerate() {
        if score > best.1 {
            best = (column, score);
        }
    }
    (best.0, f64::from(best.1))
}

fn log_sum_exp(values: impl Iterator<Item = f32> + Clone) -> f32 {
    let highest = values.clone().fold(f32::NEG_INFINITY, f32::max);
    if highest == f32::NEG_INFINITY {
        return highest;
    }
    highest
        + values
            .map(|value| (value - highest).exp())
            .sum::<f32>()
            .ln()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The model's columns, in their order. Its `vocab.json` leaves out the last two.
    const LABELS: &str = "aa ae ah ao aw ax ax-h axr ay b bcl ch d dcl dh dx eh el em en eng epi \
                          er ey f g gcl h# hh hv ih ix iy jh k kcl l m n ng nx ow oy p pau pcl q \
                          r s sh t tcl th uh uw ux v w y z zh | [UNK] [PAD] <s> </s>";

    pub(crate) fn vocabulary() -> Vocabulary {
        Vocabulary::new(&LABELS.split_whitespace().collect::<Vec<_>>()).unwrap()
    }

    /// Emissions of 20 ms frames whose best labels are `frames`; `-` is the blank.
    pub(crate) fn emissions(frames: &str) -> Emissions {
        let labels: Vec<&str> = LABELS.split_whitespace().collect();
        let frames: Vec<&str> = frames.split_whitespace().collect();
        let mut scores = Vec::new();
        for frame in &frames {
            let wanted = if *frame == "-" { BLANK } else { frame };
            let score = |label: &&str| if *label == wanted { 0.0 } else { -20.0 };
            scores.extend(labels.iter().map(score));
        }
        Emissions::new(scores, labels.len(), frames.len() * 320, 16_000).unwrap()
    }

    pub(crate) fn symbols(phones: &[TimedPhone]) -> Vec<&'static str> {
        phones.iter().map(|p| p.phone.symbol()).collect()
    }

    pub(crate) fn arpabet(spec: &str) -> Vec<ArpabetPhone> {
        spec.split_whitespace()
            .map(|p| p.parse().unwrap())
            .collect()
    }

    /// Consecutive units of 20 ms.
    fn merge(spec: &str) -> Vec<TimedPhone> {
        let unit = |(k, label): (usize, &str)| Unit {
            label: TimitLabel::ALL.iter().copied().find(|l| l.text() == label),
            start: round_ms(k as f64 * 0.02),
            end: round_ms((k + 1) as f64 * 0.02),
            score: 1.0,
        };
        merge_units(
            &spec
                .split_whitespace()
                .enumerate()
                .map(unit)
                .collect::<Vec<_>>(),
        )
    }

    fn spelled(spec: &str) -> String {
        let labels: Vec<_> = arpabet(spec)
            .into_iter()
            .flat_map(spelling)
            .map(|label| label.text())
            .collect();
        labels.join(" ")
    }

    #[test]
    fn the_citation_form_is_spelled_with_closures_and_reduced_vowels() {
        assert_eq!(spelled("T UW1"), "tcl t uw");
        assert_eq!(spelled("B AH1 T AH0 N"), "bcl b ah tcl t ax n");
        assert_eq!(spelled("B ER1 D"), "bcl b er dcl d");
        assert_eq!(spelled("B EH1 T ER0"), "bcl b eh tcl t axr");
        assert_eq!(spelled("R OW1 Z IH0 Z"), "r ow z ix z");
        assert_eq!(spelled("CH IH1 JH"), "tcl ch ih dcl jh");
    }

    #[test]
    fn a_closure_and_its_burst_are_one_stop() {
        let phones = merge("dh ae tcl t");
        assert_eq!(symbols(&phones), ["ð", "æ", "t"]);
        assert_eq!((phones[2].start, phones[2].end), (0.04, 0.08));
    }

    #[test]
    fn a_closure_alone_is_an_unreleased_stop() {
        assert_eq!(symbols(&merge("dh ae tcl")), ["ð", "æ", "t̚"]);
        // act: the /k/ closes and never releases before the /t/
        assert_eq!(symbols(&merge("ae kcl tcl t")), ["æ", "k̚", "t"]);
        // its: the closure runs into the /s/
        assert_eq!(symbols(&merge("ih tcl s")), ["ɪ", "t̚", "s"]);
    }

    #[test]
    fn a_closure_before_a_vowel_was_released_anyway() {
        assert_eq!(symbols(&merge("gcl aa tcl t")), ["ɡ", "ɑ", "t"]);
        assert_eq!(symbols(&merge("bcl l ae kcl")), ["b", "l", "æ", "k̚"]);
    }

    #[test]
    fn affricates_and_bare_bursts() {
        assert_eq!(symbols(&merge("dcl jh ah dcl jh")), ["dʒ", "ʌ", "dʒ"]);
        assert_eq!(symbols(&merge("t uw")), ["t", "u"]);
    }

    #[test]
    fn narrow_labels_are_kept_and_silences_dropped() {
        assert_eq!(
            symbols(&merge("h# w ih nx axr pau bcl b ah q en epi [UNK]")),
            ["w", "ɪ", "ɾ\u{303}", "ɚ", "b", "ʌ", "ʔ", "n\u{329}"]
        );
    }

    #[test]
    fn a_short_silence_does_not_split_a_stop() {
        let phones = merge("ae tcl pau t ih");
        assert_eq!(symbols(&phones), ["æ", "t", "ɪ"]);
        assert_eq!(phones[1].end, 0.08);
        assert_eq!(symbols(&merge("ae tcl | t ih")), ["æ", "t", "ɪ"]);
    }

    #[test]
    fn a_long_pause_after_a_closure_keeps_it_unreleased() {
        // that. [ðæt̚] … to: the burst belongs to the next word
        let unit = |label, start, end| Unit {
            label: Some(label),
            start,
            end,
            score: 1.0,
        };
        let phones = merge_units(&[
            unit(TimitLabel::Ae, 0.0, 0.02),
            unit(TimitLabel::Tcl, 0.02, 0.04),
            unit(TimitLabel::Pause, 0.04, 0.34),
            unit(TimitLabel::T, 0.34, 0.36),
            unit(TimitLabel::Uw, 0.36, 0.38),
        ]);
        assert_eq!(symbols(&phones), ["æ", "t̚", "t", "u"]);
    }

    #[test]
    fn decoding_collapses_repeats_and_merges_stops() {
        let heard = emissions("h# h# dh - ae ae tcl tcl - t - pau");
        let phones = vocabulary().decode(&heard, 1.0).unwrap();
        assert_eq!(symbols(&phones), ["ð", "æ", "t"]);
        assert_eq!(phones[0].start, 1.04);
        assert_eq!((phones[2].start, phones[2].end), (1.12, 1.2));
    }

    #[test]
    fn a_blank_between_two_equal_labels_keeps_both() {
        let phones = vocabulary().decode(&emissions("n n - n"), 0.0).unwrap();
        assert_eq!(symbols(&phones), ["n", "n"]);
    }

    #[test]
    fn silence_counts_as_blank_for_the_aligner() {
        let blank = vocabulary().blank_or_silence(&emissions("h# dh -"));
        assert!(blank[0].abs() < 1e-6 && blank[1] < -10.0 && blank[2].abs() < 1e-6);
        assert_eq!(
            log_sum_exp([f32::NEG_INFINITY; 2].into_iter()),
            f32::NEG_INFINITY
        );
    }

    #[test]
    fn a_vocabulary_must_have_every_label_once() {
        let mut labels: Vec<&str> = LABELS.split_whitespace().collect();
        labels.retain(|label| *label != "dx");
        assert_eq!(
            Vocabulary::new(&labels).unwrap_err(),
            VocabularyError::Missing("dx")
        );
        labels.push("dx");
        assert!(Vocabulary::new(&labels).is_ok());
        labels.push("dx");
        assert_eq!(
            Vocabulary::new(&labels).unwrap_err(),
            VocabularyError::Repeated("dx".into())
        );
        labels.retain(|label| *label != BLANK);
        labels.pop();
        assert_eq!(
            Vocabulary::new(&labels).unwrap_err(),
            VocabularyError::NoBlank
        );
    }

    #[test]
    fn emissions_of_another_model_are_refused() {
        let other = Emissions::new(vec![0.0; 10], 5, 640, 16_000).unwrap();
        assert_eq!(
            vocabulary().decode(&other, 0.0),
            Err(WrongVocabulary {
                emissions: 5,
                vocabulary: 66
            })
        );
    }
}
