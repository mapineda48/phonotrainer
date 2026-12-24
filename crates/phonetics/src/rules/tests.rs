use super::*;
use crate::test_support::{PHONE, phones_at};
use Phenomenon::*;

/// Recognizer that writes unreleased stops, in the middle of an utterance.
const NARROW: Setting = Setting {
    starts_utterance: false,
    hears_unreleased: true,
};
/// Recognizer that hears a held /t/ as silence.
const BROAD: Setting = Setting {
    starts_utterance: false,
    hears_unreleased: false,
};

/// A word whose phones, 60 ms each, start with it.
#[derive(Clone, Debug)]
struct Said {
    text: &'static str,
    canonical: Vec<TimedPhone>,
    realized: Vec<TimedPhone>,
    start: f64,
    end: f64,
    citation: Option<Citation>,
}

fn said(text: &'static str, canonical: &str, realized: &str) -> Said {
    let canonical = phones_at(canonical, 0.0, PHONE);
    let realized = phones_at(realized, 0.0, PHONE);
    let end = canonical.len().max(realized.len()) as f64 * PHONE;
    Said {
        text,
        canonical,
        realized,
        start: 0.0,
        end,
        citation: None,
    }
}

impl Said {
    fn cited(mut self, syllables: usize, has_t_or_d: bool) -> Self {
        self.citation = Some(Citation {
            syllables,
            has_t_or_d,
        });
        self
    }

    fn at(mut self, start: f64) -> Self {
        let delay = start - self.start;
        for phone in self.canonical.iter_mut().chain(&mut self.realized) {
            phone.start += delay;
            phone.end += delay;
        }
        self.start += delay;
        self.end += delay;
        self
    }

    fn spoken(&self) -> SpokenWord<'_> {
        SpokenWord {
            text: self.text,
            start: self.start,
            end: self.end,
            canonical: &self.canonical,
            realized: &self.realized,
            citation: self.citation,
        }
    }
}

/// The labels of consecutive words, `gap` seconds apart.
fn detect_apart(words: &[Said], gap: f64, setting: Setting) -> Vec<Labels> {
    let mut start = 0.0;
    let placed: Vec<_> = words
        .iter()
        .map(|word| {
            let word = word.clone().at(start);
            start = word.end + gap;
            word
        })
        .collect();
    let spoken: Vec<_> = placed.iter().map(Said::spoken).collect();
    detect(&spoken, setting)
}

fn detect_all(words: &[Said], setting: Setting) -> Vec<Labels> {
    detect_apart(words, 0.02, setting)
}

fn alone(word: Said, setting: Setting) -> Labels {
    detect_all(&[word], setting).remove(0)
}

/// The labels of a word on its own, whatever the recognizer.
fn labels(word: Said) -> BTreeSet<Phenomenon> {
    let narrow = alone(word.clone(), NARROW).phenomena;
    assert_eq!(narrow, alone(word, BROAD).phenomena);
    narrow
}

/// The labels of the first word of two.
fn before(word: Said, next: Said, setting: Setting) -> BTreeSet<Phenomenon> {
    detect_all(&[word, next], setting).remove(0).phenomena
}

fn link(word: Said, next: Said) -> Option<LinkType> {
    let found = detect_all(&[word, next], NARROW).remove(0);
    assert_eq!(found.link.is_some(), found.phenomena.contains(&Linking));
    found.link
}

fn form(words: &[Said]) -> Option<&'static str> {
    let found = detect_all(words, NARROW).remove(0);
    assert_eq!(
        found.contraction.is_some(),
        found.phenomena.contains(&ContractionLex)
    );
    found.contraction.map(|contraction| contraction.form)
}

// Within a word.

#[test]
fn a_full_vowel_reduces_to_schwa() {
    assert!(labels(said("does", "d ʌ z", "d ə z")).contains(&VowelReduction));
    assert!(labels(said("were", "w ɝ", "w ɚ")).contains(&VowelReduction));
    assert!(labels(said("to", "t u", "t ᵻ")).contains(&VowelReduction));
    assert!(labels(said("the", "ð ə", "ð ə")).is_empty());
    assert!(labels(said("is", "ɪ z", "ᵻ z")).is_empty());
}

