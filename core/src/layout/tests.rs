use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::model::{Chapter, Image, Kind, StyleRange, Table, TableCell};

const TEXT: &str =
    "Слезы навернулись у нее на глаза. Видно, ей нравилась эта распущенность, видно, ее рассердило, что я хотел пристыдить ее.";

fn paragraph(text: &str) -> Block {
    Block::Paragraph { text: StyledText { text: text.into(), styles: vec![] }, kind: Kind::Body }
}

fn book(blocks: Vec<Block>) -> Book {
    Book { title: "T".into(), language: Some("ru".into()), chapters: vec![Chapter { title: None, blocks }], ..Book::default() }
}

fn typesetter(style: PageStyle) -> Typesetter {
    Typesetter::new(style, Hyphenator::for_language(Some("ru")).map(Arc::new))
}

fn text_of(layout: &BlockLayout) -> &TextLayout {
    match &layout.content {
        Content::Text(t) => t,
        _ => panic!("not text"),
    }
}

/// A PNG header: enough for the typesetter to read the size.
fn png(width: u32, height: u32) -> Image {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(width.to_be_bytes());
    bytes.extend(height.to_be_bytes());
    bytes.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
    Image { content_type: "image/png".into(), bytes }
}

fn cell(text: &str, header: bool) -> TableCell {
    TableCell { text: StyledText { text: text.into(), styles: vec![] }, header, col_span: 1 }
}

#[test]
fn justified_lines_fill_the_column() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let b = book(vec![paragraph(TEXT)]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let text = text_of(&layout);
    assert!(text.lines.len() >= 3);
    // Every line but the last ends at the right edge of the column (a hyphen included).
    let right = |line: &Line| line.runs.iter().flat_map(|r| r.positions.iter()).map(|p| p[0]).fold(0.0f32, f32::max);
    for line in &text.lines[..text.lines.len() - 1] {
        assert!(right(line) > style.text_width() - 30.0 && right(line) <= style.text_width(), "line ends at {}", right(line));
    }
}

#[test]
fn pages_hold_whole_chapter_and_find_locators() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let b = book((0..30).map(|_| paragraph(TEXT)).collect());
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    assert!(ch.pages.len() > 3);
    let lines: usize = ch.pages.iter().flat_map(|p| &p.slices).map(|s| s.line_end - s.line_start).sum();
    assert_eq!(lines, ch.blocks.iter().map(|b| b.line_count()).sum::<usize>());
    for i in 0..ch.pages.len() {
        assert_eq!(ch.page_of(ch.page_start(i)), i);
    }
    let page = ch.render(1, &style, &mut t);
    assert!(page.runs.len() > 1);
    assert_eq!(page.runs.last().unwrap().ink, Ink::Secondary, "the page number comes last");
}

#[test]
fn note_markers_and_links_are_active_areas() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let text = "Текст со сноской1 и ссылкой из трёх слов.";
    let note = text.find('1').unwrap();
    let link = text.find("ссылкой").unwrap();
    let styles = vec![
        StyleRange { start: note, end: note + 1, style: Style::NoteRef, target: Some("n1".into()) },
        StyleRange { start: link, end: link + "ссылкой из трёх".len(), style: Style::Link, target: Some("l1".into()) },
    ];
    let b = book(vec![Block::Paragraph { text: StyledText { text: text.into(), styles }, kind: Kind::Body }]);
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let page = ch.render(0, &style, &mut t);
    let targets: Vec<&Target> = page.areas.iter().map(|a| &a.target).collect();
    assert_eq!(targets, [&Target::Note("n1".into()), &Target::Link("l1".into())]);
    // The link is one area across its words, drawn in the link ink.
    let area = &page.areas[1];
    assert!(area.rect.w > 120.0 && area.rect.h > 10.0, "{:?}", area.rect);
    assert!(page.runs.iter().any(|r| r.ink == Ink::Link));
    // The marker is raised: its area sits above the link's.
    assert!(page.areas[0].rect.y < area.rect.y);
}

#[test]
fn images_fit_the_column_and_are_never_split() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut blocks: Vec<Block> = (0..3).map(|_| paragraph(TEXT)).collect();
    blocks.push(Block::Image { id: "wide".into() });
    blocks.push(Block::Image { id: "missing".into() });
    blocks.push(paragraph(TEXT));
    let mut b = book(blocks);
    b.images = HashMap::from([("wide".into(), png(2000, 1000))]);
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let images: Vec<PageImage> = (0..ch.pages.len()).flat_map(|i| ch.render(i, &style, &mut t).images).collect();
    assert_eq!(images.len(), 1, "a missing image takes no room");
    let r = images[0].rect;
    assert!((r.w - style.text_width()).abs() < 0.01 && (r.h - r.w / 2.0).abs() < 0.01, "{r:?}");
    assert!(r.y + r.h <= style.height - style.margin_bottom + 0.01, "the image is not cut by the page end");
}

#[test]
fn tables_set_rows_with_rules_and_keep_the_header() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let rows = vec![
        vec![cell("Год", true), cell("Событие", true)],
        vec![cell("1812", false), cell("Отечественная война", false)],
        vec![cell("1861", false), cell("Отмена крепостного права в России", false)],
    ];
    let table = Arc::new(Table { rows });
    let mut blocks: Vec<Block> = vec![paragraph(TEXT)];
    blocks.extend((0..3).map(|row| Block::TableRow { table: table.clone(), row }));
    let b = book(blocks);
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let page = ch.render(0, &style, &mut t);
    let strengths: Vec<u8> = page.rules.iter().map(|r| r.strength).collect();
    assert_eq!(strengths, [3, 2, 1, 3], "heavy above and below, medium under the header, light between rows");
    // Rows of one table go without spacing: each row's top rule meets the previous row's bottom.
    assert!(page.rules.iter().all(|r| (r.rect.w - style.text_width()).abs() < 0.01));
    // The header is bold and the second column starts after the first one plus a gap.
    assert!(page.runs.iter().any(|r| r.font == Face::Bold.id()));
    let row = match &ch.blocks[1].content {
        Content::Row { cells, .. } => cells,
        _ => panic!("not a row"),
    };
    assert!(row[1].x > style.text_size, "{}", row[1].x);
}

