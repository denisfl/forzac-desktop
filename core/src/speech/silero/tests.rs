//! The Android app's `SileroTextTest`. The voice's files are not in the repository (CC BY-NC-SA 4.0): the tests against
//! Python's references need `FORZAC_SILERO`, a folder with the voice's `vocab.txt` and `*.tsv` and with
//! `reference/reference.json` (the Android repository's `tools/silero/export.py` writes them), and are skipped without
//! it. The others use small dictionaries written here.

use std::path::PathBuf;

use super::stress::{Stress, clean};
use super::*;

/// Networks that remember what they were asked and answer from a list.
#[derive(Default)]
struct Fake {
    logits: Vec<f32>,
    /// For a word, the stressed vowel and the "е" said as "ё" (from 1; 0 for none).
    stresses: Vec<(&'static str, usize, usize)>,
    ids: Vec<Vec<i64>>,
    starts: Vec<i64>,
    ends: Vec<i64>,
    words: Vec<String>,
}

fn sure(at: usize) -> Vec<f32> {
    (0..20).map(|i| if i == at { 20.0 } else { 0.0 }).collect()
}

impl Networks for Fake {
    fn homographs(&mut self, ids: &[Vec<i64>], starts: &[i64], ends: &[i64]) -> Result<Vec<f32>, String> {
        (self.ids, self.starts, self.ends) = (ids.to_vec(), starts.to_vec(), ends.to_vec());
        Ok(self.logits.clone())
    }

