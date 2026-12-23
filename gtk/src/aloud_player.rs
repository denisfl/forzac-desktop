//! Reading aloud in a book window (`read-aloud`): its keys, the page after the voice ([`Player`]) and the player at the
//! page's foot ([`Bar`]), as the phone apps' in one row: speed, previous, play or pause, next, sleep timer, close. While
//! there is no sound yet, a ring with a line beside it. After 4 s of reading without the pointer over it, it folds into a
//! pill in the page number's place; the pointer or a click unfolds it. "Back to reading" stands over it while the reader
//! is elsewhere in the book.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::Duration;

use forzac_core::Locator;
use forzac_core::i18n::{Language, fill, language, tr};
use forzac_core::speech::aloud::{self, Timer};
use forzac_core::speech::voices::Pack;
use gtk::{gdk, glib, prelude::*};

use crate::SharedStore;
use crate::aloud::{News, Phase, ReadAloud, Start};
use crate::icons::{self, Icon};
use crate::menu::Menu;
use crate::page_view::{PageView, THEMES, rgba};

/// The card's size and its distance from the window's foot; the pill's size.
const CARD: (i32, i32) = (420, 48);
const REST: i32 = 8;
const PILL: (i32, i32) = (88, 32);
/// The player folds after this long.
const FOLD: Duration = Duration::from_secs(4);

/// The keys while a book is read aloud.
#[derive(Clone, Copy, PartialEq)]
pub enum Key {
    Toggle,
    Close,
    Previous,
    Next,
    Slower,
    Faster,
}

type OnSave = Box<dyn Fn(bool)>;

/// A window's reading aloud: nothing until `Key::Toggle`.
pub struct Player {
    view: glib::WeakRef<PageView>,
    window: glib::WeakRef<gtk::ApplicationWindow>,
    overlay: glib::WeakRef<gtk::Overlay>,
    menu: Rc<Menu>,
    /// The voice that reads the book.
    voice: Option<&'static Pack>,
    /// Where the speed is kept; none for measurements.
    store: Option<SharedStore>,
    reading: RefCell<Option<(Rc<ReadAloud>, Rc<Bar>)>>,
    /// The page follows the voice; it moves the page now.
    following: Cell<bool>,
    moving: Cell<bool>,
    /// The sentence read last, to go on with.
    last: Cell<Option<Locator>>,
    /// Saves the reading position: at once, or soon.
    save: RefCell<Option<OnSave>>,
}

impl Player {
    pub fn new(
        view: &PageView,
        window: &gtk::ApplicationWindow,
        overlay: &gtk::Overlay,
        menu: &Rc<Menu>,
        store: Option<SharedStore>,
    ) -> Rc<Self> {
        let player = Rc::new(Player {
            view: view.downgrade(),
            window: window.downgrade(),
            overlay: overlay.downgrade(),
            menu: menu.clone(),
            voice: crate::aloud::voice_of(&view.book()),
            store,
            reading: RefCell::default(),
            following: Cell::new(true),
            moving: Cell::new(false),
            // Where the book opens: the sentence of the last time.
            last: Cell::new(Some(view.locator())),
            save: RefCell::default(),
        });
        if player.voice.is_some() {
            let p = Rc::downgrade(&player);
            view.connect_moved(move || {
                if let Some(p) = p.upgrade() {
                    p.moved();
                }
            });
            let p = Rc::downgrade(&player);
            menu.set_aloud(move || {
                if let Some(p) = p.upgrade() {
                    p.key(Key::Toggle);
                }
            });
            let p = Rc::downgrade(&player);
            menu.connect_toggled(move || {
                if let Some(bar) = p.upgrade().and_then(|p| p.bar()) {
                    bar.raise();
                }
            });
        }
        player
    }

    fn aloud(&self) -> Option<Rc<ReadAloud>> {
        self.reading.borrow().as_ref().map(|(a, _)| a.clone())
    }

