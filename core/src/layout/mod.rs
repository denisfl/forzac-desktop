//! Typesetting: blocks → lines (Knuth–Plass with Liang hyphenation over HarfRust-shaped words) → pages → page contents
//! (positioned glyph runs, images, table rules, active areas) that a shell draws as is.
//!
//! Rules follow the Android app: 1.5 em first-line indent, justified body text with hyphenation, ragged verse and
//! headings without it, fixed line height for vertical rhythm, no lone line at the top or bottom of a page, a heading
//! kept with the next block, the chapter start lowered by two lines, images and table rows never split.

mod math;
mod page;
mod pages;
mod table;

use std::collections::HashMap;
use std::sync::Arc;

pub(crate) use math::is_accent_mark;
pub use page::{ChapterLayout, EndLines, Page, PageContent, PageImage, Rule, Word, end_page, layout_note, layout_preview, paginate};
pub use pages::{BookPages, CountControl};
pub use table::{TableView, layout_table};

use crate::fonts::{self, Face, Family, FontId, Glyph, Shaper};
use crate::hyphen::Hyphenator;
use crate::knuth_plass::{self, Break, INFINITY, Item};
use crate::math::Formula;
use crate::model::{Block, Book, Kind, Locator, Style, StyledText};
use math::{MathBox, MathItem, MathLayout, MathMetrics};

/// Page geometry and text parameters, in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PageStyle {
    pub width: f32,
    pub height: f32,
    pub margin_h: f32,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub text_size: f32,
    /// Line height of body text in em.
    pub line_height: f32,
    pub justify: bool,
    pub family: Family,
    /// A page of a two-page spread (`Settings::spread`): the left page's head is the book's title.
    pub spread: bool,
    /// What the screen takes from the page at its top and bottom edges (a phone's notch or Dynamic Island, its home
    /// indicator): the margins, the running head and the foot lie inside them. 0 on the desktop (`framed`).
    pub inset_top: f32,
    pub inset_bottom: f32,
    /// The chapter's title above the text, as on the desktop; the Android app's pages have none.
    pub running_head: bool,
}

impl PageStyle {
    /// The default page for a window: a column of at most 34 em (about 65 characters), centred, in PT Serif with
    /// the normal line spacing (the default settings, see `settings`).
    pub fn for_window(width: f32, height: f32, text_size: f32) -> Self {
        Self::column(width, height, text_size, 34.0, 0.07)
    }

    /// A page with the text column at most `measure` em wide and side margins of at least `share` of its width.
    pub fn column(width: f32, height: f32, text_size: f32, measure: f32, share: f32) -> Self {
        let margin_h = (share * width).max((width - text_size * measure) / 2.0);
        PageStyle {
            width,
            height,
            margin_h,
            margin_top: 56.0,
            margin_bottom: 56.0,
            text_size,
            line_height: 1.62,
            justify: true,
            family: Family::PtSerif,
            spread: false,
            inset_top: 0.0,
            inset_bottom: 0.0,
            running_head: true,
        }
    }

    /// The page on a screen that takes `top` and `bottom` from it, with or without the running head. The margins
    /// start inside what is taken; without the head they are the Android app's, 20 above the text and 40 below it.
    pub fn framed(self, top: f32, bottom: f32, running_head: bool) -> Self {
        let (own_top, own_bottom) = if running_head { (self.margin_top, self.margin_bottom) } else { (20.0, 40.0) };
        PageStyle {
            margin_top: top + own_top,
            margin_bottom: bottom + own_bottom,
            inset_top: top,
            inset_bottom: bottom,
            running_head,
            ..self
        }
    }

    pub fn text_width(&self) -> f32 {
        self.width - 2.0 * self.margin_h
    }

    pub fn text_height(&self) -> f32 {
        self.height - self.margin_top - self.margin_bottom
    }

    /// Where a bookmark ribbon hangs (its centre) and where the corner a click toggles a bookmark in starts: the ribbon
    /// beside the text column, in the middle of a margin narrower than 80 px; the corner from 44 px inside the column.
    pub fn ribbon(&self) -> (f32, f32) {
        let right = self.width - self.margin_h;
        (right + (self.margin_h / 2.0).min(40.0), right - 44.0)
    }

    /// The ribbon's width in "Scroll", wholly in the right margin: 16 px, narrower in a narrow margin, at least 8 px.
    pub fn slot_ribbon_width(&self) -> f32 {
        (self.margin_h - 4.0).clamp(8.0, 16.0)
    }
}

/// Which theme colour a run is drawn in; the shell maps it, so typesetting does not depend on the theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Ink {
    Text = 0,
    Link = 1,
    Secondary = 2,
}

/// What an active area on a page leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// A note id in `Book::notes`.
    Note(String),
    /// A key in `Book::links`.
    Link(String),
    /// An image at least a third of the column wide, by its id in `Book::images`: it opens in the view.
    Image(String),
    /// A table, by its first row, or a formula shrunk to the column, by its place: it opens in the view (`layout_table`).
    Table(Locator),
    /// A highlight, by its start. The core never sets it: the shells add their highlights' lines to a page's areas.
    Highlight(Locator),
    /// The end page's month: the reading stats (`reading-stats`).
    Stats,
}

impl Target {
    /// An image or a table, which opens in the view rather than as a note or a link.
    pub fn is_viewable(&self) -> bool {
        matches!(self, Target::Image(_) | Target::Table(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    fn offset(self, dx: f32, dy: f32) -> Rect {
        Rect { x: self.x + dx, y: self.y + dy, ..self }
    }

    fn union(self, r: Rect) -> Rect {
        let (x, y) = (self.x.min(r.x), self.y.min(r.y));
        Rect { x, y, w: (self.x + self.w).max(r.x + r.w) - x, h: (self.y + self.h).max(r.y + r.h) - y }
    }
}

/// Glyphs of one font, size and ink. Positions are glyph origins on the baseline, y down.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphRun {
    pub font: FontId,
    pub size: f32,
    pub ink: Ink,
    pub glyphs: Vec<u16>,
    pub positions: Vec<[f32; 2]>,
}

impl GlyphRun {
    fn offset(&self, dx: f32, dy: f32) -> GlyphRun {
        GlyphRun { positions: self.positions.iter().map(|p| [p[0] + dx, p[1] + dy]).collect(), ..self.clone() }
    }
}

/// A line through struck-out text — a filled rectangle in an ink — or a list task's box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub rect: Rect,
    pub ink: Ink,
    pub shape: Shape,
}

/// What a [`Stroke`] draws in its rectangle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Fill = 0,
    /// A task's box (`☐`), drawn as on Android: an outline with rounded corners (a fifth of the side), the line a
    /// tenth of the side.
    Box = 1,
    /// A done task's box (`☑`): the box with a check mark through (0.24, 0.52), (0.43, 0.72), (0.78, 0.30) of it.
    Checked = 2,
}

/// A polyline of a formula, its points in page coordinates: a root sign, a stretched fence.
#[derive(Debug, Clone, PartialEq)]
pub struct Path {
    pub points: Vec<[f32; 2]>,
    pub width: f32,
    pub ink: Ink,
}