    fn stresses(&mut self, words: &[String]) -> Result<Vec<Logits>, String> {
        self.words = words.to_vec();
        let answer =
            |w: &String| self.stresses.iter().find(|s| s.0 == w).map_or((vec![0.0; 20], vec![0.0; 20]), |s| (sure(s.1), sure(s.2)));
        Ok(words.iter().map(answer).collect())
    }
}

const VOCAB: &str = "[PAD]\n[UNK]\n[CLS]\n[SEP]\n[HOMO]\n[/HOMO]\nзамок\nСтар\n##ый\n.\nна\n,\n##ок\nзам\nЗакрой\n";

fn small() -> Stress {
    let homographs = "замок\tз+амок\tзам+ок\nвсе\tвс+е\tвс+ё\n";
    let phrases = "замок\tзам+ок\tна [HOMO] замок [/HOMO]\n";
    let exceptions = "алена\t2\t2\nгомер\t3\t-1\n";
    Stress::parse(VOCAB, homographs, phrases, exceptions).unwrap()
}

#[test]
fn classify() {
    use Type::*;
    assert_eq!(classify_text("Кто это там стучит?"), [WhQuestion]);
    assert_eq!(classify_text("Ты придёшь завтра?"), [GeneralQuestion]);
    assert_eq!(classify_text("Чай или кофе?"), [AlternativeQuestion]);
    assert_eq!(classify_text("Хорошая погода, не правда ли?"), [TagQuestion]);
    assert_eq!(classify_text("Какая ночь! Он вышел."), [Exclamation, Statement]);
}

#[test]
fn classify_in_quotes_and_with_more_marks() {
    use Type::*;
    assert_eq!(classify_text("«Ну и когда?»"), [WhQuestion]);
    assert_eq!(classify_text("Неужели это правда?!"), [TagQuestion]);
    assert_eq!(classify_text("Придёшь, а?.."), [TagQuestion]);
    assert_eq!(classify_text("Да?"), [GeneralQuestion]);
    assert_eq!(classify_text("Валили лес?"), [GeneralQuestion], "«или» inside a word");
    assert_eq!(classify_text(" "), [Statement]);
}

#[test]
fn nothing_to_read() {
    assert_eq!(prepare("1891"), None);
    assert_eq!(prepare("* * *"), None);
}

#[test]
fn prepared_text_has_only_the_models_symbols() {
    assert_eq!(prepare(" «Да» — сказал\nон,\nкто‑то. [1]").as_deref(), Some("да – сказал. он, кто-то."));
}

#[test]
fn symbols_and_types_of_two_sentences() {
    assert_eq!(ids("а в?"), [2, 11, 46, 13, 10, 1]);
    // The space after a sentence belongs to it.
    assert_eq!(type_ids("+а! б.", "А! Б."), [5, 5, 5, 5, 5, 0, 0, 0]);
    // The original has one sentence, the stressed text two: the types come from the stressed one.
    assert_eq!(type_ids("+а! б.", "А!» Б."), [5, 5, 5, 5, 5, 0, 0, 0]);
}

#[test]
fn a_homograph_by_the_network() {
    let mut nets = Fake { logits: vec![-1.0, 1.0], ..Fake::default() };
    let text = "старый замок. закрой замок, замокни";
    assert_eq!(small().homographs(text, &mut nets).unwrap(), "старый з+амок. закрой зам+ок, замокни");
    // [CLS] Старый [HOMO] замок [/HOMO] . закрой замок , замокни . [SEP]; the shorter one is padded.
    assert_eq!(nets.ids[0], [2, 7, 8, 4, 6, 5, 9, 1, 6, 11, 1, 9, 3]);
    assert_eq!(nets.ids[1].len(), nets.ids[0].len());
    assert_eq!((nets.starts, nets.ends), (vec![3, 6], vec![5, 8]));
}

#[test]
fn an_undecided_network_takes_the_first_variant() {
    let mut nets = Fake { logits: vec![0.0], ..Fake::default() };
    assert_eq!(small().homographs("все", &mut nets).unwrap(), "вс+е");
}

#[test]
fn a_phrase_decides_without_the_network() {
    let mut nets = Fake::default();
    assert_eq!(small().homographs("закрой на замок", &mut nets).unwrap(), "закрой на зам+ок");
    assert!(nets.ids.is_empty());
    // "на" is the end of another word: not the phrase.
    nets.logits = vec![-1.0];
    assert_eq!(small().homographs("стена замок", &mut nets).unwrap(), "стена з+амок");
}

#[test]
fn a_homographs_context_is_cleaned() {
    assert_eq!(clean("– так:он -- «сказал»  ,, что?! ", true), "Такон - сказал, что? !");
    assert_eq!(clean(", и – ушёл", false), ", и ушёл.");
    assert_eq!(clean("…", true), "");
}

#[test]
fn stresses_by_the_network() {
    let mut nets = Fake { stresses: vec![("пришел", 1, 1), ("кто", 0, 0), ("потом", 1, 0)], ..Fake::default() };
    let stress = small();
    assert_eq!(stress.accentuate("кто-то пришел, потом ушла – в лес.", &mut nets).unwrap(), "кт+о-то приш+ёл, пот+ом ушла – в л+ес.");
    assert_eq!(nets.words[..4], ["кто", "то", "", "пришел"]);
    assert_eq!(stress.accentuate("ёлка", &mut nets).unwrap(), "+ёлка");
    assert_eq!(stress.accentuate("вс+ё з+амок", &mut nets).unwrap(), "вс+ё з+амок");
}

#[test]
fn stresses_by_the_exceptions() {
    assert_eq!(small().accentuate("гомер алена", &mut Fake::default()).unwrap(), "гом+ер ал+ёна");
    assert_eq!(small().accentuate("…гомер –алена", &mut Fake::default()).unwrap(), "…гом+ер –ал+ёна", "a mark glued before the word");
}

#[test]
fn a_sentence_with_a_number_to_the_networks_input() {
    let front = FrontEnd { stress: small() };
    let mut nets = Fake { stresses: vec![("сорок", 0, 0), ("лет", 0, 0)], ..Fake::default() };
    let input = front.input("40\u{A0}лет!", &mut nets).unwrap().unwrap();
    assert_eq!(input.ids, ids("с+орок л+ет!"));
    assert_eq!(input.type_ids, vec![5; 14]);
    assert!(front.input("* * *", &mut nets).unwrap().is_none());
}

#[test]
fn a_damaged_dictionary_is_an_error() {
    assert!(Stress::parse("[PAD]\n", "", "", "").is_err());
    assert!(Stress::parse(VOCAB, "замок\tз+амок\n", "", "").is_err());
    assert!(Stress::parse(VOCAB, "", "", "гомер\tx\t-1\n").is_err());
}

// Against the references.

/// As much JSON as `reference.json` has.
#[derive(Debug, Clone)]
enum Json {
    Number(f64),
    String(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    fn parse(s: &mut &str) -> Json {
        fn next(s: &mut &str) -> char {
            *s = s.trim_start();
            s.chars().next().unwrap()
        }
        match next(s) {
            open @ ('[' | '{') => {
                let (mut list, mut object) = (Vec::new(), Vec::new());
                *s = &s[1..];
                while !matches!(next(s), ']' | '}') {
                    let value = Json::parse(s);
                    if open == '{' {
                        assert_eq!(next(s), ':');
                        *s = &s[1..];
                        object.push((value.str().to_string(), Json::parse(s)));
                    } else {
                        list.push(value);
                    }
                    if next(s) == ',' {
                        *s = &s[1..];
                    }
                }
                *s = &s[1..];
                if open == '{' { Json::Object(object) } else { Json::List(list) }
            }
            '"' => {
                let end = s[1..].find('"').unwrap() + 1;
                let value = &s[1..end];
                assert!(!value.contains('\\'), "escapes are not read here: {value}");
                *s = &s[end + 1..];
                Json::String(value.to_string())
            }
            _ => {
                let end = s.find([',', ']', '}', '\n']).unwrap();
                let value = s[..end].trim().parse().unwrap();
                *s = &s[end..];
                Json::Number(value)
            }
        }
    }

    fn get(&self, key: &str) -> &Json {
        let Json::Object(fields) = self else { panic!("not an object") };
        &fields.iter().find(|f| f.0 == key).unwrap().1
    }

    fn str(&self) -> &str {
        let Json::String(s) = self else { panic!("not a string") };
        s
    }

    fn list(&self) -> &[Json] {
        let Json::List(l) = self else { panic!("not a list") };
        l
    }

    fn ints(&self) -> Vec<i64> {
        self.list().iter().map(|n| if let Json::Number(n) = n { *n as i64 } else { panic!("not a number") }).collect()
    }
}

/// The voice's folder and its 30 references.
fn references() -> Option<(PathBuf, Vec<Json>)> {
    let Some(dir) = std::env::var_os("FORZAC_SILERO").map(PathBuf::from) else {
        eprintln!("FORZAC_SILERO is not set: skipped");
        return None;
    };
    let json = std::fs::read_to_string(dir.join("reference/reference.json")).expect("no reference/reference.json in FORZAC_SILERO");
    let refs = Json::parse(&mut json.as_str()).list().to_vec();
    assert_eq!(refs.len(), 30);
    Some((dir, refs))
}

/// The references do not hold the networks' answers, so this stands in for them: it answers what the reference text
/// needs. It checks everything around the networks, not the networks.
struct FromReference<'a> {
    reference: &'a Json,
    /// The second variant of each homograph, in order.
    second: &'a dyn Fn(&str) -> String,
    asked: Vec<Vec<i64>>,
}

/// Runs of letters, with their stress marks.
fn words(text: &str) -> Vec<&str> {
    text.split(|c| !matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё' | '+')).filter(|w| !w.is_empty()).collect()
}

impl Networks for FromReference<'_> {
    fn homographs(&mut self, ids: &[Vec<i64>], starts: &[i64], ends: &[i64]) -> Result<Vec<f32>, String> {
        for (ids, (start, end)) in ids.iter().zip(starts.iter().zip(ends)) {
            assert_eq!((ids[*start as usize], ids[*end as usize]), (83828, 83829), "[HOMO] and [/HOMO]");
            self.asked.push(ids[..=ids.iter().rposition(|&id| id != 0).unwrap()].to_vec());
        }
        let expected = words(self.reference.get("homo").str());
        let answer = |input: &Json| {
            let (before, rest) = input.get("text").str().split_once("[HOMO] ").unwrap();
            let word = rest.split_once(" [/HOMO]").unwrap().0;
            if expected[words(before).len()] == (self.second)(word) { 5.0 } else { -5.0 }
        };
        Ok(self.reference.get("homo_inputs").list().iter().map(answer).collect())
    }

    fn stresses(&mut self, asked: &[String]) -> Result<Vec<Logits>, String> {
        let mut expected = words(self.reference.get("stressed").str()).into_iter();
        let answer = |word: &String| {
            let Some(expected) = (!word.is_empty()).then(|| expected.next().unwrap()) else { return (vec![0.0; 20], vec![0.0; 20]) };
            let vowels = |s: &str| s.chars().filter(|c| "аоуыэиеяёю".contains(*c)).count();
            let stress = expected.split_once('+').map_or(vec![0.0; 20], |(before, _)| sure(vowels(before)));
            let plain = expected.replace('+', "");
            let yo = word.chars().zip(plain.chars()).filter(|(c, _)| *c == 'е').position(|(_, e)| e == 'ё');
            (stress, sure(yo.map_or(0, |i| i + 1)))
        };
        Ok(asked.iter().map(answer).collect())
    }
}

#[test]
fn references_before_the_networks() {
    let Some((dir, refs)) = references() else { return };
    let front = FrontEnd::load(&dir).unwrap();
    for r in &refs {
        let text = r.get("text").str();
        assert_eq!(prepare(text).as_deref(), Some(r.get("prepared").str()));
        for input in r.get("homo_inputs").list() {
            assert_eq!(front.stress.tokens(input.get("text").str()), input.get("ids").ints(), "{text}");
        }
    }
}

#[test]
fn references_after_the_networks() {
    let Some((_, refs)) = references() else { return };
    for r in &refs {
        let (text, stressed) = (r.get("text").str(), r.get("stressed").str());
        assert_eq!(ids(stressed), r.get("ids").ints(), "{text}");
        assert_eq!(type_ids(stressed, text), r.get("type_ids").ints(), "{text}");
    }
}

#[test]
fn references_around_the_networks() {
    let Some((dir, refs)) = references() else { return };
    let front = FrontEnd::load(&dir).unwrap();
    let dictionary = std::fs::read_to_string(dir.join("homodict.tsv")).unwrap();
    let second = |word: &str| {
        let line = dictionary.lines().find(|l| l.split('\t').next() == Some(word)).unwrap();
        line.split('\t').skip(1).max().unwrap().to_string()
    };
    for r in &refs {
        let text = r.get("text").str();
        let mut nets = FromReference { reference: r, second: &second, asked: Vec::new() };
        let homo = front.stress.homographs(r.get("prepared").str(), &mut nets).unwrap();
        assert_eq!(homo, r.get("homo").str());
        assert_eq!(nets.asked, r.get("homo_inputs").list().iter().map(|i| i.get("ids").ints()).collect::<Vec<_>>(), "{text}");
        assert_eq!(front.stress.accentuate(&homo, &mut nets).unwrap(), r.get("stressed").str());
        let input = front.input(text, &mut nets).unwrap().unwrap();
        assert_eq!((input.ids, input.type_ids), (r.get("ids").ints(), r.get("type_ids").ints()), "{text}");
    }
}
