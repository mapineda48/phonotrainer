//! ARPAbet, the alphabet of the CMU dictionary.

use std::{fmt, str::FromStr};

use pt_domain::Phone;

macro_rules! symbols {
    ($($variant:ident $text:literal $phone:ident,)+) => {
        /// One of the 39 sounds the dictionary tells apart, without its stress.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum ArpabetSymbol {
            $(#[doc = $text] $variant,)+
        }

        impl ArpabetSymbol {
            /// In alphabetical order.
            pub const ALL: &'static [ArpabetSymbol] = &[$(ArpabetSymbol::$variant,)+];

            pub const fn text(self) -> &'static str {
                match self { $(ArpabetSymbol::$variant => $text,)+ }
            }

            /// The full (stressed) sound.
            const fn phone(self) -> Phone {
                match self { $(ArpabetSymbol::$variant => Phone::$phone,)+ }
            }
        }
    };
}

symbols! {
    Aa "AA" Ah,
    Ae "AE" Ae,
    Ah "AH" Uh,
    Ao "AO" Aw,
    Aw "AW" Au,
    Ay "AY" Ai,
    B "B" B,
    Ch "CH" Ch,
    D "D" D,
    Dh "DH" Dh,
    Eh "EH" Eh,
    Er "ER" RhoticEr,
    Ey "EY" Ei,
    F "F" F,
    G "G" G,
    Hh "HH" H,
    Ih "IH" Ih,
    Iy "IY" I,
    Jh "JH" Jh,
    K "K" K,
    L "L" L,
    M "M" M,
    N "N" N,
    Ng "NG" Ng,
    Ow "OW" Ou,
    Oy "OY" Oi,
    P "P" P,
    R "R" R,
    S "S" S,
    Sh "SH" Sh,
    T "T" T,
    Th "TH" Th,
    Uh "UH" Oo,
    Uw "UW" U,
    V "V" V,
    W "W" W,
    Y "Y" J,
    Z "Z" Z,
    Zh "ZH" Zh,
}

impl ArpabetSymbol {
    pub const fn is_vowel(self) -> bool {
        self.phone().is_vowel()
    }
}

/// The digit the dictionary writes after a vowel.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Stress {
    Unstressed,
    Primary,
    Secondary,
}

impl Stress {
    pub const fn digit(self) -> char {
        match self {
            Self::Unstressed => '0',
            Self::Primary => '1',
            Self::Secondary => '2',
        }
    }

    /// The IPA mark, written before the vowel.
    pub const fn mark(self) -> &'static str {
        match self {
            Self::Unstressed => "",
            Self::Primary => "ˈ",
            Self::Secondary => "ˌ",
        }
    }
}

/// A sound of a dictionary entry: `AH0`, `ER1`, `T`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ArpabetPhone {
    pub symbol: ArpabetSymbol,
    /// Every vowel has one, and so counts as a syllable, but for a bare `UW` in a few entries.
    pub stress: Option<Stress>,
}

impl ArpabetPhone {
    /// The IPA phone. `AH0` is schwa by definition in the dictionary: read as [ʌ] it would claim
    /// [ðʌ] for "the", next to the very reduction this tool teaches. `ER` follows suit, stressed
    /// [ɝ] (bird) against unstressed [ɚ] (butter).
    pub const fn phone(self) -> Phone {
        match (self.symbol, self.stress) {
            (ArpabetSymbol::Ah, Some(Stress::Unstressed)) => Phone::Schwa,
            (ArpabetSymbol::Er, None | Some(Stress::Unstressed)) => Phone::RhoticSchwa,
            (symbol, _) => symbol.phone(),
        }
    }
}

impl fmt::Display for ArpabetPhone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.symbol.text())?;
        match self.stress {
            Some(stress) => write!(f, "{}", stress.digit()),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{0:?} is not an ARPAbet phone")]
pub struct UnknownArpabet(pub String);

impl FromStr for ArpabetPhone {
    type Err = UnknownArpabet;

    fn from_str(text: &str) -> Result<Self, UnknownArpabet> {
        CODES
            .iter()
            .copied()
            .find(|phone| {
                let digit = phone.stress.map(Stress::digit);
                text.strip_prefix(phone.symbol.text())
                    .is_some_and(|rest| rest.chars().eq(digit))
            })
            .ok_or_else(|| UnknownArpabet(text.to_owned()))
    }
}

/// How many phones there are, stress included.
const PHONES: usize = 70;

/// The numbering of the embedded files, dictionary and spelling model alike: alphabetical, with
/// the bare `UW` before `UW0`.
const CODES: [ArpabetPhone; PHONES] = {
    const STRESSES: [Stress; 3] = [Stress::Unstressed, Stress::Primary, Stress::Secondary];
    let mut codes = [ArpabetPhone {
        symbol: ArpabetSymbol::Aa,
        stress: None,
    }; PHONES];
    let mut code = 0;
    let mut k = 0;
    while k < ArpabetSymbol::ALL.len() {
        let symbol = ArpabetSymbol::ALL[k];
        if !symbol.is_vowel() || matches!(symbol, ArpabetSymbol::Uw) {
            codes[code].symbol = symbol;
            code += 1;
        }
        let mut s = 0;
        while symbol.is_vowel() && s < STRESSES.len() {
            codes[code] = ArpabetPhone {
                symbol,
                stress: Some(STRESSES[s]),
            };
            code += 1;
            s += 1;
        }
        k += 1;
    }
    assert!(code == PHONES);
    codes
};

impl ArpabetPhone {
    pub(crate) fn from_code(code: usize) -> Option<Self> {
        CODES.get(code).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phones(spec: &str) -> Vec<&'static str> {
        spec.split(' ')
            .map(|p| p.parse::<ArpabetPhone>().unwrap().phone().symbol())
            .collect()
    }

    #[test]
    fn the_codes_are_those_of_the_embedded_files() {
        let codes: Vec<String> = CODES.iter().map(ToString::to_string).collect();
        assert_eq!(
            codes.join(" "),
            "AA0 AA1 AA2 AE0 AE1 AE2 AH0 AH1 AH2 AO0 AO1 AO2 AW0 AW1 AW2 AY0 AY1 AY2 B CH D DH \
             EH0 EH1 EH2 ER0 ER1 ER2 EY0 EY1 EY2 F G HH IH0 IH1 IH2 IY0 IY1 IY2 JH K L M N NG \
             OW0 OW1 OW2 OY0 OY1 OY2 P R S SH T TH UH0 UH1 UH2 UW UW0 UW1 UW2 V W Y Z ZH"
        );
    }

    #[test]
    fn every_phone_parses_back() {
        for phone in CODES {
            assert_eq!(phone.to_string().parse(), Ok(phone));
        }
        for text in ["", "AH", "AH3", "T1", "'", "ah0"] {
            assert_eq!(
                text.parse::<ArpabetPhone>(),
                Err(UnknownArpabet(text.into()))
            );
        }
    }

    #[test]
    fn an_unstressed_ah_is_schwa() {
        assert_eq!(phones("DH AH0 Z"), ["ð", "ə", "z"]);
        assert_eq!(phones("DH AH1 Z"), ["ð", "ʌ", "z"]);
        assert_eq!(phones("W AO1 T ER0"), ["w", "ɔ", "t", "ɚ"]);
    }

    #[test]
    fn a_stressed_er_is_the_stressed_r_vowel() {
        assert_eq!(phones("B ER1 D"), ["b", "ɝ", "d"]);
        assert!(Phone::RhoticEr.is_full_vowel());
        assert!(Phone::RhoticSchwa.is_schwa_like());
    }
}
