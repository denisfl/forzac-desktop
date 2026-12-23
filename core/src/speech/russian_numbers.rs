//! Numbers and Roman numerals in Russian words: the voice drops digits. A port of the Android app's
//! `RussianNumbers.kt`. Years and centuries agree with their noun and the preposition before the number ("в 1891 году" →
//! "в тысяча восемьсот девяносто первом году"), ordinals follow the ending after the hyphen ("1990-х"); other numbers
//! are cardinals in the nominative.

/// A rule reads `text` at a place and gives the end of what it matched and the words instead.
type Rule = fn(text: &[char], at: usize) -> Option<(usize, String)>;

pub fn expand(text: &str) -> String {
    const RULES: [Rule; 7] = [year_range, year, century, ordinal_by_ending, percent, number, standalone_roman];
    let mut text: Vec<char> = text.chars().collect();
    for rule in RULES {
        let mut out = Vec::with_capacity(text.len());
        let mut at = 0;
        while at < text.len() {
            if let Some((end, words)) = rule(&text, at) {
                out.extend(words.chars());
                at = end;
            } else {
                out.push(text[at]);
                at += 1;
            }
        }
        text = out;
    }
    text.into_iter().collect()
}

/// "1941–1945 гг.", "(1775–1847)".
fn year_range(t: &[char], at: usize) -> Option<(usize, String)> {
    let first = number_start(t, at)?;
    let second = dash(t, first).map(|i| (i, digits(t, i))).filter(|&(i, end)| first - at == 4 && end - i == 4)?;
    let (a, b) = (value(&t[at..first])?, value(&t[second.0..second.1])?);
    let mut end = second.1;
    let mut noun = "";
    let after = spaces(t, end);
    if after > end
        && let Some(found) = ["гг.", "годы", "годов", "годах"].into_iter().find(|w| starts_with(t, after, w))
        && !t.get(after + found.chars().count()).is_some_and(char::is_ascii_digit)
    {
        noun = found;
        end = after + found.chars().count();
    }
    // A noun means years outside these bounds too: "3000–4000 гг.", "1200–1100 гг. до н. э.".
    let years = !noun.is_empty() || ((1000..=2100).contains(&a) && (1000..=2100).contains(&b) && a < b);
    // "1000–2000 рублей" are not years: a word follows a range without "гг.".
    let word_after = t.get(spaces(t, end)).is_some_and(|c| c.is_alphabetic());
    if !years || (noun.is_empty() && word_after) {
        return Some((end, format!("{} – {}", cardinal(a), cardinal(b))));
    }
    let (form, word) = match noun {
        "" => (Form::NomM, ""),
        "гг." if in_or_about(t, at) => (Form::PrepM, " годах"),
        "гг." => (Form::GenM, " годов"),
        "годы" => (Form::NomM, " годы"),
        "годах" => (Form::PrepM, " годах"),
        _ => (Form::GenM, " годов"),
    };
    Some((end, format!("{} – {}{word}", ordinal(a, form), ordinal(b, form))))
}

/// "1891 году", "1812 г.", "1990-х годах".
fn year(t: &[char], at: usize) -> Option<(usize, String)> {
    let mut end = number_start(t, at).filter(|end| end - at <= 4)?;
    let n = value(&t[at..end])?;
    let mut by_ending = None;
    if t.get(end) == Some(&'-') {
        let ending = word(t, end + 1, &["й", "го", "му", "м", "ом", "х", "е", "ые", "ых"])?;
        by_ending = Some(ending_form(n, ending));
        end += 1 + ending.chars().count();
    }
    let noun_at = spaces(t, end);
    let noun = word(t, noun_at, &["года", "году", "годом", "годах", "годов", "годы", "год", "г."]).filter(|_| noun_at > end)?;
    let end = noun_at + noun.chars().count();
    if noun == "г." && n < 100 {
        return Some((end, t[at..end].iter().collect())); // "5 г.": grams rather than a year
    }
    let (form, noun) = match noun {
        "год" | "годы" => (Form::NomM, noun),
        "года" | "годов" => (Form::GenM, noun),
        "году" => (if in_or_about(t, at) { Form::PrepM } else { Form::DatM }, noun),
        "годом" => (Form::InstrM, noun),
        "годах" => (Form::PrepM, noun),
        _ if in_or_about(t, at) => (Form::PrepM, "году"),
        _ => (Form::GenM, "года"),
    };
    Some((end, format!("{} {noun}", ordinal(n, by_ending.unwrap_or(form)))))
}

