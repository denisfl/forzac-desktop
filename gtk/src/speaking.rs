//! The sentence read aloud on the page (`read-aloud`): its highlight under the text, and the page following the voice.

use forzac_core::{Locator, Rect};
use gtk::prelude::*;
use gtk::{graphene, gsk};

use super::{Mode, PageView, State, rgba, scroll};

/// The highlight by theme, the same as the phone apps': its colour and opacity.
const COLOURS: [(u32, f32); 6] =
    [(0x5B8DB8, 0.16), (0x6F8CA6, 0.18), (0x78A0C8, 0.22), (0x56949F, 0.18), (0x7E9CD8, 0.22), (0x7FBBB3, 0.20)];

impl PageView {
    /// Highlights `[from, to)` as the sentence read, or nothing.
    pub fn set_speaking(&self, sentence: Option<(Locator, Locator)>) {
        if self.with(|s| std::mem::replace(&mut s.speaking, sentence) != sentence) {
            self.queue_draw();
        }
    }

    /// The text shown, once it is laid out; `None` on the end page.
    pub fn shown(&self) -> Option<(Locator, Locator)> {
        let h = WidgetExt::height(self) as f32;
        self.with(|s| if Self::is_laid_out(s) { Self::shown_range(s, h) } else { None })
    }

    fn is_laid_out(s: &State) -> bool {
        s.layout.as_ref().is_some_and(|l| l.chapter == s.chapter) && !(s.mode == Mode::Scroll && s.column.align)
    }

    /// False between a jump to another place and the frame that shows it.
    pub fn laid_out(&self) -> bool {
        self.with(|s| Self::is_laid_out(s))
    }

    /// Whether some of the sentence is on the page (or the screen).
    pub fn sees(&self, (from, to): (Locator, Locator)) -> bool {
        self.shown().is_some_and(|(first, last)| from < last && to > first)
    }

    /// The reading position is `at`, on the page shown: where the voice reads.
    pub fn hold(&self, at: Locator) {
        self.with(|s| {
            if at.chapter == s.chapter {
                s.locator = at;
            }
        });
    }

    /// The voice came to the sentence: the page turns to it as by a key, the column scrolls until it is in the window
    /// above the lowest `foot` pixels; far away, it is gone to at once. Nothing to return to.
    pub fn follow(&self, (from, to): (Locator, Locator), foot: f32) {
        if self.mode() == Mode::Scroll {
            return self.scroll_to_sentence(from, to, foot);
        }
        if self.sees((from, to)) {
            return;
        }
        let next = self.with(|s| {
            if !Self::is_laid_out(s) || s.at_end {
                return false;
            }
            let Some(layout) = &s.layout else { return false };
            let ahead = s.page + if s.spread { 2 } else { 1 };
            if from.chapter == s.chapter {
                ahead < layout.pages.len() && Self::left(s, layout.page_of(from)) == ahead
            } else {
                from.chapter == s.chapter + 1 && ahead >= layout.pages.len()
            }
        });
        if next {
            self.turn(1);
            // A new chapter is laid out in the next frame, on the page that holds its position.
            self.hold(from);
        } else if self.laid_out() || self.with(|s| s.chapter != from.chapter) {
            self.show(from);
        } else {
            self.hold(from);
        }
    }

    fn scroll_to_sentence(&self, from: Locator, to: Locator, foot: f32) {
        let h = WidgetExt::height(self) as f32;
        let by = self.with(|s| {
            if !Self::is_laid_out(s) {
                return None;
            }
            let (_, top) = Self::screen_chapters(s, h).into_iter().find(|&(chapter, _)| chapter == from.chapter)?;
            let line = s.typesetter.as_ref()?.line_height;
            let layout = scroll::layout_if_ready(s, from.chapter)?;
            let (first, last) = (top + layout.flow_y(from), top + layout.flow_y(to) + line);
            if first >= 0.0 && last <= h - foot {
                return Some(0.0);
            }
            // To the top margin, from where a movement running ends.
            let running = s.column.motion.as_ref().map_or(0.0, |m| m.to - s.column.offset);
            Some(first - s.style?.margin_top - running)
        });
        match by {
            Some(by) if by.abs() < 1.0 => {}
            Some(by) if by.abs() <= 2.0 * h => self.scroll_by(by),
            _ => self.show(from),
        }
    }

    /// `node` (the pages shown) with the highlight under its text.
    pub(super) fn with_speaking(s: &State, node: gsk::RenderNode) -> gsk::RenderNode {
        let Some((from, to)) = s.speaking.filter(|(from, _)| s.layout.as_ref().is_some_and(|l| l.chapter == from.chapter)) else {
            return node;
        };
        let snapshot = gtk::Snapshot::new();
        Self::draw_speaking(s, &snapshot, &Self::shown_marks(s, from, to), 0.0);
        match snapshot.to_node() {
            Some(marks) => gsk::ContainerNode::new(&[marks, node]).upcast(),
            None => node,
        }
    }

    /// "Scroll": the highlight where its chapter reaches into the window.
    pub(super) fn draw_speaking_column(s: &mut State, snapshot: &gtk::Snapshot, h: f32) {
        let (Some((from, to)), Some(style)) = (s.speaking, s.style) else { return };
        let Some((_, top)) = Self::screen_chapters(s, h).into_iter().find(|&(chapter, _)| chapter == from.chapter) else { return };
        let Some(layout) = scroll::layout_if_ready(s, from.chapter) else { return };
        let marks = layout.flow_marks(0.0, layout.flow_height(), &style, from, to);
        Self::draw_speaking(s, snapshot, &marks, top);
    }

    fn draw_speaking(s: &State, snapshot: &gtk::Snapshot, marks: &[Rect], dy: f32) {
        let (rgb, alpha) = COLOURS[s.theme];
        let mut colour = rgba(rgb);
        colour.set_alpha(alpha);
        for r in marks {
            let bounds = graphene::Rect::new(r.x - 2.0, r.y + dy, r.w + 4.0, r.h);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(bounds, 3.0));
            snapshot.append_color(&colour, &bounds);
            snapshot.pop();
        }
    }
}
