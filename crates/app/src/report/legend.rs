//! What the colors and the marks mean, and which phenomena are worth imitating.

use pt_domain::{Family, Phenomenon};
use pt_phonetics::reference::{self, FamilyEntry, READING_ORDER, taxonomy};

use super::{color, text};

const MARKS: &str = "⋯ dotted underline = lexical contraction (“wanna”) · ‿ = linking (hover it: \
                     a consonant, an r or a w/j glide) · bold = emphasized word · dimmed = elided \
                     word / low confidence";
const SCORED: &str = " · * = label from weak/strong form scoring";

/// `has_scored_labels`: whether some label of the page carries the mark of those that do not come
/// from the phones heard.
pub(super) fn card(has_scored_labels: bool) -> String {
    let families = taxonomy().families;
    let items: String = families.iter().map(family).collect();
    format!(
        r#"<div class="card"><div class="legend">{items}<div class="item"><span class="marks">{MARKS}{scored}</span></div></div>{advice}</div>"#,
        scored = if has_scored_labels { SCORED } else { "" },
        advice = advice(&families),
    )
}

fn family(family: &FamilyEntry) -> String {
    format!(
        r#"<div class="item"><span class="dot" style="background:var(--fam-{color})"></span><span>{label} <span class='members'>({members})</span></span></div>"#,
        color = color(family.key),
        label = text(family.label),
        members = text(&family.member_labels.join(", ")),
    )
}

/// Every phenomenon, those with a color first: say it too, or only recognize it?
fn advice(families: &[FamilyEntry]) -> String {
    let colored = families.iter().flat_map(|family| {
        let members = family.members.iter();
        members.map(|&phenomenon| advice_row(phenomenon, Some(family.key)))
    });
    let others = READING_ORDER.into_iter();
    let others = others
        .filter(|phenomenon| phenomenon.family().is_none())
        .map(|phenomenon| advice_row(phenomenon, None));
    let rows: String = colored.chain(others).collect();
    format!(
        "<details><summary>Produce it or only recognize it? — what the report advises for each \
         phenomenon</summary><table><tr><th>phenomenon</th><th>practice</th><th>register</th>\
         <th>why</th></tr>{rows}</table></details>"
    )
}

fn advice_row(phenomenon: Phenomenon, family: Option<Family>) -> String {
    let dot = family.map(|family| {
        format!(
            r#"<span class="dot" style="display:inline-block;margin-right:6px;background:var(--fam-{})"></span>"#,
            color(family)
        )
    });
    let advice = reference::advice(phenomenon);
    format!(
        r#"<tr><td>{dot}{label}<div class="muted">{description}</div></td><td>{practice}</td><td>{register}</td><td>{why}</td></tr>"#,
        dot = dot.unwrap_or_default(),
        label = text(reference::label(phenomenon)),
        description = text(reference::description(phenomenon)),
        practice = text(advice.practice.label()),
        register = text(advice.register.label()),
        why = text(advice.why),
    )
}
