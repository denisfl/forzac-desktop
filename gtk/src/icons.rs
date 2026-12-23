//! [Lucide](https://lucide.dev) icons (ISC) drawn from their SVG paths: a 24×24 grid, stroke 1.75, round caps and joins,
//! in the widget's CSS colour. The spacing and margin presets are drawn in Lucide's style, as in the Android app.

use std::cell::Cell;

use gtk::subclass::prelude::*;
use gtk::{glib, gsk, prelude::*};

pub type Paths = &'static [&'static str];

pub const CHEVRON_LEFT: Paths = &["m15 18-6-6 6-6"];
pub const CHEVRON_RIGHT: Paths = &["m9 18 6-6-6-6"];
pub const LIST: Paths = &["M3 12h.01", "M3 18h.01", "M3 6h.01", "M8 12h13", "M8 18h13", "M8 6h13"];
pub const X: Paths = &["M18 6 6 18", "m6 6 12 12"];
pub const PLUS: Paths = &["M5 12h14", "M12 5v14"];
pub const MENU: Paths = &["M4 12h16", "M4 6h16", "M4 18h16"];
pub const DOWNLOAD: Paths = &["M12 15V3", "M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4", "m7 10 5 5 5-5"];
pub const SEARCH: Paths = &["M19 11a8 8 0 1 1-16 0a8 8 0 1 1 16 0", "m21 21-4.3-4.3"];
pub const HEADPHONES: Paths =
    &["M3 14h3a2 2 0 0 1 2 2v3a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-7a9 9 0 0 1 18 0v7a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3"];
pub const SKIP_BACK: Paths = &["M19 20 9 12l10-8v16z", "M5 19V5"];
pub const SKIP_FORWARD: Paths = &["m5 4 10 8-10 8V4z", "M19 5v14"];
pub const MOON: Paths = &["M12 3a6 6 0 0 0 9 9 9 9 0 1 1-9-9Z"];
/// Filled (`Icon::filled`), as the phone apps' players.
pub const PLAY: Paths = &["M5.3 1.3 22.7 12 5.3 22.7z"];
pub const PAUSE: Paths = &[
    "M4 2.7a1.3 1.3 0 0 1 1.3-1.4H8a1.3 1.3 0 0 1 1.3 1.4v18.6A1.3 1.3 0 0 1 8 22.7H5.3A1.3 1.3 0 0 1 4 21.3z",
    "M14.7 2.7A1.3 1.3 0 0 1 16 1.3h2.7A1.3 1.3 0 0 1 20 2.7v18.6a1.3 1.3 0 0 1-1.3 1.4H16a1.3 1.3 0 0 1-1.3-1.4z",
];
pub const ALIGN_JUSTIFY: Paths = &["M3 6h18", "M3 12h18", "M3 18h18"];
pub const ALIGN_LEFT: Paths = &["M3 6h18", "M3 12h12", "M3 18h15"];
pub const SPACING: [Paths; 3] =
    [&["M4 8h16", "M4 12h16", "M4 16h16"], &["M4 6h16", "M4 12h16", "M4 18h16"], &["M4 4h16", "M4 12h16", "M4 20h16"]];
pub const MARGINS: [Paths; 3] = [
    &["M3 3h18v18H3z", "M6 8h12", "M6 12h12", "M6 16h12"],
    &["M3 3h18v18H3z", "M8 8h8", "M8 12h8", "M8 16h8"],
    &["M3 3h18v18H3z", "M10 8h4", "M10 12h4", "M10 16h4"],
];

/// Adds `paths` to the cairo path of `cr` (drawn as `Icon` draws them).
pub fn trace(cr: &gtk::cairo::Context, paths: Paths) {
    for d in paths {
        if let Ok(path) = gsk::Path::parse(d) {
            path.to_cairo(cr);
        }
    }
}

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Icon {
        pub paths: Cell<Paths>,
        pub size: Cell<i32>,
        pub filled: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Icon {
        const NAME: &'static str = "ForzacIcon";
        type Type = super::Icon;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Icon {}

    impl WidgetImpl for Icon {
        fn measure(&self, _: gtk::Orientation, _: i32) -> (i32, i32, i32, i32) {
            (self.size.get(), self.size.get(), -1, -1)
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let scale = self.size.get() as f32 / 24.0;
            let stroke = gsk::Stroke::new(1.75);
            stroke.set_line_cap(gsk::LineCap::Round);
            stroke.set_line_join(gsk::LineJoin::Round);
            snapshot.save();
            snapshot.scale(scale, scale);
            for d in self.paths.get() {
                if let Ok(path) = gsk::Path::parse(d) {
                    if self.filled.get() {
                        snapshot.append_fill(&path, gsk::FillRule::Winding, &widget.color());
                    } else {
                        snapshot.append_stroke(&path, &stroke, &widget.color());
                    }
                }
            }
            snapshot.restore();
        }
    }
}

glib::wrapper! {
    pub struct Icon(ObjectSubclass<imp::Icon>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl Icon {
    /// An icon `size` logical pixels square.
    pub fn new(paths: Paths, size: i32) -> Self {
        let icon: Self = glib::Object::new();
        icon.imp().paths.set(paths);
        icon.imp().size.set(size);
        icon.set_halign(gtk::Align::Center);
        icon.set_valign(gtk::Align::Center);
        icon
    }

    /// The same with its paths filled.
    pub fn filled(paths: Paths, size: i32) -> Self {
        let icon = Self::new(paths, size);
        icon.imp().filled.set(true);
        icon
    }

    pub fn set_paths(&self, paths: Paths) {
        if self.imp().paths.replace(paths) != paths {
            self.queue_draw();
        }
    }
}
