//! The "Scroll" mode of the page view: the book as one continuous column.
//!
//! The view keeps an offset into the current chapter's column (the column height at the window's top) and draws
//! tiles: slices of the column one view high, typeset by the core and cached as render nodes per chapter and tile.
//! The next chapter follows the current one after a gap; when the window's top passes into it, it becomes the current
//! chapter. Movements run on the frame clock and stop when they arrive, so nothing is drawn while the column is still.

use std::collections::HashMap;

use forzac_core::{Area, ChapterLayout, Locator, paginate};
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{glib, graphene, gsk};

use super::{Mode, PageView, State, content_node, draw_focus, stops};

/// The longest a scroll movement takes, µs.
const MOTION: i64 = 150_000;

/// Gap between chapters in the column, in lines.
const CHAPTER_GAP: f32 = 4.0;

/// How fast a touchpad glide slows down: its velocity falls by e every 1/FRICTION seconds.
const FRICTION: f32 = 4.0;

/// A scroll movement from one offset to another; `start` is the frame time of its first frame.
pub(super) struct Motion {
    pub from: f32,
    pub to: f32,
    pub start: Option<i64>,
}

/// The scroll state of a view.
#[derive(Default)]
pub(super) struct Column {
    /// The height of the current chapter's column at the window's top.
    pub offset: f32,
    /// Tiles: render nodes and areas (tile coordinates) by chapter and tile index.
    pub tiles: HashMap<(usize, i64), (gsk::RenderNode, Vec<Area>)>,
    pub motion: Option<Motion>,
    /// A touchpad glide: velocity (pixels a second) and the time of its last frame.
    pub glide: Option<(f32, Option<i64>)>,
    /// The markers and links on screen (view coordinates), for `Tab` and clicks; computed when needed.
    pub visible: Vec<Area>,
    /// The offset is to be set from the reading position once the layout is ready.
    pub align: bool,
    /// A tick callback is running.
    pub ticking: bool,
    /// The column was just placed from the reading position.
    pub placed: bool,
}

/// How long a ribbon slides out of its slot and back into it, µs.
const SLIDE_OUT: i64 = 260_000;
const SLIDE_IN: i64 = 200_000;

/// The slot: how far it reaches past the ribbon on each side, half its thickness in the middle, and the height of the
/// shade the paper's edge casts on the ribbon.
const SLOT_LIP: f32 = 3.0;
const SLOT_HALF: f32 = 0.9;
const SLOT_SHADE: f32 = 4.0;

/// The ribbon of the bookmark `at` sliding out of its slot (the bookmark was set) or back into it (removed); `start` is
/// the frame time of its first frame.
pub(super) struct Slide {
    at: Locator,
    out: bool,
    start: Option<i64>,
}

/// CSS's `cubic-bezier(x1, y1, x2, y2)` at `t`.
fn bezier((x1, y1, x2, y2): (f32, f32, f32, f32), t: f32) -> f32 {
    let at = |a: f32, b: f32, u: f32| 3.0 * (1.0 - u) * (1.0 - u) * u * a + 3.0 * (1.0 - u) * u * u * b + u * u * u;
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..16 {
        let u = (low + high) / 2.0;
        if at(x1, x2, u) < t { low = u } else { high = u }
    }
    at(y1, y2, (low + high) / 2.0)
}

fn gap(s: &State) -> f32 {
    s.typesetter.as_ref().map_or(30.0, |t| t.line_height) * CHAPTER_GAP
}

/// The layout of `chapter`: the current one, a neighbour laid out in the background, or (when `now`) laid out now.
fn layout(s: &mut State, chapter: usize, now: bool) -> Option<&ChapterLayout> {
    if s.layout.as_ref().is_some_and(|l| l.chapter == chapter) {
        return s.layout.as_ref();
    }
    if !now && !s.neighbours.iter().any(|l| l.chapter == chapter) {
        return None;
    }
    if !s.neighbours.iter().any(|l| l.chapter == chapter) {
        let (style, t) = (s.style?, s.typesetter.as_mut()?);
        if chapter >= s.book.chapters.len() {
            return None;
        }
        s.neighbours.push(paginate(&s.book, chapter, &style, t));
    }
    s.neighbours.iter().find(|l| l.chapter == chapter)
}