/// "XIX века", "XVIII–XIX вв.".
fn century(t: &[char], at: usize) -> Option<(usize, String)> {
    if at > 0 && t[at - 1].is_ascii_alphabetic() {
        return None;
    }
    let numerals = |from: usize| t[from..].iter().take_while(|c| "IVXLCDM".contains(**c)).count() + from;
    let mut end = numerals(at);
    if end == at {
        return None;
    }
    let first = roman(&t[at..end]);
    let mut second = None;
    if let Some(from) = dash(t, end).filter(|&from| numerals(from) > from) {
        end = numerals(from);
        second = Some(roman(&t[from..end]));
    }
    let noun_at = spaces(t, end);
    let noun = word(t, noun_at, &["века", "веке", "веку", "веком", "веков", "веках", "век", "вв.", "в."]).filter(|_| noun_at > end)?;
    let end = noun_at + noun.chars().count();
    let (Some(a), Some(b)) = (first, second.map_or(Some(None), |b| b.map(Some))) else {
        return Some((end, t[at..end].iter().collect()));
    };
    let (form, noun) = match noun {
        "век" => (Form::NomM, noun),
        "века" | "веков" => (Form::GenM, noun),
        "веке" | "веках" => (Form::PrepM, noun),
        "веку" => (Form::DatM, noun),
        "веком" => (Form::InstrM, noun),
        "вв." if in_or_about(t, at) => (Form::PrepM, "веках"),
        "вв." => (Form::GenM, "веков"),
        _ if in_or_about(t, at) => (Form::PrepM, "веке"),
        _ => (Form::GenM, "века"),
    };
    let second = b.map_or(String::new(), |b| format!(" – {}", ordinal(b, form)));
    Some((end, format!("{}{second} {noun}", ordinal(a, form))))
}

/// "5-й", "20-го", "1990-е".
fn ordinal_by_ending(t: &[char], at: usize) -> Option<(usize, String)> {
    let end = number_start(t, at).filter(|&end| t.get(end) == Some(&'-'))?;
    let endings = ["ый", "ой", "ий", "й", "ого", "го", "ому", "му", "ом", "м", "ым", "ая", "я", "ую", "ю", "ое", "е", "ые", "ых", "х"];
    let ending = word(t, end + 1, &endings)?;
    let n = value(&t[at..end])?;
    Some((end + 1 + ending.chars().count(), ordinal(n, ending_form(n, ending))))
}

/// "50%", "22 %".
fn percent(t: &[char], at: usize) -> Option<(usize, String)> {
    let end = Some(digits(t, at)).filter(|&end| end > at && !(at > 0 && t[at - 1].is_ascii_digit()))?;
    let sign = if t.get(end).is_some_and(is_space) { end + 1 } else { end };
    let n = value(&t[at..end]).filter(|_| t.get(sign) == Some(&'%'))?;
    Some((sign + 1, format!("{} {}", cardinal(n), plural(n, ["процент", "процента", "процентов"]))))
}