#[test]
fn ideographic_text_breaks_between_characters() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let text = "智に働けば角が立つ。情に棹させば流される。意地を通せば窮屈だ。とかくに人の世は住みにくい。住みにくさが高じると、安い所へ引き越したくなる。";
    let b = Book { language: Some("ja".into()), ..book(vec![paragraph(text)]) };
    let mut t = Typesetter::new(style, None);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let lines = &text_of(&layout).lines;
    assert!(lines.len() >= 2, "the paragraph wraps");
    let right = |line: &Line| line.runs.iter().flat_map(|r| r.positions.iter()).map(|p| p[0]).fold(0.0f32, f32::max);
    for line in lines {
        assert!(right(line) <= style.text_width(), "line ends at {}", right(line));
    }
}

#[test]
fn pages_know_how_far_into_the_book_they_are() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut b = book((0..20).map(|_| paragraph(TEXT)).collect());
    b.chapters.push(b.chapters[0].clone());
    let mut t = typesetter(style);
    let first = paginate(&b, 0, &style, &mut t);
    let second = paginate(&b, 1, &style, &mut t);
    assert_eq!(first.progress(0), 0.0);
    assert!((second.progress(0) - 0.5).abs() < 1e-6, "the second of two equal chapters starts half way");
    let all: Vec<f32> =
        (0..first.pages.len()).map(|i| first.progress(i)).chain((0..second.pages.len()).map(|i| second.progress(i))).collect();
    assert!(all.windows(2).all(|w| w[0] < w[1]), "{all:?}");
    assert!(*all.last().unwrap() < 1.0);
}

#[test]
fn running_head_and_foot() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut b = book((0..20).map(|_| paragraph(TEXT)).collect());
    b.chapters[0].title = Some("Очень длинное название главы, которое никак не поместится в одну строку колонтитула".into());
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    fn secondary(page: &PageContent) -> Vec<&GlyphRun> {
        page.runs.iter().filter(|r| r.ink == Ink::Secondary).collect()
    }
    assert_eq!(secondary(&ch.render(0, &style, &mut t)).len(), 1, "no running head on the chapter's first page");
    let page = ch.render(1, &style, &mut t);
    let runs = secondary(&page);
    assert_eq!(runs.len(), 2, "running head and foot");
    let head = runs[0];
    let (left, right) = (head.positions[0][0], head.positions.last().unwrap()[0]);
    assert!(left >= style.margin_h - 1.0 && right <= style.width - style.margin_h, "the shortened title fits: {left}…{right}");
    assert!(head.positions[0][1] < style.margin_top, "the head is above the text");
    assert!(ch.render_body(1, &style).runs.iter().all(|r| r.ink != Ink::Secondary), "the body alone has neither");
}

#[test]
fn a_phone_page_without_running_head() {
    let window = PageStyle::for_window(400.0, 850.0, 18.0);
    let style = window.framed(59.0, 34.0, false);
    assert_eq!((style.margin_top, style.margin_bottom), (79.0, 74.0), "the Android app's margins inside what is taken");
    assert_eq!(window.framed(0.0, 0.0, true), window, "the desktop's page");
    let mut b = book((0..20).map(|_| paragraph(TEXT)).collect());
    b.chapters[0].title = Some("Глава".into());
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let page = ch.render(1, &style, &mut t);
    let secondary: Vec<&GlyphRun> = page.runs.iter().filter(|r| r.ink == Ink::Secondary).collect();
    assert_eq!(secondary.len(), 1, "the foot only");
    let foot = secondary[0].positions[0][1];
    assert!(foot > style.height - style.margin_bottom && foot < style.height - 34.0, "the foot is above the home indicator: {foot}");
    let first = page.runs.iter().find(|r| r.ink != Ink::Secondary).unwrap().positions[0][1];
    assert!(first > 79.0 && first < 79.0 + 2.0 * 18.0, "the text starts below the Dynamic Island: {first}");
}

#[test]
fn notes_are_typeset_as_one_tall_page() {
    let mut b = book(vec![paragraph(TEXT)]);
    let note = crate::model::Note { title: Some("1".into()), blocks: (0..3).map(|_| paragraph(TEXT)).collect() };
    b.notes.insert("n1".into(), note);
    let style = PageStyle { height: 10_000.0, margin_top: 16.0, margin_bottom: 16.0, ..PageStyle::for_window(500.0, 10_000.0, 18.0) };
    let mut t = typesetter(style);
    let layout = layout_note(&b, "n1", &style, &mut t).unwrap();
    assert_eq!(layout.pages.len(), 1);
    let page = layout.render_body(0, &style);
    let top = page.runs.iter().flat_map(|r| &r.positions).map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!(top < style.margin_top + 30.0, "the start is not lowered: first baseline at {top}");
    let height = layout.height(0);
    let bottom = page.runs.iter().flat_map(|r| &r.positions).map(|p| p[1]).fold(0.0, f32::max);
    assert!(bottom <= style.margin_top + height && height > 100.0, "height {height}, last baseline {bottom}");
    assert!(layout_note(&b, "missing", &style, &mut t).is_none());
}

/// How many lines the runs make: distinct baselines.
fn line_count(runs: &[GlyphRun]) -> usize {
    let mut ys: Vec<f32> = runs.iter().map(|r| r.positions[0][1]).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 0.01);
    ys.len()
}

