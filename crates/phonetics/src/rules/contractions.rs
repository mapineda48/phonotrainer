//! Lexical contractions: the reduced forms English has a spelling for (want to → wanna).
//!
//! Some come from the transcript, which already holds the reduced spelling. The others are spelled
//! in full and give themselves away by how the two words meet. "Some reduction nearby" would be no
//! evidence: "to" is [tə] nearly always, so have [hæv] to [tə] would pass for "hafta".

use pt_domain::Phone;

use super::Word;
use crate::{canonical::clean_word, nuclei};

/// A reduced form and the words behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Contraction {
    pub form: &'static str,
    pub expansion: &'static str,
}

/// Reduced spellings, with those Whisper uses for them. A bare "cause" is not one: it is just as
/// often the noun.
const SPELLED: &[(&str, &str)] = &[
    ("wanna", "want to"),
    ("gonna", "going to"),
    ("gotta", "got to"),
    ("hafta", "have to"),
    ("hasta", "has to"),
    ("gotcha", "got you"),
    ("gotchu", "got you"),
    ("didja", "did you"),
    ("didya", "did you"),
    ("dontcha", "don't you"),
    ("doncha", "don't you"),
    ("wouldja", "would you"),
    ("couldja", "could you"),
    ("whaddya", "what do you"),
    ("whaddaya", "what do you"),
    ("whatcha", "what are you"),
    ("watcha", "what are you"),
    ("whatchu", "what are you"),
    ("lemme", "let me"),
    ("gimme", "give me"),
    ("kinda", "kind of"),
    ("sorta", "sort of"),
    ("outta", "out of"),
    ("lotta", "lot of"),
    ("lotsa", "lots of"),
    ("cuppa", "cup of"),
    ("shoulda", "should have"),
    ("coulda", "could have"),
    ("woulda", "would have"),
    ("musta", "must have"),
    ("mighta", "might have"),
    ("dunno", "don't know"),
    ("betcha", "bet you"),
    ("cuz", "because"),
    ("'cuz", "because"),
    ("'cause", "because"),
    ("ya", "you"),
    ("'em", "them"),
    ("cmon", "come on"),
    ("c'mon", "come on"),
    ("imma", "i'm going to"),
    ("oughta", "ought to"),
    ("useta", "used to"),
    ("usta", "used to"),
    ("supposta", "supposed to"),
    ("sposta", "supposed to"),
    ("s'posta", "supposed to"),
    ("tryna", "trying to"),
    ("finna", "fixing to"),
];

/// What a reduced form of two words sounds like where they meet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Signature {
    /// Only nasals or flaps between the vowels: the /t/ of "to" is gone (wɑnə, ɡʌnə).
    Nasal,
    /// Like [`Signature::Nasal`], with an n among them: the /t/ of "don't" is gone (dəˈnoʊ).
    Dunno,
    /// Two /t/s fused into one flap or stop (ɡɑɾə).
    SingleStop,
    /// The same, and the v of "of" is gone too (aʊɾə).
    SingleStopWithoutV,
    /// The final consonant lost its voice (hæftə, hæstə).
    Devoiced { voiced: Phone, voiceless: Phone },
    /// The /t/ or /d/ and the j of "you" merged (ɡɑtʃə).
    Palatal,
    /// Only the m is left between the vowels (lɛmi, ɡɪmi).
    Bilabial,
    /// The v of "of" is gone (kaɪndə).
    WithoutV,
    /// "have" is a bare schwa, with no h and no v (ʃʊdə).
    BareHave,
    /// The z lost its voice and the d and the t fused into one stop (justə).
    UsedTo,
}

/// Reduced forms of three words, which [`swallows_middle_word`] recognizes.
const THREE_WORDS: &[(&str, &str)] = &[("whaddya", "what do you"), ("whatcha", "what are you")];

