//! Spoken English for the numerals and symbols the transcriber writes as digits.
//!
//! "9", "9.30", "$5" and "50%" have no dictionary form, so their citation form is built from the
//! words a speaker says: "nine thirty", "five dollars", "fifty percent". Without them every phone
//! heard there would count as an insertion.
//!
//! The transcriber's timestamps split a numeral into several "words" ("9" ".30.", "5" ",000.",
//! "9" "-1" "-1"). [`expand_tokens`] therefore works on a whole segment and gives each fragment
//! the words spoken over its own stretch of audio: "9" → nine, ".30." → thirty.
//!
//! American usage, with no "and" inside a number (one hundred twenty-five). Only ASCII digits
//! make a numeral.

const ONES: [&str; 20] = [
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];
const SCALES: [(u64, &str); 3] = [
    (1_000_000_000, "billion"),
    (1_000_000, "million"),
    (1_000, "thousand"),
];
/// The scale word of a comma group, counted from the right: 5,000 → thousand.
const GROUP_SCALES: [&str; 5] = ["", "thousand", "million", "billion", "trillion"];

/// Punctuation that sits around a token without being part of the numeral.
const LEADING: &[char] = &['"', '\'', '“', '‘', '(', '[', '{'];
const TRAILING: &[char] = &[
    '"', '\'', '”', '’', ')', ']', '}', '.', ',', '!', '?', ';', ':', '…',
];

/// 12 → twelve, 125 → one hundred twenty-five.
pub fn cardinal(n: u64) -> String {
    let below = |k: u64| k as usize; // only ever a quotient or a remainder below 20
    match n {
        0..20 => ONES[below(n)].to_owned(),
        20..100 => {
            let tens = TENS[below(n / 10)];
            match n % 10 {
                0 => tens.to_owned(),
                ones => format!("{tens}-{}", ONES[below(ones)]),
            }
        }
        100..1000 => with_rest(format!("{} hundred", ONES[below(n / 100)]), n % 100),
        _ => {
            let (value, name) = match n {
                1_000_000_000.. => SCALES[0],
                1_000_000.. => SCALES[1],
                _ => SCALES[2],
            };
            with_rest(format!("{} {name}", cardinal(n / value)), n % value)
        }
    }
}

fn with_rest(words: String, rest: u64) -> String {
    match rest {
        0 => words,
        _ => format!("{words} {}", cardinal(rest)),
    }
}

/// 1 → first, 21 → twenty-first, 30 → thirtieth.
pub fn ordinal(n: u64) -> String {
    let words = cardinal(n);
    let last = words.rfind([' ', '-']).map_or(0, |separator| separator + 1);
    let (head, unit) = words.split_at(last);
    match unit {
        "one" => format!("{head}first"),
        "two" => format!("{head}second"),
        "three" => format!("{head}third"),
        "five" => format!("{head}fifth"),
        "eight" => format!("{head}eighth"),
        "nine" => format!("{head}ninth"),
        "twelve" => format!("{head}twelfth"),
        _ => match unit.strip_suffix('y') {
            Some(stem) => format!("{head}{stem}ieth"),
            None => format!("{words}th"),
        },
    }
}

/// In pairs: 1999 → nineteen ninety-nine, 1905 → nineteen oh five, 1900 → nineteen hundred;
/// 2000 to 2009 → two thousand five.
fn year(n: u64) -> String {
    match (n, n % 100) {
        (2000..=2009, _) => cardinal(n),
        (_, 0) => format!("{} hundred", cardinal(n / 100)),
        (_, low) => format!("{} {}", cardinal(n / 100), two_digits(low)),
    }
}

/// 9:30 → nine thirty, 9:05 → nine oh five, 9:00 → nine o'clock.
fn clock(hours: u64, minutes: u64) -> String {
    format!("{} {}", cardinal(hours), minutes_past(minutes))
}

fn minutes_past(minutes: u64) -> String {
    match minutes {
        0 => "o'clock".to_owned(),
        _ => two_digits(minutes),
    }
}

/// 5 → oh five, 30 → thirty.
fn two_digits(n: u64) -> String {
    match n {
        0..10 => format!("oh {}", cardinal(n)),
        _ => cardinal(n),
    }
}

/// One by one: 911 → nine one one, 007 → zero zero seven. Anything that is not a digit is skipped.
fn digits(text: &str) -> String {
    let names: Vec<&str> = text
        .chars()
        .filter_map(|c| Some(ONES[c.to_digit(10)? as usize]))
        .collect();
    names.join(" ")
}

/// A decade: eighty → eighties, nineteen ninety → nineteen nineties.
fn plural(words: String) -> String {
    if let Some(stem) = words.strip_suffix('y') {
        format!("{stem}ies")
    } else if words.ends_with(['s', 'x']) {
        words + "es"
    } else {
        words + "s"
    }
}