#[test]
fn the_column_holds_every_line_once_and_places_round_trip() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut blocks: Vec<Block> = (0..12).map(|_| paragraph(TEXT)).collect();
    blocks.insert(5, Block::EmptyLine);
    let b = book(blocks);
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let lines_on_pages: usize = (0..ch.pages.len()).map(|i| line_count(&ch.render_body(i, &style).runs)).sum();
    // The whole column at once: every line exactly once.
    assert_eq!(line_count(&ch.render_flow(0.0, ch.flow_height(), &style).runs), lines_on_pages);
    // Slices of it draw the lines whose tops are inside them, shifted to the slice's top; tiles add up to the column.
    let (y0, y1) = (300.0, 700.0);
    let slice = ch.render_flow(y0, y1, &style);
    for r in &slice.runs {
        let y = r.positions[0][1];
        assert!(y > 0.0 && y < (y1 - y0) + t.line_height, "baseline {y} outside the slice");
    }
    assert!(!slice.runs.is_empty());
    let tile = 333.0;
    let tiles = (0..(ch.flow_height() / tile).ceil() as usize)
        .map(|k| line_count(&ch.render_flow(k as f32 * tile, (k + 1) as f32 * tile, &style).runs));
    assert_eq!(tiles.sum::<usize>(), lines_on_pages, "no line in two tiles, none missing");
    // Page starts are lines of the column and come back.
    for i in 0..ch.pages.len() {
        let at = ch.page_start(i);
        assert_eq!(ch.flow_locator(ch.flow_y(at)), at, "page {i}");
    }
    let ys: Vec<f32> = (0..ch.pages.len()).map(|i| ch.flow_y(ch.page_start(i))).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]) && *ys.last().unwrap() < ch.flow_height());
    assert_eq!(ch.flow_locator(1e9), ch.flow_locator(ch.flow_height()), "past the end: the last line");
}

#[test]
fn marks_cover_a_match_on_its_line() {
    let text = "Слово перед. Пепперберг дальше идёт текст и ещё текст, чтобы строк было несколько.";
    let b = book(vec![paragraph(text), paragraph(TEXT)]);
    let style = PageStyle::for_window(600.0, 800.0, 20.0);
    let mut t = typesetter(style);
    let layout = paginate(&b, 0, &style, &mut t);
    let hit = &crate::search::search(&b, "пепперберг")[0];
    let marks = layout.marks(0, &style, hit.start, hit.end);
    assert_eq!(marks.len(), 1, "one line");
    let m = marks[0];
    assert!(m.w > 60.0 && m.w < 200.0 && m.x > style.margin_h, "{m:?}");
    // The match's glyphs lie inside the mark: the page's runs have glyphs there on that line.
    let page = layout.render(0, &style, &mut t);
    let inside = page
        .runs
        .iter()
        .flat_map(|r| &r.positions)
        .filter(|p| p[0] >= m.x - 0.5 && p[0] < m.x + m.w && p[1] > m.y && p[1] <= m.y + m.h)
        .count();
    assert!(inside >= "Пепперберг".chars().count(), "{inside}");
    // In the column the same mark, without the page's top margin.
    let flow = layout.flow_marks(0.0, layout.flow_height(), &style, hit.start, hit.end);
    assert_eq!(flow.len(), 1);
    assert!((flow[0].x - m.x).abs() < 0.01);
    assert!(layout.marks(0, &style, crate::model::Locator { chapter: 1, ..hit.start }, hit.end).is_empty(), "another chapter");
}

#[test]
fn marks_lie_on_centred_and_right_aligned_text() {
    let words = |text: &str| StyledText { text: text.into(), styles: vec![] };
    let b =
        book(vec![Block::Heading { level: 1, text: words("Заголовок") }, Block::Paragraph { text: words("Автор"), kind: Kind::Epigraph }]);
    let style = PageStyle::for_window(600.0, 800.0, 20.0);
    let mut t = typesetter(style);
    let layout = paginate(&b, 0, &style, &mut t);
    let page = layout.render(0, &style, &mut t);
    for query in ["заголовок", "автор"] {
        let hit = &crate::search::search(&b, query)[0];
        let m = layout.marks(0, &style, hit.start, hit.end)[0];
        let first =
            page.runs.iter().flat_map(|r| &r.positions).filter(|p| p[1] > m.y && p[1] <= m.y + m.h).map(|p| p[0]).fold(f32::MAX, f32::min);
        assert!((first - m.x).abs() < 1.0, "{query}: the text at {first}, its mark at {}", m.x);
    }
}