/// "40", "250 000" with no-break or thin spaces; glued to letters ("5кг") it becomes a word of its own.
fn number(t: &[char], at: usize) -> Option<(usize, String)> {
    let mut end = Some(digits(t, at)).filter(|&end| end > at)?;
    if end - at <= 3 {
        while t.get(end).is_some_and(|&c| c != ' ' && c != '\t' && is_space(&c)) && digits(t, end + 1) == end + 4 {
            end += 4;
        }
    }
    let figures: Vec<char> = t[at..end].iter().copied().filter(char::is_ascii_digit).collect();
    let mut words = value(&figures).map_or_else(
        || {
            let names = figures.iter().filter_map(|c| c.to_digit(10)).map(|d| if d == 0 { "ноль" } else { UNITS[d as usize] });
            names.collect::<Vec<_>>().join(" ")
        },
        cardinal,
    );
    if at > 0 && t[at - 1].is_alphabetic() {
        words.insert(0, ' ');
    }
    if t.get(end).is_some_and(|c| c.is_alphabetic()) {
        words.push(' ');
    }
    Some((end, words))
}

/// "Глава IV". Only of I, V, X, L and C: "MIX", "DC" are Latin words rather than numbers.
fn standalone_roman(t: &[char], at: usize) -> Option<(usize, String)> {
    let end = at + t[at..].iter().take_while(|c| "IVXLC".contains(**c)).count();
    if (at > 0 && t[at - 1].is_ascii_alphabetic()) || t.get(end).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }
    Some((end, cardinal(roman(&t[at..end])?)))
}

/// The end of the digits that start at `at`; `None` when there are none, or they continue a number.
fn number_start(t: &[char], at: usize) -> Option<usize> {
    let continues = at > 0 && (t[at - 1].is_ascii_digit() || matches!(t[at - 1], '.' | ','));
    Some(digits(t, at)).filter(|&end| end > at && !continues)
}

fn digits(t: &[char], at: usize) -> usize {
    at + t.iter().skip(at).take_while(|c| c.is_ascii_digit()).count()
}

/// `None` above twelve digits: there are no words for them here.
fn value(digits: &[char]) -> Option<u64> {
    digits.iter().collect::<String>().parse().ok().filter(|_| digits.len() <= 12)
}

fn is_space(c: &char) -> bool {
    matches!(c, ' ' | '\t' | '\u{A0}' | '\u{202F}' | '\u{2009}')
}

fn spaces(t: &[char], at: usize) -> usize {
    at + t.iter().skip(at).take_while(|c| is_space(c)).count()
}

/// The place after a dash, with or without spaces around it.
fn dash(t: &[char], at: usize) -> Option<usize> {
    let at = spaces(t, at);
    t.get(at).filter(|c| matches!(c, '–' | '—' | '-')).map(|_| spaces(t, at + 1))
}

fn starts_with(t: &[char], at: usize, word: &str) -> bool {
    word.chars().enumerate().all(|(i, c)| t.get(at + i) == Some(&c))
}

fn is_letter(c: &char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, 'А'..='я' | 'Ё' | 'ё')
}

