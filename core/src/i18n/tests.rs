use super::*;

#[test]
fn the_language_is_the_first_preferred_one_forzac_has() {
    assert_eq!(Language::from_locales(["ru_RU.UTF-8", "en_US"]), Language::Russian);
    assert_eq!(Language::from_locales(["de-DE", "ru-RU", "en"]), Language::Russian);
    assert_eq!(Language::from_locales(["de", "en-GB", "ru"]), Language::English);
    assert_eq!(Language::from_locales(["C", "POSIX"]), Language::English);
    assert_eq!(Language::from_locales([]), Language::English);
}

#[test]
fn the_readers_choice_wins_over_the_systems_languages() {
    assert_eq!(Language::choose(Some("ru"), ["en_US.UTF-8"]), Language::Russian);
    assert_eq!(Language::choose(Some("en"), ["ru-RU", "en"]), Language::English);
    assert_eq!(Language::choose(Some(""), ["ru-RU"]), Language::Russian);
    assert_eq!(Language::choose(None, ["de", "ru"]), Language::Russian);
    assert_eq!(Language::choose(Some(Language::Russian.code()), []), Language::Russian);
}

#[test]
fn russian_words_and_plurals() {
    assert_eq!(tr_in(Language::Russian, "Highlights"), "Цитаты");
    assert_eq!(tr_in(Language::English, "Highlights"), "Highlights");
    assert_eq!(tr_in(Language::Russian, "Not in the catalogue"), "Not in the catalogue");
    let count = |n| count_in(Language::Russian, n, "{n} match", "{n} matches");
    assert_eq!(
        [count(1), count(3), count(5), count(11), count(21), count(22), count(112)],
        ["1 совпадение", "3 совпадения", "5 совпадений", "11 совпадений", "21 совпадение", "22 совпадения", "112 совпадений"]
    );
    assert_eq!(count_in(Language::English, 1, "{n} match", "{n} matches"), "1 match");
    assert_eq!(count_in(Language::English, 0, "{n} match", "{n} matches"), "0 matches");
    assert_eq!(
        fill(tr_in(Language::Russian, "Couldn't open “{name}”: {reason}"), &[("name", "a.zip"), ("reason", "x")]),
        "Не удалось открыть «a.zip»: x"
    );
}

/// The string literals `call(…)` is given in `source`: `tr("…")`, or the quoted arguments of `tr_count(n, "…", "…")`.
fn asked(source: &str, call: &str) -> Vec<String> {
    let mut out = Vec::new();
    let pattern = format!("{call}(");
    let mut from = 0;
    while let Some(i) = source[from..].find(&pattern).map(|i| from + i) {
        from = i + pattern.len();
        // Not the end of a longer name (`str(`, `test_tr(`).
        if source[..i].chars().last().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        // The literals among the arguments, up to the `)` that closes the call.
        let (mut literal, mut depth, mut chars) = (None::<String>, 0, source[from..].chars());
        while let Some(c) = chars.next() {
            match (&mut literal, c) {
                (Some(l), '\\') => match chars.next() {
                    Some('n') => l.push('\n'),
                    Some(other) => l.push(other),
                    None => {}
                },
                (Some(_), '"') => out.extend(literal.take()),
                (Some(l), c) => l.push(c),
                (None, '"') => literal = Some(String::new()),
                (None, '(') => depth += 1,
                (None, ')') if depth == 0 => break,
                (None, ')') => depth -= 1,
                _ => {}
            }
        }
    }
    out
}