#[test]
fn code_is_monospace_and_keeps_its_indentation() {
    fonts::set_assets(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets")));
    let mono = fonts::mono().expect("PT Mono in the assets");
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let code = Block::Paragraph { text: StyledText { text: "fn main() {\n    run();\n}".into(), styles: vec![] }, kind: Kind::Code };
    let b = book(vec![code]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let text = text_of(&layout);
    assert_eq!(text.lines.len(), 3);
    assert!(text.lines.iter().flat_map(|l| &l.runs).all(|r| r.font == mono), "every glyph from PT Mono");
    // Four spaces of PT Mono at 0.85 × 20 px: 0.6 em each.
    let x = text.lines[1].runs[0].positions[0][0];
    assert!((x - 4.0 * 0.6 * 17.0).abs() < 1.0, "indented by {x}");

    // Inline code: PT Mono inside a serif paragraph.
    let styled =
        StyledText { text: "Call run() now".into(), styles: vec![StyleRange { start: 5, end: 10, style: Style::Code, target: None }] };
    let b = book(vec![Block::Paragraph { text: styled, kind: Kind::Body }]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let runs = &text_of(&layout).lines[0].runs;
    assert!(runs.iter().any(|r| r.font == mono && (r.size - 18.0).abs() < 0.01), "inline code at 0.9");
    assert!(runs.iter().any(|r| r.font != mono));
}

#[test]
fn strikethrough_is_a_stroke_per_line() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let struck = |start: usize, end: usize| StyledText {
        text: TEXT.into(),
        styles: vec![StyleRange { start, end, style: Style::Strikethrough, target: None }],
    };
    // Two words on the first line: one stroke over both, in the text's ink, near the middle of the lower case.
    let two_words = "Слезы навернулись".len();
    let b = book(vec![Block::Paragraph { text: struck(0, two_words), kind: Kind::Body }]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let lines = &text_of(&layout).lines;
    assert_eq!(lines[0].strokes.len(), 1);
    let s = lines[0].strokes[0];
    assert_eq!(s.ink, Ink::Text);
    assert!(s.rect.y < 0.0 && s.rect.y > -10.0 && s.rect.w > 100.0, "{s:?}");
    // The whole paragraph: one stroke on every line.
    let b = book(vec![Block::Paragraph { text: struck(0, TEXT.len()), kind: Kind::Body }]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    assert!(text_of(&layout).lines.iter().all(|l| l.strokes.len() == 1));
    // And on the page.
    let page = paginate(&b, 0, &style, &mut t).render_body(0, &style);
    assert_eq!(page.strokes.len(), text_of(&layout).lines.len());
}

#[test]
fn a_match_in_a_table_cell_is_marked_in_the_cell() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let table = Arc::new(Table { rows: vec![vec![cell("Свойство", false), cell("Реляционная", false)]] });
    let b = book(vec![paragraph("Текст"), Block::TableRow { table: table.clone(), row: 0 }]);
    let layout = paginate(&b, 0, &style, &mut t);
    let start = table.cell_starts(0)[1];
    let at = |offset| crate::model::Locator { chapter: 0, block: 1, offset };
    let marks = layout.marks(0, &style, at(start), at(start + "Реляционная".len()));
    assert_eq!(marks.len(), 1);
    // In the second column, right of the first cell.
    assert!(marks[0].x > style.margin_h + 100.0, "{:?}", marks[0]);
}

#[test]
fn the_end_page_shows_the_title_authors_and_finished() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let mut b = book(vec![paragraph(TEXT)]);
    b.title = "Погребение ангела".into();
    b.authors = vec!["Евгений Гришковец".into()];
    let page = end_page(&b, &style, &mut t, &EndLines::default());
    let ys: Vec<f32> = page.runs.iter().map(|r| r.positions[0][1]).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "title, authors, then Finished: {ys:?}");
    assert!(ys[0] > 300.0 && *ys.last().unwrap() < 600.0, "in the middle of the window: {ys:?}");
    assert_eq!(page.runs.last().unwrap().ink, Ink::Secondary);
    assert!(page.areas.is_empty() && page.images.is_empty());

    // With the totals: the book's line, then the month's, which leads to the stats.
    let lines = EndLines { book: "6 h · 12 days".into(), month: "October: 3 books · 14 h".into() };
    let with = end_page(&b, &style, &mut t, &lines);
    let ys: Vec<f32> = with.runs.iter().map(|r| r.positions[0][1]).collect();
    assert!(ys.windows(2).all(|w| w[0] < w[1]), "{ys:?}");
    assert_eq!(with.runs.iter().map(|r| r.ink).collect::<Vec<_>>()[with.runs.len() - 2..], [Ink::Secondary, Ink::Link]);
    assert_eq!(with.areas.len(), 1);
    let (area, month) = (&with.areas[0], with.runs.last().unwrap());
    assert_eq!(area.target, Target::Stats);
    let [x, y] = month.positions[0];
    assert!(area.rect.x < x && area.rect.y < y && area.rect.y + area.rect.h > y, "{area:?} around {x}, {y}");
    assert!((area.rect.x + area.rect.w / 2.0 - 300.0).abs() < 1.0, "centred");
}

#[test]
fn wide_images_and_tables_are_areas_for_the_view() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let link = StyleRange { start: 0, end: 4, style: Style::Link, target: Some("#x".into()) };
    let rows = vec![
        vec![cell("Год", true), cell("Событие", true)],
        vec![
            cell("1812", false),
            TableCell { text: StyledText { text: "Бородино".into(), styles: vec![link] }, header: false, col_span: 1 },
        ],
        vec![cell("1861", false), cell("Реформа", false)],
    ];
    let table = Arc::new(Table { rows });
    let mut blocks = vec![Block::Image { id: "wide".into() }, Block::Image { id: "ornament".into() }, paragraph(TEXT)];
    blocks.extend((0..3).map(|row| Block::TableRow { table: table.clone(), row }));
    let mut b = book(blocks);
    b.images = HashMap::from([("wide".into(), png(400, 200)), ("ornament".into(), png(100, 20))]);
    let mut t = typesetter(style);
    let ch = paginate(&b, 0, &style, &mut t);
    let page = ch.render_body(0, &style);
    let targets: Vec<&Target> = page.areas.iter().map(|a| &a.target).collect();
    let table_at = Locator { chapter: 0, block: 3, offset: 0 };
    assert_eq!(targets, [&Target::Image("wide".into()), &Target::Table(table_at), &Target::Link("#x".into())], "no area for the ornament");
    // One area around the three rows, before the link in a cell.
    let rows: Vec<&Rule> = page.rules.iter().collect();
    let area = page.areas[1].rect;
    assert!((area.y - rows[0].rect.y).abs() < 1.0 && (area.y + area.h - rows.last().unwrap().rect.y).abs() < 1.0, "{area:?}");
    assert!((area.w - style.text_width()).abs() < 0.01);
    // The column has the same areas.
    let flow = ch.render_flow(0.0, ch.flow_height(), &style);
    assert_eq!(flow.areas.iter().map(|a| &a.target).collect::<Vec<_>>(), targets);
    // A note shows the same table without them.
    b.notes.insert("n".into(), crate::model::Note { title: None, blocks: b.chapters[0].blocks.clone() });
    let note = layout_note(&b, "n", &style, &mut t).unwrap();
    assert!(note.render_body(0, &style).areas.iter().all(|a| !a.target.is_viewable()));
}

