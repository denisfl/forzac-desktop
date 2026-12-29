//! Numbers and Roman numerals in English words: Kokoro has no tokens for digits, so `"In 1984"` would otherwise be
//! read as `"In"`. Pure text expansion with no new dependencies, following the rule pipeline of `russian_numbers.rs`.

/// A rule reads `text` at a place and gives the end of what it matched and the words instead.
type Rule = fn(text: &[char], at: usize) -> Option<(usize, String)>;

/// Expands English numbers, ranges, times, money, percentages, ordinals, years, decimals, and contextual Roman
/// numerals into words so no ASCII digit remains in the output.
pub fn expand(text: &str) -> String {
    const RULES: [Rule; 10] = [year_range, number_range, time, money, percent, ordinal, year, decimal, cardinal, roman];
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

/// `"1914–1918"`, `"1914-1918"`.
fn year_range(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let first_end = digits(t, at);
    if first_end - at != 4 {
        return None;
    }
    let second_start = dash(t, first_end)?;
    let second_end = digits(t, second_start);
    if second_end - second_start != 4 || followed_by_digit_or_suffix(t, second_end) {
        return None;
    }
    let a: u64 = parse_u64(&t[at..first_end])?;
    let b: u64 = parse_u64(&t[second_start..second_end])?;
    if !(1000..=2099).contains(&a) || !(1000..=2099).contains(&b) {
        return None;
    }
    Some((second_end, format!("{} to {}", say_year(a), say_year(b))))
}

/// `"10–20"`, `"1-5"`.
fn number_range(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let (first_end, a) = grouped_int(t, at)?;
    let second_start = dash(t, first_end)?;
    let (second_end, b) = grouped_int(t, second_start)?;
    if followed_by_digit_or_suffix(t, second_end) || t.get(second_end).is_some_and(|&c| c == ':') {
        return None;
    }
    Some((second_end, format!("{} to {}", say_cardinal(a), say_cardinal(b))))
}

/// `"9:00"`, `"14:30"`, `"2:05"`, `"9:30 am"`, `"7:00 p.m."`.
fn time(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let h_end = digits(t, at);
    let h_len = h_end - at;
    if !(1..=2).contains(&h_len) || t.get(h_end) != Some(&':') {
        return None;
    }
    let m_start = h_end + 1;
    let m_end = digits(t, m_start);
    if m_end - m_start != 2 || t.get(m_end).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let h = parse_u64(&t[at..h_end])?;
    let m = parse_u64(&t[m_start..m_end])?;
    if h > 23 || m > 59 {
        return None;
    }
    let words = if m == 0 {
        format!("{} o'clock", say_cardinal(h))
    } else if m < 10 {
        format!("{} oh {}", say_cardinal(h), say_cardinal(m))
    } else {
        format!("{} {}", say_cardinal(h), say_cardinal(m))
    };
    Some((m_end, words))
}

/// `"$5"`, `"$1"`, `"$3.50"`, `"£10"`, `"€2.99"`, `"$1,000"`.
fn money(t: &[char], at: usize) -> Option<(usize, String)> {
    let (sg, pl) = match t[at] {
        '$' => ("dollar", "dollars"),
        '£' => ("pound", "pounds"),
        '€' => ("euro", "euros"),
        _ => return None,
    };
    let num_start = at + 1;
    let (int_end, whole) = grouped_int(t, num_start)?;
    let unit = if whole == 1 { sg } else { pl };
    if t.get(int_end) == Some(&'.') && t.get(int_end + 1).is_some_and(char::is_ascii_digit) {
        let frac_end = digits(t, int_end + 1);
        let frac_len = frac_end - (int_end + 1);
        if frac_len == 2 {
            let cents = parse_u64(&t[int_end + 1..frac_end])?;
            if cents == 0 {
                return Some((frac_end, format!("{} {unit}", say_cardinal(whole))));
            }
            if cents < 10 {
                return Some((frac_end, format!("{} {unit} oh {}", say_cardinal(whole), say_cardinal(cents))));
            }
            return Some((frac_end, format!("{} {unit} {}", say_cardinal(whole), say_cardinal(cents))));
        }
        let frac_words = say_digits(&t[int_end + 1..frac_end]);
        return Some((frac_end, format!("{} point {frac_words} {pl}", say_cardinal(whole))));
    }
    Some((int_end, format!("{} {unit}", say_cardinal(whole))))
}

/// `"50%"`, `"3.5%"`.
fn percent(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let (int_end, whole) = grouped_int(t, at)?;
    let (end, num_words) = if t.get(int_end) == Some(&'.') && t.get(int_end + 1).is_some_and(char::is_ascii_digit) {
        let frac_end = digits(t, int_end + 1);
        let frac_words = say_digits(&t[int_end + 1..frac_end]);
        (frac_end, format!("{} point {frac_words}", say_cardinal(whole)))
    } else {
        (int_end, say_cardinal(whole))
    };
    let after = spaces(t, end);
    if t.get(after) != Some(&'%') {
        return None;
    }
    Some((after + 1, format!("{num_words} percent")))
}

/// `"1st"`, `"2nd"`, `"3rd"`, `"4th"`, `"21st"`, `"100th"`, `"1,001st"`.
fn ordinal(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let (num_end, n) = grouped_int(t, at)?;
    let suf_end = num_end + 2;
    if suf_end > t.len() || t.get(suf_end).is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let suf: String = t[num_end..suf_end].iter().map(char::to_ascii_lowercase).collect();
    if !matches!(suf.as_str(), "st" | "nd" | "rd" | "th") {
        return None;
    }
    Some((suf_end, say_ordinal(n)))
}

/// Four-digit years `1000..=2099` without thousands separators (`"In 1984"`, `"1900"`, `"1905"`, `"2000"`, `"2005"`, `"2024"`).
fn year(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) || t.get(at.wrapping_sub(1)) == Some(&',') {
        return None;
    }
    let end = digits(t, at);
    if end - at != 4 || t.get(end).is_some_and(|&c| matches!(c, ',' | '.') && t.get(end + 1).is_some_and(char::is_ascii_digit)) {
        return None;
    }
    if t.get(end).is_some_and(char::is_ascii_alphabetic) {
        return None;
    }
    let n = parse_u64(&t[at..end])?;
    if !(1000..=2099).contains(&n) {
        return None;
    }
    Some((end, say_year(n)))
}