impl Path {
    fn offset(&self, dx: f32, dy: f32) -> Path {
        Path { points: self.points.iter().map(|p| [p[0] + dx, p[1] + dy]).collect(), ..*self }
    }
}

/// A note marker or a link on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub rect: Rect,
    pub target: Target,
}

/// Blocks of one group (verse lines, epigraph paragraphs, rows of one table) go without spacing between them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Kind(Kind),
    EmptyLine,
    /// Rows of the table at this address.
    Table(usize),
    /// Never shares spacing with a neighbour (images).
    Alone,
}

/// One line: its runs and active areas relative to the line's left edge and baseline.
#[derive(Debug, Clone, Default)]
pub(super) struct Line {
    runs: Vec<GlyphRun>,
    areas: Vec<Area>,
    /// Lines through struck-out text.
    strokes: Vec<Stroke>,
    /// Each glyph's text offset (bytes into the block), x and advance: where a range of the text is, for marks.
    glyphs: Vec<(u32, f32, f32)>,
    /// A formula's polylines.
    paths: Vec<Path>,
    /// How far the line's formulas reach above and below the baseline.
    math: Option<(f32, f32)>,
    /// Formulas shrunk to the column, which open in the view: their text offset and rectangle.
    shrunk: Vec<(usize, Rect)>,
}

/// Lines of a paragraph set at one width.
struct TextLayout {
    lines: Vec<Line>,
    /// Byte offset in the block text where each line starts: page start → `Locator`.
    starts: Vec<usize>,
    line_height: f32,
    baseline: f32,
    /// Lines taller than the others (formulas): each line's top and the bottom of the last, and each baseline. Empty in
    /// a paragraph without formulas, whose lines are all `line_height` high.
    tops: Vec<f32>,
    baselines: Vec<f32>,
}

impl TextLayout {
    fn height(&self) -> f32 {
        self.top(self.lines.len())
    }

    /// The top of line `n`, below the paragraph's top; the bottom of the last for `n` past it.
    fn top(&self, n: usize) -> f32 {
        if self.tops.is_empty() { n as f32 * self.line_height } else { self.tops[n] }
    }

    /// The height of lines `[a, b)`.
    fn span(&self, a: usize, b: usize) -> f32 {
        if self.tops.is_empty() { (b - a) as f32 * self.line_height } else { self.tops[b] - self.tops[a] }
    }

    /// The baseline of line `n`, below its top.
    fn baseline_of(&self, n: usize) -> f32 {
        if self.baselines.is_empty() { self.baseline } else { self.baselines[n] - self.tops[n] }
    }

    fn height_of(&self, n: usize) -> f32 {
        self.span(n, n + 1)
    }

    /// The first line whose top is at or below `y`; the line count when none is.
    fn line_from(&self, y: f32) -> usize {
        if self.tops.is_empty() {
            ((y / self.line_height).ceil().max(0.0) as usize).min(self.lines.len())
        } else {
            self.tops[..self.lines.len()].partition_point(|&top| top < y)
        }
    }

    /// Makes room for the lines' formulas, with `pad` above and below.
    fn fit_formulas(&mut self, pad: f32) {
        if self.lines.iter().all(|l| l.math.is_none()) {
            return;
        }
        let below = self.line_height - self.baseline;
        let mut y = 0.0;
        for line in &self.lines {
            let (ascent, descent) = line.math.unwrap_or_default();
            let (up, down) = (self.baseline.max(ascent + pad), below.max(descent + pad));
            self.tops.push(y);
            self.baselines.push(y + up);
            y += up + down;
        }
        self.tops.push(y);
    }
}

/// A cell of a table row, its top-left corner relative to the row, and where its text starts in the row's text.
struct Cell {
    text: TextLayout,
    x: f32,
    y: f32,
    offset: usize,
}

enum Content {
    Text(TextLayout),
    Empty,
    Image {
        id: String,
        w: f32,
        h: f32,
    },
    /// A display formula: its parts from the left edge and the baseline, `baseline` below the block's top; shrunk to the
    /// column, it opens in the view.
    Formula {
        line: Line,
        w: f32,
        h: f32,
        baseline: f32,
        shrunk: bool,
    },
    /// Row `row` of its table. Rule strengths: 0 none, 1 light between rows, 2 medium under the header, 3 heavy above and
    /// below the table.
    Row {
        row: usize,
        cells: Vec<Cell>,
        rules: (u8, u8),
        height: f32,
        width: f32,
    },
}

/// A typeset block.
pub struct BlockLayout {
    content: Content,
    x: f32,
    group: Group,
    space_before: f32,
    space_after: f32,
    keep_with_next: bool,
}

impl BlockLayout {
    fn height(&self) -> f32 {
        match &self.content {
            Content::Text(t) => t.height(),
            Content::Empty => 0.0,
            Content::Image { h, .. } | Content::Formula { h, .. } => *h,
            Content::Row { height, .. } => *height,
        }
    }

    /// Images and table rows are never split between pages.
    fn atomic(&self) -> bool {
        matches!(self.content, Content::Image { .. } | Content::Row { .. } | Content::Formula { .. })
    }

