# Forzac for desktop

An offline reader for FB2, FB3, EPUB, TXT and Markdown books with book-quality typesetting, and for PDF as on paper — hyphenation, justification, no lone lines
at page edges — for Linux (first of all [Omarchy](https://omarchy.org)) and macOS. Keyboard first, few settings,
free. The desktop sibling of Forzac for Android.

**Status:** released before 1.0; the downloads are on [the releases page](https://github.com/denisfl/forzac-desktop/releases/latest)
and on [forzac.app/desktop](https://forzac.app/desktop/). The stack
is described in [ADR 0001](docs/adr/0001-stack.md), the spike results in [docs/spike.md](docs/spike.md), the plan to 1.0
in [docs/roadmap.md](docs/roadmap.md).

**Try it in your browser:** [forzac.app/read](https://forzac.app/read/) opens your own FB2, FB3 or
EPUB with Forzac's typesetting, themes and fonts. The book stays on your computer. It is the web reader of Forzac for
Android, a separate implementation from this app, so some keys and details differ.

Work is planned with [OpenSpec](https://github.com/Fission-AI/OpenSpec): each feature is a change in
`openspec/changes/<name>` (`proposal → specs → design → tasks`), implemented from its tasks and archived when done.
In Claude Code: `/opsx:propose`, `/opsx:apply`, `/opsx:archive`.

## How it is built

```
core/    Rust: model, parsers, hyphenation, shaping (HarfRust), Knuth–Plass, pagination → pages as glyph runs
gtk/     Linux shell: GTK 4 (Rust), pages drawn as GSK text nodes
macos/   macOS shell: AppKit (Swift), pages drawn with Core Text, turned with Core Animation
assets/  bundled fonts (PT Serif, Literata, Source Serif 4, PT Sans, PT Mono for code, STIX Two Math for formulas; OFL) and hyphenation patterns (hyph-utf8) with their licences
data/    .desktop file, MIME type for FB3, icons (made by scripts/icons.py from the Android app's vector icon)
packaging/aur/  AUR packages: forzac (from source), forzac-bin (release archives)
```

## Build and run

Linux (GTK 4.14 or newer, fontconfig):

```bash
cargo run --release -p forzac-gtk -- book.fb2.zip
```

With "Read aloud" it also needs libpulse's development files and the voice's runtime, PyTorch Lite, which
`scripts/pytorch-linux.sh` builds once (git, g++, [uv](https://docs.astral.sh/uv/)):

```bash
PYTORCH_LITE=$(scripts/pytorch-linux.sh) cargo run --release -p forzac-gtk --features silero -- book.fb2.zip
```

macOS (Xcode command line tools, Rust with the `aarch64-apple-darwin` target):

```bash
macos/build.sh && open macos/build/Forzac.app      # FORZAC_VOICE=1 macos/build.sh: with "Read aloud"
```

`Forzac.app` opens books from Finder ("Open With", or set it as the default app for EPUB and FB2), from `⌘O` and from
the Dock icon. The build is signed ad hoc, without a Developer ID. The download for forzac.app is a disk image
with a SHA-256 checksum (`scripts/package-macos.sh X.Y.Z`); a downloaded copy needs a first-open step in macOS,
described for the download page in [docs/macos-first-open.md](docs/macos-first-open.md).

A book reopens where it was left; the settings are remembered, and book and library windows reopen at the size
(on macOS also the place) they were left at. Until a theme is chosen, the theme follows the
system's light or dark appearance.

Books live in one folder, `~/Books` (`~/Книги` if the interface was Russian when the folder was made). A book opened
from anywhere else is copied there as `Author — Title.ext` (the original stays where it was; the same book is not
copied twice), and books put into the folder by hand or by a sync service join the library. An existing folder of that
name is used as it is: nothing in it is renamed or moved, subfolders and other formats are left alone. The first start
of a version with the folder copies the books read before into it. "Change…" beside the Books folder in the settings
moves the books to another folder — one kept by Dropbox, iCloud Drive or Syncthing, say — or uses it as it is.
Computers sharing such a folder share where each book was left, bookmarks, highlights, shelves and edits too: each
writes its own file into the folder's `.forzac/` when the library shows ([the format](docs/sync-format.md)).

Without a file, Forzac shows the library window with two sections, "Books" and "Reading stats", as the Android app
has them. On macOS a segmented control in the toolbar switches them (`⌘1`, `⌘2`), with "+" and the search field or
Share beside it and every command in the menu bar; on Linux the switcher is in the header, with "+" and search or
"Save Image…" at its start and the main menu (Settings `Ctrl+,`, Keyboard Shortcuts `Ctrl+?`, About; `F10`) at its end,
and in a window narrower than 550 pixels — half a laptop screen in Omarchy — it becomes a pill at the bottom
(`Ctrl+1`, `Ctrl+2`). "Books" shows the folder's books with their covers, the last one to continue first (`Enter`
opens one, `/` searches, `F` shows the Books folder, `d` removes a book: its file goes to the Trash, its bookmarks and
highlights stay for when it is put back, `s` shows the stats, `?` the library's keys). "Reading stats" shows a month or
a year: the hours, the books finished, the days with a book, a calendar shaded by the time read, and the finished
books; its picture goes to the share menu on macOS and is saved on Linux. Tabs sort and group it by title, author, series or shelf
(`Tab`); a book's "⋯" menu shows its details, edits them (kept by Forzac, the file is not changed) and puts it on
shelves, and "Send to Kindle" converts it to MOBI and copies it onto a Kindle connected by cable (one older than 2024,
which shows as a disk); a dropped folder or `Ctrl+Shift+O` adds a whole folder of books. The settings (`⌘,` on macOS, the main menu on Linux) hold the theme — the
reading theme, chosen there without a book — the language and syncing. The state is kept in
`$XDG_DATA_HOME/forzac/state` on Linux and `~/Library/Application Support/Forzac/state` on macOS, cover thumbnails in
`$XDG_CACHE_HOME/forzac/covers` and `~/Library/Caches/Forzac/covers`.

**Read aloud.** A book in Russian is read by a voice that works on the computer, without the network: `a` or the
headphones in the menu. The first time Forzac downloads the voice (223 MB, from `voices.forzac.app`), the only request
it makes for it; nothing about the book is sent. The sentence heard is marked and the pages follow it; the player at the
foot of the page has the speed, the sentences back and forward and a sleep timer, and the system's media keys work. The
book reopens at the sentence where the voice stopped. The voice lies in `$XDG_DATA_HOME/forzac/voices` on Linux and
`~/Library/Application Support/Forzac/voices` on macOS; Settings › Voices in the library deletes it. Reading pauses when
the headphones are unplugged; on Linux that is WirePlumber's doing, and Raspberry Pi OS 13 has one too old for it: there
the voice goes on through the next output. Other languages have no voice yet.

Tests: `cargo test -p forzac-core`. Measurements on a Linux desktop: `scripts/measure.sh book.fb2.zip`.

## Keys

| Keys | Action |
|---|---|
| `j` `l` `→` `↓` `Space` `PgDn` | next page (Scroll mode: `j` `↓` a line, the others a screen) |
| `k` `h` `←` `↑` `Shift+Space` `PgUp` `Backspace` | previous page (Scroll mode: `k` `↑` a line, the others a screen) |
| `Ctrl+D` `Ctrl+U` | Scroll mode: half a screen down / up |
| `m` | Slide (pages; two side by side in a wide window) or Scroll (a continuous column), keeping the top line |
| `Enter` (or a click in the middle of the page) | the menu: back to the books, the section, the contents, a slider over the whole book (`←` `→` `h` `l` move it, `Enter` goes there), "Page N of M", the minutes left in the chapter, "Aa" for the settings; `Esc` closes |
| `]` `[` | next / previous chapter |
| `g` `G` `Home` `End` | chapter start / end |
| `o` | contents (`/` filters, `Enter` jumps, `←` `→` switch to the bookmarks and the highlights; in the highlights `d` deletes, `c` copies one, `Ctrl+C`/`⌘C` all) |
| `b` (macOS also `⌘D`) | bookmark the page (a ribbon marks it); again to remove the bookmark |
| `B` | bookmarks (`Enter` goes, `d` removes) |
| `v`, then `h` `l` `j` `k`, `v`, `o` | select text from the keyboard: a word cursor, `v` anchors, `o` moves the other end; `Enter` highlight, `c` (or `Ctrl+C`, macOS `⌘C`) copy, macOS `s` share, `Esc` back |
| `/` (macOS also `⌘F`) | search in the book: case and ё/е do not matter; `Enter` goes to a match |
| `n` `N` (macOS also `⌘G` `⇧⌘G`) | next / previous match; `Esc` clears the highlight |
| `Tab` `Shift+Tab`, then `Enter` | note markers, links, pictures and tables on the page (or click them) |
| `+` `−` `0`, arrows `h` `j` `k` `l` `Space`, `Esc` `q` | in a picture or table opened full window: zoom, fit, move, close (also the wheel, the touchpad, a drag, a pinch, `Ctrl`+wheel; macOS `⌘`+wheel) |
| `Ctrl+O` (macOS also `⌘[`) | back after a jump (the "← Back" pill at the foot of the page does the same) |
| `s` | settings: theme, font, text size, line spacing, alignment, margins, pages (`j` `k` choose, `h` `l` change; macOS also `⌘,`) |
| `+` `−` `0` | text size, the default size |
| `t` `T` | theme |
| `a` | read aloud, pause, go on; after turning away, back to the sentence being read |
| `,` `.` | the previous / next sentence |
| `<` `>` | slower / faster |
| `A` (or `Esc`) | stop reading aloud |
| `f` `F11` (macOS: `⌃⌘F`) | full screen |
| `?` | the keys (`Esc` closes) |
| `q` `Ctrl+W` (macOS: `⌘W`) | close |

A wheel step turns a page; one touchpad swipe turns one page; a click in the left or right third of the page turns it
(a click on a picture at least a third of the column wide or on a table opens it full window instead; a click in the
top right corner above the text sets or removes a bookmark); a drag selects text by words (in Slide a double click in
the middle third takes a word, a triple click the paragraph), a click on a highlight offers Delete and Copy;
in Scroll mode the wheel and touchpad scroll smoothly. A link to a short passage (a figure, a table, a paragraph)
opens it over the page, like a note. After the last page comes an end page that marks the book as finished.
Keys work in any keyboard layout. The interface is in English or Russian, as the system prefers (on Linux `LANGUAGE`, `LC_ALL`,
`LC_MESSAGES`, `LANG`; on macOS the preferred languages).

## Install on Linux

The files are on [the releases page](https://github.com/denisfl/forzac-desktop/releases/latest). Arch and Omarchy: the AUR packages `forzac` (builds from source) and `forzac-bin` (the
release build), in `packaging/aur/` and not in the AUR itself yet; Omarchy is checked in an Arch x86_64 container only, not on hardware. Raspberry Pi
OS 13 (arm64): `sudo apt install ./forzac-linux-arm64.deb`, made by `scripts/package-deb.sh` in Debian 13
(`ci/debian.Dockerfile`; the release workflow builds it). Forzac runs as one process: books opened while it runs open
in new windows of that process.

The release archives and the macOS app look for a newer release on GitHub at most once a day, when the library
opens, and offer it in one line on top of "Books"; on macOS a click installs it (Sparkle, from the release's EdDSA-signed disk
image) and restarts the app. Packages leave updates to their package manager: a build whose
`share/forzac` holds a file named `packaged` (the AUR packages and the `.deb` install it) never asks.

## Default reader on Linux

Outside GNOME and KDE (Hyprland, labwc, sway), `xdg-open` needs File::MimeInfo (`perl-file-mimeinfo`,
`libfile-mimeinfo-perl`) to type books by name; the packages depend on it and print this command after installing:

```bash
xdg-mime default app.truenrth.forzac.desktop application/epub+zip application/x-fictionbook+xml application/x-zip-compressed-fb2 application/x-fb3
```

## Licences

The code is licensed under the [Mozilla Public License 2.0](LICENSE). Bundled: PT Serif, Literata, Source Serif 4, PT Sans and STIX Two Math — SIL Open Font License 1.1 (`OFL.txt` in each `assets/fonts/` folder); Russian hyphenation patterns — LPPL 1.2 or later, English — free use
with the notice kept (`assets/hyph/*.lic.txt`). The runtime of the voice, PyTorch Lite with its libraries, is built in: BSD, MIT, Apache 2.0 and MPL 2.0
(`assets/pytorch/LICENSES.txt`). The voice "Xenia" by [Silero](https://silero.ai) is downloaded, not bundled: CC BY-NC-SA 4.0, for
non-commercial use. The macOS app embeds [Sparkle](https://sparkle-project.org) — MIT
(`Contents/Resources/licenses/Sparkle-LICENSE`).
