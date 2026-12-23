//! The Android app's `RussianNumbersTest`, then what only this port does.

use super::{cardinal, expand};

#[test]
fn cardinals() {
    assert_eq!(cardinal(0), "ноль");
    assert_eq!(cardinal(40), "сорок");
    assert_eq!(cardinal(1891), "тысяча восемьсот девяносто один");
    assert_eq!(cardinal(250_000), "двести пятьдесят тысяч");
    assert_eq!(cardinal(21_012), "двадцать одна тысяча двенадцать");
    assert_eq!(cardinal(3_002_000), "три миллиона две тысячи");
}

#[test]
fn years_agree_with_noun_and_preposition() {
    assert_eq!(expand("родился в 1891 году"), "родился в тысяча восемьсот девяносто первом году");
    assert_eq!(expand("весной 1891 года"), "весной тысяча восемьсот девяносто первого года");
    assert_eq!(expand("к 1900 году"), "к тысяча девятисотому году");
    assert_eq!(expand("в 2000 году"), "в двухтысячном году");
    assert_eq!(expand("в 2005 году"), "в две тысячи пятом году");
    assert_eq!(expand("в 1812 г."), "в тысяча восемьсот двенадцатом году");
    assert_eq!(expand("осень 1812 г."), "осень тысяча восемьсот двенадцатого года");
    assert_eq!(expand("1941 год"), "тысяча девятьсот сорок первый год");
    assert_eq!(expand("в 1990-х годах"), "в тысяча девятьсот девяностых годах");
}

#[test]
fn year_ranges() {
    assert_eq!(expand("(1775–1847)"), "(тысяча семьсот семьдесят пятый – тысяча восемьсот сорок седьмой)");
    assert_eq!(expand("в 1941–1945 гг."), "в тысяча девятьсот сорок первом – тысяча девятьсот сорок пятом годах");
    assert_eq!(expand("1000–2000 рублей"), "тысяча – две тысячи рублей");
}

#[test]
fn centuries() {
    assert_eq!(expand("в начале XIX века"), "в начале девятнадцатого века");
    assert_eq!(expand("в XX веке"), "в двадцатом веке");
    assert_eq!(expand("в XX в."), "в двадцатом веке");
    assert_eq!(expand("XVIII–XIX вв."), "восемнадцатого – девятнадцатого веков");
    assert_eq!(expand("XXI век"), "двадцать первый век");
}

#[test]
fn ordinals_by_suffix() {
    assert_eq!(expand("5-й подъезд"), "пятый подъезд");
    assert_eq!(expand("до 20-го числа"), "до двадцатого числа");
    assert_eq!(expand("1990-е"), "тысяча девятьсот девяностые");
    assert_eq!(expand("3-я глава"), "третья глава");
}

#[test]
fn plain_numbers_and_percents() {
    assert_eq!(expand("250 тысяч человек"), "двести пятьдесят тысяч человек");
    assert_eq!(expand("250 000 человек"), "двести пятьдесят тысяч человек");
    assert_eq!(expand("40 романов"), "сорок романов");
    assert_eq!(expand("50%"), "пятьдесят процентов");
    assert_eq!(expand("22 %"), "двадцать два процента");
    assert_eq!(expand("5кг"), "пять кг");
}

#[test]
fn roman_standalone() {
    assert_eq!(expand("Глава IV"), "Глава четыре");
    assert_eq!(expand("MIX"), "MIX");
}

#[test]
fn a_number_too_long_for_words_is_read_by_digits() {
    let digits = "один два три четыре пять шесть семь восемь девять ноль один два три";
    assert_eq!(expand("1234567890123"), digits);
    assert_eq!(expand("1234567890123-й"), format!("{digits}-й"));
    assert_eq!(expand("1234567890123%"), format!("{digits}%"));
    assert_eq!(expand(&"9".repeat(40)).split(' ').count(), 40);
}

#[test]
fn groups_of_thousands_end_at_a_wrong_group() {
    assert_eq!(expand("1\u{A0}000\u{A0}000 лет"), "миллион лет");
    assert_eq!(expand("1\u{A0}000\u{A0}00"), "тысяча\u{A0}ноль");
}

#[test]
fn a_wrong_roman_number_stays() {
    for text in ["IIX", "в IIX веке", "CMD", "VX", "IIII"] {
        assert_eq!(expand(text), text);
    }
    assert_eq!(expand("XLIX глава"), "сорок девять глава");
}

#[test]
fn a_noun_after_a_range_means_years() {
    assert_eq!(expand("3000–4000 гг."), "трёхтысячного – четырёхтысячного годов");
    assert_eq!(expand("1200–1100 гг. до н. э."), "тысяча двухсотого – тысяча сотого годов до н. э.");
    assert_eq!(expand("в 1200–1100 годах"), "в тысяча двухсотом – тысяча сотом годах");
}

#[test]
fn a_few_grams_are_not_a_year() {
    assert_eq!(expand("5 г."), "пять г.");
}
