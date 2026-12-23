//! The desktop's media controls while a book is read aloud: an MPRIS player on the session bus, for `playerctl`, the
//! media keys of Hyprland, GNOME and KDE and their media widgets. The book that played last has it until its player closes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use gtk::{gio, glib, prelude::*};

use crate::aloud::{News, ReadAloud};

const NAME: &str = "org.mpris.MediaPlayer2.forzac";
const PATH: &str = "/org/mpris/MediaPlayer2";
const APP: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

const INTERFACES: &str = "<node>
  <interface name='org.mpris.MediaPlayer2'>
    <method name='Raise'/>
    <method name='Quit'/>
    <property name='CanQuit' type='b' access='read'/>
    <property name='CanRaise' type='b' access='read'/>
    <property name='HasTrackList' type='b' access='read'/>
    <property name='Identity' type='s' access='read'/>
    <property name='DesktopEntry' type='s' access='read'/>
    <property name='SupportedUriSchemes' type='as' access='read'/>
    <property name='SupportedMimeTypes' type='as' access='read'/>
  </interface>
  <interface name='org.mpris.MediaPlayer2.Player'>
    <method name='Next'/>
    <method name='Previous'/>
    <method name='Pause'/>
    <method name='PlayPause'/>
    <method name='Stop'/>
    <method name='Play'/>
    <method name='Seek'><arg name='Offset' type='x' direction='in'/></method>
    <method name='SetPosition'><arg name='TrackId' type='o' direction='in'/><arg name='Position' type='x' direction='in'/></method>
    <method name='OpenUri'><arg name='Uri' type='s' direction='in'/></method>
    <property name='PlaybackStatus' type='s' access='read'/>
    <property name='Rate' type='d' access='read'/>
    <property name='MinimumRate' type='d' access='read'/>
    <property name='MaximumRate' type='d' access='read'/>
    <property name='Metadata' type='a{sv}' access='read'/>
    <property name='Volume' type='d' access='read'/>
    <property name='Position' type='x' access='read'/>
    <property name='CanGoNext' type='b' access='read'/>
    <property name='CanGoPrevious' type='b' access='read'/>
    <property name='CanPlay' type='b' access='read'/>
    <property name='CanPause' type='b' access='read'/>
    <property name='CanSeek' type='b' access='read'/>
    <property name='CanControl' type='b' access='read'/>
  </interface>
</node>";

#[derive(Default)]
struct Controls {
    reader: Weak<ReadAloud>,
    owner: Option<gio::OwnerId>,
    /// The bus and the objects on it, once it answered.
    bus: Option<(gio::DBusConnection, Vec<gio::RegistrationId>)>,
    /// The status and the chapter told last.
    told: Option<(bool, String)>,
}

thread_local! {
    static CONTROLS: RefCell<Controls> = RefCell::default();
}

fn controls<R>(f: impl FnOnce(&mut Controls) -> R) -> R {
    CONTROLS.with(|c| f(&mut c.borrow_mut()))
}

fn reader() -> Option<Rc<ReadAloud>> {
    controls(|c| c.reader.upgrade())
}

/// `reader` has the controls from now on.
pub fn take(reader: &Rc<ReadAloud>) {
    let owned = controls(|c| {
        c.reader = Rc::downgrade(reader);
        c.told = None;
        c.owner.is_some()
    });
    if owned {
        return update(reader);
    }
    let flags = gio::BusNameOwnerFlags::NONE;
    // Without a session bus there are no media controls, and nothing to say about it.
    let owner = gio::bus_own_name(gio::BusType::Session, NAME, flags, |bus, _| register(&bus), |_, _| {}, |_, _| {});
    controls(|c| c.owner = Some(owner));
}

