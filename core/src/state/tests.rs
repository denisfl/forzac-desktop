use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::model::{Chapter, Kind, StyledText};

/// A fresh directory for one test's state file.
fn dir() -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("forzac-state-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn book(id: &str, chapters: &[usize]) -> Book {
    let paragraph = Block::Paragraph { text: StyledText { text: "0123456789".into(), styles: vec![] }, kind: Kind::Body };
    Book {
        id: id.into(),
        title: format!("Book\t{id}"),
        authors: vec!["A. Author".into(), "B. Author".into()],
        chapters: chapters.iter().map(|&n| Chapter { title: None, blocks: vec![paragraph.clone(); n] }).collect(),
        ..Book::default()
    }
}

fn at(chapter: usize, block: usize, offset: usize) -> Locator {
    Locator { chapter, block, offset }
}

#[test]
fn positions_and_settings_survive_a_restart() {
    let file = dir().join("state");
    let b = book("aaaa", &[4, 4]);
    let mut store = Store::open(&file);
    assert_eq!(store.position(&b, Path::new("/books/a.fb2")), None);
    store.save_position(&b, Path::new("/books/a.fb2"), at(1, 2, 5), false).unwrap();
    store.set_setting("theme", "Dark").unwrap();

    let store = Store::open(&file);
    assert_eq!(store.position(&b, Path::new("/books/a.fb2")), Some(at(1, 2, 5)));
    assert_eq!(store.setting("theme"), Some("Dark"));
    let entry = &store.saved.books[0];
    assert_eq!((entry.title.as_str(), entry.authors.as_str()), ("Book\taaaa", "A. Author, B. Author"), "tabs survive escaping");
    assert!((entry.progress - 0.8125).abs() < 1e-4, "{} ≠ (4·10 + 2·10 + 5) / 80", entry.progress);
}

#[test]
fn a_moved_file_keeps_its_position_and_a_changed_one_falls_back_to_the_path() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    store.save_position(&book("aaaa", &[3, 3]), Path::new("/old/a.epub"), at(1, 1, 0), false).unwrap();
    assert_eq!(store.position(&book("aaaa", &[3, 3]), Path::new("/new/a.epub")), Some(at(1, 1, 0)), "same content elsewhere");
    assert_eq!(store.position(&book("bbbb", &[3, 3]), Path::new("/old/a.epub")), Some(at(1, 1, 0)), "new content, same path");
    assert_eq!(store.position(&book("bbbb", &[3, 3]), Path::new("/other.epub")), None);
}

#[test]
fn positions_are_clamped_to_the_book() {
    let b = book("aaaa", &[3, 2]);
    assert_eq!(clamp(&b, at(1, 1, 7)), at(1, 1, 7));
    assert_eq!(clamp(&b, at(1, 9, 7)), at(1, 1, 0), "past the chapter's end: its last block");
    assert_eq!(clamp(&b, at(5, 2, 3)), at(1, 0, 0), "past the last chapter: its start");
}

#[test]
fn writes_keep_what_another_process_wrote() {
    let file = dir().join("state");
    let mut first = Store::open(&file);
    let mut second = Store::open(&file);
    first.save_position(&book("aaaa", &[2]), Path::new("/a"), at(0, 1, 0), false).unwrap();
    second.save_position(&book("bbbb", &[2]), Path::new("/b"), at(0, 0, 3), false).unwrap();
    second.set_setting("text-size", "22").unwrap();
    first.set_setting("theme", "Sepia").unwrap();
    let store = Store::open(&file);
    assert_eq!(store.saved.books.len(), 2);
    assert_eq!((store.setting("theme"), store.setting("text-size")), (Some("Sepia"), Some("22")));
}

#[test]
fn damaged_lines_are_skipped() {
    let file = dir().join("state");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let good = "book\tid1\t0\t1\t2\t0.5\t100\t/a\tT\tA";
    std::fs::write(&file, format!("{HEADER}\ngarbage\nbook\tid2\tx\t1\t2\t0.5\t100\t/b\tT\tA\n{good}\nsetting\tonly-key\n")).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.saved.books.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["id1"]);
    assert!(store.saved.settings.is_empty());
    std::fs::write(&file, "not a state file").unwrap();
    assert!(Store::open(&file).saved.books.is_empty());
}