#[test]
fn a_diphthong_flattens_into_its_first_element() {
    for (text, canonical, realized) in [
        ("I", "aɪ", "æ"),
        ("I'll", "aɪ l", "ɑː l"),
        ("know", "n oʊ", "n ɔ"),
        ("cupcakes", "k ʌ p k eɪ k s", "k ʌ p k ɪ k s"),
        ("out", "aʊ t", "æ t"),
        ("boy", "b ɔɪ", "b ɔ"),
    ] {
        let found = labels(said(text, canonical, realized));
        assert!(found.contains(&Monophthongization), "{text}");
    }
    assert!(labels(said("I", "aɪ", "u")).is_empty());
}

#[test]
fn a_weak_article_is_never_a_flattened_diphthong() {
    for realized in ["ɐ", "ə", "ɪ"] {
        assert_eq!(
            labels(said("a", "eɪ", realized)),
            BTreeSet::from([VowelReduction])
        );
    }
    assert!(labels(said("a", "eɪ", "ɛ")).is_empty());
}

#[test]
fn a_final_t_lost_in_a_cluster_is_deleted() {
    for (text, canonical, realized) in [
        ("next", "n ɛ k s t", "n ɛ k s"),
        ("don't", "d oʊ n t", "d oʊ n"),
        ("and", "æ n d", "æ n"),
    ] {
        let found = labels(said(text, canonical, realized));
        assert_eq!(found, BTreeSet::from([TDeletion]), "{text}");
    }
}

#[test]
fn a_final_t_lost_after_a_vowel_depends_on_the_recognizer() {
    let that = said("that", "ð æ t", "ð æ");
    assert_eq!(
        alone(that.clone(), BROAD).phenomena,
        BTreeSet::from([TUnreleased])
    );
    assert_eq!(alone(that, NARROW).phenomena, BTreeSet::from([TDeletion]));
}

#[test]
fn an_unreleased_t_is_a_word_final_label() {
    let that = alone(said("that", "ð æ t", "ð æ t̚"), NARROW);
    assert_eq!(that.phenomena, BTreeSet::from([TUnreleased]));
    let held = alone(said("didn't", "d ɪ d ə n t", "d ɪ d̚ n̩ t̚"), NARROW);
    assert!(held.phenomena.contains(&TUnreleased));
    let released = alone(said("didn't", "d ɪ d ə n t", "d ɪ d̚ n̩ t"), NARROW);
    assert!(!released.phenomena.contains(&TUnreleased));
}

#[test]
fn a_t_closes_into_a_glottal_stop() {
    assert!(labels(said("button", "b ʌ t n̩", "b ʌ ʔ n̩")).contains(&Glottalization));
    // The syllabic n keeps the syllable.
    let button = said("button", "b ʌ t ə n", "b ʌ ʔ n̩").cited(2, true);
    assert_eq!(labels(button), BTreeSet::from([Glottalization]));
    // At the start of a word it is the onset of the next vowel.
    assert!(!labels(said("to", "t u", "ʔ u")).contains(&Glottalization));
}

#[test]
fn the_dictionary_settles_a_canonical_that_already_holds_the_change() {
    let button = said("button", "b ʌ ʔ n̩", "b ʌ ʔ n̩");
    assert!(labels(button.clone()).contains(&Glottalization));
    assert!(labels(button.cited(2, true)).contains(&Glottalization));
    assert!(labels(said("uh-oh", "ʌ ʔ oʊ", "ʌ ʔ oʊ").cited(2, false)).is_empty());

    let water = said("water", "w ɔ ɾ ɚ", "w ɔ ɾ ɚ");
    assert!(labels(water.clone()).contains(&Flapping));
    assert!(labels(water.cited(2, true)).contains(&Flapping));
    assert!(labels(said("xler", "ɾ ɚ", "ɾ ɚ").cited(1, false)).is_empty());
}

