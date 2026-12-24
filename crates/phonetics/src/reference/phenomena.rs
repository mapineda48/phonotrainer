//! The phenomena in the words a learner reads.

use pt_domain::Phenomenon;

use super::{Advice, Practice, Register};

/// As the interfaces list them: within a family, the order its members are shown in.
pub const READING_ORDER: [Phenomenon; 16] = {
    use Phenomenon::*;
    [
        VowelReduction,
        Monophthongization,
        ElisionSyllable,
        WordElision,
        Flapping,
        TDeletion,
        TUnreleased,
        Glottalization,
        ThStopping,
        Palatalization,
        Linking,
        HDropping,
        ContractionLex,
        PlaceAssimilation,
        NtReduction,
        FunctionElision,
    ]
};

pub const fn label(phenomenon: Phenomenon) -> &'static str {
    match phenomenon {
        Phenomenon::VowelReduction => "vowel reduction",
        Phenomenon::Monophthongization => "monophthongization",
        Phenomenon::ElisionSyllable => "elided syllable",
        Phenomenon::WordElision => "elided word",
        Phenomenon::Flapping => "flapping",
        Phenomenon::TDeletion => "t/d deletion",
        Phenomenon::TUnreleased => "unreleased t/d",
        Phenomenon::Glottalization => "glottalization",
        Phenomenon::ThStopping => "th-stopping",
        Phenomenon::Palatalization => "palatalization",
        Phenomenon::Linking => "linking",
        Phenomenon::HDropping => "h-dropping",
        Phenomenon::ContractionLex => "lexical contraction",
        Phenomenon::PlaceAssimilation => "place assimilation",
        Phenomenon::NtReduction => "nt → n",
        Phenomenon::FunctionElision => "function-word elision",
    }
}

/// What it is, in one sentence and with an example.
pub const fn description(phenomenon: Phenomenon) -> &'static str {
    match phenomenon {
        Phenomenon::VowelReduction => {
            "A full vowel reduces to schwa in an unstressed syllable. does → dəz"
        }
        Phenomenon::Monophthongization => "A diphthong is realized as a plain vowel. my → ma",
        Phenomenon::ElisionSyllable => {
            "A whole syllable is lost. probably → pɹɑbli, camera → kæmɹə"
        }
        Phenomenon::WordElision => "The word leaves no acoustic trace: fast speech swallows it.",
        Phenomenon::Flapping => "/t/ or /d/ between vowels sounds like a soft r. water → wɔɾɚ",
        Phenomenon::TDeletion => {
            "A final /t/ or /d/ drops out of a consonant cluster. next day → nɛks deɪ"
        }
        Phenomenon::TUnreleased => {
            "A final /t/ or /d/ closes but is never released: an unreleased [t̚]. (The espeak \
            engine cannot hear the closure and infers it from a /t/ missing after a vowel.) that \
            → ðæt̚"
        }
        Phenomenon::Glottalization => "/t/ closes into a glottal stop. button → bʌʔn̩",
        Phenomenon::ThStopping => "θ and ð are pronounced as the stops t/d. that → dat",
        Phenomenon::Palatalization => {
            "t+j and d+j merge into tʃ/dʒ at the end of a word. got you → gotcha"
        }
        Phenomenon::Linking => {
            "The word runs into the next vowel: a final consonant (does it → dʌ‿zɪt), an r (far \
            away → fɑɹ‿əweɪ) or a w/j glide (go on → ɡoʊ‿wɑn)."
        }
        Phenomenon::HDropping => "The unstressed h disappears. tell him → tell im",
        Phenomenon::ContractionLex => "A lexicalized reduced form. want to → wanna",
        Phenomenon::PlaceAssimilation => {
            "A final n/t/d takes the place of the next consonant. ten bucks → tɛm bʌks, in case → \
            ɪŋ keɪs"
        }
        Phenomenon::NtReduction => {
            "/nt/ before a vowel loses its /t/: a plain n or a nasal flap. twenty → twɛni, winter \
            → wɪɾ̃ɚ"
        }
        Phenomenon::FunctionElision => {
            "A function word loses a consonant as well as its vowel. of → ə, them → əm"
        }
    }
}

pub const fn advice(phenomenon: Phenomenon) -> Advice {
    match phenomenon {
        Phenomenon::VowelReduction => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "Unstressed vowels turning to schwa is the engine of English rhythm, and the \
                  first thing the report says to produce (§4, stage 2).",
        },
        Phenomenon::Monophthongization => Advice {
            practice: Practice::Understand,
            register: Register::Marked,
            why: "Diphthongs flattened into one vowel (Southern /aɪ/ → [aː]) are regional (§5): \
                  recognize them, don't imitate them.",
        },
        Phenomenon::ElisionSyllable => Advice {
            practice: Practice::Understand,
            register: Register::Casual,
            why: "Schwa deletion (famly, prob'ly, camra) is very common but casual: \
                  understanding it comes first (§3E, §5).",
        },
        Phenomenon::WordElision => Advice {
            practice: Practice::Understand,
            register: Register::Casual,
            why: "A word swallowed by fast speech: something to hear, not to aim for.",
        },
        Phenomenon::Flapping => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "Safe to produce and one of the most rewarding things to learn (§3A).",
        },
        Phenomenon::TDeletion => Advice {
            practice: Practice::Understand,
            register: Register::Casual,
            why: "Dropping the t/d of a cluster (next day, old man) belongs to casual speech; \
                  all dialects do it before a consonant (§3E, §5).",
        },
        Phenomenon::TUnreleased => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "A final /t/ held without a burst (what, that) is the everyday American form; \
                  releasing it fully sounds over-careful (§3B).",
        },
        Phenomenon::Glottalization => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "Safe before a syllabic n (button, important — stage 3); before a vowel it is \
                  optional and led by young Western speakers (§3B).",
        },
        Phenomenon::ThStopping => Advice {
            practice: Practice::Understand,
            register: Register::Marked,
            why: "th → d/t is an AAVE and regional feature (§5): recognize it; a learner should \
                  keep working on θ/ð instead (§7).",
        },
        Phenomenon::Palatalization => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "didja, gotcha, doncha are universal and safe to produce (§3D).",
        },
        Phenomenon::Linking => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "Consonant–vowel linking, linking r and the w/j glides are fundamental to \
                  fluency and safe to produce (§3G).",
        },
        Phenomenon::HDropping => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "Safe in unstressed pronouns and auxiliaries — but never at the start of a \
                  sentence (§3C).",
        },
        Phenomenon::ContractionLex => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "gonna, wanna, gotta, gimme, lemme, kinda are universal and safe; some forms \
                  are marked — see each form (§1).",
        },
        Phenomenon::PlaceAssimilation => Advice {
            practice: Practice::Understand,
            register: Register::Casual,
            why: "tem bucks, ing case happen only in fast, natural speech; forced, they sound \
                  odd (§3F, §7).",
        },
        Phenomenon::NtReduction => Advice {
            practice: Practice::Understand,
            register: Register::Marked,
            why: "winter → winner is very American and widespread but variable; the report files \
                  it under understand only (§5).",
        },
        Phenomenon::FunctionElision => Advice {
            practice: Practice::Produce,
            register: Register::Universal,
            why: "of → ə and them → əm are the weak forms the report says to produce (§2, stage \
                  2): lotsa, kinda, tell 'em.",
        },
    }
}