fn is_digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit())
}

/// Digits with thousands separators after the first.
fn is_grouped_digits(text: &str) -> bool {
    text.starts_with(|c: char| c.is_ascii_digit())
        && text
            .bytes()
            .all(|byte| byte.is_ascii_digit() || byte == b',')
}

/// The token without the punctuation around it.
fn core(token: &str) -> &str {
    token.trim_start_matches(LEADING).trim_end_matches(TRAILING)
}

fn symbol(core: &str) -> Option<&'static str> {
    Some(match core {
        "%" => "percent",
        "&" => "and",
        "+" => "plus",
        "@" => "at",
        _ => return None,
    })
}

fn is_numeral(core: &str) -> bool {
    symbol(core).is_some() || core.contains(|c: char| c.is_ascii_digit())
}

/// A bare digit string, commas allowed, as it is usually said.
fn number(text: &str) -> Option<String> {
    let plain = text.replace(',', "");
    if !is_digits(&plain) {
        return None;
    }
    // too long for any number people say as one
    let Ok(n) = plain.parse() else {
        return Some(digits(&plain));
    };
    let is_code = plain.len() > 1 && plain.starts_with('0') // 007, 0800
        || plain == "911" // the emergency number, never "nine hundred eleven"
        || plain.len() > 9;
    Some(if text.contains(',') {
        cardinal(n)
    } else if is_code {
        digits(&plain)
    } else if matches!(n, 1100..=2099) {
        year(n)
    } else {
        cardinal(n)
    })
}

/// One token on its own as it is said; `None` if it is neither a numeral nor a symbol.
fn spoken(token: &str) -> Option<String> {
    let core = core(token);
    if let Some(name) = symbol(core) {
        return Some(name.to_owned());
    }
    if !is_numeral(core) {
        return None;
    }
    money(core)
        .or_else(|| percentage(core))
        .or_else(|| time_of_day(core))
        .or_else(|| decimal(core))
        .or_else(|| numbered(core))
        .or_else(|| decade(core))
        .or_else(|| Some(format!("minus {}", number(digits_after(core, '-')?)?)))
        .or_else(|| number(core))
        .or_else(|| mixed(core))
}

fn digits_after(text: &str, prefix: char) -> Option<&str> {
    text.strip_prefix(prefix).filter(|rest| is_digits(rest))
}

/// $5, $5.50
fn money(core: &str) -> Option<String> {
    let amount = core.strip_prefix('$')?;
    let (dollars, cents) = match amount.split_once('.') {
        Some((dollars, cents)) if cents.len() == 2 && is_digits(cents) => {
            (dollars, cents.parse().ok()?)
        }
        Some(_) => return None,
        None => (amount, 0),
    };
    if !is_grouped_digits(dollars) {
        return None;
    }
    let dollars: u64 = dollars.replace(',', "").parse().ok()?;
    let mut words = cardinal(dollars) + if dollars == 1 { " dollar" } else { " dollars" };
    if cents > 0 {
        words += &format!(" and {} ", cardinal(cents));
        words += if cents == 1 { "cent" } else { "cents" };
    }
    Some(words)
}

/// 50%, 1.5%
fn percentage(core: &str) -> Option<String> {
    let amount = core.strip_suffix('%')?;
    let readable = match amount.split_once('.') {
        Some((whole, fraction)) => is_grouped_digits(whole) && is_digits(fraction),
        None => is_grouped_digits(amount),
    };
    if !readable {
        return None;
    }
    Some(spoken(amount)? + " percent")
}

/// 9:30, 9.30
fn time_of_day(core: &str) -> Option<String> {
    let (hours, minutes) = core.split_once([':', '.'])?;
    if hours.len() > 2 || minutes.len() != 2 || !is_digits(hours) || !is_digits(minutes) {
        return None;
    }
    match (hours.parse().ok()?, minutes.parse().ok()?) {
        (hours @ 0..=23, minutes @ 0..=59) => Some(clock(hours, minutes)),
        _ => None,
    }
}

/// 3.5
fn decimal(core: &str) -> Option<String> {
    let (whole, fraction) = core.split_once('.')?;
    if !is_digits(whole) || !is_digits(fraction) {
        return None;
    }
    Some(format!("{} point {}", number(whole)?, digits(fraction)))
}

/// 1st, 22nd
fn numbered(core: &str) -> Option<String> {
    let (n, suffix) = core.split_at_checked(core.len().checked_sub(2)?)?;
    let is_suffix = ["st", "nd", "rd", "th"]
        .iter()
        .any(|known| suffix.eq_ignore_ascii_case(known));
    if !is_suffix || !is_digits(n) {
        return None;
    }
    n.parse().ok().map(ordinal)
}