    fn bar(&self) -> Option<Rc<Bar>> {
        self.reading.borrow().as_ref().map(|(_, b)| b.clone())
    }

    /// Calls `f(now)` when the position is to be saved.
    pub fn connect_save(&self, f: impl Fn(bool) + 'static) {
        *self.save.borrow_mut() = Some(Box::new(f));
    }

    fn save(&self, now: bool) {
        if let Some(f) = self.save.borrow().as_ref() {
            f(now);
        }
    }

    /// The start of the sentence read: the reading position while a book is read aloud.
    pub fn spoken(&self) -> Option<Locator> {
        self.aloud()?.sentence().map(|s| s.0)
    }

    pub fn key(self: &Rc<Self>, key: Key) {
        let Some(aloud) = self.aloud() else {
            if key == Key::Toggle {
                self.start();
            }
            return;
        };
        match key {
            Key::Toggle if !self.following.get() => self.back_to_reading(),
            Key::Toggle => aloud.toggle(),
            Key::Close => {
                self.close();
            }
            Key::Previous => aloud.skip(false),
            Key::Next => aloud.skip(true),
            Key::Slower => aloud.step_rate(false),
            Key::Faster => aloud.step_rate(true),
        }
    }

    /// From the first sentence that begins on the page, or the one read last when it is there.
    fn start(self: &Rc<Self>) {
        let (Some(pack), Some(view), Some(overlay)) = (self.voice, self.view.upgrade(), self.overlay.upgrade()) else { return };
        // The end page has no text: nothing is left to read.
        let Some((from, to)) = view.shown() else { return };
        let book = view.book();
        let rate = self.store.as_ref().map_or(1.0, |s| aloud::rate(&s.borrow()));
        let cover = Some(crate::library::thumbnail(&book.id)).filter(|c| c.metadata().is_ok_and(|m| m.len() > 0));
        let aloud = ReadAloud::new(book, pack, Start { from, to, resume: self.last.get() }, rate, cover);
        let bar = Bar::new(self, &aloud, &overlay, &view);
        *self.reading.borrow_mut() = Some((aloud.clone(), bar));
        self.following.set(true);
        let p = Rc::downgrade(self);
        aloud.connect(move |news| {
            let Some(p) = p.upgrade() else { return };
            match news {
                News::Sentence => p.sentence_read(),
                News::Changed => p.changed(),
                News::Closed => {
                    p.close();
                }
                News::Raise => {
                    if let Some(w) = p.window.upgrade() {
                        w.present();
                    }
                }
            }
        });
        aloud.start();
    }

    /// Stops reading; false when nothing was read.
    pub fn close(&self) -> bool {
        if self.reading.borrow().is_none() {
            return false;
        }
        self.save(true); // the sentence's place, before the page's counts again
        let Some((aloud, bar)) = self.reading.take() else { return false };
        aloud.close();
        bar.remove();
        self.following.set(true);
        if let Some(view) = self.view.upgrade() {
            view.set_speaking(None);
        }
        true
    }

    /// The voice came to another sentence: its highlight, the page after it while the page follows; the reader back
    /// where it is read is followed again.
    fn sentence_read(self: &Rc<Self>) {
        let (Some(view), Some(sentence)) = (self.view.upgrade(), self.aloud().and_then(|a| a.sentence())) else { return };
        self.last.set(Some(sentence.0));
        view.set_speaking(Some(sentence));
        if self.following.get() {
            self.follow()
        } else {
            self.moved()
        }
        self.save(false);
    }

    fn follow(&self) {
        let (Some(view), Some((aloud, bar))) = (self.view.upgrade(), self.reading.borrow().clone()) else { return };
        let Some(sentence) = aloud.sentence() else { return };
        self.following.set(true);
        self.moving.set(true);
        view.follow(sentence, (CARD.1 + 2 * REST) as f32);
        self.moving.set(false);
        view.hold(sentence.0);
        bar.show_back(false);
    }

    fn back_to_reading(&self) {
        self.follow();
    }