#[test]
fn th_becomes_a_stop() {
    assert!(labels(said("that", "ð æ t", "d æ t")).contains(&ThStopping));
    assert!(labels(said("think", "θ ɪ ŋ k", "t ɪ ŋ k")).contains(&ThStopping));
}

#[test]
fn a_t_between_vowels_flaps() {
    assert_eq!(
        labels(said("water", "w ɔ t ɚ", "w ɔ ɾ ɚ")),
        BTreeSet::from([Flapping])
    );
}

#[test]
fn nt_before_a_vowel_reduces_and_never_flaps() {
    for (text, canonical, realized) in [
        ("twenty", "t w ɛ n t i", "t w ɛ n i"),
        ("plenty", "p l ɛ n t i", "p l ɛ n ɾ i"),
        ("winter", "w ɪ n t ɚ", "w ɪ ɾ̃ ɚ"),
    ] {
        let found = labels(said(text, canonical, realized));
        assert_eq!(found, BTreeSet::from([NtReduction]), "{text}");
    }
    assert!(labels(said("twenty", "t w ɛ n t i", "t w ɛ n t i")).is_empty());
}

#[test]
fn a_lost_syllable_is_counted_against_the_citation_form() {
    let probably = said("probably", "p ɹ ɑ b ə b l i", "p ɹ ɑ b l i");
    assert_eq!(labels(probably.clone()), BTreeSet::from([ElisionSyllable]));
    assert_eq!(
        labels(probably.cited(3, false)),
        BTreeSet::from([ElisionSyllable])
    );
    // The aligned canonical may lack it too.
    let camera = said("camera", "k æ m ɹ ə", "k æ m ɹ ə").cited(3, false);
    assert!(labels(camera).contains(&ElisionSyllable));
    let camera = said("camera", "k æ m ɹ ə", "k æ m ɚ ɹ ə").cited(3, false);
    assert!(!labels(camera).contains(&ElisionSyllable));
    // The dictionary form of an unknown word is a guess, so it is not given.
    assert!(labels(said("muy", "m w i", "m w i")).is_empty());
    assert!(labels(said("muy", "m w i", "m w i").cited(2, false)).contains(&ElisionSyllable));
}

#[test]
fn another_spelling_of_a_syllable_is_not_a_lost_one() {
    for (text, canonical, realized, syllables) in [
        ("button", "b ʌ ʔ n̩", "b ʌ t n", 2),
        ("didn't", "d ɪ d n t", "d ɪ d n t", 2),
        ("people", "p iː p əl", "p iː p l", 2),
        ("idea", "aɪ d iə", "aɪ d iə", 3),
        ("science", "s aɪə n s", "s aɪə n s", 2),
        // More nuclei than the dictionary: dropping the extra one loses nothing.
        ("they're", "ð eɪ ɚ", "ð eɪ", 1),
    ] {
        let found = labels(said(text, canonical, realized).cited(syllables, true));
        assert!(!found.contains(&ElisionSyllable), "{text}");
    }
}

#[test]
fn a_word_nobody_heard_has_no_other_label() {
    for setting in [NARROW, BROAD] {
        let words = [
            said("so", "s oʊ", "s oʊ"),
            said("that", "ð æ t", ""),
            said("works", "w ɝ k s", "w ɝ k s"),
        ];
        let that = &detect_all(&words, setting)[1];
        assert!(that.low_confidence);
        assert_eq!(that.phenomena, BTreeSet::from([WordElision]));
    }
}

#[test]
fn a_scrap_of_a_word_is_not_a_word_heard() {
    let him = Said {
        realized: phones_at("ɪ", 0.0, 0.01),
        ..said("him", "h ɪ m", "")
    };
    let him = &detect_all(&[said("tell", "t ɛ l", "t ɛ l"), him], NARROW)[1];
    assert!(him.low_confidence);
    assert_eq!(him.phenomena, BTreeSet::from([WordElision]));
}