#[test]
fn a_table_for_the_view_has_columns_by_content() {
    let long = "Отмена крепостного права в России стала одной из самых значительных реформ девятнадцатого века и изменила жизнь миллионов";
    let marker = StyleRange { start: "Москва".len(), end: "Москва1".len(), style: Style::NoteRef, target: Some("n1".into()) };
    let rows = vec![
        vec![cell("Год", true), cell("Событие", true), cell("Место", true)],
        vec![
            cell("1812", false),
            cell(long, false),
            TableCell { text: StyledText { text: "Москва1".into(), styles: vec![marker] }, header: false, col_span: 1 },
        ],
    ];
    let table = Arc::new(Table { rows });
    let mut blocks = vec![paragraph(TEXT)];
    blocks.extend((0..2).map(|row| Block::TableRow { table: table.clone(), row }));
    let b = book(blocks);
    let size = 20.0;
    let style = PageStyle {
        text_size: size,
        margin_h: 0.0,
        margin_top: 0.0,
        margin_bottom: 0.0,
        ..PageStyle::for_window(100_000.0, 100_000.0, size)
    };
    let mut t = typesetter(style);
    assert!(layout_table(&b, Locator { chapter: 0, block: 0, offset: 0 }, &mut t).is_none(), "a paragraph is not a table");
    assert!(layout_table(&b, Locator { chapter: 0, block: 2, offset: 0 }, &mut t).is_none(), "nor a later row");
    let view = layout_table(&b, Locator { chapter: 0, block: 1, offset: 0 }, &mut t).unwrap();
    let g = t.natural_geometry(&table);
    // The long cell's column is capped at 20 em and wraps; the others are as wide as their text.
    assert!((g.w[1] - 20.0 * size).abs() < 0.01, "{:?}", g.w);
    assert!(g.w[0] < 4.0 * size && g.w[2] < 6.0 * size, "{:?}", g.w);
    assert!((view.width - (g.w.iter().sum::<f32>() + 2.0 * size)).abs() < 0.01);
    let rules: Vec<u8> = view.content.rules.iter().map(|r| r.strength).collect();
    assert_eq!(rules, [3, 2, 3]);
    assert!(view.content.rules.iter().all(|r| (r.rect.w - view.width).abs() < 0.01), "rules span the table");
    assert!((view.content.rules.last().unwrap().rect.y + 0.75 - view.height).abs() < 0.01, "the height ends at the last rule");
    let lines = line_count(&view.content.runs);
    assert!(lines >= 4, "the long cell wraps: {lines} lines");
    assert_eq!(view.content.areas.len(), 1);
    assert_eq!(view.content.areas[0].target, Target::Note("n1".into()));
}

#[test]
fn book_pages_are_the_chapters_pages() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut b = book((0..12).map(|_| paragraph(TEXT)).collect());
    b.chapters.push(Chapter { title: Some("Вторая".into()), blocks: (0..30).map(|_| paragraph(TEXT)).collect() });
    b.chapters.push(Chapter { title: None, blocks: vec![paragraph("Конец.")] });
    let mut t = typesetter(style);
    let chapters: Vec<ChapterLayout> = (0..3).map(|c| paginate(&b, c, &style, &mut t)).collect();
    let pages = BookPages::count(&b, style, t.hyphenator(), &CountControl::default()).unwrap();
    assert_eq!(pages.total(), chapters.iter().map(|c| c.pages.len()).sum::<usize>());
    assert_eq!(pages.chapter_starts(), [0, chapters[0].pages.len(), chapters[0].pages.len() + chapters[1].pages.len()]);
    let mut n = 0;
    for ch in &chapters {
        for i in 0..ch.pages.len() {
            assert_eq!(pages.start(n), ch.page_start(i));
            assert_eq!(pages.page_of(ch.page_start(i)), n);
            assert_eq!(pages.of_chapter_page(ch.chapter, i), n);
            n += 1;
        }
    }
    // A place in the middle of a page belongs to it; past the end, the last page.
    let mid = Locator { offset: 5, ..chapters[1].page_start(2) };
    assert_eq!(pages.page_of(mid), chapters[0].pages.len() + 2);
    assert_eq!(pages.page_of(Locator { chapter: 9, ..Locator::default() }), pages.total() - 1);
    assert_eq!(pages.start(10_000), chapters[2].page_start(0));
    // Near: the same or the neighbouring page, across a chapter's end too, either way round.
    let (one, two) = (&chapters[0], &chapters[1]);
    let last = one.page_start(one.pages.len() - 1);
    assert!(pages.near(mid, two.page_start(2), false) && pages.near(two.page_start(3), mid, false));
    assert!(!pages.near(mid, two.page_start(4), false) && !pages.near(two.page_start(0), mid, false));
    assert!(pages.near(last, two.page_start(0), false) && pages.near(two.page_start(0), last, false));
    assert!(!pages.near(last, two.page_start(1), false) && pages.near(last, two.page_start(1), true));
    assert!(!pages.near(last, chapters[2].page_start(0), false));
    assert!(two.near(two.page_start(0), two.page_start(3), true) && !two.near(two.page_start(0), two.page_start(2), false));
    // A stopped count gives nothing; a count waits while the reader moves.
    let control = CountControl::default();
    control.stop();
    assert!(BookPages::count(&b, style, None, &control).is_none());
    let control = CountControl::default();
    control.moved();
    let t = std::time::Instant::now();
    assert!(BookPages::count(&b, style, None, &control).is_some());
    assert!(t.elapsed() >= std::time::Duration::from_millis(450), "{:?}", t.elapsed());
}