    /// The page moved: by the reader, or a column that arrived.
    fn moved(self: &Rc<Self>) {
        let (Some(view), Some((aloud, bar))) = (self.view.upgrade(), self.reading.borrow().clone()) else { return };
        let Some(sentence) = aloud.sentence().filter(|_| !self.moving.get()) else { return };
        if !view.laid_out() {
            // After the frame that lays the place out.
            let p = Rc::downgrade(self);
            view.add_tick_callback(move |view, _| {
                if !view.laid_out() {
                    return glib::ControlFlow::Continue;
                }
                if let Some(p) = p.upgrade() {
                    p.moved();
                }
                glib::ControlFlow::Break
            });
            return;
        }
        let sees = view.sees(sentence);
        self.following.set(sees);
        if sees {
            view.hold(sentence.0);
        }
        bar.show_back(!sees);
    }

    fn changed(&self) {
        let Some((aloud, bar)) = self.reading.borrow().clone() else { return };
        if let Some(store) = &self.store
            && aloud::rate(&store.borrow()) != aloud.rate()
            && let Err(e) = aloud::remember_rate(&mut store.borrow_mut(), aloud.rate())
        {
            eprintln!("cannot save the reading state: {e}");
        }
        bar.update();
    }
}

/// The player's widgets over the page.
struct Bar {
    aloud: Weak<ReadAloud>,
    menu: Weak<Menu>,
    overlay: glib::WeakRef<gtk::Overlay>,
    /// Places the three over the page; gone with them.
    placing: Cell<Option<glib::SignalHandlerId>>,
    card: gtk::Box,
    pill: gtk::Box,
    back: gtk::Button,
    controls: gtk::Box,
    waiting: gtk::Box,
    speed: gtk::Button,
    toggle: gtk::Button,
    toggle_icon: Icon,
    timer_left: gtk::Label,
    again: gtk::Button,
    ring: gtk::DrawingArea,
    /// How much of the ring is drawn: the share downloaded.
    share: Rc<Cell<f64>>,
    message: gtk::Label,
    pill_icon: Icon,
    pill_speed: gtk::Label,
    pointer: gtk::EventControllerMotion,
    folded: Cell<bool>,
    folding: RefCell<Option<glib::SourceId>>,
    was_reading: Cell<bool>,
}

fn button(child: &impl IsA<gtk::Widget>, class: &str, (width, height): (i32, i32), tooltip: &str) -> gtk::Button {
    let b = gtk::Button::builder().child(child).focusable(false).valign(gtk::Align::Center).build();
    b.add_css_class(class);
    b.set_size_request(width, height);
    b.set_tooltip_text(Some(tooltip).filter(|t| !t.is_empty()));
    b
}

fn text(s: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(s));
    l.add_css_class("aloud-text");
    l
}

fn row(spacing: i32) -> gtk::Box {
    gtk::Box::new(gtk::Orientation::Horizontal, spacing)
}

fn spacer() -> gtk::Box {
    let b = row(0);
    b.set_hexpand(true);
    b
}