#[test]
fn bookmarks_survive_a_restart_and_other_processes() {
    let file = dir().join("state");
    let (a, b) = (book("aaaa", &[4, 4]), book("bbbb", &[2]));
    let mut first = Store::open(&file);
    let mut second = Store::open(&file);
    first.set_bookmarks(&a, &[at(1, 2, 5), at(0, 3, 0), at(1, 2, 5)]).unwrap();
    second.set_bookmarks(&b, &[at(0, 1, 0)]).unwrap();
    second.save_position(&b, Path::new("/b"), at(0, 0, 3), false).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.bookmarks(&a), [at(0, 3, 0), at(1, 2, 5)], "in reading order, once each");
    assert_eq!(store.bookmarks(&b), [at(0, 1, 0)]);
    assert_eq!(store.bookmarks(&book("cccc", &[1])), []);
    first.set_bookmarks(&a, &[]).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.bookmarks(&a), []);
    assert_eq!(store.bookmarks(&b), [at(0, 1, 0)], "another book's bookmarks are kept");
    assert_eq!(store.saved.books.len(), 1);
}

#[test]
fn damaged_bookmarks_are_skipped() {
    let file = dir().join("state");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, format!("{HEADER}\nbookmark\tid1\t0\tx\t2\nbookmark\tid1\t0\t1\nbookmark\tid1\t1\t2\t3\n")).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.bookmarks(&book("id1", &[1])), [at(1, 2, 3)]);
}

#[test]
fn quotes_survive_a_restart_and_keep_other_books() {
    let file = dir().join("state");
    let (a, b) = (book("aaaa", &[4, 4]), book("bbbb", &[2]));
    let mut store = Store::open(&file);
    store.set_quotes(&a, &[(at(1, 2, 5), at(1, 3, 0)), (at(0, 0, 0), at(0, 0, 4))]).unwrap();
    store.set_quotes(&b, &[(at(0, 1, 0), at(0, 1, 3))]).unwrap();
    store.set_bookmarks(&a, &[at(0, 1, 0)]).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.quotes(&a), [(at(0, 0, 0), at(0, 0, 4)), (at(1, 2, 5), at(1, 3, 0))], "in reading order");
    assert_eq!(store.quotes(&b), [(at(0, 1, 0), at(0, 1, 3))]);
    assert_eq!(store.bookmarks(&a), [at(0, 1, 0)], "bookmarks kept beside them");
    std::fs::write(&file, format!("{HEADER}\nquote\tid1\t0\t1\t2\t0\t1\nquote\tid1\t0\t1\t5\t0\t1\t2\nquote\tid1\t0\t1\t2\t0\t1\t9\n"))
        .unwrap();
    assert_eq!(Store::open(&file).quotes(&book("id1", &[1])), [(at(0, 1, 2), at(0, 1, 9))], "short and empty ranges are skipped");
}

#[test]
fn recent_books_are_the_existing_files_last_opened_first() {
    let d = dir();
    std::fs::create_dir_all(&d).unwrap();
    let (a, b) = (d.join("a.fb2"), d.join("b.fb2"));
    std::fs::write(&a, "x").unwrap();
    std::fs::write(&b, "x").unwrap();
    let file = d.join("state");
    std::fs::write(
        &file,
        format!(
            "{HEADER}\nbook\tA\t0\t0\t0\t0.1\t100\t{}\tA\t\nbook\tB\t0\t0\t0\t0.2\t300\t{}\tB\t\nbook\tC\t0\t0\t0\t0.3\t200\t/gone.fb2\tC\t\n",
            a.display(),
            b.display()
        ),
    )
    .unwrap();
    let store = Store::open(&file);
    assert_eq!(store.recent(10).iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["B", "A"]);
    assert_eq!(store.recent(1).len(), 1);
    assert_eq!(store.books().iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["B", "A"]);
}