#[test]
fn coverage_goes_from_the_first_phone_to_the_last() {
    let peak = |symbol: &str, start: f64| phones_at(symbol, start, 0.03);
    let business = Said {
        realized: [peak("b", 0.02), peak("z", 0.20), peak("s", 0.42)].concat(),
        ..said("business", "b ɪ z n ə s", "")
    };
    assert!(!alone(business, NARROW).low_confidence);
}

/// Whisper sometimes gives a word no time at all, and its two t's are then equal in everything. The
/// previous application took the last for the first and lost the label.
#[test]
fn equal_phones_are_told_apart_by_their_position() {
    let treat = Said {
        canonical: phones_at("t ɹ i t", 0.0, 0.0),
        end: 0.0,
        ..said("treat", "", "t ɹ i ʔ")
    };
    assert_eq!(
        alone(treat, NARROW).phenomena,
        BTreeSet::from([Glottalization])
    );
}

// Weak forms.

#[test]
fn an_unstressed_h_drops() {
    let him = said("him", "h ɪ m", "ɪ m");
    let words = [said("tell", "t ɛ l", "t ɛ l"), him.clone()];
    assert!(detect_all(&words, NARROW)[1].phenomena.contains(&HDropping));
    // Never at the start of an utterance.
    assert!(
        !alone(him.clone(), Setting::default())
            .phenomena
            .contains(&HDropping)
    );
    assert!(alone(him, NARROW).phenomena.contains(&HDropping));
}

#[test]
fn a_glottal_attack_in_place_of_the_h_is_a_dropped_h() {
    let words = [said("in", "ɪ n", "ɪ n"), said("his", "h ɪ z", "ʔ ɪ z")];
    let found = detect_all(&words, NARROW);
    assert_eq!(found[1].phenomena, BTreeSet::from([HDropping]));
    assert_eq!(found[0].link, None);
    // Other words keep their h.
    assert!(labels(said("hat", "h æ t", "ʔ æ t")).is_empty());
}

#[test]
fn a_function_word_loses_a_consonant() {
    let of = said("of", "ʌ v", "ə");
    let kind_of_fun = [
        said("kind", "k aɪ n d", "k aɪ n"),
        of.clone(),
        said("fun", "f ʌ n", "f ʌ n"),
    ];
    let found = &detect_all(&kind_of_fun, NARROW)[1].phenomena;
    assert!(found.contains(&FunctionElision));
    assert!(labels(said("them", "ð ɛ m", "ə m")).contains(&FunctionElision));
    // Have → ə: the h has a label of its own.
    let found = labels(said("have", "h æ v", "ə"));
    assert!(found.is_superset(&BTreeSet::from([HDropping, FunctionElision])));
    // Of it → ə vɪt: the v was said with the next word.
    let found = before(of, said("it", "ɪ t", "v ɪ t"), NARROW);
    assert!(!found.contains(&FunctionElision));
}

// Between words.

#[test]
fn a_consonant_links_onto_the_next_vowel() {
    let does_it = [said("does", "d ʌ z", "d ə z"), said("it", "ɪ t", "ɪ t")];
    let found = detect_all(&does_it, NARROW).remove(0);
    assert_eq!(found.link, Some(LinkType::Consonant));
    assert!(found.phenomena.contains(&Linking));
    // Not across a pause.
    assert_eq!(detect_apart(&does_it, 1.5, NARROW)[0].link, None);
}