impl Bar {
    fn new(player: &Rc<Player>, aloud: &Rc<ReadAloud>, overlay: &gtk::Overlay, view: &PageView) -> Rc<Self> {
        let card = row(6);
        for class in ["forzac-panel", "aloud-surface", "aloud-card"] {
            card.add_css_class(class);
        }
        let controls = row(0);
        controls.set_hexpand(true);
        let speed = button(&text(""), "aloud-chip", (60, 32), &format!("{} (< >)", tr("Speed")));
        let previous = button(&Icon::new(icons::SKIP_BACK, 20), "aloud-round", (36, 36), &format!("{} (,)", tr("Previous sentence")));
        let toggle_icon = Icon::filled(icons::PAUSE, 18);
        let toggle = button(&toggle_icon, "aloud-round", (40, 40), "");
        let next = button(&Icon::new(icons::SKIP_FORWARD, 20), "aloud-round", (36, 36), &format!("{} (.)", tr("Next sentence")));
        toggle.set_margin_start(8);
        toggle.set_margin_end(8);
        let timer_left = text("");
        let face = row(4);
        face.set_halign(gtk::Align::Center);
        face.append(&Icon::new(icons::MOON, 15));
        face.append(&timer_left);
        let timer = button(&face, "aloud-chip", (74, 32), tr("Sleep timer"));
        controls.append(&speed);
        controls.append(&spacer());
        controls.append(&previous);
        controls.append(&toggle);
        controls.append(&next);
        controls.append(&spacer());
        controls.append(&timer);

        let waiting = row(12);
        waiting.set_hexpand(true);
        let share = Rc::new(Cell::new(0.0));
        let ring = gtk::DrawingArea::builder().content_width(32).content_height(32).valign(gtk::Align::Center).build();
        let (s, v) = (share.clone(), view.downgrade());
        ring.set_draw_func(move |ring, cr, w, h| {
            let Some(view) = v.upgrade() else { return };
            let palette = THEMES[view.theme()];
            let (x, y) = (f64::from(w) / 2.0, f64::from(h) / 2.0);
            let top = -std::f64::consts::FRAC_PI_2;
            let share = if ring.has_css_class("turning") { 0.25 } else { s.get() };
            cr.set_line_width(3.0);
            cr.set_line_cap(gtk::cairo::LineCap::Round);
            for (colour, share) in [(palette.line, 1.0), (palette.ink, share)] {
                let c = rgba(colour);
                cr.set_source_rgb(c.red().into(), c.green().into(), c.blue().into());
                cr.arc(x, y, x - 2.0, top, top + share * std::f64::consts::TAU);
                if share > 0.0 {
                    let _ = cr.stroke();
                }
            }
        });
        let message = text("");
        message.add_css_class("muted");
        message.set_ellipsize(gtk::pango::EllipsizeMode::End);
        message.set_xalign(0.0);
        message.set_hexpand(true);
        let again = button(&text(tr("Try again")), "aloud-chip", (-1, 32), "");
        waiting.append(&ring);
        waiting.append(&message);
        waiting.append(&again);

        let close = button(&Icon::new(icons::X, 18), "aloud-round", (36, 36), &format!("{} (A)", tr("Stop reading aloud")));
        close.add_css_class("muted");
        card.append(&controls);
        card.append(&waiting);
        card.append(&close);

        let pill = row(7);
        for class in ["forzac-panel", "aloud-surface", "aloud-pill"] {
            pill.add_css_class(class);
        }
        let pill_icon = Icon::filled(icons::PAUSE, 12);
        let pill_speed = text("");
        pill_icon.set_halign(gtk::Align::End);
        pill_icon.set_hexpand(true);
        pill_speed.set_halign(gtk::Align::Start);
        pill_speed.set_hexpand(true);
        pill.append(&pill_icon);
        pill.append(&pill_speed);
        pill.set_can_target(false);

        let back = gtk::Button::builder().child(&text(tr("Back to reading"))).focusable(false).visible(false).build();
        back.set_tooltip_text(Some(&format!("{} (a)", tr("Back to reading"))));
        // Its own colours: not a panel's, whose buttons have no background.
        back.add_css_class("aloud-back");

        let pointer = gtk::EventControllerMotion::new();
        card.add_controller(pointer.clone());
        let bar = Rc::new(Bar {
            aloud: Rc::downgrade(aloud),
            menu: Rc::downgrade(&player.menu),
            overlay: overlay.downgrade(),
            placing: Cell::default(),
            card,
            pill,
            back,
            controls,
            waiting,
            speed,
            toggle,
            toggle_icon,
            timer_left,
            again,
            ring,
            share,
            message,
            pill_icon,
            pill_speed,
            pointer,
            folded: Cell::new(false),
            folding: RefCell::default(),
            was_reading: Cell::new(false),
        });

        // A click on the player keeps it unfolded 4 s more.
        let act = |button: &gtk::Button, f: fn(&Rc<ReadAloud>)| {
            let weak = Rc::downgrade(&bar);
            button.connect_clicked(move |_| {
                let Some(bar) = weak.upgrade() else { return };
                if let Some(aloud) = bar.aloud.upgrade() {
                    f(&aloud);
                }
                bar.unfold();
            });
        };
        act(&bar.speed, |a| a.next_rate());
        act(&previous, |a| a.skip(false));
        act(&bar.toggle, |a| a.toggle());
        act(&next, |a| a.skip(true));
        act(&timer, |a| a.next_timer());
        act(&bar.again, |a| a.start());
        let p = Rc::downgrade(player);
        close.connect_clicked(move |_| {
            if let Some(p) = p.upgrade() {
                p.close();
            }
        });
        let p = Rc::downgrade(player);
        bar.back.connect_clicked(move |_| {
            if let Some(p) = p.upgrade() {
                p.back_to_reading();
            }
        });
        let over = gtk::EventControllerMotion::new();
        let weak = Rc::downgrade(&bar);
        over.connect_enter(move |_, _, _| {
            if let Some(bar) = weak.upgrade() {
                bar.unfold();
            }
        });
        bar.pill.add_controller(over);
        // A finger does not hover.
        let tap = gtk::GestureClick::new();
        let weak = Rc::downgrade(&bar);
        tap.connect_released(move |_, _, _, _| {
            if let Some(bar) = weak.upgrade() {
                bar.unfold();
            }
        });
        bar.pill.add_controller(tap);

        // Just over the page: under the menu and the panels, whenever they were made.
        let weak = Rc::downgrade(&bar);
        bar.placing.set(Some(
            overlay.connect_get_child_position(move |overlay, child| weak.upgrade()?.place(child, overlay.width(), overlay.height())),
        ));
        for widget in [bar.back.upcast_ref::<gtk::Widget>(), bar.pill.upcast_ref(), bar.card.upcast_ref()] {
            overlay.add_overlay(widget);
            widget.insert_after(overlay, Some(view));
        }
        // The transition needs a frame with the closed style first.
        let weak = Rc::downgrade(&bar);
        bar.card.add_tick_callback(move |card, _| {
            if weak.upgrade().is_some_and(|b| !b.folded.get()) {
                card.add_css_class("open");
            }
            glib::ControlFlow::Break
        });
        bar.update();
        bar
    }