#[test]
fn a_forgotten_book_keeps_its_bookmarks_and_highlights() {
    let file = dir().join("state");
    let (a, b) = (book("aaaa", &[4]), book("bbbb", &[4]));
    let mut store = Store::open(&file);
    store.save_position(&a, Path::new("/books/a.fb2"), at(0, 2, 0), false).unwrap();
    store.save_position(&b, Path::new("/books/b.fb2"), at(0, 3, 0), false).unwrap();
    store.set_bookmarks(&a, &[at(0, 1, 0), at(0, 2, 0)]).unwrap();
    store.set_quotes(&a, &[(at(0, 1, 0), at(0, 1, 4))]).unwrap();
    store.forget("aaaa").unwrap();

    let store = Store::open(&file);
    assert_eq!(store.position(&a, Path::new("/books/a.fb2")), None, "the entry and its position are gone");
    assert_eq!(store.position(&b, Path::new("/books/b.fb2")), Some(at(0, 3, 0)), "the other book stays");
    assert_eq!(store.bookmarks(&a), [at(0, 1, 0), at(0, 2, 0)]);
    assert_eq!(store.quotes(&a), [(at(0, 1, 0), at(0, 1, 4))]);
}

#[test]
fn book_ids_are_the_android_apps() {
    // SHA-256("abc") = ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad; Android keeps 16 bytes.
    assert_eq!(book_id(b"abc"), "ba7816bf8f01cfea414140de5dae2223");
    let a = vec![7u8; 200_000];
    let mut c = a.clone();
    c[100_000] = 8; // only the middle differs: unlike the old id, another book
    assert_ne!(book_id(&a), book_id(&c));
    assert_eq!(book_id(&a), book_id(&a.clone()));
    assert_eq!(legacy_id(&a), legacy_id(&c), "the old id skipped the middle");
    assert_eq!(legacy_id(b"short").len(), 16);
}

#[test]
fn ids_are_renamed_everywhere() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    let (old, new) = (book("0123456789abcdef", &[4]), book("ffffffffffffffffffffffffffffffff", &[4]));
    store.save_position(&old, Path::new("/books/a.fb2"), at(0, 2, 0), false).unwrap();
    store.set_bookmarks(&old, &[at(0, 1, 0)]).unwrap();
    store.set_quotes(&old, &[(at(0, 1, 0), at(0, 1, 4))]).unwrap();
    store.set_bookmarks(&new, &[at(0, 3, 0)]).unwrap();
    let cached = Cached { name: "a.fb2".into(), size: 1, mtime: 1, id: old.id.clone(), title: "A".into(), ..Cached::default() };
    store.set_files(vec![cached]).unwrap();

    let ids = HashMap::from([(old.id.clone(), new.id.clone())]);
    store.rename_ids(&ids).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.position(&new, Path::new("/elsewhere.fb2")), Some(at(0, 2, 0)));
    assert_eq!(store.bookmarks(&new), [at(0, 1, 0), at(0, 3, 0)], "merged with the bookmarks already there");
    assert_eq!(store.quotes(&new), [(at(0, 1, 0), at(0, 1, 4))]);
    assert!(store.bookmarks(&old).is_empty());
    assert_eq!(store.files()[0].id, new.id);
    assert_eq!(store.entries().len(), 1);

    let before = std::fs::metadata(&file).unwrap().modified().unwrap();
    let mut store = Store::open(&file);
    store.rename_ids(&ids).unwrap();
    assert_eq!(std::fs::metadata(&file).unwrap().modified().unwrap(), before, "nothing to rename, nothing written");
}

#[test]
fn of_two_entries_for_one_id_the_later_opened_stays() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    let (old, new) = (book("0123456789abcdef", &[4]), book("ffffffffffffffffffffffffffffffff", &[4]));
    store.save_position(&old, Path::new("/books/old.fb2"), at(0, 1, 0), false).unwrap();
    store.save_position(&new, Path::new("/books/new.fb2"), at(0, 3, 0), false).unwrap();
    store.write(|saved| saved.books[0].opened -= 10).unwrap();
    store.rename_ids(&HashMap::from([(old.id.clone(), new.id.clone())])).unwrap();
    assert_eq!(store.entries().len(), 1);
    assert_eq!(store.position(&new, Path::new("/x.fb2")), Some(at(0, 3, 0)));
}