/// The layout of `chapter` when it is laid out already (the current one or a neighbour).
pub(super) fn layout_if_ready(s: &State, chapter: usize) -> Option<&ChapterLayout> {
    s.layout.as_ref().filter(|l| l.chapter == chapter).or_else(|| s.neighbours.iter().find(|l| l.chapter == chapter))
}

fn layout_of(s: &mut State, chapter: usize) -> Option<&ChapterLayout> {
    layout(s, chapter, true)
}

/// Makes `chapter` (a neighbour) the current chapter, keeping the old one as a neighbour.
fn make_current(s: &mut State, chapter: usize) {
    if layout_of(s, chapter).is_none() {
        return;
    }
    let i = s.neighbours.iter().position(|l| l.chapter == chapter).unwrap();
    let layout = s.neighbours.swap_remove(i);
    if let Some(old) = s.layout.replace(layout) {
        s.neighbours.push(old);
    }
    s.chapter = chapter;
    // Tiles of chapters left behind are dropped in idle time, not in the frame that crosses the boundary.
    let old: Vec<_> = s.column.tiles.extract_if(|(c, _), _| c.abs_diff(chapter) > 1).collect();
    if !old.is_empty() {
        glib::idle_add_local_once(move || drop(old));
    }
}

/// Moves to the chapter the window's top is in and keeps the offset inside the book; true when the chapter changed.
fn normalize(s: &mut State, height: f32) -> bool {
    let start = s.chapter;
    loop {
        let Some(length) = s.layout.as_ref().map(|l| l.flow_height() + gap(s)) else { return false };
        if s.column.offset >= length && s.chapter + 1 < s.book.chapters.len() {
            make_current(s, s.chapter + 1);
            shift(s, -length);
        } else if s.column.offset < 0.0 && s.chapter > 0 {
            let chapter = s.chapter - 1;
            let g = gap(s);
            let Some(previous) = layout_of(s, chapter).map(|l| l.flow_height() + g) else { return false };
            make_current(s, chapter);
            shift(s, previous);
        } else {
            break;
        }
    }
    // The ends of the book; after the last paragraph, the end screen a window high.
    let last = s.chapter + 1 == s.book.chapters.len();
    let end = s.layout.as_ref().map_or(0.0, |l| if last { l.flow_height() } else { (l.flow_height() - height).max(0.0) });
    let clamped = if last { s.column.offset.clamp(0.0, end) } else { s.column.offset.max(0.0) };
    if clamped != s.column.offset {
        s.column.offset = clamped;
        s.column.glide = None;
        if let Some(m) = &mut s.column.motion {
            m.to = m.to.clamp(if s.chapter == 0 { 0.0 } else { f32::MIN }, if last { end } else { f32::MAX });
        }
    }
    s.chapter != start
}

/// Moves the offset and a running movement by `by` (when the current chapter changes under them).
fn shift(s: &mut State, by: f32) {
    s.column.offset += by;
    if let Some(m) = &mut s.column.motion {
        m.from += by;
        m.to += by;
    }
}

impl PageView {
    /// Switches between "Slide" and "Scroll", keeping the line at the top of the text; returns the new mode.
    pub fn toggle_mode(&self) -> Mode {
        let mode = self.with(|s| {
            let margin = s.style.map_or(0.0, |st| st.margin_top);
            match s.mode {
                Mode::Slide => {
                    s.mode = Mode::Scroll;
                    s.column = Default::default();
                    if let Some(l) = &s.layout {
                        // The page's first line: after a re-layout the reading position lies inside the page.
                        s.locator = l.page_start(s.page);
                        s.column.offset = l.flow_y(s.locator) - margin;
                    }
                }
                Mode::Scroll => {
                    s.mode = Mode::Slide;
                    if let Some(l) = &s.layout {
                        s.locator = l.flow_locator(s.column.offset + margin);
                        s.page = l.page_of(s.locator);
                    }
                    s.column = Default::default();
                }
            }
            s.turn = None;
            s.focus = None;
            s.at_end = false;
            s.column_end = false;
            s.jumped = true;
            s.mode
        });
        self.moved();
        self.queue_draw();
        mode
    }