#[test]
fn a_link_may_be_heard_in_the_next_word() {
    let an_apple = link(
        said("an", "æ n", "æ"),
        said("apple", "æ p ə l", "n æ p ə l"),
    );
    assert_eq!(an_apple, Some(LinkType::Consonant));
    let door_over = link(
        said("door", "d ɔːɹ", "d ɔːɹ"),
        said("over", "oʊ v ɚ", "ɹ oʊ v ɚ"),
    );
    assert_eq!(door_over, Some(LinkType::R));
    let go_and = link(said("go", "ɡ oʊ", "ɡ oʊ"), said("and", "æ n d", "w ə n"));
    assert_eq!(go_and, Some(LinkType::GlideW));
    // "the" turns into [ði] before a vowel.
    let the_other = link(said("the", "ð ə", "ð ə"), said("other", "ʌ ð ɚ", "j ʌ ð ɚ"));
    assert_eq!(the_other, Some(LinkType::GlideJ));
    // After an r-colored vowel, a w is noise.
    let for_a = link(said("for", "f ɔːɹ", "f ɔːɹ"), said("in", "ɪ n", "w ɪ n"));
    assert_eq!(for_a, None);
}

#[test]
fn a_vowel_links_with_the_sound_it_ends_in() {
    let far_away = link(
        said("far", "f ɑːɹ", "f ɑːɹ"),
        said("away", "ə w eɪ", "ə w eɪ"),
    );
    assert_eq!(far_away, Some(LinkType::R));
    let go_on = link(said("go", "ɡ oʊ", "ɡ oʊ"), said("on", "ɑ n", "ɑ n"));
    assert_eq!(go_on, Some(LinkType::GlideW));
    let he_is = link(said("he", "h i", "h i"), said("is", "ɪ z", "ɪ z"));
    assert_eq!(he_is, Some(LinkType::GlideJ));
    // A schwa has no glide to offer.
    let a_apple = link(said("a", "ə", "ə"), said("apple", "æ p ə l", "æ p ə l"));
    assert_eq!(a_apple, None);
}

#[test]
fn a_glottal_onset_a_held_stop_or_a_full_stop_keep_words_apart() {
    let only = said("only", "oʊ n l i", "ʔ oʊ n l i");
    assert_eq!(link(said("the", "ð ə", "ð i"), only), None);
    let is = said("is", "ɪ z", "ɪ z");
    assert_eq!(link(said("that", "ð æ t", "ð æ t̚"), is.clone()), None);
    for text in ["Stop.", "Stop?”", "Stop!) "] {
        assert_eq!(link(said(text, "s t ɑ p", "s t ɑ p"), is.clone()), None);
    }
    let stop = said("Stop,", "s t ɑ p", "s t ɑ p");
    assert_eq!(link(stop, is), Some(LinkType::Consonant));
}

#[test]
fn t_and_j_merge_into_a_palatal() {
    let got = said("got", "ɡ ɑ t", "ɡ ɑ tʃ");
    let found = before(got, said("you", "j u", "ə"), NARROW);
    assert!(found.contains(&Palatalization));
}

#[test]
fn a_final_alveolar_takes_the_place_of_the_next_onset() {
    let bucks = said("bucks", "b ʌ k s", "b ʌ k s");
    let case = said("case", "k eɪ s", "k eɪ s");
    let ten = said("ten", "t ɛ n", "t ɛ m");
    assert!(before(ten, bucks.clone(), NARROW).contains(&PlaceAssimilation));
    let in_ = said("in", "ɪ n", "ɪ ŋ");
    assert!(before(in_, case.clone(), NARROW).contains(&PlaceAssimilation));
    let that = said("that", "ð æ t", "ð æ p̚");
    assert!(before(that, bucks, NARROW).contains(&PlaceAssimilation));
    // An m does not come from a velar.
    assert!(!before(said("in", "ɪ n", "ɪ m"), case, NARROW).contains(&PlaceAssimilation));
    // Get [ɡɛt̚ m] my [aɪ]: the m is the next word's, after a t left as it was.
    let get = said("get", "ɡ ɛ t", "ɡ ɛ t̚ m");
    assert!(!before(get, said("my", "m aɪ", "aɪ"), NARROW).contains(&PlaceAssimilation));
}