    fn line_count(&self) -> usize {
        match &self.content {
            Content::Text(t) => t.lines.len(),
            _ => 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Align {
    Left,
    Center,
    Right,
}

/// What an item of the paragraph stands for, beyond its width.
#[derive(Clone, Copy)]
enum Meta {
    Plain,
    Indent,
    /// Text `[start, end)` of the paragraph.
    Text(usize, usize),
    /// A hyphenation point: the hyphen is drawn in the style of this piece when the line breaks here.
    Hyphen(usize),
}

/// A word, or the part of it in one style and one font, shaped as a whole: kerning inside the word is kept across
/// syllables.
struct Piece {
    start: usize,
    font: FontId,
    size: f32,
    rise: f32,
    scale: f32,
    /// Ascender and descender in pixels, for the active area of a marker or link.
    ascent: f32,
    descent: f32,
    segment: usize,
    glyphs: Arc<[Glyph]>,
    /// A formula: `glyphs` is one stand-in for its width.
    formula: Option<Arc<Fitted>>,
}

/// A formula typeset for a column.
pub(super) struct Fitted {
    line: Line,
    width: f32,
    ascent: f32,
    descent: f32,
    shrunk: bool,
}

/// A run of one style: face (or the monospace face), size, raise, ink, target and strikethrough.
#[derive(Clone)]
struct Segment {
    start: usize,
    end: usize,
    face: Face,
    mono: bool,
    strike: bool,
    size: f32,
    rise: f32,
    ink: Ink,
    target: Option<Target>,
    /// Set with the font's own small capitals (`smcp`).
    small_caps: bool,
    /// A formula's key in `Book::math`.
    formula: Option<String>,
}

#[derive(Clone, Copy)]
struct Spec {
    width: f32,
    x: f32,
    align: Align,
    justify: bool,
    hyphenate: bool,
    group: Group,
    space_before: f32,
    space_after: f32,
    indent: bool,
    /// How far lines after the first start right of the first: a list item's wrapped lines under its text, not its
    /// marker.
    hang: f32,
    /// Verse: the part of a line that does not fit goes on 1 em right of the line's start (`verse_breaks`).
    hanging: bool,
    keep_with_next: bool,
    italic: bool,
    bold: bool,
    /// Code: the monospace face.
    mono: bool,
    scale: f32,
    line_scale: f32,
}

/// Lays out blocks for one page style. Holds the shaping caches; one per thread.
pub struct Typesetter {
    style: PageStyle,
    shaper: Shaper,
    hyphenator: Option<Arc<Hyphenator>>,
    /// Column geometry per table, by the table's address: computed once per table.
    tables: HashMap<usize, Arc<table::Geometry>>,
    /// Body line height: the unit of vertical spacing.
    pub line_height: f32,
    /// The fonts of the four faces in the style's family.
    faces: [FontId; 4],
    /// The monospace font for code; the regular face when it cannot be read.
    mono: FontId,
    /// The book's formulas, as of the last block; typeset ones by key, size, width and whether they are display ones.
    formulas: Arc<HashMap<String, Formula>>,
    fitted: HashMap<(String, u32, u32, bool), Arc<Fitted>>,
    /// The width formulas of the paragraph being set shrink to.
    formula_width: f32,
}

impl Typesetter {
    pub fn new(style: PageStyle, hyphenator: Option<Arc<Hyphenator>>) -> Self {
        let line_height = (style.text_size * style.line_height).floor();
        let faces = Face::ALL.map(|f| style.family.face(f));
        let mono = fonts::mono().unwrap_or(faces[0]);
        Typesetter {
            style,
            shaper: Shaper::new(),
            hyphenator,
            tables: HashMap::new(),
            line_height,
            faces,
            mono,
            formulas: Arc::default(),
            fitted: HashMap::new(),
            formula_width: 0.0,
        }
    }

    /// The font of `face` in the style's family.
    fn font_of(&self, face: Face) -> FontId {
        self.faces[face as usize]
    }

    /// The font a segment is set in.
    fn segment_font(&self, seg: &Segment) -> FontId {
        if seg.mono { self.mono } else { self.font_of(seg.face) }
    }

    pub fn style(&self) -> &PageStyle {
        &self.style
    }

    pub fn hyphenator(&self) -> Option<Arc<Hyphenator>> {
        self.hyphenator.clone()
    }

    fn base_spec(&self) -> Spec {
        Spec {
            width: self.style.text_width(),
            x: 0.0,
            align: Align::Left,
            justify: false,
            hyphenate: true,
            group: Group::Kind(Kind::Body),
            space_before: 0.0,
            space_after: 0.0,
            indent: false,
            hang: 0.0,
            hanging: false,
            keep_with_next: false,
            italic: false,
            bold: false,
            mono: false,
            scale: 1.0,
            line_scale: 1.0,
        }
    }

    /// `None` for a block that takes no room: an image that is missing or cannot be read.
    pub fn layout(&mut self, block: &Block, book: &Book) -> Option<BlockLayout> {
        self.use_formulas(book);
        let w = self.style.text_width();
        let lh = self.line_height;
        let half = lh / 2.0;
        let base = self.base_spec();
        let justify = self.style.justify;
        match block {
            Block::EmptyLine => Some(BlockLayout {
                content: Content::Empty,
                x: 0.0,
                group: Group::EmptyLine,
                space_before: 0.0,
                space_after: 0.0,
                keep_with_next: false,
            }),
            Block::Image { id } => self.image(id, book),
            Block::TableRow { table, row } => Some(self.table_row(table, *row)),
            Block::Formula { key } => self.formula_block(key),
            Block::Heading { text, level } => Some(self.make(
                text,
                Spec {
                    align: Align::Center,
                    hyphenate: false,
                    group: Group::Kind(Kind::Subtitle),
                    space_before: lh,
                    space_after: lh,
                    keep_with_next: true,
                    bold: true,
                    scale: if *level <= 1 { 1.35 } else { 1.15 },
                    line_scale: 1.15 / self.style.line_height,
                    ..base
                },
            )),
            Block::Paragraph { text, kind } => {
                let spec = match kind {
                    Kind::Body => Spec { justify, indent: true, ..base },
                    Kind::Cite => Spec {
                        width: w * 0.92,
                        x: w * 0.08,
                        justify,
                        indent: true,
                        group: Group::Kind(Kind::Cite),
                        space_before: half,
                        space_after: half,
                        ..base
                    },
                    Kind::Epigraph => Spec {
                        width: w * 0.7,
                        x: w * 0.3,
                        group: Group::Kind(Kind::Epigraph),
                        space_before: half,
                        italic: true,
                        scale: 0.92,
                        ..base
                    },
                    Kind::TextAuthor => {
                        Spec { align: Align::Right, group: Group::Kind(Kind::Epigraph), space_after: lh, scale: 0.92, ..base }
                    }
                    Kind::Verse => Spec {
                        width: w * 0.88,
                        x: w * 0.12,
                        hyphenate: false,
                        hanging: true,
                        group: Group::Kind(Kind::Verse),
                        space_before: half,
                        space_after: half,
                        ..base
                    },
                    Kind::Subtitle => Spec {
                        align: Align::Center,
                        hyphenate: false,
                        group: Group::Kind(Kind::Subtitle),
                        space_before: lh,
                        space_after: half,
                        keep_with_next: true,
                        bold: true,
                        ..base
                    },
                    Kind::Code => Spec {
                        hyphenate: false,
                        group: Group::Kind(Kind::Code),
                        space_before: half,
                        space_after: half,
                        mono: true,
                        scale: 0.85,
                        ..base
                    },
                    // As on Android: ragged right, no first-line indent, a nested item further right (four levels at
                    // most), wrapped lines under the text after the marker.
                    Kind::ListItem(level) => {
                        let x = (*level).min(MAX_LIST_LEVEL) as f32 * self.style.text_size * 1.5;
                        let hang = self.marker_width(text, &base);
                        Spec { width: w - x, x, hang, group: Group::Kind(Kind::ListItem(0)), space_before: half, space_after: half, ..base }
                    }
                };
                let mut layout = self.make(text, spec);
                if let (Kind::ListItem(_), Content::Text(lines)) = (kind, &mut layout.content) {
                    task_box(lines, &text.text, self.style.text_size);
                }
                Some(layout)
            }
        }
    }

    /// The width of a list item's marker and its space ("• ", "1. ", "☐ "), shaped as the paragraph shapes it (a task's
    /// box comes from a fallback font): where its wrapped lines start.
    fn marker_width(&mut self, text: &StyledText, base: &Spec) -> f32 {
        let Some(space) = text.text.find(' ') else { return 0.0 };
        let marker = StyledText { text: text.text[..space].to_owned(), styles: Vec::new() };
        let probe = self.text(&marker, base);
        let end = probe.lines.first().and_then(|l| l.glyphs.last()).map_or(0.0, |&(_, x, advance)| x + advance);
        end + self.width_of(self.font_of(Face::Regular), " ", self.style.text_size)
    }

    /// One logical pixel per image pixel, scaled down to the column and the page; never split.
    fn image(&mut self, id: &str, book: &Book) -> Option<BlockLayout> {
        let image = book.images.get(id)?;
        let (iw, ih) = crate::images::size(&image.bytes)?;
        if iw <= 0.0 || ih <= 0.0 {
            return None;
        }
        let scale = 1f32.min(self.style.text_width() / iw).min(self.style.text_height() / ih);
        let (w, h) = (iw * scale, ih * scale);
        let half = self.line_height / 2.0;
        Some(BlockLayout {
            content: Content::Image { id: id.to_owned(), w, h },
            x: (self.style.text_width() - w) / 2.0,
            group: Group::Alone,
            space_before: half,
            space_after: half,
            keep_with_next: false,
        })
    }

    fn make(&mut self, text: &StyledText, spec: Spec) -> BlockLayout {
        let layout = self.text(text, &spec);
        BlockLayout {
            content: Content::Text(layout),
            x: spec.x,
            group: spec.group,
            space_before: spec.space_before,
            space_after: spec.space_after,
            keep_with_next: spec.keep_with_next,
        }
    }

    /// A paragraph set into lines of `spec.width`. The first-line indent is the first line's only: lines after a line
    /// break (`br`) start at the edge, as in HTML.
    fn text(&mut self, text: &StyledText, spec: &Spec) -> TextLayout {
        let size = self.style.text_size * spec.scale;
        self.formula_width = spec.width;
        let mut segments = segments(text, size, spec.italic, spec.bold, spec.mono);
        let shown = self.small_caps(&text.text, &mut segments);
        let shown = shown.as_deref().unwrap_or(&text.text);
        let indent = if spec.indent { self.style.text_size * 1.5 } else { 0.0 };
        let (items, meta, pieces) = self.items(shown, &segments, indent, spec.justify, spec.hyphenate, spec.mono);
        let (breaks, hangs) = if spec.hanging {
            verse_breaks(&items, shown, size, spec.width)
        } else {
            let breaks = knuth_plass::break_lines(&items, |line| if line == 0 { spec.width } else { spec.width - spec.hang });
            let hangs = (0..breaks.len()).map(|n| if n == 0 { 0.0 } else { spec.hang }).collect();
            (breaks, hangs)
        };
        let (lines, starts) = self.lines(&items, &meta, &pieces, &segments, &breaks, &hangs, spec);

        let line_height = (size * self.style.line_height * spec.line_scale).floor();
        let face = segments.first().map_or(self.font_of(Face::Regular), |s| self.segment_font(s));
        let (asc, desc) = self.shaper.line_metrics(face);
        let units = size / self.shaper.units_per_em(face);
        let baseline = (line_height - (asc - desc) * units) / 2.0 + asc * units;
        let mut layout = TextLayout { lines, starts, line_height, baseline, tops: Vec::new(), baselines: Vec::new() };
        layout.fit_formulas(size * FORMULA_PAD);
        layout
    }

    /// The formulas of `book` from now on.
    pub(super) fn use_formulas(&mut self, book: &Book) {
        if !Arc::ptr_eq(&self.formulas, &book.math) {
            self.formulas = book.math.clone();
            self.fitted.clear();
        }
    }

    /// Formula `key` at `size`, shrunk to `width` when wider, though not below [`MIN_FORMULA_SCALE`].
    fn fitted(&mut self, key: &str, size: f32, width: f32, display: bool) -> Option<Arc<Fitted>> {
        let cache = (key.to_owned(), size.to_bits(), width.to_bits(), display);
        if let Some(f) = self.fitted.get(&cache) {
            return Some(f.clone());
        }
        let formulas = self.formulas.clone();
        let node = &formulas.get(key)?.node;
        let mut set = MathLayout::new(self, size, display).layout(node);
        let shrunk = set.width > width && set.width > 0.0;
        if shrunk {
            let smaller = size * MIN_FORMULA_SCALE.max(width / set.width * 0.98);
            set = MathLayout::new(self, smaller, display).layout(node);
        }
        let fitted = Arc::new(self.formula_line(&set, shrunk));
        self.fitted.insert(cache, fitted.clone());
        Some(fitted)
    }

    /// A typeset formula as what a page draws.
    fn formula_line(&mut self, set: &MathBox, shrunk: bool) -> Fitted {
        let mut line = Line { math: Some((set.ascent, set.descent)), ..Line::default() };
        for item in &set.items {
            match item {
                MathItem::Text { text, x, y, size, italic, bold } => {
                    let mut at = *x;
                    for (font, glyphs, scale) in self.formula_runs(text, *size, *italic, *bold) {
                        for g in glyphs.iter() {
                            let position = [at + g.x_offset as f32 * scale, y - g.y_offset as f32 * scale];
                            push_glyph(&mut line.runs, font, *size, Ink::Text, g.id, position);
                            at += g.advance as f32 * scale;
                        }
                    }
                }
                MathItem::Rule { x, y, w, h } => {
                    line.strokes.push(Stroke { rect: Rect { x: *x, y: *y, w: *w, h: *h }, ink: Ink::Text, shape: Shape::Fill })
                }
                MathItem::Path { points, width } => line.paths.push(Path { points: points.clone(), width: *width, ink: Ink::Text }),
            }
        }
        Fitted { line, width: set.width, ascent: set.ascent, descent: set.descent, shrunk }
    }

    /// A token of a formula shaped in the book's face, the math face for what it lacks, each with its pixels per font unit.
    fn formula_runs(&mut self, text: &str, size: f32, italic: bool, bold: bool) -> Vec<(FontId, Arc<[Glyph]>, f32)> {
        let base = self.font_of(Face::of(italic, bold));
        let mut runs = Vec::new();
        let (mut start, mut run_font) = (0, None);
        for (at, ch) in text.char_indices().chain([(text.len(), '\0')]) {
            let font = (at < text.len()).then(|| fonts::math_font_for(base, ch));
            if font != run_font {
                if let Some(f) = run_font.filter(|_| at > start) {
                    let scale = size / self.shaper.units_per_em(f);
                    runs.push((f, self.shaper.shape(f, &text[start..at]), scale));
                }
                (start, run_font) = (at, font);
            }
        }
        runs
    }

    /// A display formula: centred, half a line around it, never split.
    fn formula_block(&mut self, key: &str) -> Option<BlockLayout> {
        let (width, half) = (self.style.text_width(), self.line_height / 2.0);
        let f = self.fitted(key, self.style.text_size, width, true)?;
        let pad = self.line_height * 0.25;
        Some(BlockLayout {
            content: Content::Formula {
                line: f.line.clone(),
                w: f.width,
                h: f.ascent + f.descent + 2.0 * pad,
                baseline: pad + f.ascent,
                shrunk: f.shrunk,
            },
            x: ((width - f.width) / 2.0).max(0.0),
            group: Group::Alone,
            space_before: half,
            space_after: half,
            keep_with_next: false,
        })
    }

    /// Formula `key` set at the typesetter's text size for the view: not shrunk.
    pub(super) fn formula_view(&mut self, key: &str, display: bool) -> Option<(Line, f32, f32, f32)> {
        let f = self.fitted(key, self.style.text_size, f32::MAX, display)?;
        Some((f.line.clone(), f.width, f.ascent, f.descent))
    }

    /// The widest formula of `text` and the width of them all, at `size`: for a table's columns.
    pub(super) fn formula_widths(&mut self, text: &StyledText, size: f32) -> (f32, f32) {
        let (mut widest, mut all) = (0f32, 0.0);
        for key in text.styles.iter().filter(|s| s.style == Style::Math).filter_map(|s| s.target.as_deref()) {
            if let Some(f) = self.fitted(key, size, f32::MAX, false) {
                widest = widest.max(f.width);
                all += f.width;
            }
        }
        (widest, all)
    }

    /// Small capitals of a font without its own (`smcp`): lower-case letters set as capitals at
    /// [`SMALL_CAPS_SCALE`] of the size, in a copy of the text for typesetting only. A letter whose capital is longer
    /// ("ß") stays: the copy has the text's length, so offsets, marks and the `Locator` are the text's. `None` when no
    /// letter changed; segments in a font with small capitals keep their flag and are shaped with them.
    fn small_caps(&mut self, text: &str, segments: &mut Vec<Segment>) -> Option<String> {
        if !segments.iter().any(|s| s.small_caps) {
            return None;
        }
        let mut shown: Option<String> = None;
        let mut out = Vec::with_capacity(segments.len());
        for seg in std::mem::take(segments) {
            if !seg.small_caps || self.shaper.has_small_caps(self.segment_font(&seg)) {
                out.push(seg);
                continue;
            }
            // Runs of replaced letters and of the rest, each a segment of its own size.
            let mut run: Option<(usize, bool)> = None;
            for (offset, c) in text[seg.start..seg.end].char_indices().chain([(seg.end - seg.start, '\0')]) {
                let at = seg.start + offset;
                let capital = if at < seg.end { capital_of(c) } else { None };
                if let Some(capital) = capital {
                    let shown = shown.get_or_insert_with(|| text.to_owned());
                    shown.replace_range(at..at + c.len_utf8(), capital.encode_utf8(&mut [0; 4]));
                }
                let reduced = capital.is_some();
                match run {
                    Some((start, r)) if at == seg.end || r != reduced => {
                        let size = if r { seg.size * SMALL_CAPS_SCALE } else { seg.size };
                        out.push(Segment { start, end: at, size, small_caps: false, ..seg.clone() });
                        run = Some((at, reduced));
                    }
                    None => run = Some((at, reduced)),
                    _ => {}
                }
            }
        }
        *segments = out;
        shown
    }

    /// The paragraph as boxes (syllables), glue (spaces) and penalties (hyphenation points, breaks after dashes). In
    /// `code` the spaces that start a line are boxes, so its indentation stays.
    #[allow(clippy::too_many_arguments)]
    fn items(
        &mut self,
        text: &str,
        segments: &[Segment],
        indent: f32,
        justify: bool,
        hyphenate: bool,
        code: bool,
    ) -> (Vec<Item>, Vec<Meta>, Vec<Piece>) {
        let mut items = Vec::new();
        let mut meta = Vec::new();
        let mut pieces = Vec::new();
        if indent > 0.0 {
            items.push(Item::Box { width: indent });
            meta.push(Meta::Indent);
        }
        let mut i = 0;
        while i < text.len() {
            let c = text[i..].chars().next().unwrap();
            if c == '\n' {
                items.push(Item::Glue { width: 0.0, stretch: 100_000.0, shrink: 0.0 });
                items.push(Item::Penalty { width: 0.0, penalty: -INFINITY, flagged: false });
                meta.extend([Meta::Plain, Meta::Plain]);
                i += 1;
                continue;
            }
            if c == EM_SPACE {
                // A verse line's indent: exactly 1 em, whatever the font has (most book faces lack the character).
                items.push(Item::Box { width: segments[segment_at(segments, i)].size });
                meta.push(Meta::Plain);
                i += c.len_utf8();
                continue;
            }
            if c == ' ' {
                let seg = &segments[segment_at(segments, i)];
                let space = self.width_of(self.segment_font(seg), " ", seg.size);
                let line_start = text[..i].trim_end_matches(' ').is_empty() || text[..i].trim_end_matches(' ').ends_with('\n');
                if code && line_start {
                    items.push(Item::Box { width: space });
                    meta.push(Meta::Plain);
                } else if justify {
                    items.push(Item::Glue { width: space, stretch: space * 0.5, shrink: space * 0.33 });
                    meta.push(Meta::Plain);
                } else {
                    // Ragged right (Knuth): the stretch lives in the break, so lines keep natural spacing.
                    items.push(Item::Glue { width: 0.0, stretch: space * 3.0, shrink: 0.0 });
                    items.push(Item::Penalty { width: 0.0, penalty: 0.0, flagged: false });
                    items.push(Item::Glue { width: space, stretch: -space * 3.0, shrink: 0.0 });
                    meta.extend([Meta::Plain, Meta::Plain, Meta::Plain]);
                }
                i += 1;
                continue;
            }
            let end = text[i..].find([' ', '\n', EM_SPACE]).map_or(text.len(), |e| i + e);
            let penalty = if justify { 50.0 } else { 300.0 };
            // A tie after a short word (`typography::normalize`) may break at a cost, which pays only where the line would
            // otherwise be set with holes (Android's `justify-gaps`). Justified text only: a ragged line has no holes.
            if let Some(at) = tie_in(text, i, end).filter(|_| justify) {
                self.word(text, segments, (i, at), hyphenate, penalty, &mut items, &mut meta, &mut pieces);
                let seg = &segments[segment_at(segments, at)];
                // As wide as the no-break space was inside the word, so a tie that holds sets as before.
                let space = self.width_of(self.segment_font(seg), "\u{a0}", seg.size);
                items.push(Item::Penalty { width: 0.0, penalty: TIE_COST, flagged: false });
                items.push(Item::Glue { width: space, stretch: 0.0, shrink: 0.0 });
                meta.extend([Meta::Plain, Meta::Plain]);
                i = at + NBSP.len_utf8();
                continue;
            }
            self.word(text, segments, (i, end), hyphenate, penalty, &mut items, &mut meta, &mut pieces);
            i = end;
        }
        // End of paragraph: the last line is not stretched.
        items.push(Item::Penalty { width: 0.0, penalty: INFINITY, flagged: false });
        items.push(Item::Glue { width: 0.0, stretch: 100_000.0, shrink: 0.0 });
        items.push(Item::Penalty { width: 0.0, penalty: -INFINITY, flagged: false });
        meta.extend([Meta::Plain, Meta::Plain, Meta::Plain]);
        (items, meta, pieces)
    }

    /// Pieces of the word `[start, end)`: one per style segment and font. Characters the book face lacks are shaped
    /// with a fallback font (`fonts::font_for`).
    fn word_pieces(&mut self, text: &str, segments: &[Segment], (start, end): (usize, usize), pieces: &mut Vec<Piece>) {
        for (index, seg) in segments.iter().enumerate().filter(|(_, s)| s.start < end && s.end > start) {
            let (a, b) = (seg.start.max(start), seg.end.min(end));
            if let Some(key) = &seg.formula {
                if let Some(f) = self.fitted(key, seg.size, self.formula_width, false) {
                    // One stand-in glyph for the formula's width, on a fine scale, so that the line sees a character.
                    let stand_in = Glyph { id: 1, advance: (f.width * 64.0).round() as i32, x_offset: 0, y_offset: 0, cluster: 0 };
                    let glyphs: Arc<[Glyph]> = Arc::from([stand_in]);
                    pieces.push(Piece {
                        start: a,
                        font: self.segment_font(seg),
                        size: seg.size,
                        rise: 0.0,
                        scale: 1.0 / 64.0,
                        ascent: f.ascent,
                        descent: f.descent,
                        segment: index,
                        glyphs,
                        formula: Some(f),
                    });
                }
                continue;
            }
            let base = self.segment_font(seg);
            // Nearly always the book face has every character: no glyph 0 (.notdef), and the shape is cached.
            let whole = self.piece(text, a, b, base, seg, index);
            if whole.glyphs.iter().all(|g| g.id != 0) {
                pieces.push(whole);
                continue;
            }
            let mut run_start = a;
            let mut run_font = None;
            for (offset, ch) in text[a..b].char_indices().chain([(b - a, '\0')]) {
                let at = a + offset;
                let font = if at == b { None } else { Some(fonts::font_for(base, ch)) };
                if font != run_font {
                    if let Some(f) = run_font.filter(|_| at > run_start) {
                        pieces.push(self.piece(text, run_start, at, f, seg, index));
                    }
                    run_start = at;
                    run_font = font;
                }
            }
        }
    }

    fn piece(&mut self, text: &str, a: usize, b: usize, font: FontId, seg: &Segment, segment: usize) -> Piece {
        let glyphs = self.shaper.shape_as(font, &text[a..b], seg.small_caps);
        let scale = seg.size / self.shaper.units_per_em(font);
        let (asc, desc) = self.shaper.line_metrics(font);
        Piece {
            start: a,
            font,
            size: seg.size,
            rise: seg.rise,
            scale,
            ascent: asc * scale,
            descent: -desc * scale,
            segment,
            glyphs,
            formula: None,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn word(
        &mut self,
        text: &str,
        segments: &[Segment],
        (start, end): (usize, usize),
        hyphenate: bool,
        penalty: f32,
        items: &mut Vec<Item>,
        meta: &mut Vec<Meta>,
        pieces: &mut Vec<Piece>,
    ) {
        let first_piece = pieces.len();
        self.word_pieces(text, segments, (start, end), pieces);
        let word_pieces = &pieces[first_piece..];

        // Break points inside the word.
        let mut cuts: Vec<(usize, Cut)> = Vec::new();
        let chars: Vec<(usize, char)> = text[start..end].char_indices().map(|(o, c)| (start + o, c)).collect();
        let mut k = 0;
        while k < chars.len() {
            if chars[k].1.is_alphabetic() {
                let run_start = k;
                while k < chars.len() && chars[k].1.is_alphabetic() {
                    k += 1;
                }
                if let (true, Some(h)) = (hyphenate && k - run_start >= 5, &self.hyphenator) {
                    let letters: Vec<char> = chars[run_start..k].iter().map(|(_, c)| *c).collect();
                    cuts.extend(h.hyphenate(&letters).into_iter().map(|p| (chars[run_start + p].0, Cut::Hyphen)));
                }
            } else {
                if matches!(chars[k].1, '-' | '—') && k > 0 && k + 1 < chars.len() {
                    cuts.push((chars[k + 1].0, Cut::Break));
                }
                k += 1;
            }
        }
        // Chinese and Japanese have no spaces: a line may break between characters, but not before closing
        // punctuation or after opening punctuation (kinsoku).
        for pair in chars.windows(2) {
            let (a, b) = (pair[0].1, pair[1].1);
            if (is_ideographic(a) || is_ideographic(b)) && !NO_LINE_START.contains(b) && !NO_LINE_END.contains(a) {
                cuts.push((pair[1].0, Cut::Ideographic));
            }
        }
        // Only where a glyph cluster starts: never inside a ligature.
        cuts.retain(|(at, _)| word_pieces.iter().any(|p| p.glyphs.iter().any(|g| p.start + g.cluster as usize == *at)));
        cuts.sort_by_key(|c| c.0);
        cuts.dedup_by_key(|c| c.0);

        let mut at = start;
        for (pos, cut) in cuts.into_iter().chain([(end, Cut::Break)]) {
            items.push(Item::Box { width: span_width(word_pieces, at, pos) });
            meta.push(Meta::Text(at, pos));
            if pos < end {
                if cut == Cut::Ideographic {
                    // A little stretch between characters, so justified lines without spaces can fill the column.
                    let size = segments[segment_at(segments, pos)].size;
                    items.push(Item::Glue { width: 0.0, stretch: size * 0.1, shrink: 0.0 });
                    meta.push(Meta::Plain);
                } else if cut == Cut::Hyphen {
                    let index = first_piece + word_pieces.iter().rposition(|p| p.start < pos).unwrap_or(0);
                    let piece = &pieces[index];
                    let width = self.width_of(self.segment_font(&segments[piece.segment]), "-", piece.size);
                    items.push(Item::Penalty { width, penalty, flagged: true });
                    meta.push(Meta::Hyphen(index));
                } else {
                    items.push(Item::Penalty { width: 0.0, penalty: 0.0, flagged: false });
                    meta.push(Meta::Plain);
                }
            }
            at = pos;
        }
    }

    fn width_of(&mut self, font: FontId, s: &str, size: f32) -> f32 {
        let scale = size / self.shaper.units_per_em(font);
        self.shaper.shape(font, s).iter().map(|g| g.advance as f32 * scale).sum()
    }

    #[allow(clippy::too_many_arguments)]
    fn lines(
        &mut self,
        items: &[Item],
        meta: &[Meta],
        pieces: &[Piece],
        segments: &[Segment],
        breaks: &[Break],
        hangs: &[f32],
        spec: &Spec,
    ) -> (Vec<Line>, Vec<usize>) {
        let mut lines = Vec::new();
        let mut starts = Vec::new();
        let mut from = 0;
        let mut prev_end = 0;
        for (n, br) in breaks.iter().enumerate() {
            let last = n + 1 == breaks.len();
            let mut s = from;
            while s < br.index && !matches!(items[s], Item::Box { .. }) {
                s += 1;
            }
            let mut line = Line::default();
            let mut x = hangs[n];
            let mut line_start = None;
            for k in s..br.index {
                match (items[k], meta[k]) {
                    (Item::Box { width }, Meta::Text(a, b)) => {
                        line_start.get_or_insert(a);
                        draw(&mut line, pieces, segments, a, b, x);
                        x += width;
                        prev_end = b;
                    }
                    (Item::Box { width }, _) => x += width,
                    (Item::Glue { width, stretch, shrink }, _) => {
                        // The last line is not stretched, but one the breaker shrank must be drawn shrunk.
                        x += width
                            + if br.ratio < 0.0 {
                                br.ratio * shrink
                            } else if spec.justify && !last {
                                br.ratio * stretch
                            } else {
                                0.0
                            };
                    }
                    (Item::Penalty { .. }, _) => {}
                }
            }
            if let (Item::Penalty { width, flagged: true, .. }, Meta::Hyphen(index)) = (items[br.index], meta[br.index]) {
                let piece = &pieces[index];
                let seg = &segments[piece.segment];
                let font = self.segment_font(seg);
                let scale = piece.size / self.shaper.units_per_em(font);
                for g in self.shaper.shape(font, "-").iter() {
                    let at = [x + g.x_offset as f32 * scale, -piece.rise - g.y_offset as f32 * scale];
                    push_glyph(&mut line.runs, font, piece.size, seg.ink, g.id, at);
                }
                x += width;
            }
            let shift = match spec.align {
                Align::Left => 0.0,
                Align::Center => (spec.width - x) / 2.0,
                Align::Right => spec.width - x,
            };
            if shift != 0.0 {
                line.runs.iter_mut().flat_map(|r| r.positions.iter_mut()).for_each(|p| p[0] += shift);
                line.glyphs.iter_mut().for_each(|g| g.1 += shift);
                line.areas.iter_mut().for_each(|a| a.rect.x += shift);
                line.strokes.iter_mut().for_each(|s| s.rect.x += shift);
                line.paths.iter_mut().flat_map(|p| p.points.iter_mut()).for_each(|p| p[0] += shift);
                line.shrunk.iter_mut().for_each(|s| s.1.x += shift);
            }
            lines.push(line);
            starts.push(line_start.unwrap_or(prev_end));
            from = br.index + 1;
        }
        (lines, starts)
    }
}

/// Breaks of a verse paragraph and where each line starts. Each line of the poem (up to a line break) is broken on its
/// own, and the part that does not fit goes on 1 em right of where the line starts, its indent (em spaces) included —
/// so that it is not taken for the next line, as Standard Ebooks' CSS sets it.
fn verse_breaks(items: &[Item], text: &str, size: f32, width: f32) -> (Vec<Break>, Vec<f32>) {
    let (mut breaks, mut hangs) = (Vec::new(), Vec::new());
    let mut lines = text.split('\n');
    let mut from = 0;
    for (k, item) in items.iter().enumerate() {
        if !matches!(item, Item::Penalty { penalty, .. } if *penalty <= -INFINITY) {
            continue;
        }
        let em = lines.next().map_or(0, |l| l.chars().take_while(|c| *c == EM_SPACE).count());
        let hang = (em + 1) as f32 * size;
        for (n, b) in
            knuth_plass::break_lines(&items[from..=k], |line| if line == 0 { width } else { width - hang }).into_iter().enumerate()
        {
            breaks.push(Break { index: from + b.index, ratio: b.ratio });
            hangs.push(if n == 0 { 0.0 } else { hang });
        }
        from = k + 1;
    }
    (breaks, hangs)
}

/// The capital a lower-case letter is set as in small capitals: one character as long as the letter, else `None`.
fn capital_of(c: char) -> Option<char> {
    if !c.is_lowercase() {
        return None;
    }
    let mut upper = c.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(u), None) if u.len_utf8() == c.len_utf8() => Some(u),
        _ => None,
    }
}

/// The cost of breaking a tie after a short word: about that of a line whose spaces are three times as wide as they should be,
/// so a tie gives way only to a hole (measured on Android's test book: lines with spaces over 3× halved, about one line
/// in 140 ending in a short word).
const TIE_COST: f32 = 5000.0;
const NBSP: char = '\u{a0}';

/// The first tie in word `[start, end)` of `text`: a no-break space after a one-letter word of `typography::SHORT_WORDS`.
fn tie_in(text: &str, start: usize, end: usize) -> Option<usize> {
    let word = &text[start..end];
    word.char_indices()
        .map(|(o, c)| (start + o, c))
        .find(|&(at, c)| {
            let mut before = text[..at].chars().rev();
            c == NBSP
                && before.next().is_some_and(|p| crate::typography::SHORT_WORDS.contains(p))
                && before.next().is_none_or(|q| !q.is_alphabetic())
        })
        .map(|(at, _)| at)
}

/// Room above and below a formula on its line, in em.
const FORMULA_PAD: f32 = 0.15;
/// The smallest a formula wider than the column shrinks to, as on Android: smaller, it could not be read.
const MIN_FORMULA_SCALE: f32 = 0.55;

/// The sizes of a token of a formula, from its glyphs.
impl MathMetrics for Typesetter {
    fn measure(&mut self, text: &str, size: f32, italic: bool, bold: bool) -> (f32, f32, f32) {
        let (mut width, mut ascent, mut descent) = (0.0, 0f32, 0f32);
        for (font, glyphs, scale) in self.formula_runs(text, size, italic, bold) {
            for g in glyphs.iter() {
                width += g.advance as f32 * scale;
                let (up, down) = match self.shaper.glyph_heights(font, g.id) {
                    Some(heights) => heights,
                    None if g.id == 0 || text.trim().is_empty() => (0.0, 0.0),
                    None => self.shaper.line_metrics(font),
                };
                ascent = ascent.max(up * scale);
                descent = descent.max(-down * scale);
            }
        }
        (width, ascent, descent)
    }
}

/// The em space of a verse line's indent (`i1`…`i9` in Standard Ebooks).
const EM_SPACE: char = '\u{2003}';

/// The capitals set for small capitals in a font without its own: about the height of the lower case.
const SMALL_CAPS_SCALE: f32 = 0.78;

/// A break point inside a word.
#[derive(Clone, Copy, PartialEq)]
enum Cut {
    Hyphen,
    /// After a hard hyphen or a dash.
    Break,
    /// Between Chinese or Japanese characters.
    Ideographic,
}

/// A task item (`☐ `, `☑ `): its character drawn as a box the size of a letter in the text's ink, as on Android; a done
/// task's text in the secondary ink.
fn task_box(layout: &mut TextLayout, text: &str, size: f32) {
    let done = text.starts_with("☑ ");
    if !done && !text.starts_with("☐ ") {
        return;
    }
    let Some(line) = layout.lines.first_mut() else { return };
    let Some(&(0, x, advance)) = line.glyphs.first() else { return };
    if let Some(run) = line.runs.first_mut() {
        run.glyphs.remove(0);
        run.positions.remove(0);
        if run.glyphs.is_empty() {
            line.runs.remove(0);
        }
    }
    if done {
        for line in &mut layout.lines {
            line.runs.iter_mut().for_each(|r| r.ink = Ink::Secondary);
            line.strokes.iter_mut().for_each(|s| s.ink = Ink::Secondary);
        }
    }
    let side = size * 0.74;
    let rect = Rect { x: x + (advance - side) / 2.0, y: -side * 0.9, w: side, h: side };
    let shape = if done { Shape::Checked } else { Shape::Box };
    layout.lines[0].strokes.push(Stroke { rect, ink: Ink::Text, shape });
}

/// Deeper list items are not moved further right: a narrow window would leave no room for their text.
const MAX_LIST_LEVEL: u32 = 4;

/// Characters that may not start a line (closing punctuation, small kana, the prolonged sound mark).
const NO_LINE_START: &str =
    "、。，．・：；？！ー）」』】〕〉》｝］〙〗〟’”ゝゞヽヾ々ぁぃぅぇぉっゃゅょゎゕゖァィゥェォッャュョヮヵヶ‐゠〜?!),.:;]}";
/// Characters that may not end a line (opening punctuation).
const NO_LINE_END: &str = "（「『【〔〈《｛［〘〖〝‘“([{";

/// Han ideographs, kana and CJK punctuation, which are set without spaces.
fn is_ideographic(c: char) -> bool {
    matches!(c as u32, 0x2E80..=0x2FDF | 0x3000..=0x30FF | 0x3100..=0x31FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF)
}

fn segment_at(segments: &[Segment], at: usize) -> usize {
    segments.iter().position(|s| at >= s.start && at < s.end).unwrap_or(segments.len() - 1)
}

/// Runs of one style: cut at every style range edge. `mono`: the whole paragraph is code.
fn segments(text: &StyledText, size: f32, italic: bool, bold: bool, mono: bool) -> Vec<Segment> {
    let len = text.text.len();
    let mut cuts = vec![0, len];
    for r in &text.styles {
        cuts.push(r.start.min(len));
        cuts.push(r.end.min(len));
    }
    cuts.sort_unstable();
    cuts.dedup();
    let mut out: Vec<Segment> = cuts
        .windows(2)
        .map(|w| {
            let (s, e) = (w[0], w[1]);
            let range = |st: Style| text.styles.iter().find(|r| r.style == st && r.start <= s && r.end >= e);
            let has = |st: Style| range(st).is_some();
            let small = has(Style::Superscript) || has(Style::NoteRef) || has(Style::Subscript);
            let rise = if has(Style::Superscript) || has(Style::NoteRef) {
                size * 0.35
            } else if has(Style::Subscript) {
                -size * 0.15
            } else {
                0.0
            };
            let note = range(Style::NoteRef).and_then(|r| r.target.clone()).map(Target::Note);
            let link = range(Style::Link).and_then(|r| r.target.clone()).map(Target::Link);
            // Inline code at 0.9, as on Android; a code paragraph is already set smaller.
            let code = has(Style::Code) && !mono;
            Segment {
                start: s,
                end: e,
                face: Face::of(italic || has(Style::Emphasis), bold || has(Style::Strong)),
                mono: mono || code,
                strike: has(Style::Strikethrough),
                size: if small {
                    size * 0.7
                } else if code {
                    size * 0.9
                } else {
                    size
                },
                rise,
                ink: if link.is_some() { Ink::Link } else { Ink::Text },
                target: note.or(link),
                small_caps: has(Style::SmallCaps),
                formula: range(Style::Math).and_then(|r| r.target.clone()),
            }
        })
        .collect();
    if out.is_empty() {
        out.push(Segment {
            start: 0,
            end: 0,
            face: Face::of(italic, bold),
            mono,
            strike: false,
            size,
            rise: 0.0,
            ink: Ink::Text,
            target: None,
            small_caps: false,
            formula: None,
        });
    }
    out
}

/// Width of text `[a, b)` of a word: advances of the glyphs whose clusters start there.
fn span_width(pieces: &[Piece], a: usize, b: usize) -> f32 {
    pieces
        .iter()
        .flat_map(|p| p.glyphs.iter().map(move |g| (p, g)))
        .filter(|(p, g)| (a..b).contains(&(p.start + g.cluster as usize)))
        .map(|(p, g)| g.advance as f32 * p.scale)
        .sum()
}

/// Glyphs of text `[a, b)` at `x`; note markers and links also extend the line's active areas.
fn draw(line: &mut Line, pieces: &[Piece], segments: &[Segment], a: usize, b: usize, mut x: f32) {
    for p in pieces {
        let seg = &segments[p.segment];
        if let Some(f) = &p.formula {
            if (a..b).contains(&p.start) {
                draw_formula(line, f, seg, p.start, x);
                x += f.width;
            }
            continue;
        }
        for g in p.glyphs.iter() {
            if !(a..b).contains(&(p.start + g.cluster as usize)) {
                continue;
            }
            push_glyph(
                &mut line.runs,
                p.font,
                p.size,
                seg.ink,
                g.id,
                [x + g.x_offset as f32 * p.scale, -p.rise - g.y_offset as f32 * p.scale],
            );
            let advance = g.advance as f32 * p.scale;
            line.glyphs.push(((p.start + g.cluster as usize) as u32, x, advance));
            if seg.strike {
                // Through the middle of the lower case, across the spaces between struck words.
                let h = (p.size * 0.06).max(1.0);
                let rect = Rect { x, y: -p.rise - p.size * 0.27 - h / 2.0, w: advance, h };
                match line.strokes.last_mut() {
                    Some(s) if s.ink == seg.ink && s.rect.y == rect.y && s.rect.x + s.rect.w >= x - 2.0 * p.size => {
                        s.rect.w = x + advance - s.rect.x
                    }
                    _ => line.strokes.push(Stroke { rect, ink: seg.ink, shape: Shape::Fill }),
                }
            }
            if let Some(target) = &seg.target {
                let rect = Rect { x, y: -p.rise - p.ascent, w: advance, h: p.ascent + p.descent };
                match line.areas.last_mut() {
                    // The words of one link are one area: across the (possibly stretched) spaces between them.
                    Some(area) if area.target == *target && area.rect.x + area.rect.w >= x - 2.0 * p.size => {
                        let bottom = (area.rect.y + area.rect.h).max(rect.y + rect.h);
                        area.rect.y = area.rect.y.min(rect.y);
                        area.rect.h = bottom - area.rect.y;
                        area.rect.w = x + advance - area.rect.x;
                    }
                    _ => line.areas.push(Area { rect, target: target.clone() }),
                }
            }
            x += advance;
        }
    }
}

/// A formula at `x`, in its text's ink.
fn draw_formula(line: &mut Line, f: &Fitted, seg: &Segment, at: usize, x: f32) {
    line.runs.extend(f.line.runs.iter().map(|r| GlyphRun { ink: seg.ink, ..r.offset(x, 0.0) }));
    line.strokes.extend(f.line.strokes.iter().map(|s| Stroke { rect: s.rect.offset(x, 0.0), ink: seg.ink, ..*s }));
    line.paths.extend(f.line.paths.iter().map(|p| Path { ink: seg.ink, ..p.offset(x, 0.0) }));
    line.glyphs.push((at as u32, x, f.width));
    let (ascent, descent) = line.math.unwrap_or_default();
    line.math = Some((ascent.max(f.ascent), descent.max(f.descent)));
    let rect = Rect { x, y: -f.ascent, w: f.width, h: f.ascent + f.descent };
    if let Some(target) = &seg.target {
        line.areas.push(Area { rect, target: target.clone() });
    } else if f.shrunk {
        line.shrunk.push((at, rect));
    }
}

fn push_glyph(runs: &mut Vec<GlyphRun>, font: FontId, size: f32, ink: Ink, id: u32, at: [f32; 2]) {
    match runs.last_mut() {
        Some(r) if r.font == font && r.size == size && r.ink == ink => {
            r.glyphs.push(id as u16);
            r.positions.push(at);
        }
        _ => runs.push(GlyphRun { font, size, ink, glyphs: vec![id as u16], positions: vec![at] }),
    }
}

#[cfg(test)]
mod tests;