    pub fn mode(&self) -> Mode {
        self.with(|s| s.mode)
    }

    /// Sets the mode before the view is shown.
    pub fn set_mode(&self, mode: Mode) {
        self.with(|s| {
            s.mode = mode;
            s.column.align = true;
        });
    }

    /// "Scroll": moves the column by `dy` pixels with a smooth movement; a movement running continues from where it is.
    pub(super) fn scroll_by(&self, dy: f32) {
        self.with(|s| {
            s.column.glide = None;
            let to = s.column.motion.as_ref().map_or(s.column.offset, |m| m.to) + dy;
            s.column.motion = Some(Motion { from: s.column.offset, to, start: None });
            s.focus = None;
        });
        self.imp().frames.borrow_mut().push(Vec::new());
        self.tick();
        self.queue_draw();
    }

    /// "Scroll": moves the column by `dy` pixels at once (touchpad).
    pub(super) fn scroll_pixels(&self, dy: f32) {
        let h = WidgetExt::height(self) as f32;
        self.with(|s| {
            s.column.motion = None;
            s.column.glide = None;
            s.column.offset += dy;
            s.focus = None;
            normalize(s, h);
        });
        self.settle(false);
        self.queue_draw();
    }

    /// "Scroll": glides on after a touchpad flick at `velocity` pixels a second.
    pub(super) fn glide(&self, velocity: f32) {
        self.with(|s| s.column.glide = Some((velocity, None)));
        self.imp().frames.borrow_mut().push(Vec::new());
        self.tick();
    }

    /// Runs the movement or glide on the frame clock until it ends.
    fn tick(&self) {
        if self.with(|s| std::mem::replace(&mut s.column.ticking, true)) {
            return;
        }
        self.add_tick_callback(|view, clock| {
            let now = clock.frame_time();
            if let Some(frames) = view.imp().frames.borrow_mut().last_mut() {
                frames.push(now);
            }
            if let Some(t) = clock.current_timings() {
                view.imp().refresh.set(t.refresh_interval());
            }
            let h = WidgetExt::height(view) as f32;
            // The first frame of a movement already moves (as if it had started a refresh earlier): a frame that draws
            // what is on screen presents nothing and the next one comes a refresh late.
            let refresh = clock.current_timings().map_or(8_333, |t| t.refresh_interval()).clamp(4_000, 17_000);
            let (running, chapter_changed) = view.with(|s| {
                if let Some(m) = &mut s.column.motion {
                    let start = *m.start.get_or_insert(now - refresh);
                    let p = ((now - start) as f32 / MOTION as f32).clamp(0.0, 1.0);
                    let eased = 1.0 - (1.0 - p).powi(3); // ease-out cubic
                    s.column.offset = m.from + (m.to - m.from) * eased;
                    if p >= 1.0 {
                        s.column.motion = None;
                    }
                } else if let Some((v, last)) = &mut s.column.glide {
                    let dt = last.map_or(0.0, |l| (now - l) as f32 / 1e6);
                    *last = Some(now);
                    s.column.offset += *v * dt;
                    *v *= (-FRICTION * dt).exp();
                    if v.abs() < 20.0 {
                        s.column.glide = None;
                    }
                }
                let changed = normalize(s, h);
                let running = s.column.motion.is_some() || s.column.glide.is_some();
                if !running {
                    s.column.ticking = false;
                }
                (running, changed)
            });
            view.queue_draw();
            if chapter_changed {
                // Out of the frame: the next background job starts in idle time.
                let v = view.downgrade();
                glib::idle_add_local_once(move || {
                    if let Some(v) = v.upgrade() {
                        v.prefetch();
                    }
                });
            }
            if running {
                glib::ControlFlow::Continue
            } else {
                view.settle(false);
                glib::ControlFlow::Break
            }
        });
    }