#[test]
fn a_final_t_said_with_the_next_vowel_is_not_deleted() {
    let get = said("get", "ɡ ɛ t", "ɡ ɛ");
    for setting in [NARROW, BROAD] {
        let get_it = before(get.clone(), said("it", "ɪ t", "t ɪ t"), setting);
        assert_eq!(get_it, BTreeSet::from([Linking]));
        let geddit = before(get.clone(), said("it", "ɪ t", "ɾ ɪ t"), setting);
        assert_eq!(geddit, BTreeSet::from([Flapping, Linking]));
    }
    // Get to: that t is the next word's own.
    let get_to = before(get, said("to", "t uː", "t ə"), NARROW);
    assert_eq!(get_to, BTreeSet::from([TDeletion]));
}

#[test]
fn a_final_nt_depends_on_the_next_word() {
    let it = |realized| said("it", "ɪ t", realized);
    let want_it = before(said("want", "w ɑ n t", "w ɑ ɾ̃"), it("ɪ t"), NARROW);
    assert!(want_it.contains(&NtReduction) && !want_it.contains(&TDeletion));
    let and = said("and", "æ n d", "æ n");
    let and_i = before(and.clone(), said("I", "aɪ", "aɪ"), NARROW);
    assert!(and_i.contains(&NtReduction) && !and_i.contains(&TDeletion));
    // Before a consonant it is a cluster like any other.
    let and_then = before(and, said("then", "ð ɛ n", "ð ɛ n"), NARROW);
    assert_eq!(and_then, BTreeSet::from([TDeletion]));
    // The t was said, with the next word.
    let wan_tit = before(said("want", "w ɑ n t", "w ɑ n"), it("t ɪ t"), NARROW);
    assert!(!wan_tit.contains(&NtReduction) && !wan_tit.contains(&TDeletion));
}

#[test]
fn a_word_with_nothing_to_compare_against_has_no_labels() {
    let words = [said("%", "", "t ə n"), said("it", "ɪ t", "ɪ t")];
    let found = detect_all(&words, NARROW).remove(0);
    assert!(found.phenomena.is_empty());
    assert_eq!(found.link, None);
}

// Lexical contractions.

#[test]
fn a_reduced_spelling_is_a_contraction() {
    let gonna = alone(said("Gonna,", "ɡ ə n ə", "ɡ ə n ə"), NARROW);
    assert_eq!(
        gonna.contraction,
        Some(Contraction {
            form: "gonna",
            expansion: "going to"
        })
    );
    let expansion = |text| {
        let word = said(text, "k ɔː z", "k ə z");
        alone(word, NARROW).contraction.map(|c| c.expansion)
    };
    assert_eq!(expansion("'em"), Some("them"));
    assert_eq!(expansion("'cause"), Some("because"));
    // The noun.
    assert_eq!(expansion("cause"), None);
}

#[test]
fn two_words_contract_when_they_sound_like_the_form() {
    let go = said("go", "ɡ oʊ", "ɡ oʊ");
    for (a, a_canonical, a_real, b, b_canonical, b_real, expected) in [
        ("want", "w ɑ n t", "w ɑ n", "to", "t u", "ə", "wanna"),
        ("want", "w ɔ n t", "w ɔ", "to", "t uː", "ɾ ə", "wanna"),
        ("going", "ɡ oʊ ɪ ŋ", "ɡ ʌ n", "to", "t uː", "ə", "gonna"),
        ("going", "ɡ oʊ ɪ ŋ", "ɡ ʌ ɾ̃", "to", "t u", "ə", "gonna"),
        ("got", "ɡ ɑː t", "ɡ ɑː ɾ", "to", "t uː", "ə", "gotta"),
        ("have", "h æ v", "h æ f", "to", "t uː", "t ə", "hafta"),
        ("got", "ɡ ɑː t", "ɡ ɑː tʃ", "you", "j uː", "ə", "gotcha"),
        ("would", "w ʊ d", "w ʊ dʒ", "you", "j u", "ə", "wouldja"),
        ("let", "l ɛ t", "l ɛ", "me", "m iː", "m iː", "lemme"),
        ("kind", "k aɪ n d", "k aɪ n d", "of", "ʌ v", "ə", "kinda"),
        ("out", "aʊ t", "aʊ ɾ", "of", "ʌ v", "ə", "outta"),
        ("should", "ʃ ʊ d", "ʃ ʊ d", "have", "h æ v", "ə", "shoulda"),
        ("don't", "d oʊ n t", "d oʊ n", "know", "n oʊ", "oʊ", "dunno"),
        (
            "trying",
            "t ɹ aɪ ɪ ŋ",
            "t ɹ aɪ n",
            "to",
            "t u",
            "ə",
            "tryna",
        ),
        ("used", "j u z d", "j u s", "to", "t u", "t ə", "useta"),
        // The vowel of "don't" was not heard; the palatal was.
        ("don't", "d oʊ n t", "dʒ", "you", "j uː", "uː", "dontcha"),
    ] {
        let words = [
            said(a, a_canonical, a_real),
            said(b, b_canonical, b_real),
            go.clone(),
        ];
        assert_eq!(form(&words), Some(expected));
    }
}