#[test]
fn every_string_the_shells_ask_for_has_its_russian_and_none_is_left_over() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut asked_for: Vec<String> = asked_by_help().iter().map(|s| s.to_string()).collect();
    for (dir, ext, calls) in
        [("gtk/src", "rs", ["tr", "tr_count"]), ("core/src", "rs", ["tr", "tr_count"]), ("macos", "swift", ["tr", "trCount"])]
    {
        for path in files(&root.join(dir)) {
            if path.extension().is_some_and(|e| e == ext) && !path.to_string_lossy().contains("i18n") {
                let source = std::fs::read_to_string(&path).unwrap();
                asked_for.extend(asked(&source, calls[0]));
                // A count's English singular (its first literal) has no Russian of its own.
                asked_for.extend(asked(&source, calls[1]).chunks(2).filter_map(|pair| pair.last().cloned()));
            }
        }
    }
    let plural_ones: Vec<&str> = PLURALS.iter().map(|p| p.0).collect();
    let missing: Vec<&String> = asked_for.iter().filter(|s| russian(s).is_none() && !plural_ones.contains(&s.as_str())).collect();
    assert!(missing.is_empty(), "no Russian for {missing:?}");
    let unused: Vec<&str> =
        RUSSIAN.iter().map(|e| e.0).chain(plural_ones.iter().copied()).filter(|e| !asked_for.iter().any(|a| a == e)).collect();
    assert!(unused.is_empty(), "nobody asks for {unused:?}");
}

/// The files under `dir`, in its subdirectories too.
fn files(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() { out.extend(files(&path)) } else { out.push(path) }
    }
    out
}

#[test]
fn the_help_has_every_key_in_its_sections() {
    let linux = help(Platform::Linux);
    let mac = help(Platform::Mac);
    let titles: Vec<&str> = linux.sections.iter().map(|s| s.title).collect();
    // Reading aloud only where the build has it.
    assert_eq!(titles.contains(&"Read aloud"), cfg!(feature = "silero"));
    let others: Vec<&str> = titles.into_iter().filter(|t| *t != "Read aloud").collect();
    assert_eq!(others, ["Reading", "Moving", "Book", "Selection", "View", "Mouse", "Picture or table"]);
    let rows = |h: &Help| h.sections.iter().map(|s| s.rows.len()).sum::<usize>();
    // Share is the Mac's only.
    assert_eq!(rows(&mac), rows(&linux) + 1);
    assert!(mac.sections[3].rows.iter().any(|r| r.keys == "s" && r.meaning == "share"));
    assert!(linux.sections.iter().find(|s| s.title == "Mouse").unwrap().rows.iter().all(|r| r.keys.is_empty()));
    assert_eq!(linux.sections[0].rows[0].keys, "j l → ↓ Space PgDn");
    assert_eq!(mac.sections[2].rows[1].keys, "b ⌘D");
    assert_eq!(linux.support, "There could be an ad here. There isn’t, and there won’t be, so Forzac runs on your thanks 😀");
}

#[test]
fn the_help_text_for_the_mac() {
    let text = help_text(Platform::Mac);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[..3], ["Keys", "# Reading", "j l → ↓ Space PgDn\tnext page (in Scroll: a line)"]);
    assert!(lines.contains(&"\ta click on a picture or a table opens it"));
    assert_eq!(lines.last(), Some(&"There could be an ad here. There isn’t, and there won’t be, so Forzac runs on your thanks 😀"));
}

#[test]
fn the_library_help_has_its_sections_and_each_shells_keys() {
    let linux = library_help(Platform::Linux);
    let mac = library_help(Platform::Mac);
    let titles: Vec<&str> = linux.sections.iter().map(|s| s.title).collect();
    assert_eq!(titles, ["Books", "Reading stats", "Window"]);
    let keys = |h: &Help| h.sections.iter().flat_map(|s| s.rows.iter().map(|r| r.keys)).collect::<Vec<_>>();
    // The main menu is Linux's only; the share and the save are each one shell's.
    assert!(keys(&linux).contains(&"F10") && !keys(&mac).iter().any(|k| k.contains("F10")));
    assert!(linux.sections[1].rows.iter().any(|r| r.keys == "s" && r.meaning == "save the picture"));
    assert!(mac.sections[1].rows.iter().any(|r| r.keys == "s" && r.meaning == "share"));
    assert!(keys(&mac).contains(&"⌘1 ⌘2") && keys(&linux).contains(&"Ctrl+1 Ctrl+2"));
    assert_eq!(linux.support, help(Platform::Linux).support);
    let text = library_help_text(Platform::Linux);
    assert_eq!(text.lines().take(2).collect::<Vec<_>>(), ["Keys", "# Books"]);
}
