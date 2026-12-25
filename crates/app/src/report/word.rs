//! A word: in the text of its phrase, with what is known of it under the pointer, and as a row of
//! the table.

use pt_domain::{
    Phenomenon,
    analysis::{AlignedPhone, Segment, Word, WordClass, WordForm},
};
use pt_phonetics::reference::{self, lexical_advice, link_label};

use super::{color, signed, text};

/// Where nothing was heard.
const NOTHING: &str = "∅";

/// A word with what its phrase says of it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Spoken<'a> {
    word: &'a Word,
    is_emphasized: bool,
    prominence: Option<f64>,
    class: Option<WordClass>,
}

impl<'a> Spoken<'a> {
    pub(super) fn all(segment: &'a Segment) -> Vec<Self> {
        let words = segment.words.iter().enumerate();
        words
            .map(|(i, word)| Self {
                word,
                is_emphasized: segment.emphasis_word_idx == Some(i),
                prominence: segment.prominence.get(i).copied(),
                class: segment.word_classes.get(i).copied(),
            })
            .collect()
    }

    /// The word in the text. It carries what separates it from the next one: a space, or the tie
    /// of a link.
    pub(super) fn in_text(&self) -> String {
        let word = self.word;
        let family = word.phenomena.iter().find_map(|label| label.family());
        let style = family
            .map(color)
            .map(|color| format!("--fam: var(--fam-{color}); --tint: var(--tint-{color});"));
        let classes = [
            ("w", true),
            ("hl", family.is_some()),
            (
                "contr",
                word.phenomena.contains(&Phenomenon::ContractionLex),
            ),
            ("emph", self.is_emphasized),
            ("lowconf", word.low_confidence),
        ];
        let classes = classes.into_iter().filter(|(_, applies)| *applies);
        let classes: Vec<_> = classes.map(|(class, _)| class).collect();
        let form = word.lexical_form.as_deref();
        let chip = form.map(|form| format!(r#"<span class="chip">{}</span>"#, text(form)));
        format!(
            r#"<span class="{classes}" style="{style}">{written}<span class="tip">{facts}</span></span>{chip}{next}"#,
            classes = classes.join(" "),
            style = style.unwrap_or_default(),
            written = text(&word.word),
            facts = self.facts().join("<br>"),
            chip = chip.unwrap_or_default(),
            next = link(word),
        )
    }

    /// The lines under the pointer.
    fn facts(&self) -> Vec<String> {
        let word = self.word;
        let realized = match word.realized_ipa.as_str() {
            "" => NOTHING,
            heard => heard,
        };
        let mut facts = vec![
            fact("dict.", &ipa(&format!("/{}/", word.dict_ipa))),
            fact("canonical", &ipa(&format!("[{}]", word.canonical_ipa))),
            fact("realized", &ipa(&format!("[{realized}]"))),
        ];
        if !word.realized_raw_ipa.is_empty() {
            let raw = ipa(&format!("[{}]", word.realized_raw_ipa));
            facts.push(fact("realized (raw)", &raw));
        }
        if word.attracted_count > 0 {
            facts.push(remark(&format!(
                "{} phone(s) attracted to the canonical form",
                word.attracted_count
            )));
        }
        if word.low_confidence {
            facts.push(remark("low confidence (possibly silence/laughter)"));
        }
        if let Some(phenomena) = phenomena(word) {
            facts.push(fact("phenomena", &phenomena));
        }
        if !word.variant_labels.is_empty() {
            facts.push(remark(
                "* from weak/strong form scoring, not from the recognized phones",
            ));
        }
        if let Some(scoring) = word.form.as_ref().and_then(scoring) {
            facts.push(fact("form scoring", &scoring));
        }
        if let Some(prominence) = self.prominence {
            let class = self
                .class
                .map(|class| format!(" · {} word", class_name(class)));
            let class = class.unwrap_or_default();
            facts.push(fact("prominence", &format!("{prominence:.2}{class}")));
        }
        if self.is_emphasized {
            facts.push(remark("emphasized word of the segment"));
        }
        if word.oov {
            facts.push(remark("out of dictionary (g2p)"));
        }
        facts
    }

    pub(super) fn row(&self, has_prominence: bool) -> String {
        let word = self.word;
        let realized = match phones(&word.realized_aligned) {
            heard if heard.is_empty() => NOTHING.to_owned(),
            heard => heard,
        };
        let realized = match word.realized_raw_ipa.as_str() {
            "" => realized,
            raw => format!("{raw} → {realized}"),
        };
        let phenomena = phenomena(word);
        format!(
            r#"<tr><td class="t">{start:.2}–{end:.2}</td><td>{written}</td><td class="ipa">/{dictionary}/</td><td class="ipa">{canonical}</td><td class="ipa">{realized}</td><td>{phenomena}</td>{prominence}</tr>"#,
            start = word.start,
            end = word.end,
            written = text(&word.word),
            dictionary = text(&word.dict_ipa),
            canonical = text(&phones(&word.canonical_aligned)),
            realized = text(&realized),
            phenomena = phenomena.as_deref().unwrap_or("—"),
            prominence = if has_prominence {
                self.prominence_cell()
            } else {
                String::new()
            },
        )
    }

    fn prominence_cell(&self) -> String {
        let Some(prominence) = self.prominence else {
            return "<td>—</td>".to_owned();
        };
        format!(
            r#"<td class="num"><span class="pbar" style="width:{width:.0}px"></span>{prominence:.2} <span class="muted">{class}</span></td>"#,
            width = prominence * 40.0,
            class = self.class.map(class_name).unwrap_or_default(),
        )
    }
}

fn fact(name: &str, html: &str) -> String {
    format!("{} {html}", remark(name))
}

fn remark(plain: &str) -> String {
    format!(r#"<span class="lbl">{}</span>"#, text(plain))
}

fn ipa(symbols: &str) -> String {
    format!(r#"<span class="ipa">{}</span>"#, text(symbols))
}

fn phones(aligned: &[AlignedPhone]) -> String {
    let symbols: Vec<_> = aligned.iter().map(|phone| phone.0.as_str()).collect();
    symbols.join(" ")
}

const fn class_name(class: WordClass) -> &'static str {
    match class {
        WordClass::Content => "content",
        WordClass::Function => "function",
    }
}

fn link(word: &Word) -> String {
    if !word.boundary_link_next {
        return " ".to_owned();
    }
    let title = match word.boundary_link_type {
        Some(link) => format!("linking: {}", link_label(link)),
        None => "linking".to_owned(),
    };
    format!(r#"<span class="tie" title="{}">‿</span>"#, text(&title))
}

/// What happened to the word, each thing with whether it is worth imitating. `None` when nothing
/// did.
fn phenomena(word: &Word) -> Option<String> {
    let labels = word.phenomena.iter().map(|&label| labeled(word, label));
    let form = word.lexical_form.as_deref();
    let form = form.map(|form| reduced(form, word.lexical_expansion.as_deref()));
    let all: Vec<_> = labels.chain(form).collect();
    (!all.is_empty()).then(|| all.join(", "))
}

fn labeled(word: &Word, label: Phenomenon) -> String {
    let link = word.boundary_link_type;
    let link = link.filter(|_| label == Phenomenon::Linking);
    let link = link.map(|link| format!(" ({})", link_label(link)));
    let is_scored = word.variant_labels.contains(&label);
    // A reduced form that is known comes with its own advice, which is more precise.
    let form = word.lexical_form.as_deref().and_then(lexical_advice);
    let practice = if label == Phenomenon::ContractionLex && form.is_some() {
        String::new()
    } else {
        muted(&format!("· {}", reference::advice(label).practice.label()))
    };
    format!(
        "{name}{link}{mark}{practice}",
        name = text(reference::label(label)),
        link = text(&link.unwrap_or_default()),
        mark = if is_scored { "*" } else { "" },
    )
}

/// wanna, from want to.
fn reduced(form: &str, expansion: Option<&str>) -> String {
    let expansion = expansion.map(|full| muted(&format!("← {full}")));
    let advice = lexical_advice(form).map(|advice| {
        let (practice, register) = (advice.practice.label(), advice.register.label());
        muted(&format!("· {practice}, {register}"))
    });
    format!(
        "“{}”{}{}",
        text(form),
        expansion.unwrap_or_default(),
        advice.unwrap_or_default()
    )
}

/// Something said in a lower voice after what it is about.
fn muted(plain: &str) -> String {
    format!(r#" <span class="muted">{}</span>"#, text(plain))
}

/// Which form of a function word sounded more likely, and by how much. Only the espeak engine
/// scored them.
fn scoring(form: &WordForm) -> Option<String> {
    let margin = signed(form.weak_margin?);
    let kind = if form.weak { "weak" } else { "strong" };
    let h = form.h_drop_margin.map(|margin| {
        let h = match form.h_dropped {
            Some(true) => "dropped",
            _ => "kept",
        };
        format!(" · h {h} ({})", signed(margin))
    });
    Some(format!(
        "{kind} form {}, margin {margin}{}",
        ipa(&format!("[{}]", form.ipa)),
        h.unwrap_or_default()
    ))
}