/// `"3.14"`, `"0.5"`, `"1,234.56"`.
fn decimal(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) {
        return None;
    }
    let (int_end, whole) = grouped_int(t, at)?;
    if t.get(int_end) != Some(&'.') || !t.get(int_end + 1).is_some_and(char::is_ascii_digit) {
        return None;
    }
    let frac_end = digits(t, int_end + 1);
    let frac_words = say_digits(&t[int_end + 1..frac_end]);
    Some((frac_end, format!("{} point {frac_words}", say_cardinal(whole))))
}

/// Cardinals with optional `,` thousands separators (`"10,000"`, `"0"`, `"1,234,567"`), falling back to digit-by-digit
/// for numbers beyond `u64` / trillions so no ASCII digit is ever left behind.
fn cardinal(t: &[char], at: usize) -> Option<(usize, String)> {
    if !t[at].is_ascii_digit() {
        return None;
    }
    if let Some((end, n)) = grouped_int(t, at) {
        return Some((end, say_cardinal(n)));
    }
    let end = digits(t, at);
    Some((end, say_digits(&t[at..end])))
}

/// Contextual Roman numerals:
/// - After structural keywords (`Chapter XIV`, `Part IV`, `Book II`, `Act III`, `Scene II`, `Volume V`, `Vol. IV`,
///   `Section VI`) -> cardinal (`Chapter fourteen`).
/// - After a capitalized name (`Henry VIII`, `Louis XIV`, `George III`, `Charles I`) -> `the <Ordinal>` (`Henry the Eighth`).
/// - Leaves the pronoun `"I"` and ordinary words untouched.
fn roman(t: &[char], at: usize) -> Option<(usize, String)> {
    if preceded_by_alnum(t, at) || !is_roman_char(t[at]) {
        return None;
    }
    let mut end = at;
    while end < t.len() && is_roman_char(t[end]) {
        end += 1;
    }
    if t.get(end).is_some_and(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    let value = parse_roman(&t[at..end])?;
    let prev = prev_word(t, at)?;
    let prev_lower = prev.to_ascii_lowercase();
    if matches!(prev_lower.as_str(), "chapter" | "part" | "book" | "act" | "scene" | "volume" | "vol" | "vol." | "section") {
        return Some((end, say_cardinal(value)));
    }
    // Monarch / pope / titled names: capitalized word before Roman numeral (e.g. "Henry VIII", "Charles I").
    // Never expand standalone "I" unless preceded by a capitalized name (not sentence start or lowercase word).
    let prev_is_name = prev.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && prev.len() >= 2
        && prev.chars().skip(1).any(|c| c.is_ascii_lowercase())
        && !matches!(prev_lower.as_str(), "the" | "and" | "but" | "for" | "when" | "that" | "then" | "yes" | "no" | "oh" | "so");
    if prev_is_name && value <= 50 {
        let ord = capitalize_first(&say_ordinal(value));
        return Some((end, format!("the {ord}")));
    }
    None
}

fn say_year(n: u64) -> String {
    if n == 2000 {
        return "two thousand".to_owned();
    }
    if (2001..=2009).contains(&n) {
        return format!("two thousand {}", say_cardinal(n - 2000));
    }
    let hi = n / 100;
    let lo = n % 100;
    if lo == 0 {
        format!("{} hundred", say_cardinal(hi))
    } else if lo < 10 {
        format!("{} oh {}", say_cardinal(hi), say_cardinal(lo))
    } else {
        format!("{} {}", say_cardinal(hi), say_cardinal(lo))
    }
}

fn say_digits(ds: &[char]) -> String {
    ds.iter().filter_map(|&c| c.to_digit(10)).map(|d| say_cardinal(d as u64)).collect::<Vec<_>>().join(" ")
}

fn say_cardinal(mut n: u64) -> String {
    if n == 0 {
        return "zero".to_owned();
    }
    const SCALES: [(u64, &str); 4] =
        [(1_000_000_000_000, "trillion"), (1_000_000_000, "billion"), (1_000_000, "million"), (1_000, "thousand")];
    let mut parts = Vec::new();
    for (scale, name) in SCALES {
        if n >= scale {
            let chunk = n / scale;
            n %= scale;
            parts.push(say_under_1000(chunk));
            parts.push(name.to_owned());
        }
    }
    if n > 0 {
        parts.push(say_under_1000(n));
    }
    parts.join(" ")
}

fn say_under_1000(n: u64) -> String {
    const ONES: [&str; 20] = [
        "",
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
    const TENS: [&str; 10] = ["", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];
    let mut parts = Vec::new();
    let h = n / 100;
    let rem = n % 100;
    if h > 0 {
        parts.push(format!("{} hundred", ONES[h as usize]));
    }
    if rem >= 20 {
        let t = rem / 10;
        let o = rem % 10;
        if o > 0 {
            parts.push(format!("{}-{}", TENS[t as usize], ONES[o as usize]));
        } else {
            parts.push(TENS[t as usize].to_owned());
        }
    } else if rem > 0 {
        parts.push(ONES[rem as usize].to_owned());
    }
    parts.join(" ")
}

fn say_ordinal(n: u64) -> String {
    let words = say_cardinal(n);
    if let Some((prefix, last)) = words.rsplit_once(' ') {
        return format!("{prefix} {}", ordinalize_last(last));
    }
    ordinalize_last(&words)
}

fn ordinalize_last(word: &str) -> String {
    if let Some((tens, ones)) = word.rsplit_once('-') {
        return format!("{tens}-{}", ordinalize_word(ones));
    }
    ordinalize_word(word)
}

fn ordinalize_word(w: &str) -> String {
    match w {
        "one" => "first".to_owned(),
        "two" => "second".to_owned(),
        "three" => "third".to_owned(),
        "five" => "fifth".to_owned(),
        "eight" => "eighth".to_owned(),
        "nine" => "ninth".to_owned(),
        "twelve" => "twelfth".to_owned(),
        _ if w.ends_with('y') => format!("{}ieth", &w[..w.len() - 1]),
        _ => format!("{w}th"),
    }
}

fn digits(t: &[char], mut i: usize) -> usize {
    while i < t.len() && t[i].is_ascii_digit() {
        i += 1;
    }
    i
}

/// Parses an integer with optional valid `,` thousands separators (e.g. `"10,000"`, `"1,234,567"`, `"42"`).
fn grouped_int(t: &[char], at: usize) -> Option<(usize, u64)> {
    let first_end = digits(t, at);
    if first_end == at {
        return None;
    }
    let mut end = first_end;
    while t.get(end) == Some(&',') && t.get(end + 1).is_some_and(char::is_ascii_digit) {
        let g_end = digits(t, end + 1);
        if g_end - (end + 1) != 3 {
            break;
        }
        end = g_end;
    }
    let s: String = t[at..end].iter().filter(|&&c| c != ',').collect();
    let n = s.parse::<u64>().ok()?;
    Some((end, n))
}

fn dash(t: &[char], at: usize) -> Option<usize> {
    let i = spaces(t, at);
    let ch = *t.get(i)?;
    if matches!(ch, '–' | '—' | '-') { Some(spaces(t, i + 1)) } else { None }
}

fn spaces(t: &[char], mut i: usize) -> usize {
    while i < t.len() && t[i].is_whitespace() {
        i += 1;
    }
    i
}

fn preceded_by_alnum(t: &[char], at: usize) -> bool {
    at > 0 && t[at - 1].is_ascii_alphanumeric()
}

fn followed_by_digit_or_suffix(t: &[char], end: usize) -> bool {
    t.get(end).is_some_and(|c| c.is_ascii_alphanumeric())
}

fn parse_u64(chars: &[char]) -> Option<u64> {
    chars.iter().collect::<String>().parse::<u64>().ok()
}

fn is_roman_char(c: char) -> bool {
    matches!(c, 'I' | 'V' | 'X' | 'L' | 'C' | 'D' | 'M')
}

fn parse_roman(chars: &[char]) -> Option<u64> {
    if chars.is_empty() || chars.len() > 15 {
        return None;
    }
    let val = |c: char| -> Option<u64> {
        match c {
            'I' => Some(1),
            'V' => Some(5),
            'X' => Some(10),
            'L' => Some(50),
            'C' => Some(100),
            'D' => Some(500),
            'M' => Some(1000),
            _ => None,
        }
    };
    let mut total = 0u64;
    let mut prev = 0u64;
    for &c in chars.iter().rev() {
        let v = val(c)?;
        if v < prev {
            total = total.checked_sub(v)?;
        } else {
            total += v;
            prev = v;
        }
    }
    (total > 0 && total <= 3999).then_some(total)
}

fn prev_word(t: &[char], at: usize) -> Option<String> {
    let mut end = at;
    while end > 0 && t[end - 1].is_whitespace() {
        end -= 1;
    }
    if end == at {
        return None;
    }
    let mut start = end;
    while start > 0 && (t[start - 1].is_ascii_alphabetic() || t[start - 1] == '.') {
        start -= 1;
    }
    (start < end).then(|| t[start..end].iter().collect())
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests;