#[test]
fn a_thousand_books_read_and_write_quickly() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    store
        .write(|saved| {
            for i in 0..1000 {
                saved.books.push(Entry {
                    id: format!("{i:016x}"),
                    path: PathBuf::from(format!("/home/reader/Books/Some author/A long book title number {i}.fb2.zip")),
                    title: format!("A long book title number {i}"),
                    authors: "Some Author".into(),
                    position: at(i % 40, i % 300, i),
                    progress: 0.5,
                    opened: i as u64,
                    series: None,
                    shelves: Vec::new(),
                });
            }
        })
        .unwrap();
    let t = std::time::Instant::now();
    let mut store = Store::open(&file);
    let read = t.elapsed();
    store.save_position(&book("aaaa", &[2]), Path::new("/a"), at(0, 1, 0), false).unwrap();
    let elapsed = t.elapsed();
    eprintln!("1000 books: read in {read:?}, read and one save in {elapsed:?}");
    assert_eq!(store.saved.books.len(), 1001);
    // The requirement is 10 ms on a Raspberry Pi 5 in a release build; debug builds are many times slower.
    assert!(elapsed.as_millis() < 200, "{elapsed:?}");
}

#[test]
fn progress_of_many_places_matches_one_by_one() {
    let b = book("aaaa", &[3, 5, 2]);
    let places = [at(0, 0, 0), at(1, 0, 0), at(1, 4, 0), at(2, 1, 0)];
    let many = progress_of(&b, &places);
    for (p, place) in many.iter().zip(places) {
        assert!((p - progress(&b, place)).abs() < 1e-6);
    }
}

#[test]
fn a_finished_book_reads_100_percent() {
    let file = dir().join("state");
    let b = book("aaaa", &[4, 4]);
    let mut store = Store::open(&file);
    store.save_position(&b, Path::new("/books/a.fb2"), at(1, 3, 0), true).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.position(&b, Path::new("/books/a.fb2")), Some(at(1, 3, 0)), "the last page's start");
    assert_eq!(store.saved.books[0].progress, 1.0);
}

fn cached(name: &str, id: &str) -> Cached {
    Cached {
        name: name.into(),
        size: 1234,
        mtime: 1_760_000_000_123_456_789,
        id: id.into(),
        title: "Война\tи мир".into(),
        authors: "Лев Толстой".into(),
        series: Series::parse("Эпопеи", Some("1.5")),
    }
}

#[test]
fn file_lines_survive_a_restart_and_other_writes() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    let files = vec![cached("Лев Толстой — Война и мир.fb2", "aaaa"), cached("broken.epub", "")];
    store.set_files(files.clone()).unwrap();
    let mut other = Store::open(&file);
    other.save_position(&book("bbbb", &[2]), Path::new("/b"), at(0, 1, 0), false).unwrap();
    other.set_setting("theme", "Dark").unwrap();
    let store = Store::open(&file);
    assert_eq!(store.files(), files);
    assert_eq!(store.entries().len(), 1);
}

#[test]
fn edits_are_kept_by_id() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    let edits = Edits {
        title: Some("Своё\tназвание".into()),
        authors: None,
        series: Some(Series::parse("Мир", Some("2.5"))),
        genres: Some(vec!["Фэнтези".into(), "Юмор".into()]),
    };
    store.set_edits("a", edits.clone()).unwrap();
    store.set_edits("b", Edits { series: Some(None), ..Edits::default() }).unwrap();
    store.forget("a").unwrap();
    let mut store = Store::open(&file);
    assert_eq!(store.edits_of("a"), edits, "a round trip; kept when the book is forgotten");
    assert_eq!(store.edits_of("b").series, Some(None), "no series");
    store.set_edits("a", Edits::default()).unwrap();
    assert!(Store::open(&file).edits_of("a").is_empty());
}

#[test]
fn shelves_are_kept_by_id() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    store.set_shelf("a", " Летом ", true).unwrap();
    store.set_shelf("b", "летом", true).unwrap();
    store.set_shelf("b", "Работа", true).unwrap();
    store.set_shelf("a", "", true).unwrap();
    let mut store = Store::open(&file);
    assert_eq!(store.shelves_of("b"), ["Летом", "Работа"], "an existing shelf's spelling");
    assert_eq!(store.shelf_names(), ["Летом", "Работа"]);
    store.set_shelf("b", "РАБОТА", false).unwrap();
    store.forget("a").unwrap();
    let store = Store::open(&file);
    assert_eq!(store.shelf_names(), ["Летом"], "a shelf without books is gone");
    assert_eq!(store.shelves_of("a"), ["Летом"], "kept when the book is forgotten");
}