/// Reduced forms of two words, and how each one sounds.
const TWO_WORDS: &[(&str, &str, Signature)] = {
    use Signature::*;
    const F_FOR_V: Signature = Devoiced {
        voiced: Phone::V,
        voiceless: Phone::F,
    };
    const S_FOR_Z: Signature = Devoiced {
        voiced: Phone::Z,
        voiceless: Phone::S,
    };
    &[
        ("wanna", "want to", Nasal),
        ("gonna", "going to", Nasal),
        ("tryna", "trying to", Nasal),
        ("finna", "fixing to", Nasal),
        ("gotta", "got to", SingleStop),
        ("oughta", "ought to", SingleStop),
        ("hafta", "have to", F_FOR_V),
        ("hasta", "has to", S_FOR_Z),
        ("useta", "used to", UsedTo),
        ("supposta", "supposed to", UsedTo),
        ("gotcha", "got you", Palatal),
        ("didja", "did you", Palatal),
        ("dontcha", "don't you", Palatal),
        ("betcha", "bet you", Palatal),
        ("wouldja", "would you", Palatal),
        ("couldja", "could you", Palatal),
        ("lemme", "let me", Bilabial),
        ("gimme", "give me", Bilabial),
        ("kinda", "kind of", WithoutV),
        ("sorta", "sort of", WithoutV),
        ("cuppa", "cup of", WithoutV),
        ("lotsa", "lots of", WithoutV),
        ("outta", "out of", SingleStopWithoutV),
        ("lotta", "lot of", SingleStopWithoutV),
        ("shoulda", "should have", BareHave),
        ("coulda", "could have", BareHave),
        ("woulda", "would have", BareHave),
        ("musta", "must have", BareHave),
        ("mighta", "might have", BareHave),
        ("dunno", "don't know", Dunno),
    ]
};

/// "going to" before one of these is motion toward a place, which never contracts (*I'm gonna the
/// store).
const GONNA_BLOCKERS: &[&str] = &[
    "the", "a", "an", "this", "that", "these", "those", "my", "your", "his", "her", "its", "our",
    "their", "some", "any", "every", "each", "no", "another", "me", "him", "us", "them",
];

/// The contraction that starts at the first of `words`. `palatalized`: a palatal was heard at the
/// boundary between the first word and the second.
pub(super) fn find(words: &[Word<'_>], palatalized: bool) -> Option<Contraction> {
    let three = THREE_WORDS
        .iter()
        .find(|(_, expansion)| spelled_in_full(words, expansion).is_some_and(swallows_middle_word));
    if let Some(&(form, expansion)) = three {
        return Some(Contraction { form, expansion });
    }
    let two = TWO_WORDS.iter().find(|(form, expansion, signature)| {
        spelled_in_full(words, expansion).is_some_and(|pair| {
            let blocked = *form == "gonna" && is_motion(&pair[1], words.get(2));
            !blocked && sounds_like(*signature, pair, palatalized)
        })
    });
    if let Some(&(form, expansion, _)) = two {
        return Some(Contraction { form, expansion });
    }
    let first = words.first()?;
    let &(form, expansion) = SPELLED.iter().find(|(form, _)| *form == first.clean)?;
    Some(Contraction { form, expansion })
}

/// The words that `expansion` covers, when `words` starts with them.
fn spelled_in_full<'w, 'a>(words: &'w [Word<'a>], expansion: &str) -> Option<&'w [Word<'a>]> {
    let group = words.get(..expansion.split(' ').count())?;
    let clean = group.iter().map(|word| word.clean.as_str());
    clean.eq(expansion.split(' ')).then_some(group)
}