#[test]
fn heads_of_a_spread() {
    let single = PageStyle::for_window(600.0, 500.0, 20.0);
    let spread = PageStyle { spread: true, ..single };
    let mut b = book((0..20).map(|_| paragraph(TEXT)).collect());
    b.title = "Одноэтажная Америка".into();
    b.chapters[0].title = Some("Глава 1".into());
    let mut t = typesetter(single);
    let ch = paginate(&b, 0, &single, &mut t);
    assert!(ch.pages.len() >= 4);
    let font = t.font_of(Face::Regular);
    let (book_title, chapter) = (t.shaper.shape(font, "Одноэтажная Америка").len(), t.shaper.shape(font, "Глава 1").len());
    let head = |page: &PageContent| page.runs.iter().find(|r| r.ink == Ink::Secondary).unwrap().glyphs.len();
    assert_eq!(head(&ch.render(2, &spread, &mut t)), book_title, "a left page: the book");
    assert_eq!(head(&ch.render(3, &spread, &mut t)), chapter, "a right page: the chapter");
    assert_eq!(head(&ch.render(2, &single, &mut t)), chapter, "a single page: the chapter");
}

#[test]
fn foot_with_book_pages() {
    let style = PageStyle::for_window(600.0, 500.0, 20.0);
    let mut b = book((0..12).map(|_| paragraph(TEXT)).collect());
    b.chapters.push(Chapter { title: None, blocks: (0..12).map(|_| paragraph(TEXT)).collect() });
    let mut t = typesetter(style);
    let pages = BookPages::count(&b, style, t.hyphenator(), &CountControl::default()).unwrap();
    let ch = paginate(&b, 1, &style, &mut t);
    let foot = |page: &PageContent| page.runs.last().unwrap().glyphs.len();
    let font = t.font_of(Face::Regular);
    let expected = format!("{} of {}", pages.chapter_starts()[1] + 2, pages.total());
    assert_eq!(foot(&ch.render_numbered(1, &style, &mut t, Some(&pages))), t.shaper.shape(font, &expected).len());
    // Counted for another window: the chapter's pages as before.
    let other = BookPages::count(&b, PageStyle::for_window(500.0, 500.0, 20.0), None, &CountControl::default()).unwrap();
    let old = format!("2 / {} · {}%", ch.pages.len(), (ch.progress(1) * 100.0).round() as u32);
    assert_eq!(foot(&ch.render_numbered(1, &style, &mut t, Some(&other))), t.shaper.shape(font, &old).len());
}

#[test]
fn list_items_hang_under_their_text() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let item =
        |level: u32| Block::Paragraph { text: StyledText { text: format!("1. {TEXT}"), styles: vec![] }, kind: Kind::ListItem(level) };
    let b = book(vec![item(0), item(1), item(9)]);
    let top = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let lines = &text_of(&top).lines;
    assert!(lines.len() >= 2);
    let first = lines[0].runs[0].positions[0][0];
    let second = lines[1].runs[0].positions[0][0];
    assert!(first.abs() < 0.01, "the marker at the edge, no first-line indent: {first}");
    let text_start = lines[0].glyphs.iter().find(|g| g.0 == "1. ".len() as u32).map_or(0.0, |g| g.1);
    assert!((second - text_start).abs() < 0.5, "wrapped lines under the text after the marker: {second} vs {text_start}");
    assert_eq!(top.x, 0.0);
    let nested = t.layout(&b.chapters[0].blocks[1], &b).unwrap();
    assert!((nested.x - 30.0).abs() < 0.01, "a level further right by 1.5 em");
    let deep = t.layout(&b.chapters[0].blocks[2], &b).unwrap();
    assert!((deep.x - 4.0 * 30.0).abs() < 0.01, "at most four levels");
    assert_eq!(top.group, nested.group, "items of one list go without spacing between them");
}

#[test]
fn tasks_are_boxes_and_done_ones_muted() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let task = |text: &str| Block::Paragraph { text: StyledText { text: text.into(), styles: vec![] }, kind: Kind::ListItem(0) };
    let b = book(vec![task(&format!("☐ {TEXT}")), task("☑ сделано")]);
    let open = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let lines = &text_of(&open).lines;
    let boxes: Vec<&Stroke> = lines[0].strokes.iter().filter(|s| s.shape != Shape::Fill).collect();
    assert_eq!(boxes.len(), 1);
    assert_eq!((boxes[0].shape, boxes[0].ink), (Shape::Box, Ink::Text));
    assert!((boxes[0].rect.w - 20.0 * 0.74).abs() < 0.01, "the size of a letter");
    let first_glyph = lines[0].runs.iter().flat_map(|r| &r.positions).map(|p| p[0]).fold(f32::MAX, f32::min);
    assert!(first_glyph > boxes[0].rect.x + boxes[0].rect.w, "the character is not drawn under the box");
    let second = lines[1].runs[0].positions[0][0];
    assert!((second - first_glyph).abs() < 0.5, "wrapped lines under the text: {second} vs {first_glyph}");
    assert!(lines.iter().flat_map(|l| &l.runs).all(|r| r.ink == Ink::Text));

    let done = t.layout(&b.chapters[0].blocks[1], &b).unwrap();
    let line = &text_of(&done).lines[0];
    assert_eq!(line.strokes.iter().find(|s| s.shape != Shape::Fill).map(|s| (s.shape, s.ink)), Some((Shape::Checked, Ink::Text)));
    assert!(line.runs.iter().all(|r| r.ink == Ink::Secondary), "a done task's text muted");
}

fn styled(text: &str, kind: Kind, styles: Vec<StyleRange>) -> Block {
    Block::Paragraph { text: StyledText { text: text.into(), styles }, kind }
}

fn first_x(line: &Line) -> f32 {
    line.glyphs.first().map_or(0.0, |g| g.1)
}