/// 80s, 1990's
fn decade(core: &str) -> Option<String> {
    let n = core.strip_suffix('s')?;
    let n = n.strip_suffix('\'').unwrap_or(n);
    if !is_digits(n) {
        return None;
    }
    number(n).map(plural)
}

/// Letters and digits in one token (COVID-19, F-16, mp3, 24/7): the digits are said, the letters
/// kept.
fn mixed(core: &str) -> Option<String> {
    let has_letters = core.contains(|c: char| c.is_ascii_alphabetic());
    let parts = core.split(['-', '/']).filter(|part| !part.is_empty());
    if !has_letters && parts.count() < 2 {
        return None;
    }
    let mut words = Vec::new();
    let mut rest = core;
    while let Some(first) = rest.chars().next() {
        let kind = Kind::of(first);
        let end = rest.find(|c| Kind::of(c) != kind).unwrap_or(rest.len());
        let (run, tail) = rest.split_at(end);
        match kind {
            Kind::Digit => words.extend(number(run)),
            Kind::Letter => words.push(run.to_ascii_lowercase()),
            Kind::Other => {}
        }
        rest = tail;
    }
    (!words.is_empty()).then(|| words.join(" "))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Digit,
    Letter,
    Other,
}

impl Kind {
    fn of(c: char) -> Self {
        match c {
            '0'..='9' => Self::Digit,
            'a'..='z' | 'A'..='Z' | '\'' => Self::Letter,
            _ => Self::Other,
        }
    }
}

/// The words of each fragment of *one* numeral that the transcriber split.
fn split_numeral(fragments: &[&str]) -> Vec<String> {
    comma_groups(fragments)
        .or_else(|| point_or_minutes(fragments))
        .or_else(|| dashed_digits(fragments))
        // anything else: each fragment on its own
        .unwrap_or_else(|| {
            let alone = |fragment: &&str| spoken(fragment).unwrap_or_default();
            fragments.iter().map(alone).collect()
        })
}

/// What follows `separator` in every fragment but the first, if it is digits in all of them.
fn digits_of_rest<'a>(rest: &[&'a str], separator: char) -> Option<Vec<&'a str>> {
    rest.iter()
        .map(|part| digits_after(part, separator))
        .collect()
}

/// 5 | ,000 → five | thousand. Each group says its value after the scale word of the group before
/// it, because that word is spoken over this fragment's audio.
fn comma_groups(fragments: &[&str]) -> Option<Vec<String>> {
    let (first, rest) = fragments.split_first()?;
    let head = first.trim_start_matches('$');
    if !is_digits(head) || fragments.len() > GROUP_SCALES.len() {
        return None;
    }
    let groups = std::iter::once(head).chain(digits_of_rest(rest, ',')?);
    let values: Vec<u64> = groups
        .map(|group| group.parse().ok())
        .collect::<Option<_>>()?;

    let mut said: Vec<Vec<String>> = vec![Vec::new(); values.len()];
    for (k, value) in values.iter().enumerate().filter(|(_, value)| **value > 0) {
        said[k].push(cardinal(*value));
        if let Some(next) = said.get_mut(k + 1) {
            next.push(GROUP_SCALES[values.len() - 1 - k].to_owned());
        }
    }
    if first.starts_with('$') {
        said.last_mut()?.push("dollars".to_owned());
    }
    Some(said.iter().map(|words| words.join(" ")).collect())
}

/// 9 | .30 → nine | thirty; 3 | .5 → three | point five.
fn point_or_minutes(fragments: &[&str]) -> Option<Vec<String>> {
    let [first, second] = fragments else {
        return None;
    };
    let whole = first.trim_start_matches('$');
    let fraction = second.strip_prefix(['.', ':'])?;
    if !is_digits(whole) || !is_digits(fraction) {
        return None;
    }
    if fraction.len() == 2
        && let (Ok(hours @ 0..=23), Ok(minutes @ 0..=59)) = (whole.parse(), fraction.parse())
    {
        return Some(vec![cardinal(hours), minutes_past(minutes)]);
    }
    Some(vec![number(whole)?, format!("point {}", digits(fraction))])
}

/// 9 | -1 | -1, 555 | -1234: numbers like these are read digit by digit.
fn dashed_digits(fragments: &[&str]) -> Option<Vec<String>> {
    let (first, rest) = fragments.split_first()?;
    if !is_digits(first.trim_start_matches('$')) {
        return None;
    }
    // whatever follows the digits of a fragment is not said
    rest.iter()
        .all(|part| part.starts_with('-'))
        .then(|| fragments.iter().map(|part| digits(part)).collect())
}

