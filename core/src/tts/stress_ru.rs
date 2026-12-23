//! Russian text normalization and `+` stress placement for `Silero v5_cis_base` (MIT).
//!
//! `v5_cis_base` expects an explicit `+` immediately before the stressed vowel of each Russian word (e.g. `к+ошка`,
//! `приш+ёл`). Words with `ё` are stressed deterministically; multi-syllable words are looked up in an open-source
//! stress dictionary (`stress_ru.bin` inside the `ru` voice pack), with a deterministic fallback for out-of-vocabulary
//! words and basic expansion of numbers and common abbreviations.

use std::collections::HashMap;
use std::fs;
use std::io::{self, Read};
use std::path::Path;

const YO_FLAG: u8 = 0x80;
const IDX_MASK: u8 = 0x7F;

/// Compact Russian stress dictionary mapping lowercased unstressed word -> stressed vowel char index (plus bit `0x80`
/// when `е` at that index should be restored to `ё`).
#[derive(Debug, Default, Clone)]
pub struct StressDict {
    entries: HashMap<String, u8>,
}

impl StressDict {
    pub fn new() -> Self {
        Self::default()
    }

    /// Parses a UTF-8 stress dictionary where each non-empty line is a stressed Russian word with `+` before the
    /// stressed vowel (e.g. `к+ошка`, `приш+ёл`). Lines starting with `#` are ignored. Words containing `ё` are also
    /// indexed under their `е` spelling so books printed without `ё` get automatic `ё` restoration.
    pub fn parse(content: &str) -> Self {
        let mut entries = HashMap::new();
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((plain, idx)) = parse_stressed_word(line)
                && idx <= IDX_MASK as usize
            {
                let idx_u8 = idx as u8;
                if plain.contains('ё') {
                    let without_yo = plain.replace('ё', "е");
                    entries.entry(without_yo).or_insert(idx_u8 | YO_FLAG);
                }
                entries.entry(plain).or_insert(idx_u8);
            }
        }
        Self { entries }
    }

    /// Loads `stress_ru.bin` from disk (auto-detecting gzip compression or plain UTF-8 text).
    pub fn load(path: &Path) -> io::Result<Self> {
        let raw = fs::read(path)?;
        let content = if raw.starts_with(&[0x1f, 0x8b]) {
            let mut dec = flate2::read::GzDecoder::new(raw.as_slice());
            let mut s = String::new();
            dec.read_to_string(&mut s)?;
            s
        } else {
            String::from_utf8(raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?
        };
        Ok(Self::parse(&content))
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Normalizes Russian text (abbreviations, numbers) and inserts `+` stress markers for `Silero v5_cis_base`.
    pub fn prepare(&self, text: &str) -> String {
        let expanded = expand_abbreviations(text);
        let mut out = String::with_capacity(expanded.len() + expanded.len() / 5);
        let chars: Vec<char> = expanded.chars().collect();
        let mut i = 0usize;

        let mut last_word = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c.is_ascii_digit() {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_digit() {
                    i += 1;
                }
                let digits: String = chars[start..i].iter().collect();
                // Check for hyphenated ordinal suffix like `5-го`, `19-м`, `20-х`, `1-я`.
                let mut suffix = String::new();
                if i + 1 < chars.len() && chars[i] == '-' && is_cyrillic_or_plus(chars[i + 1]) {
                    let s_start = i + 1;
                    let mut s_end = s_start;
                    while s_end < chars.len() && is_cyrillic_or_plus(chars[s_end]) {
                        s_end += 1;
                    }
                    suffix = chars[s_start..s_end].iter().collect::<String>().to_lowercase();
                    i = s_end;
                }
                let next_word = peek_next_cyrillic_word(&chars, i);
                let next_noun = peek_next_cyrillic_noun(&chars, i);
                if let Ok(n) = digits.parse::<u64>()
                    && n <= 999_999
                {
                    let (words, consume_g_dot) = number_in_context(n, &last_word, &suffix, &next_word, &next_noun);
                    out.push_str(&self.stress_sentence_words(&words));
                    if consume_g_dot {
                        // Skip trailing ` г.` or ` гг.` already expanded into `году`/`года`/`годах`.
                        while i < chars.len() && chars[i].is_whitespace() {
                            i += 1;
                        }
                        while i < chars.len() && (chars[i] == 'г' || chars[i] == 'Г' || chars[i] == '.') {
                            i += 1;
                        }
                    }
                    last_word = words.split_whitespace().next_back().unwrap_or("").to_lowercase();
                } else {
                    out.push_str(&digits);
                }
            } else if c.is_ascii_alphabetic() {
                let start = i;
                while i < chars.len() && chars[i].is_ascii_alphabetic() {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let cyr = transliterate_latin_to_ru(&word);
                out.push_str(&self.stress_word(&cyr));
                last_word = cyr;
            } else if is_cyrillic_or_plus(c) {
                let start = i;
                while i < chars.len() && is_cyrillic_or_plus(chars[i]) {
                    i += 1;
                }
                let word: String = chars[start..i].iter().collect();
                let lower = word.to_lowercase();
                // Check for indefinite hyphenated suffix (`как-то`, `что-то`, `где-то`, `кто-нибудь`, `как-либо`).
                let has_indef_suffix = if i + 1 < chars.len() && chars[i] == '-' {
                    let s_start = i + 1;
                    let mut s_end = s_start;
                    while s_end < chars.len() && is_cyrillic_or_plus(chars[s_end]) {
                        s_end += 1;
                    }
                    let suf: String = chars[s_start..s_end].iter().collect::<String>().to_lowercase();
                    matches!(suf.as_str(), "то" | "либо" | "нибудь")
                } else {
                    false
                };
                let next_word = peek_next_cyrillic_word(&chars, i);
                if has_indef_suffix {
                    let wchars: Vec<char> = word.chars().collect();
                    let vowels: Vec<usize> = wchars.iter().enumerate().filter_map(|(k, &ch)| is_ru_vowel(ch).then_some(k)).collect();
                    if vowels.len() == 1 && !word.contains('+') {
                        out.push_str(&insert_plus(&wchars, vowels[0]));
                    } else {
                        out.push_str(&self.stress_word(&word));
                    }
                } else if let Some(stressed) = contextual_homograph(&last_word, &lower, &next_word) {
                    out.push_str(stressed);
                } else {
                    out.push_str(&self.stress_word(&word));
                }
                last_word = lower;
            } else {
                if matches!(c, '.' | '!' | '?' | ',' | ';' | ':' | '—' | '(' | ')') {
                    last_word.clear();
                }
                out.push(c);
                i += 1;
            }
        }
        out
    }

    fn stress_sentence_words(&self, phrase: &str) -> String {
        phrase.split(' ').map(|w| self.stress_word(w)).collect::<Vec<_>>().join(" ")
    }

    /// Inserts `+` before the stressed vowel of a single Cyrillic word (preserving original casing).
    pub fn stress_word(&self, word: &str) -> String {
        if word.contains('+') {
            return word.to_owned();
        }
        let chars: Vec<char> = word.chars().collect();
        let vowels: Vec<usize> = chars.iter().enumerate().filter_map(|(i, &c)| is_ru_vowel(c).then_some(i)).collect();
        if vowels.is_empty() {
            return word.to_owned();
        }

        // 1. `ё`/`Ё` is always stressed in Russian.
        if let Some(yo_idx) = chars.iter().position(|&c| matches!(c, 'ё' | 'Ё')) {
            return insert_plus(&chars, yo_idx);
        }

        let lower = word.to_lowercase();

        // 2. Single-syllable words: leave unstressed proclitic/enclitic particles unstressed, stress content words.
        if vowels.len() == 1 {
            if is_unstressed_particle(&lower) {
                return word.to_owned();
            }
            return insert_plus(&chars, vowels[0]);
        }

        // 3. Dictionary lookup (including automatic `е -> ё` restoration when flagged).
        if let Some(&packed) = self.entries.get(&lower) {
            let idx = (packed & IDX_MASK) as usize;
            if idx < chars.len() && is_ru_vowel(chars[idx]) {
                if packed & YO_FLAG != 0 && matches!(chars[idx], 'е' | 'Е') {
                    let mut restored = chars;
                    restored[idx] = if restored[idx] == 'Е' { 'Ё' } else { 'ё' };
                    return insert_plus(&restored, idx);
                }
                return insert_plus(&chars, idx);
            }
        }

        // 4. Out-of-vocabulary fallback: penultimate vowel (natural Russian stem default).
        let fallback = vowels[vowels.len().saturating_sub(2)];
        insert_plus(&chars, fallback)
    }
}

fn parse_stressed_word(s: &str) -> Option<(String, usize)> {
    let plus_pos = s.find('+')?;
    let mut plain = String::with_capacity(s.len() - 1);
    let mut stress_char_idx = None;
    let mut char_idx = 0usize;
    for (byte_pos, ch) in s.char_indices() {
        if byte_pos == plus_pos {
            stress_char_idx = Some(char_idx);
            continue;
        }
        if ch == '+' {
            continue;
        }
        for lc in ch.to_lowercase() {
            plain.push(lc);
            char_idx += 1;
        }
    }
    let idx = stress_char_idx?;
    (idx < char_idx).then_some((plain, idx))
}

fn insert_plus(chars: &[char], vowel_idx: usize) -> String {
    let mut out = String::with_capacity(chars.len() * 2 + 1);
    for (i, &c) in chars.iter().enumerate() {
        if i == vowel_idx {
            out.push('+');
        }
        out.push(c);
    }
    out
}

fn is_ru_vowel(c: char) -> bool {
    matches!(c, 'а' | 'е' | 'ё' | 'и' | 'о' | 'у' | 'ы' | 'э' | 'ю' | 'я' | 'А' | 'Е' | 'Ё' | 'И' | 'О' | 'У' | 'Ы' | 'Э' | 'Ю' | 'Я')
}

fn is_cyrillic_or_plus(c: char) -> bool {
    c == '+' || ('\u{0400}'..='\u{04FF}').contains(&c)
}

fn is_unstressed_particle(lower: &str) -> bool {
    matches!(
        lower,
        "а" | "и"
            | "о"
            | "у"
            | "в"
            | "к"
            | "с"
            | "во"
            | "со"
            | "ко"
            | "об"
            | "от"
            | "до"
            | "из"
            | "за"
            | "на"
            | "по"
            | "не"
            | "ни"
            | "но"
            | "же"
            | "ли"
            | "бы"
            | "да"
            | "ну"
            | "то"
            | "для"
            | "без"
            | "под"
            | "над"
            | "при"
            | "про"
            | "что"
            | "как"
            | "так"
            | "где"
            | "кто"
            | "чем"
            | "вот"
            | "тут"
            | "там"
            | "уж"
            | "ведь"
            | "лишь"
            | "хоть"
    )
}

fn expand_abbreviations(text: &str) -> String {
    let mut s = text.to_owned();
    for (abbr, full) in [
        ("т. е.", "то есть"),
        ("т. д.", "так далее"),
        ("т. п.", "тому подобное"),
        ("т.е.", "то есть"),
        ("т.д.", "так далее"),
        ("т.п.", "тому подобное"),
        ("и др.", "и другие"),
        ("и пр.", "и прочее"),
        ("см. стр.", "смотри страницу"),
        ("стр.", "страница"),
        ("рис.", "рисунок"),
    ] {
        if s.contains(abbr) {
            s = s.replace(abbr, full);
        }
    }
    s
}

/// Converts a non-negative integer `0..=999_999` into cardinal Russian words.
pub fn number_to_russian(n: u64) -> String {
    if n == 0 {
        return "ноль".to_owned();
    }
    let mut parts = Vec::new();
    let thousands = (n / 1000) as usize;
    let rest = (n % 1000) as usize;

    if thousands > 0 {
        push_triplet(thousands, true, &mut parts);
        let unit = match (thousands % 10, thousands % 100) {
            (1, h) if h != 11 => "тысяча",
            (2..=4, h) if !(12..=14).contains(&h) => "тысячи",
            _ => "тысяч",
        };
        parts.push(unit);
    }
    if rest > 0 {
        push_triplet(rest, false, &mut parts);
    }
    parts.join(" ")
}

fn push_triplet(n: usize, feminine: bool, out: &mut Vec<&'static str>) {
    const HUNDREDS: [&str; 10] = ["", "сто", "двести", "триста", "четыреста", "пятьсот", "шестьсот", "семьсот", "восемьсот", "девятьсот"];
    const TENS: [&str; 10] = ["", "", "двадцать", "тридцать", "сорок", "пятьдесят", "шестьдесят", "семьдесят", "восемьдесят", "девяносто"];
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
    const ONES_M: [&str; 10] = ["", "один", "два", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять"];
    const ONES_F: [&str; 10] = ["", "одна", "две", "три", "четыре", "пять", "шесть", "семь", "восемь", "девять"];

    let h = n / 100;
    let t = (n % 100) / 10;
    let o = n % 10;
    if h > 0 {
        out.push(HUNDREDS[h]);
    }
    if t == 1 {
        out.push(TEENS[o]);
    } else {
        if t > 1 {
            out.push(TENS[t]);
        }
        if o > 0 {
            out.push(if feminine { ONES_F[o] } else { ONES_M[o] });
        }
    }
}

fn contextual_homograph(prev: &str, word: &str, next: &str) -> Option<&'static str> {
    match word {
        // `уж+е` ("already") vs `+уже` ("narrower": "стало уже", "гораздо уже").
        "уже" => {
            if matches!(
                prev,
                "гораздо"
                    | "намного"
                    | "чуть"
                    | "немного"
                    | "значительно"
                    | "ещё"
                    | "еще"
                    | "стал"
                    | "стала"
                    | "стало"
                    | "стали"
                    | "быть"
                    | "будет"
                    | "вдвое"
                    | "втрое"
            ) {
                Some("+уже")
            } else {
                Some("уж+е")
            }
        }
        // `г+ода` (gen. sg. of year: "четыре года", "1914 года", "этого года") vs `год+а` (nom./acc. pl.: "прошли года").
        "года" => {
            if matches!(prev, "два" | "две" | "три" | "четыре" | "полтора" | "с" | "до" | "от" | "после" | "около")
                || prev.ends_with("ого")
                || prev.ends_with("его")
            {
                Some("г+ода")
            } else if matches!(prev, "прошли" | "шли" | "минувшие" | "долгие" | "многие" | "те" | "эти" | "были" | "идут" | "летят")
            {
                Some("год+а")
            } else {
                Some("г+ода")
            }
        }
        // `бер+ёт` (verb: "берет на себя") vs `бер+ет` (noun: "красный берет").
        "берет" => {
            if matches!(
                prev,
                "красный"
                    | "черный"
                    | "чёрный"
                    | "синий"
                    | "зеленый"
                    | "зелёный"
                    | "голубой"
                    | "белый"
                    | "надеть"
                    | "снял"
                    | "надел"
            ) {
                Some("бер+ет")
            } else {
                Some("бер+ёт")
            }
        }
        // `г+орода` (gen. sg.) vs `город+а` (pl.).
        "города" => {
            if matches!(
                prev,
                "из" | "от"
                    | "до"
                    | "у"
                    | "около"
                    | "возле"
                    | "вокруг"
                    | "после"
                    | "центра"
                    | "истории"
                    | "улицы"
                    | "жители"
                    | "глава"
                    | "мэр"
            ) || prev.ends_with("ого")
                || prev.ends_with("его")
            {
                Some("г+орода")
            } else {
                None
            }
        }
        // `д+ома` (at home / gen. sg.) vs `дом+а` (pl. houses).
        "дома" => {
            if matches!(
                prev,
                "из" | "от"
                    | "до"
                    | "у"
                    | "около"
                    | "возле"
                    | "был"
                    | "была"
                    | "были"
                    | "остался"
                    | "осталась"
                    | "сидел"
                    | "сидела"
                    | "живет"
                    | "живёт"
                    | "нет"
                    | "не"
            ) || prev.ends_with("ого")
                || prev.ends_with("его")
                || next.is_empty()
            {
                Some("д+ома")
            } else {
                None
            }
        }
        // `с+амого` ("the very": "до самого того вечера") vs `самог+о` ("himself").
        "самого" => {
            if matches!(
                next,
                "того"
                    | "этого"
                    | "начала"
                    | "конца"
                    | "утра"
                    | "вечера"
                    | "дня"
                    | "верха"
                    | "низа"
                    | "дна"
                    | "края"
                    | "центра"
                    | "сердца"
                    | "момента"
            ) || matches!(prev, "до" | "с" | "от" | "у")
            {
                Some("с+амого")
            } else {
                None
            }
        }
        // `клейм+а` (gen. sg. of stigma/brand: "ощущением клейма") vs `кл+ейма` (pl.).
        "клейма" => {
            if matches!(prev, "ощущением" | "чувством" | "без" | "от" | "этого" | "того" | "печати" | "знаком" | "отпечатком")
            {
                Some("клейм+а")
            } else {
                None
            }
        }
        // `гот+ов` (short adj. "ready": "не готов") vs `г+отов` (gen. pl. "of the Goths").
        "готов" => Some("гот+ов"),
        // `осозна+ём` ("we realize").
        "осознаем" => Some("осозна+ём"),
        // `прид+ёт` ("will come").
        "придет" => Some("прид+ёт"),
        // `р+ода` (gen. sg. "of a kind": "своего рода") vs `род+а` (pl.).
        "рода" => {
            if matches!(
                prev,
                "своего"
                    | "этого"
                    | "того"
                    | "такого"
                    | "всякого"
                    | "разного"
                    | "с"
                    | "от"
                    | "из"
                    | "до"
                    | "без"
            ) {
                Some("р+ода")
            } else {
                None
            }
        }
        // `лес+у` (locative: "в лесу") vs `л+есу` (dative: "к лесу").
        "лесу" => {
            if matches!(prev, "в" | "во" | "на") {
                Some("лес+у")
            } else {
                None
            }
        }
        // `ещ+ё` ("still / yet").
        "еще" => Some("ещ+ё"),
        // `в+ечера` (gen. sg. "of the evening": "того вечера") vs `вечер+а` (pl.).
        "вечера" => {
            if matches!(
                prev,
                "того"
                    | "этого"
                    | "самого"
                    | "до"
                    | "с"
                    | "от"
                    | "после"
                    | "около"
                    | "каждого"
                    | "одного"
                    | "конца"
                    | "начала"
                    | "середины"
            ) || prev.ends_with("ого")
                || prev.ends_with("его")
            {
                Some("в+ечера")
            } else {
                None
            }
        }
        // `вс+ё` ("everything / still") vs `вс+е` ("everyone / all").
        "все" => {
            if matches!(
                next,
                "потеряно"
                    | "кончено"
                    | "хорошо"
                    | "плохо"
                    | "равно"
                    | "время"
                    | "ещё"
                    | "еще"
                    | "же"
                    | "таки"
                    | "так"
                    | "это"
                    | "будет"
                    | "было"
                    | "стало"
                    | "идёт"
                    | "идет"
                    | "прошло"
                    | "верно"
                    | "ясно"
                    | "понятно"
                    | "готово"
                    | "возможно"
                    | "просто"
                    | "сложно"
                    | "правильно"
                    | "нормально"
                    | "отлично"
                    | "больше"
                    | "меньше"
                    | "чаще"
                    | "реже"
                    | "сильнее"
                    | "дальше"
                    | "ближе"
                    | "выше"
                    | "ниже"
                    | "лучше"
                    | "хуже"
            ) || next.ends_with("но")
                || next.ends_with("ло")
                || next.ends_with("то")
                || next.ends_with("во")
            {
                Some("вс+ё")
            } else {
                None
            }
        }
        _ => None,
    }
}

fn peek_next_cyrillic_word(chars: &[char], mut i: usize) -> String {
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    let start = i;
    while i < chars.len() && (is_cyrillic_or_plus(chars[i]) || chars[i] == '.') {
        i += 1;
    }
    chars[start..i].iter().collect::<String>().to_lowercase()
}

/// Peeks past whitespace, digits, commas, and closing parentheses to find the head noun after a number list
/// (e.g. `20, 3000) слушателями` -> `слушателями`).
fn peek_next_cyrillic_noun(chars: &[char], mut i: usize) -> String {
    while i < chars.len() && (chars[i].is_whitespace() || chars[i].is_ascii_digit() || matches!(chars[i], ',' | ')' | '(')) {
        i += 1;
    }
    let start = i;
    while i < chars.len() && is_cyrillic_or_plus(chars[i]) {
        i += 1;
    }
    chars[start..i].iter().collect::<String>().to_lowercase()
}

#[derive(Clone, Copy)]
enum OrdForm {
    NomM,  // -ый/-ой/-ий (первый, второй, третий)
    NomF,  // -ая/-ья
    NomN,  // -ое/-ье
    Gen,   // -ого/-его (первого, третьего)
    Dat,   // -ому/-ему
    Prep,  // -ом/-ем (четырнадцатом)
    PlGen, // -ых/-их (двадцатых)
}

/// Expands a number using surrounding Russian context (years, dates, hyphenated ordinals, prepositions, feminine nouns).
/// Returns `(expanded_words, consume_trailing_g_dot)`.
fn number_in_context(n: u64, prev: &str, suffix: &str, next: &str, next_noun: &str) -> (String, bool) {
    // 1. Explicit hyphenated ordinal suffix (`5-й`, `5-го`, `5-м`, `5-му`, `5-я`, `5-е`, `20-х`).
    if !suffix.is_empty() {
        let form = match suffix {
            "го" | "ого" | "его" => Some(OrdForm::Gen),
            "му" | "ому" | "ему" => Some(OrdForm::Dat),
            "м" | "ом" | "ем" => Some(OrdForm::Prep),
            "я" | "ая" | "ья" => Some(OrdForm::NomF),
            "е" | "ое" | "ье" => Some(OrdForm::NomN),
            "х" | "ых" | "их" => Some(OrdForm::PlGen),
            "й" | "ый" | "ой" | "ий" => Some(OrdForm::NomM),
            _ => None,
        };
        if let Some(f) = form {
            return (ordinal_to_russian(n, f, false), false);
        }
    }

    // 2. Date: `1..=31` followed by a Russian month in genitive (`25 марта` -> `двадцать пятого`).
    if (1..=31).contains(&n)
        && matches!(
            next.trim_end_matches('.'),
            "января"
                | "февраля"
                | "марта"
                | "апреля"
                | "мая"
                | "июня"
                | "июля"
                | "августа"
                | "сентября"
                | "октября"
                | "ноября"
                | "декабря"
        )
    {
        return (ordinal_to_russian(n, OrdForm::Gen, false), false);
    }

    // 3. Year: `1000..=2100` followed by `год*` / `г.` / `гг.` or preceded by year prepositions.
    let next_clean = next.trim_end_matches('.');
    let is_year_word = matches!(next_clean, "год" | "года" | "году" | "годом" | "годе" | "годах" | "годов" | "г" | "гг");
    if (1000..=2100).contains(&n) && (is_year_word || matches!(prev, "в" | "во" | "с" | "до" | "к" | "после" | "около")) {
        let (form, g_expand) = match next_clean {
            "года" | "годов" => (OrdForm::Gen, None),
            "году" | "годе" => (if prev == "к" { OrdForm::Dat } else { OrdForm::Prep }, None),
            "годах" => (OrdForm::Prep, None),
            "год" => (OrdForm::NomM, None),
            "г" | "гг" => match prev {
                "с" | "от" | "до" | "после" | "около" => (OrdForm::Gen, Some("года")),
                "к" => (OrdForm::Dat, Some("году")),
                _ => (OrdForm::Prep, Some(if next_clean == "гг" { "годах" } else { "году" })),
            },
            _ => match prev {
                "с" | "от" | "до" | "после" | "около" => (OrdForm::Gen, None),
                "к" => (OrdForm::Dat, None),
                _ => (OrdForm::Prep, None),
            },
        };
        let mut s = ordinal_to_russian(n, form, true);
        if let Some(g_word) = g_expand {
            s.push(' ');
            s.push_str(g_word);
            return (s, true);
        }
        return (s, false);
    }

    // 4a. Instrumental cardinal before instrumental plural noun (`с двумя (тремя, 20, 3000) слушателями`)
    //     or after instrumental prepositions (`между`, `над`, `под`, `перед`).
    if (next_noun.ends_with("ами") || next_noun.ends_with("ями") || matches!(prev, "между" | "над" | "под" | "перед"))
        && let Some(inst) = cardinal_instrumental(n)
    {
        return (inst, false);
    }

    // 4b. Genitive cardinal after common prepositions (`из 10`, `до 5`, `лет с 20`, `около 100`, `более 20`).
    if matches!(prev, "из" | "от" | "до" | "без" | "около" | "более" | "менее" | "свыше" | "после" | "с" | "со")
        && let Some(genitive) = cardinal_genitive(n)
    {
        return (genitive, false);
    }

    // 5. Feminine `одна`/`две` before common feminine nouns.
    if n <= 999 && matches!(n % 10, 1 | 2) && !matches!(n % 100, 11 | 12) && is_common_feminine(next_clean) {
        let mut parts = Vec::new();
        push_triplet(n as usize, true, &mut parts);
        return (parts.join(" "), false);
    }

    (number_to_russian(n), false)
}

fn is_common_feminine(word: &str) -> bool {
    matches!(
        word,
        "тысяча"
            | "тысячи"
            | "книга"
            | "книги"
            | "страница"
            | "страницы"
            | "неделя"
            | "недели"
            | "минута"
            | "минуты"
            | "секунда"
            | "секунды"
            | "часть"
            | "части"
            | "глава"
            | "главы"
            | "рука"
            | "руки"
            | "сторона"
            | "стороны"
            | "война"
            | "войны"
            | "армия"
            | "армии"
            | "дивизия"
            | "дивизии"
            | "рота"
            | "роты"
            | "строка"
            | "строки"
    )
}

fn ordinal_to_russian(n: u64, form: OrdForm, year_style: bool) -> String {
    if n == 0 {
        return match form {
            OrdForm::NomM => "нулевой",
            OrdForm::NomF => "нулевая",
            OrdForm::NomN => "нулевое",
            OrdForm::Gen => "нулевого",
            OrdForm::Dat => "нулевому",
            OrdForm::Prep => "нулевом",
            OrdForm::PlGen => "нулевых",
        }
        .to_owned();
    }
    let mut parts: Vec<String> = Vec::new();
    let thousands = (n / 1000) as usize;
    let rest = (n % 1000) as usize;

    if thousands > 0 {
        if rest == 0 {
            let prefix = thousand_ord_prefix(thousands);
            return format!("{prefix}{}", inflect_ord_stem("тысячн", false, form));
        }
        if year_style && thousands == 1 {
            parts.push("тысяча".to_owned());
        } else {
            let mut p = Vec::new();
            push_triplet(thousands, true, &mut p);
            for w in p {
                parts.push(w.to_owned());
            }
            let unit = match (thousands % 10, thousands % 100) {
                (1, h) if h != 11 => "тысяча",
                (2..=4, h) if !(12..=14).contains(&h) => "тысячи",
                _ => "тысяч",
            };
            parts.push(unit.to_owned());
        }
    }

    let h = rest / 100;
    let t = (rest % 100) / 10;
    let o = rest % 10;

    if h > 0 {
        if t == 0 && o == 0 {
            const H_ORD: [&str; 10] =
                ["", "сот", "двухсот", "трёхсот", "четырёхсот", "пятисот", "шестисот", "семисот", "восьмисот", "девятисот"];
            parts.push(inflect_ord_stem(H_ORD[h], false, form));
            return parts.join(" ");
        }
        const HUNDREDS: [&str; 10] =
            ["", "сто", "двести", "триста", "четыреста", "пятьсот", "шестьсот", "семьсот", "восемьсот", "девятьсот"];
        parts.push(HUNDREDS[h].to_owned());
    }

    if t == 1 {
        const TEENS_ORD: [&str; 10] = [
            "десят",
            "одиннадцат",
            "двенадцат",
            "тринадцат",
            "четырнадцат",
            "пятнадцат",
            "шестнадцат",
            "семнадцат",
            "восемнадцат",
            "девятнадцат",
        ];
        parts.push(inflect_ord_stem(TEENS_ORD[o], false, form));
    } else {
        if t > 1 {
            if o == 0 {
                const TENS_ORD: [&str; 10] =
                    ["", "", "двадцат", "тридцат", "сороков", "пятидесят", "шестидесят", "семидесят", "восьмидесят", "девяност"];
                parts.push(inflect_ord_stem(TENS_ORD[t], t == 4, form));
                return parts.join(" ");
            }
            const TENS: [&str; 10] =
                ["", "", "двадцать", "тридцать", "сорок", "пятьдесят", "шестьдесят", "семьдесят", "восемьдесят", "девяносто"];
            parts.push(TENS[t].to_owned());
        }
        if o > 0 {
            if o == 3 {
                let w = match form {
                    OrdForm::NomM => "третий",
                    OrdForm::NomF => "третья",
                    OrdForm::NomN => "третье",
                    OrdForm::Gen => "третьего",
                    OrdForm::Dat => "третьему",
                    OrdForm::Prep => "третьем",
                    OrdForm::PlGen => "третьих",
                };
                parts.push(w.to_owned());
            } else {
                const ONES_ORD: [&str; 10] = ["", "перв", "втор", "", "четвёрт", "пят", "шест", "седьм", "восьм", "девят"];
                let stressed_end = matches!(o, 2 | 6 | 7 | 8);
                parts.push(inflect_ord_stem(ONES_ORD[o], stressed_end, form));
            }
        }
    }
    parts.join(" ")
}

fn inflect_ord_stem(stem: &str, stressed_end: bool, form: OrdForm) -> String {
    let end = match form {
        OrdForm::NomM => {
            if stressed_end {
                "ой"
            } else {
                "ый"
            }
        }
        OrdForm::NomF => "ая",
        OrdForm::NomN => "ое",
        OrdForm::Gen => "ого",
        OrdForm::Dat => "ому",
        OrdForm::Prep => "ом",
        OrdForm::PlGen => "ых",
    };
    format!("{stem}{end}")
}

fn cardinal_instrumental(n: u64) -> Option<String> {
    let exact = match n {
        0 => "нулём",
        1 => "одним",
        2 => "двумя",
        3 => "тремя",
        4 => "четырьмя",
        5 => "пятью",
        6 => "шестью",
        7 => "семью",
        8 => "восемью",
        9 => "девятью",
        10 => "десятью",
        11 => "одиннадцатью",
        12 => "двенадцатью",
        13 => "тринадцатью",
        14 => "четырнадцатью",
        15 => "пятнадцатью",
        16 => "шестнадцатью",
        17 => "семнадцатью",
        18 => "восемнадцатью",
        19 => "девятнадцатью",
        20 => "двадцатью",
        30 => "тридцатью",
        40 => "сорока",
        50 => "пятьюдесятью",
        60 => "шестьюдесятью",
        70 => "семьюдесятью",
        80 => "восемьюдесятью",
        90 => "девяноста",
        100 => "ста",
        200 => "двумястами",
        300 => "тремястами",
        400 => "четырьмястами",
        500 => "пятьюстами",
        1000 => "тысячей",
        _ => {
            if n.is_multiple_of(1000) && (2..=20).contains(&(n / 1000)) {
                let k = cardinal_instrumental(n / 1000)?;
                return Some(format!("{k} тысячами"));
            }
            return None;
        }
    };
    Some(exact.to_owned())
}

fn cardinal_genitive(n: u64) -> Option<String> {
    let exact = match n {
        0 => "нуля",
        1 => "одного",
        2 => "двух",
        3 => "трёх",
        4 => "четырёх",
        5 => "пяти",
        6 => "шести",
        7 => "семи",
        8 => "восьми",
        9 => "девяти",
        10 => "десяти",
        11 => "одиннадцати",
        12 => "двенадцати",
        13 => "тринадцати",
        14 => "четырнадцати",
        15 => "пятнадцати",
        16 => "шестнадцати",
        17 => "семнадцати",
        18 => "восемнадцати",
        19 => "девятнадцати",
        20 => "двадцати",
        30 => "тридцати",
        40 => "сорока",
        50 => "пятидесяти",
        60 => "шестидесяти",
        70 => "семидесяти",
        80 => "восьмидесяти",
        90 => "девяноста",
        100 => "ста",
        200 => "двухсот",
        300 => "трёхсот",
        400 => "четырёхсот",
        500 => "пятисот",
        1000 => "тысячи",
        _ => return None,
    };
    Some(exact.to_owned())
}

fn thousand_ord_prefix(thousands: usize) -> String {
    let exact = match thousands {
        1 => "",
        2 => "двух",
        3 => "трёх",
        4 => "четырёх",
        5 => "пяти",
        6 => "шести",
        7 => "семи",
        8 => "восьми",
        9 => "девяти",
        10 => "десяти",
        _ => {
            if let Some(g) = cardinal_genitive(thousands as u64) {
                return g;
            }
            let mut p = Vec::new();
            push_triplet(thousands, true, &mut p);
            return p.join("");
        }
    };
    exact.to_owned()
}

/// Transliterates ASCII Latin words inside Russian text into Cyrillic phonetics so Silero does not emit raw `'h'` noise.
fn transliterate_latin_to_ru(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    match lower.as_str() {
        "the" => return "зе".to_owned(),
        "of" => return "оф".to_owned(),
        "and" => return "энд".to_owned(),
        "in" => return "ин".to_owned(),
        "to" => return "ту".to_owned(),
        "for" => return "фор".to_owned(),
        "with" => return "виз".to_owned(),
        "new" => return "нью".to_owned(),
        "york" => return "йорк".to_owned(),
        "moth" => return "мот".to_owned(),
        _ => {}
    }
    let bytes = lower.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len * 2);
    let mut i = 0usize;
    while i < len {
        if i + 1 < len {
            let dig = match (bytes[i], bytes[i + 1]) {
                (b's', b'h') => Some("ш"),
                (b'c', b'h') => Some("ч"),
                (b't', b'h') => Some("т"),
                (b'p', b'h') => Some("ф"),
                (b'c', b'k') => Some("к"),
                (b'e', b'e') | (b'e', b'a') => Some("и"),
                (b'o', b'o') => Some("у"),
                (b'q', b'u') => Some("кв"),
                (b'k', b'h') => Some("х"),
                (b'z', b'h') => Some("ж"),
                (b't', b's') => Some("ц"),
                (b'y', b'a') => Some("я"),
                (b'y', b'u') => Some("ю"),
                (b'y', b'o') => Some("ё"),
                (b'y', b'e') => Some("е"),
                _ => None,
            };
            if let Some(s) = dig {
                out.push_str(s);
                i += 2;
                continue;
            }
        }
        let b = bytes[i];
        // Drop silent trailing `e` on longer words (e.g. "time", "house").
        if b == b'e' && i + 1 == len && len > 3 {
            i += 1;
            continue;
        }
        let mapped = match b {
            b'a' => "а",
            b'b' => "б",
            b'c' => {
                if bytes.get(i + 1).is_some_and(|n| matches!(n, b'e' | b'i' | b'y')) {
                    "с"
                } else {
                    "к"
                }
            }
            b'd' => "д",
            b'e' => "е",
            b'f' => "ф",
            b'g' => "г",
            b'h' => "х",
            b'i' => "и",
            b'j' => "дж",
            b'k' => "к",
            b'l' => "л",
            b'm' => "м",
            b'n' => "н",
            b'o' => "о",
            b'p' => "п",
            b'q' => "к",
            b'r' => "р",
            b's' => "с",
            b't' => "т",
            b'u' => "у",
            b'v' => "в",
            b'w' => "в",
            b'x' => "кс",
            b'y' => "и",
            b'z' => "з",
            _ => "",
        };
        out.push_str(mapped);
        i += 1;
    }
    out
}