#[test]
fn a_state_without_file_lines_and_damaged_file_lines() {
    let file = dir().join("state");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, format!("{HEADER}\nbook\tid1\t0\t1\t2\t0.5\t100\t/a\tT\tA\n")).unwrap();
    let store = Store::open(&file);
    assert!(store.files().is_empty());
    assert_eq!(store.entries().len(), 1, "a 0.9.0 state reads as before");
    let good = "file\ta.fb2\t10\t20\tid\tT\tA\tS\t2";
    let old = "file\td.fb2\t10\t20\tid\tT\tA"; // 0.11: no series, read again
    std::fs::write(&file, format!("{HEADER}\nfile\tb.fb2\tten\t20\tid\tT\tA\t\t\nfile\tc.fb2\t10\n{old}\n{good}\n")).unwrap();
    let mut store = Store::open(&file);
    assert_eq!(store.files().iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a.fb2"]);
    store.set_setting("theme", "Dark").unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap().matches("file\t").count(), 1, "damaged lines dropped at the write");
}

#[test]
fn a_book_is_pointed_at_its_copy() {
    let file = dir().join("state");
    let mut store = Store::open(&file);
    let b = book("aaaa", &[4]);
    store.save_position(&b, Path::new("/downloads/a.fb2"), at(0, 3, 1), false).unwrap();
    store.set_bookmarks(&b, &[at(0, 2, 0)]).unwrap();
    store.set_path("aaaa", Path::new("/books/a.fb2")).unwrap();
    let store = Store::open(&file);
    assert_eq!(store.entries()[0].path, Path::new("/books/a.fb2"));
    assert_eq!(store.position(&b, Path::new("/books/a.fb2")), Some(at(0, 3, 1)));
    assert_eq!(store.bookmarks(&b), [at(0, 2, 0)]);
}

#[test]
fn a_pdfs_place_is_its_page() {
    let book = crate::model::Book { pdf: Some(641), ..crate::model::Book::default() };
    let page = |block| Locator { chapter: 0, block, offset: 0 };
    assert_eq!(clamp(&book, page(300)), page(300));
    assert_eq!(clamp(&book, page(900)), page(640), "from a changed file");
    assert!((progress(&book, page(320)) - 0.5).abs() < 1e-6);
    assert_eq!(progress_of(&book, &[page(0), page(640)]), [0.0, 1.0]);
}

#[test]
fn a_picture_books_progress_ends_at_its_last_page() {
    let pictures = crate::model::Pictures { pages: vec![None; 24], rtl: true };
    let book = crate::model::Book { pictures: Some(pictures), ..crate::model::Book::default() };
    let page = |block| Locator { chapter: 0, block, offset: 0 };
    assert!((progress(&book, page(11)) - 0.5).abs() < 1e-6, "12 / 24");
    assert_eq!(progress(&book, page(23)), 1.0);
    assert_eq!(clamp(&book, page(99)), page(23));
}

#[test]
fn a_book_is_marked_finished_and_read_again() {
    let file = dir().join("state");
    let b = book("aaaa", &[4, 4]);
    let mut store = Store::open(&file);
    store.save_position(&b, Path::new("/books/a.fb2"), at(1, 2, 5), false).unwrap();
    let entry = store.saved.books[0].clone();
    store.mark_finished(&entry).unwrap();
    assert_eq!(store.saved.books[0].progress, 1.0);
    assert_eq!(store.position(&b, Path::new("/books/a.fb2")), Some(at(1, 2, 5)), "the place stays");

    // Never opened: remembered at its start.
    let new = Entry { id: "bbbb".into(), path: "/books/b.fb2".into(), title: "B".into(), ..Entry::default() };
    store.mark_finished(&new).unwrap();
    let store2 = Store::open(&file);
    let e = store2.saved.books.iter().find(|e| e.id == "bbbb").unwrap();
    assert_eq!((e.title.as_str(), e.progress, e.position), ("B", 1.0, Locator::default()));
    assert!(e.opened > 0);

    store.restart("aaaa").unwrap();
    let e = store.saved.books.iter().find(|e| e.id == "aaaa").unwrap();
    assert_eq!((e.progress, e.position), (0.0, Locator::default()));
    store.restart("unknown").unwrap();
    assert_eq!(store.saved.books.len(), 2);
}