/// For each word of a segment, the words it stands for, or `None` when it is an ordinary word.
///
/// An empty string is a fragment with no words of its own (the last ",000" of 5,000,000): it has
/// no citation form.
pub fn expand_tokens(tokens: &[impl AsRef<str>]) -> Vec<Option<String>> {
    let cores: Vec<&str> = tokens.iter().map(|token| core(token.as_ref())).collect();
    let mut expanded = Vec::with_capacity(tokens.len());
    while let Some(core) = cores.get(expanded.len()) {
        let start = expanded.len();
        if !is_numeral(core) {
            expanded.push(None);
            continue;
        }
        let continued = cores[start..]
            .windows(2)
            .take_while(|pair| ends_in_digit(pair[0]) && is_continuation(pair[1]))
            .count();
        if continued > 0 {
            let fragments = &cores[start..=start + continued];
            expanded.extend(split_numeral(fragments).into_iter().map(Some));
        } else if let Some(n) = digits_after(core, '-')
            && start > 0
            && cores[start - 1].ends_with(char::is_alphabetic)
        {
            expanded.push(number(n)); // COVID | -19: a joined name, not "minus"
        } else {
            expanded.push(spoken(core));
        }
    }
    expanded
}

fn ends_in_digit(core: &str) -> bool {
    core.ends_with(|c: char| c.is_ascii_digit())
}

/// ".30", ",000", "-1"
fn is_continuation(core: &str) -> bool {
    core.strip_prefix(['.', ',', ':', '-'])
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `tokens` are separated by spaces; `None` is written `-`.
    fn check(tokens: &str, expected: &[&str]) {
        let tokens: Vec<&str> = tokens.split(' ').collect();
        let expanded = expand_tokens(&tokens);
        let expanded: Vec<&str> = expanded
            .iter()
            .map(|e| e.as_deref().unwrap_or("-"))
            .collect();
        assert_eq!(expanded, expected, "{tokens:?}");
    }

    #[test]
    fn standalone_tokens() {
        check("7", &["seven"]);
        check("12", &["twelve"]);
        check("115", &["one hundred fifteen"]);
        check(
            "999,999",
            &["nine hundred ninety-nine thousand nine hundred ninety-nine"],
        );
        check("1999", &["nineteen ninety-nine"]);
        check("1905", &["nineteen oh five"]);
        check("1900", &["nineteen hundred"]);
        check("2005", &["two thousand five"]);
        check("2024", &["twenty twenty-four"]);
        check("9:30", &["nine thirty"]);
        check("9:05", &["nine oh five"]);
        check("9:00", &["nine o'clock"]);
        check("3.5", &["three point five"]);
        check(
            "1st 2nd 3rd 21st 30th",
            &["first", "second", "third", "twenty-first", "thirtieth"],
        );
        check("$5", &["five dollars"]);
        check("$1", &["one dollar"]);
        check("$5.50", &["five dollars and fifty cents"]);
        check("50%", &["fifty percent"]);
        check("%", &["percent"]);
        check("80s 1990s", &["eighties", "nineteen nineties"]);
        check("911", &["nine one one"]);
        check("007", &["zero zero seven"]);
        check("-5", &["minus five"]);
        check("COVID-19", &["covid nineteen"]);
        check("hello don't", &["-", "-"]);
    }

    #[test]
    fn each_fragment_of_a_split_numeral_says_its_own_part() {
        check("in bed at 9 .30.", &["-", "-", "-", "nine", "thirty"]);
        check("at 9 :05", &["-", "nine", "oh five"]);
        check("Over 5 ,000.", &["-", "five", "thousand"]);
        check(
            "1 ,250 ,000",
            &["one", "million two hundred fifty", "thousand"],
        );
        check("5 ,000 ,000", &["five", "million", ""]);
        check("$5 ,000", &["five", "thousand dollars"]);
        check("nanny 9 -1 -1 we've", &["-", "nine", "one", "one", "-"]);
        check("COVID -19", &["-", "nineteen"]);
        check("over 7 million", &["-", "seven", "-"]);
        check("3 .5", &["three", "point five"]);
    }

    #[test]
    fn ordinals_and_big_numbers() {
        assert_eq!(ordinal(12), "twelfth");
        assert_eq!(ordinal(100), "one hundredth");
        assert_eq!(cardinal(1_000_001), "one million one");
    }

    /// The Python application failed on all of these, or read "None percent".
    #[test]
    fn odd_numerals_are_not_an_error() {
        check("9 .5%", &["nine", ""]);
        check("1 ,000 ,000 ,000 ,000", &["one", "trillion", "", "", ""]);
        check("1,234.5%", &["-"]);
        check("² ٣", &["-", "-"]);
        check("99999999999999999999999", &[&vec!["nine"; 23].join(" ")]);
    }
}