/// Tells the desktop what changed of `reader`, when it has the controls.
pub fn update(reader: &ReadAloud) {
    let bus = controls(|c| {
        let now = (reader.playing(), reader.section());
        if !std::ptr::eq(c.reader.as_ptr(), reader) || c.told.as_ref() == Some(&now) {
            return None;
        }
        let bus = c.bus.as_ref().map(|(bus, _)| bus.clone())?;
        c.told = Some(now);
        Some(bus)
    });
    let Some(bus) = bus else { return };
    let changed: HashMap<&str, glib::Variant> =
        ["PlaybackStatus", "Metadata"].into_iter().map(|name| (name, property(Some(reader), name))).collect();
    let _ = bus.emit_signal(
        None,
        PATH,
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
        Some(&(PLAYER, changed, Vec::<String>::new()).to_variant()),
    );
}

/// The controls go with `reader`, when it has them.
pub fn drop(reader: &ReadAloud) {
    let gone = controls(|c| if std::ptr::eq(c.reader.as_ptr(), reader) { std::mem::take(c) } else { Controls::default() });
    if let Some((bus, objects)) = gone.bus {
        for object in objects {
            let _ = bus.unregister_object(object);
        }
    }
    if let Some(owner) = gone.owner {
        gio::bus_unown_name(owner);
    }
}

fn register(bus: &gio::DBusConnection) {
    let Ok(node) = gio::DBusNodeInfo::for_xml(INTERFACES) else { return };
    let mut objects = Vec::new();
    for name in [APP, PLAYER] {
        let Some(interface) = node.lookup_interface(name) else { continue };
        let object = bus
            .register_object(PATH, &interface)
            .method_call(|_, _, _, _, method, _, call| {
                if let Some(reader) = reader() {
                    act(&reader, method);
                }
                call.return_value(None);
            })
            .property(|_, _, _, _, name| property(reader().as_deref(), name))
            .build();
        objects.extend(object);
    }
    controls(|c| c.bus = Some((bus.clone(), objects)));
}

fn act(reader: &Rc<ReadAloud>, method: &str) {
    match method {
        "Play" => reader.play(),
        "Pause" | "Stop" => reader.pause(),
        "PlayPause" => reader.toggle(),
        "Next" => reader.skip(true),
        "Previous" => reader.skip(false),
        "Raise" => reader.tell(News::Raise),
        _ => {}
    }
}

fn property(reader: Option<&ReadAloud>, name: &str) -> glib::Variant {
    match name {
        "Identity" => "Forzac".to_variant(),
        "DesktopEntry" => crate::APP_ID.to_variant(),
        "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        "PlaybackStatus" => if reader.is_some_and(|r| r.playing()) { "Playing" } else { "Paused" }.to_variant(),
        "Metadata" => metadata(reader).to_variant(),
        // The voice's own speed is not the player's: the controls would offer any.
        "Rate" | "MinimumRate" | "MaximumRate" | "Volume" => 1.0f64.to_variant(),
        "Position" => 0i64.to_variant(),
        "CanRaise" | "CanGoNext" | "CanGoPrevious" | "CanPlay" | "CanPause" | "CanControl" => true.to_variant(),
        _ => false.to_variant(),
    }
}

fn metadata(reader: Option<&ReadAloud>) -> HashMap<String, glib::Variant> {
    let mut data = HashMap::new();
    let Some(reader) = reader else { return data };
    let track = glib::variant::ObjectPath::try_from("/app/truenrth/forzac/book".to_owned()).expect("a valid path");
    data.insert("mpris:trackid".to_owned(), track.to_variant());
    data.insert("xesam:title".to_owned(), reader.about.title.to_variant());
    data.insert("xesam:artist".to_owned(), reader.about.authors.to_variant());
    data.insert("xesam:album".to_owned(), reader.section().to_variant());
    if let Some(Ok(cover)) = reader.about.cover.as_ref().map(|c| glib::filename_to_uri(c, None)) {
        data.insert("mpris:artUrl".to_owned(), cover.as_str().to_variant());
    }
    data
}