    /// The column has stopped: the reading position is its top line. `jump`: it got there by `g`/`G`, not by
    /// scrolling.
    fn settle(&self, jump: bool) {
        self.with(|s| {
            s.jumped = jump;
            let margin = s.style.map_or(0.0, |st| st.margin_top);
            if let Some(l) = &s.layout {
                s.locator = l.flow_locator(s.column.offset + margin);
                // The end screen fills the window: the book is finished.
                s.column_end = s.chapter + 1 == s.book.chapters.len() && s.column.offset >= l.flow_height() - 0.5;
            }
        });
        self.moved();
        self.prepare();
    }

    /// Builds the tiles a screen above and below in idle time, so the next movement only draws.
    pub(super) fn prepare(&self) {
        let view = self.downgrade();
        glib::idle_add_local_once(move || {
            if let Some(view) = view.upgrade() {
                let (w, h) = (WidgetExt::width(&view) as f32, WidgetExt::height(&view) as f32);
                let fresh = view.with(|s| {
                    let mut fresh = Vec::new();
                    if s.column.motion.is_none() && s.column.glide.is_none() {
                        let before: std::collections::HashSet<(usize, i64)> = s.column.tiles.keys().copied().collect();
                        for_tiles(s, -h, 2.0 * h, h, true, |_, _, _| {});
                        fresh = s.column.tiles.iter().filter(|(k, _)| !before.contains(k)).map(|(_, (n, _))| n.clone()).collect();
                    }
                    fresh
                });
                // Drawn once off screen: the renderer rasterises their glyphs now, not in the frame that shows them.
                if let Some(renderer) = view.native().and_then(|n| n.renderer()) {
                    let scale = view.scale_factor() as f32;
                    for node in fresh {
                        let scaled = gsk::TransformNode::new(&node, Some(&gsk::Transform::new().scale(scale, scale)));
                        let _ = renderer.render_texture(&scaled, Some(&graphene::Rect::new(0.0, 0.0, w * scale, h * scale)));
                    }
                }
            }
        });
    }

    /// True once after the column was placed (a first display, a jump): the tiles around are then prepared.
    pub(super) fn placed(s: &mut State) -> bool {
        std::mem::take(&mut s.column.placed)
    }

    /// The markers and links on screen, in view coordinates (for `Tab` and clicks).
    pub(super) fn visible_areas(s: &mut State, h: f32) -> &[Area] {
        let mut visible = Vec::new();
        for_tiles(s, 0.0, h, h, true, |y, _, areas| {
            visible.extend(
                areas
                    .iter()
                    .map(|a| Area { rect: forzac_core::Rect { y: a.rect.y + y, ..a.rect }, target: a.target.clone() })
                    .filter(|a| a.rect.y + a.rect.h > 0.0 && a.rect.y < h),
            );
        });
        // The end screen's month, when the end screen is in the window.
        if let Some(top) = s.end_top {
            visible.extend(
                s.end_areas.iter().map(|a| Area { rect: forzac_core::Rect { y: a.rect.y + top, ..a.rect }, target: a.target.clone() }),
            );
        }
        s.column.visible = visible;
        &s.column.visible
    }