/// The first of `words` at `at` with no letter after it.
fn word(t: &[char], at: usize, words: &[&'static str]) -> Option<&'static str> {
    words.iter().copied().find(|w| starts_with(t, at, w) && !t.get(at + w.chars().count()).is_some_and(is_letter))
}

/// The word before `at` is "в", "во", "о" or "об".
fn in_or_about(t: &[char], at: usize) -> bool {
    let before = t[..at].iter().rev().skip_while(|c| is_space(c));
    let mut word: Vec<char> = before.take_while(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')).copied().collect();
    word.reverse();
    ["в", "во", "о", "об"].contains(&word.into_iter().collect::<String>().to_lowercase().as_str())
}

/// The value of a Roman number written correctly.
fn roman(s: &[char]) -> Option<u64> {
    const SIGNS: [(u64, &str); 13] = [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ];
    let (mut total, mut at) = (0, 0);
    for (value, sign) in SIGNS {
        while starts_with(s, at, sign) {
            total += value;
            at += sign.len();
        }
    }
    // Correct is what the value itself is written as.
    let (mut rest, mut written) = (total, String::new());
    for (value, sign) in SIGNS {
        while rest >= value {
            rest -= value;
            written += sign;
        }
    }
    (at == s.len() && (1..4000).contains(&total) && written.chars().eq(s.iter().copied())).then_some(total)
}

/// The nominative, masculine: 1891 → "тысяча восемьсот девяносто один".
fn cardinal(n: u64) -> String {
    if n == 0 {
        return "ноль".into();
    }
    let mut words = Vec::new();
    let mut rest = n;
    for (scale, forms) in SCALES {
        let k = rest / scale;
        // "тысяча восемьсот", "миллион": without "одна", "один".
        if k > 1 {
            triplet(k, scale == 1000, &mut words);
        }
        if k > 0 {
            words.push(plural(k, forms));
        }
        rest %= scale;
    }
    triplet(rest, false, &mut words);
    words.join(" ")
}

/// Only the last word changes: "тысяча восемьсот девяносто первом".
fn ordinal(n: u64, form: Form) -> String {
    if n == 0 {
        return format!("нулев{}", form.ending("ой"));
    }
    let low = (n % 1000) as usize;
    if low == 0 {
        let k = (n / 1000 % 1000) as usize;
        if !(1..=9).contains(&k) {
            return format!("{}н{}", cardinal(n), form.ending("ый")); // rare: "миллионный"
        }
        let head = if n >= 1_000_000 { cardinal(n - n % 1_000_000) + " " } else { String::new() };
        return format!("{head}{}тысячн{}", THOUSAND_PREFIX[k], form.ending("ый"));
    }
    let mut head = Vec::new();
    let thousands = cardinal(n - low as u64);
    if n >= 1000 {
        head.push(thousands.as_str());
    }
    let r = low % 100;
    if r > 0 && low >= 100 {
        head.push(HUNDREDS[low / 100]);
    }
    if r > 20 && !r.is_multiple_of(10) {
        head.push(TENS[r / 10]);
    }
    let (stem, nominative) = match r {
        0 => (HUNDRED_ORDINALS[low / 100], "ый"),
        10..20 => (TEEN_ORDINALS[r - 10], "ый"),
        _ if r.is_multiple_of(10) => TEN_ORDINALS[r / 10],
        _ => UNIT_ORDINALS[r % 10],
    };
    let last = format!("{stem}{}", form.ending(nominative));
    head.push(&last);
    head.join(" ")
}

/// The case, gender and number of an ordinal.
#[derive(Clone, Copy)]
enum Form {
    NomM,
    GenM,
    DatM,
    PrepM,
    InstrM,
    NomF,
    AccF,
    ObliqueF,
    NomN,
    NomPl,
    GenPl,
}

impl Form {
    /// The adjective's ending; `nominative` is the masculine one: "ый", "ой" or the soft "ий" ("третий").
    fn ending(self, nominative: &'static str) -> &'static str {
        let (hard, soft) = match self {
            Form::NomM => (nominative, "ий"),
            Form::GenM => ("ого", "ьего"),
            Form::DatM => ("ому", "ьему"),
            Form::PrepM => ("ом", "ьем"),
            Form::InstrM => ("ым", "ьим"),
            Form::NomF => ("ая", "ья"),
            Form::AccF => ("ую", "ью"),
            Form::ObliqueF => ("ой", "ьей"),
            Form::NomN => ("ое", "ье"),
            Form::NomPl => ("ые", "ьи"),
            Form::GenPl => ("ых", "ьих"),
        };
        if nominative == "ий" { soft } else { hard }
    }
}

/// The form by the ending after a hyphen. "-е" after a round number is a decade: "1990-е".
fn ending_form(n: u64, ending: &str) -> Form {
    match ending {
        "ой" => Form::ObliqueF,
        "го" | "ого" => Form::GenM,
        "му" | "ому" => Form::DatM,
        "м" | "ом" => Form::PrepM,
        "ым" => Form::InstrM,
        "я" | "ая" => Form::NomF,
        "ю" | "ую" => Form::AccF,
        "е" if n >= 10 && n.is_multiple_of(10) => Form::NomPl,
        "е" | "ое" => Form::NomN,
        "ые" => Form::NomPl,
        "х" | "ых" => Form::GenPl,
        _ => Form::NomM, // "й", "ый", "ий"
    }
}

/// The words of a number below 1000; none for 0.
fn triplet(n: u64, feminine: bool, words: &mut Vec<&'static str>) {
    let (hundreds, r) = (n as usize / 100, n as usize % 100);
    let (tens, units) = if (10..20).contains(&r) { ("", TEENS[r - 10]) } else { (TENS[r / 10], UNITS[r % 10]) };
    let units = match units {
        "один" if feminine => "одна",
        "два" if feminine => "две",
        units => units,
    };
    words.extend([HUNDREDS[hundreds], tens, units].into_iter().filter(|w| !w.is_empty()));
}

fn plural(n: u64, [one, few, many]: [&'static str; 3]) -> &'static str {
    match (n % 100, n % 10) {
        (11..=14, _) => many,
        (_, 1) => one,
        (_, 2..=4) => few,
        _ => many,
    }
}

const UNITS: [&str; 10] = ["", "один", "два", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять"];
const TEENS: [&str; 10] = [
    "десять",
    "одиннадцать",
    "двенадцать",
    "тринадцать",
    "четырнадцать",
    "пятнадцать",
    "шестнадцать",
    "семнадцать",
    "восемнадцать",
    "девятнадцать",
];
const TENS: [&str; 10] = ["", "", "двадцать", "тридцать", "сорок", "пятьдесят", "шестьдесят", "семьдесят", "восемьдесят", "девяносто"];
const HUNDREDS: [&str; 10] = ["", "сто", "двести", "триста", "четыреста", "пятьсот", "шестьсот", "семьсот", "восемьсот", "девятьсот"];
const SCALES: [(u64, [&str; 3]); 3] = [
    (1_000_000_000, ["миллиард", "миллиарда", "миллиардов"]),
    (1_000_000, ["миллион", "миллиона", "миллионов"]),
    (1_000, ["тысяча", "тысячи", "тысяч"]),
];

/// Stems of the ordinals with their masculine nominative endings.
const UNIT_ORDINALS: [(&str, &str); 10] = [
    ("", ""),
    ("перв", "ый"),
    ("втор", "ой"),
    ("трет", "ий"),
    ("четвёрт", "ый"),
    ("пят", "ый"),
    ("шест", "ой"),
    ("седьм", "ой"),
    ("восьм", "ой"),
    ("девят", "ый"),
];
const TEEN_ORDINALS: [&str; 10] =
    ["десят", "одиннадцат", "двенадцат", "тринадцат", "четырнадцат", "пятнадцат", "шестнадцат", "семнадцат", "восемнадцат", "девятнадцат"];
const TEN_ORDINALS: [(&str, &str); 10] = [
    ("", ""),
    ("", ""),
    ("двадцат", "ый"),
    ("тридцат", "ый"),
    ("сороков", "ой"),
    ("пятидесят", "ый"),
    ("шестидесят", "ый"),
    ("семидесят", "ый"),
    ("восьмидесят", "ый"),
    ("девяност", "ый"),
];
const HUNDRED_ORDINALS: [&str; 10] =
    ["", "сот", "двухсот", "трёхсот", "четырёхсот", "пятисот", "шестисот", "семисот", "восьмисот", "девятисот"];
const THOUSAND_PREFIX: [&str; 10] = ["", "", "двух", "трёх", "четырёх", "пяти", "шести", "семи", "восьми", "девяти"];

#[cfg(test)]
mod tests;