#[test]
fn the_first_line_indent_is_the_first_lines_only() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let b = book(vec![paragraph("To\nThe Inhabitants of Space\nAnd H. C.")]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let xs: Vec<f32> = text_of(&layout).lines.iter().map(first_x).collect();
    assert_eq!(xs, [30.0, 0.0, 0.0], "an indent of 1.5 em, then lines after a break at the edge");
}

#[test]
fn a_long_verse_line_goes_on_one_em_right_of_its_start() {
    let style = PageStyle::for_window(600.0, 900.0, 20.0);
    let mut t = typesetter(style);
    let long = "And her first footsteps touch’d a verdant hill, crowning its lawny crest with amber flame, silv’ring the untainted gushes of its rill";
    let b = book(vec![styled(&format!("Now Morning\n\u{2003}{long}\nShort"), Kind::Verse, vec![])]);
    let layout = t.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let lines = &text_of(&layout).lines;
    assert!(lines.len() >= 4, "the long line wraps");
    let xs: Vec<f32> = lines.iter().map(first_x).collect();
    assert_eq!(xs[0], 0.0);
    assert_eq!(xs[1], 20.0, "an indented line 1 em in");
    assert!(lines[1].runs.iter().flat_map(|r| &r.glyphs).all(|&g| g != 0), "the em space is room, not a missing glyph");
    assert_eq!(xs[2], 40.0, "its wrapped part 2 em in");
    assert_eq!(*xs.last().unwrap(), 0.0, "the next line at the edge");
}

#[test]
fn small_capitals_of_the_font_or_reduced_capitals() {
    let mut style = PageStyle::for_window(600.0, 900.0, 20.0);
    let text = "By John Keats.";
    let name = text.find("John").unwrap()..text.find('.').unwrap();
    let caps = vec![StyleRange { start: name.start, end: name.end, style: Style::SmallCaps, target: None }];
    let b = book(vec![paragraph(text), styled(text, Kind::Body, caps)]);
    let runs = |style: PageStyle, block: usize| {
        let mut t = typesetter(style);
        let layout = t.layout(&b.chapters[0].blocks[block], &b).unwrap();
        let line = &text_of(&layout).lines[0];
        (line.runs.clone(), line.glyphs.iter().map(|g| g.0).collect::<Vec<_>>())
    };

    // PT Serif has no small capitals: capitals at 0.78 of the size, the text's offsets kept.
    let (plain, plain_offsets) = runs(style, 0);
    let (caps, offsets) = runs(style, 1);
    assert_eq!(offsets, plain_offsets, "the same characters at the same offsets");
    let sizes: Vec<f32> = caps.iter().map(|r| r.size).collect();
    let small = 20.0 * SMALL_CAPS_SCALE;
    assert_eq!(sizes, [20.0, small, 20.0, small, 20.0], "By J, ohn, K, eats, the full stop");
    let mut shaper = crate::fonts::Shaper::new();
    let o = shaper.shape(Face::Regular.id(), "OHN")[0].id;
    assert_eq!(caps[1].glyphs[0] as u32, o, "a capital O");
    assert_ne!(plain.len(), caps.len());

    // Literata has them: one size, the font's own glyphs.
    crate::fonts::set_assets(std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets")));
    style.family = Family::Literata;
    let (plain, _) = runs(style, 0);
    let (caps, _) = runs(style, 1);
    assert!(caps.iter().all(|r| r.size == 20.0));
    assert_eq!(caps.iter().map(|r| r.glyphs.len()).sum::<usize>(), plain.iter().map(|r| r.glyphs.len()).sum::<usize>());
    assert_ne!(caps[0].glyphs, plain[0].glyphs, "small capital glyphs");
}

fn style() -> PageStyle {
    crate::settings::Settings::default().page_style(760.0, 980.0)
}

/// A book of `blocks` with one formula per key.
fn math_book(blocks: Vec<Block>, formulas: Vec<(&str, crate::math::MathNode)>) -> Book {
    let math: HashMap<String, crate::math::Formula> =
        formulas.into_iter().map(|(k, n)| (k.to_owned(), crate::math::Formula::new(n, false))).collect();
    Book { math: math.into(), ..book(blocks) }
}

fn with_formula(before: &str, key: &str, after: &str) -> StyledText {
    let text = format!("{before}\u{FFFC}{after}");
    let styles = vec![StyleRange { start: before.len(), end: before.len() + 3, style: Style::Math, target: Some(key.into()) }];
    StyledText { text, styles }
}

fn tall_fraction() -> crate::math::MathNode {
    use crate::math::{MathNode as N, TokenKind::Identifier};
    let tower = |inner: N| N::Frac { num: inner.into(), den: N::token("b", Identifier).into(), line: true };
    tower(tower(tower(N::token("a", Identifier))))
}

fn wide_row() -> crate::math::MathNode {
    use crate::math::{MathNode as N, TokenKind::Identifier};
    N::Row((0..200).map(|_| N::token("x", Identifier)).collect())
}

#[test]
fn a_line_is_as_tall_as_its_formula_and_the_others_keep_their_height() {
    let style = style();
    let filler = TEXT.repeat(2);
    let text = with_formula(&filler, "f", &filler);
    let b = math_book(vec![Block::Paragraph { text, kind: Kind::Body }], vec![("f", tall_fraction())]);
    let mut ts = typesetter(style);
    let layout = ts.layout(&b.chapters[0].blocks[0], &b).unwrap();
    let t = text_of(&layout);
    let heights: Vec<f32> = (0..t.lines.len()).map(|n| t.height_of(n)).collect();
    let tall = heights.iter().filter(|h| **h > t.line_height + 0.5).count();
    assert_eq!(tall, 1, "{heights:?}");
    assert_eq!(heights.iter().filter(|h| (**h - t.line_height).abs() < 0.01).count(), heights.len() - 1, "the others");
    assert!((t.height() - heights.iter().sum::<f32>()).abs() < 0.01);
    assert!((t.top(t.lines.len()) - t.height()).abs() < 0.01);
}

#[test]
fn a_paragraph_without_formulas_keeps_one_line_height() {
    let b = book(vec![paragraph(TEXT)]);
    let mut ts = typesetter(style());
    let layout = ts.layout(&b.chapters[0].blocks[0], &b).unwrap();
    assert!(text_of(&layout).tops.is_empty());
}

#[test]
fn a_formula_counts_as_one_word_on_its_line_and_draws_its_parts() {
    let text = with_formula("a ", "f", " b");
    let b = math_book(vec![Block::Paragraph { text, kind: Kind::Body }], vec![("f", tall_fraction())]);
    let style = style();
    let mut ts = typesetter(style);
    let l = paginate(&b, 0, &style, &mut ts);
    let p = l.render_body(0, &style);
    assert!(!p.strokes.is_empty(), "a fraction's rules");
    assert!(p.runs.iter().all(|r| r.glyphs.iter().all(|g| *g != 0)), "no missing glyph");
    let words = l.words(0, &style, &b);
    assert_eq!(words.len(), 3, "{words:?}");
    assert_eq!(words[1].end.offset - words[1].start.offset, 3, "the character");
}

#[test]
fn a_wide_formula_shrinks_and_opens_in_the_view_and_one_that_fits_does_not() {
    use crate::math::{MathNode as N, TokenKind::Identifier};
    let style = style();
    let blocks = vec![
        Block::Paragraph { text: with_formula("w ", "wide", ""), kind: Kind::Body },
        Block::Paragraph { text: with_formula("n ", "narrow", ""), kind: Kind::Body },
        Block::Formula { key: "wide".into() },
    ];
    let b = math_book(blocks, vec![("wide", wide_row()), ("narrow", N::token("x", Identifier))]);
    let mut ts = typesetter(style);
    let l = paginate(&b, 0, &style, &mut ts);
    let content = l.render_body(0, &style);
    let tables: Vec<Locator> =
        content.areas.iter().filter_map(|a| if let Target::Table(at) = a.target { Some(at) } else { None }).collect();
    assert_eq!(tables, [Locator { chapter: 0, block: 0, offset: 2 }, Locator { chapter: 0, block: 2, offset: 0 }]);
    for at in tables {
        let view = layout_table(&b, at, &mut ts).expect("the view");
        assert!(view.width > style.text_width(), "at the book's size");
        assert!(view.height > 0.0 && !view.content.runs.is_empty());
    }
}

#[test]
fn a_stretched_fence_is_a_polyline_on_the_page() {
    use crate::math::{MathNode as N, TokenKind::Number};
    let matrix = N::Matrix { rows: (0..3).map(|_| vec![N::token("1", Number); 3]).collect(), align: vec![], lines: vec![] };
    let fenced = N::Fenced { open: "(".into(), close: ")".into(), content: matrix.into() };
    let b = math_book(vec![Block::Formula { key: "m".into() }], vec![("m", fenced)]);
    let style = style();
    let mut ts = typesetter(style);
    let p = paginate(&b, 0, &style, &mut ts).render_body(0, &style);
    assert_eq!(p.paths.len(), 2);
    let inside = |x: f32| x >= 0.0 && x <= style.width;
    assert!(p.paths.iter().all(|l| l.points.iter().all(|q| inside(q[0]))), "on the page: {:?}", p.paths);
}

#[test]
fn formulas_read_as_their_linear_text() {
    use crate::math::{
        MathNode as N,
        TokenKind::{Identifier, Number},
    };
    let scripted = N::Scripts { base: N::token("a", Identifier).into(), sub: Some(N::token("11", Number).into()), sup: None };
    let text = with_formula("the ", "f", " element");
    let b = math_book(vec![Block::Paragraph { text, kind: Kind::Body }, Block::Formula { key: "f".into() }], vec![("f", scripted)]);
    let end = Locator { chapter: 1, ..Locator::default() };
    assert_eq!(b.text(Locator::default(), end, usize::MAX), "the a_11 element\na_11");
    let hits = crate::search::search(&b, "element");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].snippet.contains("a_11"), "{}", hits[0].snippet);
    assert_eq!(hits[0].start.offset, "the \u{FFFC} ".len(), "offsets count the character");
    assert!(crate::search::search(&b, "a_11").is_empty(), "not searched inside");
}