    /// Draws the column: the tiles of the current chapter and of the following ones that reach into the window.
    pub(super) fn draw_column(s: &mut State, snapshot: &gtk::Snapshot, h: f32) {
        let (Some(style), true) = (s.style, s.layout.is_some()) else { return };
        if std::mem::take(&mut s.column.align) {
            let at = s.locator;
            if let Some(l) = &s.layout {
                s.column.offset = l.flow_y(at) - style.margin_top;
            }
            s.column.placed = true;
        }
        normalize(s, h);
        Self::draw_speaking_column(s, snapshot, h);
        // While the column moves, a chapter not laid out yet is left for the background (drawn when it arrives).
        let still = s.column.motion.is_none() && s.column.glide.is_none();
        for_tiles(s, 0.0, h, h, still, |y, node, _| {
            snapshot.save();
            snapshot.translate(&graphene::Point::new(0.0, y));
            snapshot.append_node(node);
            snapshot.restore();
        });
        // The end screen after the last chapter's column, when it reaches into the window.
        let last = s.book.chapters.len() - 1;
        s.end_top = None;
        let (mut chapter, mut top) = (s.chapter, -s.column.offset.round());
        while chapter < last
            && let Some(length) = layout(s, chapter, false).map(|l| l.flow_height())
        {
            top += length + gap(s);
            chapter += 1;
        }
        if chapter == last
            && let Some(length) = layout(s, last, false).map(|l| l.flow_height())
            && top + length < h
            && let Some(node) = Self::end_node(s)
        {
            s.end_top = Some(top + length);
            snapshot.save();
            snapshot.translate(&graphene::Point::new(0.0, top + length));
            snapshot.append_node(&node);
            snapshot.restore();
        }
        // The match highlighted: in the current chapter or the next one, where it reaches into the window.
        for (chapter, top) in [
            (s.chapter, -s.column.offset.round()),
            (s.chapter + 1, -s.column.offset.round() + s.layout.as_ref().map_or(0.0, |l| l.flow_height()) + gap(s)),
        ] {
            if let Some((from, to)) = Self::highlighted(s, chapter)
                && let Some(l) = layout(s, chapter, false)
            {
                let marks = l.flow_marks(0.0, l.flow_height(), &style, from, to);
                Self::draw_marks(s, snapshot, &marks, top);
            }
        }
        // The focused stop.
        if s.focus.is_some() {
            let areas = Self::visible_areas(s, h).to_vec();
            if let Some(stop) = s.focus.and_then(|f| stops(&areas).get(f).copied()) {
                draw_focus(snapshot, s.theme, &areas, stop);
            }
        }
    }

    /// The chapters reaching into the window `h` high and where their columns start on screen (on whole pixels, as the
    /// tiles are drawn); a chapter not laid out yet ends the list.
    pub(super) fn screen_chapters(s: &mut State, h: f32) -> Vec<(usize, f32)> {
        let mut out = Vec::new();
        let (mut chapter, mut top) = (s.chapter, -s.column.offset.round());
        while top < h && chapter < s.book.chapters.len() {
            let Some(length) = layout_if_ready(s, chapter).map(|l| l.flow_height()) else { break };
            out.push((chapter, top));
            top += length + gap(s);
            chapter += 1;
        }
        out
    }

    /// The ribbons on screen: their bookmarks and the tops of their lines, one for the bookmarks of one line; those
    /// sliding back into their slots included.
    fn slot_ribbons(s: &mut State, h: f32) -> Vec<(Locator, f32)> {
        let mut out: Vec<(Locator, f32)> = Vec::new();
        for (chapter, top) in Self::screen_chapters(s, h) {
            let Some(l) = layout_if_ready(s, chapter) else { continue };
            let leaving = s.slides.iter().filter(|r| !r.out).map(|r| &r.at);
            for at in s.bookmarks.iter().chain(leaving).filter(|m| m.chapter == chapter) {
                let y = top + l.flow_y(*at);
                if y < h + SLOT_HALF && y + super::RIBBON_LENGTH > 0.0 && !out.iter().any(|r| r.1 == y) {
                    out.push((*at, y));
                }
            }
        }
        out
    }

    /// The bookmarks changed from `before`: the new ones' ribbons slide out of their slots, the removed ones' back in.
    pub(super) fn slide_ribbons(s: &mut State, before: &[Locator]) {
        let set = s.bookmarks.iter().filter(|m| !before.contains(m)).map(|&at| Slide { at, out: true, start: None });
        let gone = before.iter().filter(|m| !s.bookmarks.contains(m)).map(|&at| Slide { at, out: false, start: None });
        let new: Vec<Slide> = set.chain(gone).collect();
        s.slides.retain(|r| !new.iter().any(|n| n.at == r.at));
        s.slides.extend(new);
    }