    fn remove(&self) {
        if let Some(id) = self.folding.take() {
            id.remove();
        }
        let Some(overlay) = self.overlay.upgrade() else { return };
        if let Some(id) = self.placing.take() {
            overlay.disconnect(id);
        }
        for widget in [self.card.upcast_ref::<gtk::Widget>(), self.pill.upcast_ref(), self.back.upcast_ref()] {
            overlay.remove_overlay(widget);
        }
    }

    /// Where `child` is in the window `w` × `h`, when it is the player's.
    fn place(&self, child: &gtk::Widget, w: i32, h: i32) -> Option<gdk::Rectangle> {
        let centred = |width: i32, y: i32, height: i32| Some(gdk::Rectangle::new((w - width) / 2, y, width, height));
        let top = h - REST - self.lift() - CARD.1;
        if child == self.card.upcast_ref::<gtk::Widget>() {
            return centred(CARD.0.min(w - 24), top, CARD.1);
        }
        if child == self.pill.upcast_ref::<gtk::Widget>() {
            // Centred on the foot (half the bottom margin, 56 px), over the page number, as "← Back".
            return centred(PILL.0, h - 28 - PILL.1 / 2, PILL.1);
        }
        if child == self.back.upcast_ref::<gtk::Widget>() {
            let (_, size) = child.preferred_size();
            return centred(size.width(), top - 12 - size.height(), size.height());
        }
        None
    }

    /// The open reading menu takes the window's foot: its height, 0 without it.
    fn lift(&self) -> i32 {
        self.menu.upgrade().map_or(0, |m| m.foot())
    }