#[test]
fn a_tie_after_a_short_word_is_found_and_only_there() {
    let text = "Он шёл в\u{a0}лес и\u{a0}пел, 10\u{a0}000 —\u{a0}всё";
    let word = |w: &str| {
        let at = text.find(w).unwrap();
        (at, at + w.len())
    };
    let (a, b) = word("в\u{a0}лес");
    assert_eq!(tie_in(text, a, b), Some(a + "в".len()));
    let (a, b) = word("10\u{a0}000");
    assert_eq!(tie_in(text, a, b), None, "a number keeps its space");
    let (a, b) = word("—\u{a0}всё");
    assert_eq!(tie_in(text, a, b), None, "a dash keeps its space");
}

#[test]
fn a_tie_breaks_only_in_justified_text() {
    // A column where "о" would otherwise leave a hole: ragged text never breaks the tie.
    let text = "Слова слова слова о\u{a0}учительнице-одиночке слова слова слова слова о\u{a0}несправедливости".repeat(6);
    let b = book(vec![paragraph(&text)]);
    let ends_in_tie = |justify: bool| {
        let mut style = style();
        style.justify = justify;
        style.width = 330.0;
        let mut ts = typesetter(style);
        let l = ts.layout(&b.chapters[0].blocks[0], &b).unwrap();
        let t = text_of(&l);
        (1..t.starts.len()).any(|n| text[..t.starts[n]].trim_end().ends_with(" о"))
    };
    assert!(!ends_in_tie(false));
}