    /// Draws the ribbons hanging from their slots at the marked lines, wholly in the right margin; ends the slides that
    /// have finished.
    pub(super) fn draw_slot_ribbons(s: &mut State, snapshot: &gtk::Snapshot, h: f32, now: i64, refresh: i64) {
        // The first frame already moves, as a scroll movement's does.
        s.slides.retain_mut(|r| now - *r.start.get_or_insert(now - refresh) < if r.out { SLIDE_OUT } else { SLIDE_IN });
        let Some(style) = s.style else { return };
        let dark = super::THEMES[s.theme].paper < 0x808080;
        let colour = super::rgba(if dark { super::RIBBON_DARK } else { super::RIBBON_LIGHT });
        let black = |alpha: f32| gtk::gdk::RGBA::new(0.0, 0.0, 0.0, alpha);
        let (w, length) = (style.slot_ribbon_width(), super::RIBBON_LENGTH);
        let x = style.ribbon().0 - w / 2.0;
        for (at, y) in Self::slot_ribbons(s, h) {
            // How much of the ribbon is out.
            let out = s.slides.iter().find(|r| r.at == at).map_or(1.0, |r| {
                let t = (now - r.start.unwrap_or(now)) as f32;
                if r.out {
                    bezier((0.4, 0.0, 0.2, 1.0), t / SLIDE_OUT as f32)
                } else {
                    1.0 - bezier((0.4, 0.0, 1.0, 1.0), t / SLIDE_IN as f32)
                }
            });
            snapshot.push_clip(&graphene::Rect::new(x - w, y, 3.0 * w, 2.0 * length));
            Self::draw_strip(snapshot, &colour, x, w, y - (1.0 - out) * length, y + out * length);
            snapshot.pop();
            snapshot.append_linear_gradient(
                &graphene::Rect::new(x, y, w, SLOT_SHADE.min(out * length)),
                &graphene::Point::new(x, y),
                &graphene::Point::new(x, y + SLOT_SHADE),
                &[gsk::ColorStop::new(0.0, black(0.28 * out)), gsk::ColorStop::new(1.0, black(0.0))],
            );
            let slot = gsk::PathBuilder::new();
            slot.move_to(x - SLOT_LIP, y);
            slot.quad_to(x + w / 2.0, y - 2.0 * SLOT_HALF, x + w + SLOT_LIP, y);
            slot.quad_to(x + w / 2.0, y + 2.0 * SLOT_HALF, x - SLOT_LIP, y);
            slot.close();
            snapshot.append_fill(&slot.to_path(), gsk::FillRule::Winding, &black(if dark { 0.75 } else { 0.45 } * out));
        }
    }

    /// A click at (`x`, `y`) on a ribbon (from its slot down to its tail, across the margin) removes its line's bookmarks;
    /// false when none is there.
    pub(super) fn click_ribbon(&self, x: f32, y: f32) -> bool {
        let h = WidgetExt::height(self) as f32;
        let hit = self.with(|s| {
            if s.style.is_none_or(|st| x < st.ribbon().0 - 20.0) {
                return false;
            }
            let hit = |&(_, top): &(Locator, f32)| y >= top && y <= top + super::RIBBON_LENGTH + 4.0;
            let Some((at, _)) = Self::slot_ribbons(s, h).into_iter().find(hit) else { return false };
            let before = s.bookmarks.clone();
            let line = |m: Locator, s: &State| layout_if_ready(s, at.chapter).map(|l| l.flow_y(m));
            let gone: Vec<Locator> = before.iter().copied().filter(|m| m.chapter == at.chapter && line(*m, s) == line(at, s)).collect();
            s.bookmarks.retain(|m| !gone.contains(m));
            Self::slide_ribbons(s, &before);
            true
        });
        if hit {
            self.saved_bookmarks();
            self.move_ribbons();
        }
        hit
    }

    /// The text on screen: from the line at the top margin to the first line at or below the window's bottom, in a
    /// following chapter when the window reaches into it.
    pub(super) fn screen_range(s: &mut State, h: f32) -> Option<(Locator, Locator)> {
        let margin = s.style?.margin_top;
        s.layout.as_ref()?;
        let from = line_at(s, s.chapter, s.column.offset + margin);
        let to = line_at(s, s.chapter, s.column.offset + h);
        Some((from, to))
    }