/// what do you → wʌɾəjə or wʌdʒə, what are you → wʌtʃə: a flap, a palatal or a syllable less.
fn swallows_middle_word(group: &[Word<'_>]) -> bool {
    let syllables = |phones: Vec<Phone>| nuclei::count(phones.into_iter().map(Into::into)).total;
    let heard = heard_together(group);
    let expected = group.iter().flat_map(|word| &word.canonical).copied();
    heard.iter().any(|&p| p.is_flap() || is_affricate(p))
        || syllables(heard) < syllables(expected.collect())
}

/// The phones of a group in a row: which word a phone at a boundary was shared out to is arbitrary.
fn heard_together(group: &[Word<'_>]) -> Vec<Phone> {
    group
        .iter()
        .flat_map(|word| &word.realized)
        .copied()
        .collect()
}

/// Is "going to" followed by what makes it motion instead of future?
fn is_motion(to: &Word<'_>, after: Option<&Word<'_>>) -> bool {
    let ends_clause = to
        .spoken
        .text
        .trim_end()
        .ends_with(['.', '?', '!', ',', ';', ':']);
    let Some(after) = after.filter(|_| !ends_clause) else {
        return false;
    };
    let text = after
        .spoken
        .text
        .trim_matches(['"', '\'', '“', '”', '‘', '’', '¿', '¡', '-']);
    let clean = clean_word(text);
    // A capitalized word in the middle of a sentence is a name (going to Denver).
    let is_name = text.starts_with(char::is_uppercase)
        && !matches!(clean.as_str(), "i" | "i'm" | "i'll" | "i'd" | "i've");
    is_name || GONNA_BLOCKERS.contains(&clean.as_str())
}

fn sounds_like(signature: Signature, pair: &[Word<'_>], palatalized: bool) -> bool {
    // The palatal is enough even when the vowel of the first word was lost: don't [dʒ] you [uː].
    (signature == Signature::Palatal && palatalized)
        || Junction::of(&heard_together(pair)).is_some_and(|junction| junction.matches(signature))
}

/// Where two words meet, as heard.
#[derive(Debug)]
struct Junction<'a> {
    /// The consonants between the last two vowels.
    between: &'a [Phone],
    last_vowel: Phone,
    /// The consonants after the last vowel.
    tail: &'a [Phone],
}

impl<'a> Junction<'a> {
    /// `None` with fewer than two vowels: the second word was not heard well enough to judge.
    fn of(phones: &'a [Phone]) -> Option<Self> {
        let last = phones.iter().rposition(|phone| phone.is_vowel())?;
        let previous = phones[..last].iter().rposition(|phone| phone.is_vowel())?;
        Some(Self {
            between: &phones[previous + 1..last],
            last_vowel: phones[last],
            tail: &phones[last + 1..],
        })
    }

    fn matches(&self, signature: Signature) -> bool {
        use Phone::{Flap, H, M, N, NasalFlap, Ng, S, V, Z};

        let has = |phone: Phone| self.between.contains(&phone);
        let only = |allowed: &[Phone]| {
            !self.between.is_empty() && self.between.iter().all(|phone| allowed.contains(phone))
        };
        let single_stop = matches!(self.between, [phone] if is_junction_stop(*phone));
        let without_v = !self.tail.contains(&V);
        match signature {
            Signature::Nasal => only(&[N, Ng, Flap, NasalFlap]),
            Signature::Dunno => only(&[N, Flap, NasalFlap]) && (has(N) || has(NasalFlap)),
            Signature::SingleStop => single_stop,
            Signature::SingleStopWithoutV => single_stop && without_v,
            Signature::Devoiced { voiced, voiceless } => has(voiceless) && !has(voiced),
            Signature::Palatal => self.between.iter().any(|&phone| is_affricate(phone)),
            Signature::Bilabial => only(&[M]),
            Signature::WithoutV => without_v,
            Signature::BareHave => without_v && !has(H) && self.last_vowel.is_schwa_like(),
            Signature::UsedTo => {
                let stops = self.between.iter().filter(|&&p| is_junction_stop(p));
                has(S) && !has(Z) && stops.count() <= 1
            }
        }
    }
}

/// What a /t/ or /d/ between two words may be heard as.
fn is_junction_stop(phone: Phone) -> bool {
    use Phone::*;
    matches!(
        phone,
        T | D | GlottalStop | UnreleasedT | UnreleasedD | Flap | NasalFlap
    )
}

fn is_affricate(phone: Phone) -> bool {
    matches!(phone, Phone::Ch | Phone::Jh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_form_heard_is_one_that_can_be_spelled() {
        let two = TWO_WORDS.iter().map(|&(form, words, _)| (form, words));
        for contraction in THREE_WORDS.iter().copied().chain(two) {
            assert!(SPELLED.contains(&contraction), "{contraction:?}");
        }
    }
}
