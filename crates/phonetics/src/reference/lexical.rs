//! Advice for each lexical reduced form: nearly all are safe to produce in an informal register.

use super::{Advice, Practice, Register};

const UNIVERSAL: Advice = Advice {
    practice: Practice::Produce,
    register: Register::Universal,
    why: "Universal informal form, safe to produce (§1).",
};
const CASUAL: Advice = Advice {
    practice: Practice::Produce,
    register: Register::Casual,
    why: "Common informal form: fine in relaxed speech (§1).",
};

const fn marked(why: &'static str) -> Advice {
    Advice {
        practice: Practice::Understand,
        register: Register::Marked,
        why,
    }
}

const FORMS: &[(&[&str], Advice)] = &[
    (
        &[
            "gonna", "wanna", "gotta", "hafta", "lemme", "gimme", "dunno", "kinda", "outta",
            "gotcha", "gotchu", "coulda", "shoulda", "woulda", "didja", "didya", "dontcha",
            "doncha", "wouldja", "couldja", "'em", "cmon", "c'mon",
        ],
        UNIVERSAL,
    ),
    (
        &[
            "hasta", "oughta", "useta", "usta", "supposta", "sposta", "s'posta", "sorta", "lotta",
            "lotsa", "betcha", "whatcha", "watcha", "whatchu", "whaddya", "whaddaya", "musta",
            "mighta", "ya", "cuz", "'cuz", "'cause",
        ],
        CASUAL,
    ),
    (
        &["tryna"],
        marked(
            "Younger and AAVE speech (§1): understand it; from a non-native speaker it can sound \
             put on.",
        ),
    ),
    (
        &["finna"],
        marked("Southern and AAVE (fixing to, §1): understand it only."),
    ),
    (
        &["imma"],
        marked("I'm gonna reduced further, associated with AAVE: understand it only."),
    ),
    (
        &["cuppa"],
        marked("Mostly British (§1): recognize it in American speech, don't adopt it."),
    ),
];

/// Every reduced form with its advice.
pub fn lexical_forms() -> impl Iterator<Item = (&'static str, Advice)> {
    FORMS
        .iter()
        .flat_map(|(forms, advice)| forms.iter().map(|form| (*form, *advice)))
}

/// Advice for a reduced form as `lexical_form` writes it (gonna).
pub fn lexical_advice(form: &str) -> Option<Advice> {
    lexical_forms().find_map(|(known, advice)| (known == form).then_some(advice))
}