    /// "Scroll": jumps to the top line or the end of the current chapter.
    pub(super) fn column_edge(&self, end: bool) {
        let h = WidgetExt::height(self) as f32;
        self.with(|s| {
            s.column.motion = None;
            s.column.glide = None;
            s.column.offset = if end { s.layout.as_ref().map_or(0.0, |l| (l.flow_height() - h).max(0.0)) } else { 0.0 };
            s.focus = None;
        });
        self.settle(true);
        self.queue_draw();
    }

    /// "Scroll": sets the offset from the reading position (after a jump).
    pub(super) fn align_column(s: &mut State) {
        s.column.motion = None;
        s.column.glide = None;
        s.column.align = true;
    }
}

/// The first line starting at or below height `y` of `chapter`'s column, or of the chapters after it when `y` is past
/// its last line (the next chapter's start when that one is not laid out, or after the book's end).
fn line_at(s: &mut State, mut chapter: usize, mut y: f32) -> Locator {
    let g = gap(s);
    loop {
        let Some(l) = layout(s, chapter, false) else { return Locator { chapter, ..Locator::default() } };
        let at = l.flow_locator(y);
        if l.flow_y(at) >= y - 0.5 {
            return at;
        }
        y = (y - l.flow_height() - g).max(0.0);
        chapter += 1;
    }
}

/// Calls `f(y, node, areas)` for every tile reaching into the window's range `[from, to)` (window coordinates; the
/// window is `h` high and the tiles are as high), building tiles that are not cached; `y` is the tile's top on screen.
/// A chapter not laid out yet is laid out now only when `now`.
fn for_tiles(s: &mut State, from: f32, to: f32, h: f32, now: bool, mut f: impl FnMut(f32, &gsk::RenderNode, &[Area])) {
    let tile = h.max(1.0).round();
    let mut chapter = s.chapter;
    // Where this chapter's column starts on screen, on a whole pixel: text moved by fractions of a pixel would have its
    // glyphs rasterised again for every fraction, in the frames of a movement.
    let mut top = -s.column.offset.round();
    while top < to && chapter < s.book.chapters.len() {
        let Some(length) = layout(s, chapter, now).map(|l| l.flow_height()) else { break };
        // From one tile above the range: its last line may hang into it.
        let first = ((from - top) / tile).floor() as i64 - 1;
        let last = ((to - top) / tile).floor() as i64;
        for k in first.max(0)..=last {
            if k as f32 * tile >= length {
                break;
            }
            if build_tile(s, chapter, k, tile)
                && let Some((node, areas)) = s.column.tiles.get(&(chapter, k))
            {
                f(top + k as f32 * tile, node, areas);
            }
        }
        top += length + gap(s);
        chapter += 1;
    }
}

/// Builds tile `k` of `chapter`'s column unless cached; false when it cannot be built.
fn build_tile(s: &mut State, chapter: usize, k: i64, tile: f32) -> bool {
    if s.column.tiles.contains_key(&(chapter, k)) {
        return true;
    }
    let Some(style) = s.style else { return false };
    let (y0, y1) = (k as f32 * tile, (k + 1) as f32 * tile);
    let Some(content) = layout_of(s, chapter).map(|l| l.render_flow(y0, y1, &style)) else { return false };
    let node =
        content_node(&content, s.theme, &mut s.fonts, &mut s.textures, &s.book).unwrap_or_else(|| gsk::ContainerNode::new(&[]).upcast());
    // Highlights under the text, and among the tile's areas (`Tab`, clicks).
    let Some(l) = layout_if_ready(s, chapter) else { return false };
    let marks = |from, to| l.flow_marks(y0, y1, &style, from, to);
    let node = match super::selection::baked(s, chapter, marks) {
        Some(bands) => gsk::ContainerNode::new(&[bands, node]).upcast(),
        None => node,
    };
    let areas = super::selection::with_highlights(s, chapter, content.areas, marks);
    s.column.tiles.insert((chapter, k), (node, areas));
    true
}