    /// The menu opened or closed.
    fn raise(&self) {
        if let Some(overlay) = self.overlay.upgrade() {
            overlay.queue_allocate();
        }
        if self.lift() > 0 {
            self.show_folded(false);
        }
    }

    /// "Back to reading" while the page does not follow the voice.
    fn show_back(&self, on: bool) {
        self.back.set_visible(on);
    }

    /// Everything as the reader's state says.
    fn update(self: &Rc<Self>) {
        let Some(aloud) = self.aloud.upgrade() else { return };
        let phase = aloud.phase();
        let line = match phase {
            Phase::Downloading(bytes) => {
                let (done, total) = ((bytes / 1_000_000).to_string(), (aloud.pack.size() / 1_000_000).to_string());
                self.share.set(bytes as f64 / aloud.pack.size() as f64);
                fill(tr("Downloading the voice · {done} of {total} MB"), &[("done", &done), ("total", &total)])
            }
            Phase::Failed => tr("The voice didn’t download.").to_owned(),
            Phase::Preparing => tr("Preparing the voice…").to_owned(),
            Phase::Broken => tr("The voice didn’t load.").to_owned(),
            Phase::Ready => String::new(),
        };
        if !matches!(phase, Phase::Downloading(_)) {
            self.share.set(0.0);
        }
        if phase == Phase::Preparing {
            self.ring.add_css_class("turning")
        } else {
            self.ring.remove_css_class("turning")
        }
        self.ring.queue_draw();
        self.message.set_text(&line);
        self.controls.set_visible(phase == Phase::Ready);
        self.waiting.set_visible(phase != Phase::Ready);
        self.again.set_visible(matches!(phase, Phase::Failed | Phase::Broken));

        let point = if language() == Language::Russian { "," } else { "." };
        let rate = format!("{:.1}×", aloud.rate()).replace('.', point);
        if let Some(label) = self.speed.child().and_downcast::<gtk::Label>() {
            label.set_text(&rate);
        }
        self.pill_speed.set_text(&rate);
        let playing = aloud.playing();
        for icon in [&self.toggle_icon, &self.pill_icon] {
            icon.set_paths(if playing { icons::PAUSE } else { icons::PLAY });
        }
        self.toggle.set_tooltip_text(Some(&format!("{} (a)", tr(if playing { "Pause" } else { "Play" }))));
        let left = match aloud.timer() {
            (Timer::Off, _) => String::new(),
            (Timer::Chapter, _) => tr("chapter").to_owned(),
            (_, minutes) => minutes.to_string(),
        };
        self.timer_left.set_visible(!left.is_empty());
        self.timer_left.set_text(&left);
        // Unfolded while paused or waiting for the voice; 4 s after reading starts it folds.
        let reading = playing && phase == Phase::Ready;
        if self.was_reading.replace(reading) != reading {
            self.unfold();
        }
    }

    /// Unfolded now; folded after 4 s of reading with the pointer away.
    fn unfold(self: &Rc<Self>) {
        self.show_folded(false);
        if let Some(id) = self.folding.take() {
            id.remove();
        }
        if !self.was_reading.get() {
            return;
        }
        let weak = Rc::downgrade(self);
        *self.folding.borrow_mut() = Some(glib::timeout_add_local_once(FOLD, move || {
            let Some(bar) = weak.upgrade() else { return };
            bar.folding.take(); // fired: the id is no longer valid
            if bar.pointer.contains_pointer() || bar.lift() > 0 { bar.unfold() } else { bar.show_folded(true) }
        }));
    }

    /// The card or the pill: the other one fades out and gives its clicks to the page.
    fn show_folded(&self, on: bool) {
        self.folded.set(on);
        for (widget, shown) in [(self.card.upcast_ref::<gtk::Widget>(), !on), (self.pill.upcast_ref(), on)] {
            widget.set_can_target(shown);
            if shown { widget.add_css_class("open") } else { widget.remove_css_class("open") }
        }
    }
}