#[test]
fn a_reduced_neighbor_is_no_contraction() {
    let go = said("go", "ɡ oʊ", "ɡ oʊ");
    for (a, a_canonical, a_real, b, b_canonical, b_real) in [
        ("want", "w ɑ n t", "w ɑ n t", "to", "t u", "t u"),
        ("want", "w ɔ n t", "w ɔ n t", "to", "t uː", "t ə"),
        ("have", "h æ v", "h æ v", "to", "t uː", "t ə"),
        ("going", "ɡ oʊ ɪ ŋ", "ɡ oʊ ɪ ŋ", "to", "t uː", "t ə"),
        ("trying", "t ɹ aɪ ɪ ŋ", "t ɹ aɪ ɪ ŋ", "to", "t u", "t ə"),
        ("used", "j u z d", "j u z d", "to", "t u", "t ə"),
        ("kind", "k aɪ n d", "k aɪ n", "of", "ʌ v", "ʌ v"),
        ("let", "l ɛ t", "l ɛ t", "me", "m iː", "m iː"),
        ("should", "ʃ ʊ d", "ʃ ʊ d", "have", "h æ v", "ə v"),
        ("don't", "d oʊ n t", "d oʊ n t", "know", "n oʊ", "n oʊ"),
        ("out", "aʊ t", "aʊ ɾ", "of", "ʌ v", "ʌ v"),
    ] {
        let words = [
            said(a, a_canonical, a_real),
            said(b, b_canonical, b_real),
            go.clone(),
        ];
        assert_eq!(form(&words), None, "{a} {b}");
    }
}

#[test]
fn three_words_contract() {
    let words = [
        said("what", "w ʌ t", "w ʌ"),
        said("do", "d uː", "ɾ ə"),
        said("you", "j uː", "j ə"),
    ];
    assert_eq!(form(&words), Some("whaddya"));
}

#[test]
fn going_to_a_place_never_contracts() {
    let going_to = [said("going", "ɡ oʊ ɪ ŋ", "ɡ ʌ n"), said("to", "t uː", "ə")];
    let before = |after: &'static str| {
        let after = said(after, "ð ə", "ð ə");
        form(&[&going_to[..], &[after]].concat())
    };
    for place in ["the", "my", "them", "Denver", "“Denver"] {
        assert_eq!(before(place), None, "{place}");
    }
    for verb in ["be", "I'm"] {
        assert_eq!(before(verb), Some("gonna"), "{verb}");
    }
    assert_eq!(form(&going_to), Some("gonna"));
}

#[test]
fn a_citation_comes_from_the_dictionary_and_never_from_a_guess() {
    let pronouncer = crate::canonical::Pronouncer::embedded().unwrap();
    let of = |word| Citation::of(&pronouncer.pronounce(word));
    let facts = |syllables, has_t_or_d| {
        Some(Citation {
            syllables,
            has_t_or_d,
        })
    };
    assert_eq!(of("camera"), facts(3, false));
    assert_eq!(of("water"), facts(2, true));
    assert_eq!(of("poopsikins"), None);
    assert_eq!(of("#"), None);
}
