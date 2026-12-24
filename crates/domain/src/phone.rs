//! The closed inventory of English phones.
//!
//! Every recognizer maps its own labels into this set before anything else runs, so rules match
//! on variants and the compiler knows every phone there is. Analyses imported from older versions
//! may hold other symbols: the document types keep those as text (see [`crate::analysis`]).

use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// What a phone is to the rules. Each phone has exactly one kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PhoneKind {
    Consonant,
    /// A consonant that is a syllable nucleus on its own (button [bʌʔn̩]).
    SyllabicConsonant,
    /// A reduced vowel: ə, ɐ, ɚ and ᵻ.
    Schwa,
    /// A vowel that is neither reduced nor one of the five diphthongs.
    Vowel,
    Diphthong,
}

macro_rules! inventory {
    ($($(#[$note:meta])* $variant:ident $symbol:literal $kind:ident,)+) => {
        /// One phone of the inventory.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Phone {
            $(#[doc = $symbol] #[doc = ""] $(#[$note])* $variant,)+
        }

        impl Phone {
            pub const ALL: &'static [Phone] = &[$(Phone::$variant,)+];

            /// The IPA symbol, as written in `analysis.json`.
            pub const fn symbol(self) -> &'static str {
                match self { $(Phone::$variant => $symbol,)+ }
            }

            pub const fn kind(self) -> PhoneKind {
                match self { $(Phone::$variant => PhoneKind::$kind,)+ }
            }
        }

        impl FromStr for Phone {
            type Err = UnknownPhone;

            fn from_str(symbol: &str) -> Result<Self, UnknownPhone> {
                match symbol {
                    $($symbol => Ok(Phone::$variant),)+
                    _ => Err(UnknownPhone(symbol.to_owned())),
                }
            }
        }
    };
}

// Combining marks are written as escapes: U+0303 tilde, U+0329 and U+030D syllabic,
// U+031A no audible release.
inventory! {
    // Vowels.
    I "i" Vowel,
    ILong "iː" Vowel,
    Ih "ɪ" Vowel,
    Eh "ɛ" Vowel,
    Ae "æ" Vowel,
    Ah "ɑ" Vowel,
    AhLong "ɑː" Vowel,
    RoundedAh "ɒ" Vowel,
    Uh "ʌ" Vowel,
    Oo "ʊ" Vowel,
    U "u" Vowel,
    ULong "uː" Vowel,
    Aw "ɔ" Vowel,
    AwLong "ɔː" Vowel,
    Er "ɜ" Vowel,
    ErLong "ɜː" Vowel,
    /// Stressed r-colored vowel (bird).
    RhoticEr "ɝ" Vowel,
    // Reduced vowels.
    Schwa "ə" Schwa,
    NearOpenSchwa "ɐ" Schwa,
    /// Unstressed r-colored vowel (butter).
    RhoticSchwa "ɚ" Schwa,
    /// Reduced high vowel (roses).
    HighSchwa "ᵻ" Schwa,
    // Diphthongs.
    Ai "aɪ" Diphthong,
    Au "aʊ" Diphthong,
    Ei "eɪ" Diphthong,
    Oi "ɔɪ" Diphthong,
    Ou "oʊ" Diphthong,
    // Vowel sequences the espeak engine writes as one token.
    AiSchwa "aɪə" Vowel,
    AiRhoticSchwa "aɪɚ" Vowel,
    ISchwa "iə" Vowel,
    ESchwa "eə" Vowel,
    IhR "ɪɹ" Vowel,
    EhR "ɛɹ" Vowel,
    OoR "ʊɹ" Vowel,
    AwLongR "ɔːɹ" Vowel,
    OLongR "oːɹ" Vowel,
    AhLongR "ɑːɹ" Vowel,
    SchwaL "əl" Vowel,
    /// Starts with a glide, so the rules read it as a consonant.
    Ju "ju" Consonant,
    // Consonants.
    P "p" Consonant,
    B "b" Consonant,
    T "t" Consonant,
    D "d" Consonant,
    K "k" Consonant,
    G "ɡ" Consonant,
    Ch "tʃ" Consonant,
    Jh "dʒ" Consonant,
    F "f" Consonant,
    V "v" Consonant,
    Th "θ" Consonant,
    Dh "ð" Consonant,
    S "s" Consonant,
    Z "z" Consonant,
    Sh "ʃ" Consonant,
    Zh "ʒ" Consonant,
    H "h" Consonant,
    M "m" Consonant,
    N "n" Consonant,
    Ng "ŋ" Consonant,
    L "l" Consonant,
    R "ɹ" Consonant,
    W "w" Consonant,
    J "j" Consonant,
    // Allophones that are themselves the phenomena.
    Flap "ɾ" Consonant,
    NasalFlap "ɾ\u{303}" Consonant,
    GlottalStop "ʔ" Consonant,
    UnreleasedP "p\u{31a}" Consonant,
    UnreleasedB "b\u{31a}" Consonant,
    UnreleasedT "t\u{31a}" Consonant,
    UnreleasedD "d\u{31a}" Consonant,
    UnreleasedK "k\u{31a}" Consonant,
    UnreleasedG "ɡ\u{31a}" Consonant,
    SyllabicM "m\u{329}" SyllabicConsonant,
    SyllabicN "n\u{329}" SyllabicConsonant,
    SyllabicL "l\u{329}" SyllabicConsonant,
    SyllabicNg "ŋ\u{30d}" SyllabicConsonant,
}

/// The symbol is not in the English inventory.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not a phone of the English inventory")]
pub struct UnknownPhone(pub String);

impl Phone {
    pub const fn is_vowel(self) -> bool {
        matches!(
            self.kind(),
            PhoneKind::Vowel | PhoneKind::Schwa | PhoneKind::Diphthong
        )
    }

    pub const fn is_consonant(self) -> bool {
        !self.is_vowel()
    }

    pub const fn is_schwa_like(self) -> bool {
        matches!(self.kind(), PhoneKind::Schwa)
    }

    /// A vowel that is not reduced.
    pub const fn is_full_vowel(self) -> bool {
        self.is_vowel() && !self.is_schwa_like()
    }

    pub const fn is_diphthong(self) -> bool {
        matches!(self.kind(), PhoneKind::Diphthong)
    }

    pub const fn is_syllabic(self) -> bool {
        matches!(self.kind(), PhoneKind::SyllabicConsonant)
    }

    pub const fn is_flap(self) -> bool {
        matches!(self, Phone::Flap | Phone::NasalFlap)
    }

    /// The released stop behind an unreleased one ([t̚] → [t]); `None` for any other phone.
    pub const fn released(self) -> Option<Phone> {
        Some(match self {
            Phone::UnreleasedP => Phone::P,
            Phone::UnreleasedB => Phone::B,
            Phone::UnreleasedT => Phone::T,
            Phone::UnreleasedD => Phone::D,
            Phone::UnreleasedK => Phone::K,
            Phone::UnreleasedG => Phone::G,
            _ => return None,
        })
    }
}

impl fmt::Display for Phone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol())
    }
}

impl Serialize for Phone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.symbol())
    }
}

impl<'de> Deserialize<'de> for Phone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Symbol;

        impl de::Visitor<'_> for Symbol {
            type Value = Phone;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("an IPA symbol of the English inventory")
            }

            fn visit_str<E: de::Error>(self, symbol: &str) -> Result<Phone, E> {
                symbol.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(Symbol)
    }
}

/// A phone placed in time, in absolute seconds of the recording.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimedPhone {
    pub phone: Phone,
    pub start: f64,
    pub end: f64,
    /// Mean probability the recognizer gave it, 0 to 1.
    pub score: f64,
}

impl TimedPhone {
    pub fn midpoint(&self) -> f64 {
        (self.start + self.end) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_symbol_parses_back_to_its_phone() {
        for &phone in Phone::ALL {
            assert_eq!(phone.symbol().parse(), Ok(phone));
        }
        let symbols: HashSet<_> = Phone::ALL.iter().map(|p| p.symbol()).collect();
        assert_eq!(symbols.len(), Phone::ALL.len());
        assert_eq!(Phone::ALL.len(), 75);
    }

    #[test]
    fn a_symbol_outside_the_inventory_is_refused() {
        assert_eq!("x".parse::<Phone>(), Err(UnknownPhone("x".into())));
        assert!(serde_json::from_str::<Phone>("\"x\"").is_err());
    }

    #[test]
    fn unreleased_stops_know_their_released_counterpart() {
        assert_eq!(Phone::UnreleasedT.released(), Some(Phone::T));
        assert_eq!(Phone::T.released(), None);
    }

    #[test]
    fn a_syllabic_consonant_is_not_a_vowel() {
        assert!(Phone::SyllabicN.is_consonant());
        assert!(Phone::SyllabicN.is_syllabic());
    }
}
