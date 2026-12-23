// Forzac for macOS: an AppKit shell over forzac-core.
//
// One window per book; books open from Finder ("Open With", double-click, the Dock icon), `⌘O`, the library or the
// command line, from the Books folder (~/Books, ~/Книги): a book from elsewhere is copied there first (`books-folder`).
// Started without a book, the library shows (`Library.swift`). Positions, the library's books and settings
// are remembered in ~/Library/Application Support/Forzac/state (`--state PATH`: another file), cover thumbnails in
// ~/Library/Caches/Forzac/covers.
//
// Spike flags: --measure (time to the first presented page), --turns N (N animated page turns, then the frame intervals
// inside the animations, as the GTK shell prints them), --png out.png (first page), --chapter N, --page N (the
// page of the chapter --png saves), --panel settings|contents|bookmarks|highlights|help|note:ID|image:ID|table:CHAPTER.BLOCK and --theme N, --size WxH (with
// --png: the whole window with that panel or view open, in that theme; --keys "ll+\t\r" then sends those keys to it
// first, 0.3 s apart: letters, digits, + - =, \t Tab, \r Return, \e Esc, an upper-case letter with Shift; --mouse
// "down X Y; drag X Y; up X Y; move X Y; click X Y N" then sends those mouse events to the page, 0.15 s apart, at
// points of the page, y down), --scroll (in "Scroll"), --menus (prints the menus' titles and quits); with any of them the reading
// state is neither read nor written, unless --state names one. --library shows the library from the state (with
// --png: saves it once its covers have arrived, after --keys, and quits; when a key opened the stats, saves them
// instead, and --picture out.png their picture).

import AppKit

let processStart = Date()

/// `\t`, `\r` and `\e` in a `--keys` value as Tab, Return and Esc.
func unescape(_ s: String) -> String {
    s.replacingOccurrences(of: "\\t", with: "\t").replacingOccurrences(of: "\\r", with: "\r").replacingOccurrences(of: "\\e", with: "\u{1b}")
}

/// Whether macOS shows a dark appearance.
func systemIsDark() -> Bool { NSApp.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua }

/// A book's window: the page, its panels and the help.
final class Reader: NSObject, NSWindowDelegate {
    let window: NSWindow
    let view: PageView
    let path: String
    private let container = NSView()
    private let help = HelpView()
    private var settingsSheet: SettingsSheet?
    private var contents: ContentsPanel?
    private var search: SearchPanel?
    private weak var note: NoteSheet?
    /// The image or table view over the page, while it is open.
    private weak var viewer: Viewer?
    private let state: OpaquePointer?
    private var saveTimer: Timer?
    /// The reading menu, made when it first opens.
    private var menu: ReaderMenu?
    /// The toolbar over the page's top margin that comes with the pointer (`macos-reading-bar`).
    private var bar: ReadingBar!
    private var barMonitor: Any?
    /// The voice that reads the book (`read-aloud`), −1 none; the book being read aloud and its player.
    private var voice: Int32 = -1
    private var aloud: ReadAloud?
    private var aloudBar: ReadAloudBar?
    /// The page follows the voice; not while the reader is elsewhere in the book ("Back to reading").
    private var following = true
    /// The sentence read last: reading starts there again when it is on the page. At first, where the book opened.
    private var lastRead: ForzacLocator?
    var onClose: ((Reader) -> Void)?
    /// "Back to library" in the menu, after the window closed: the library shows.
    var onLibrary: (() -> Void)?

    /// Why the last `init` failed: the core's reason (`forzac_open`), 0 when it did not.
    static var openError: UInt32 = 0
    /// `openError`: not a failure, a book of picture pages.
    static let pictureBook: UInt32 = 100
    /// Keeps the display awake while reading; ended 10 minutes after the last input or when the window resigns.
    private var activity: NSObjectProtocol?
    private var awakeTimer: Timer?
    private var inputMonitor: Any?

    init?(path: String, state: OpaquePointer?, chapter: UInt32? = nil) {
        Reader.openError = 0
        guard let doc = forzac_open(path, &Reader.openError) else { return nil }
        // Its window is another's: `AppDelegate.open` goes there.
        if forzac_pictures(doc) > 0 {
            forzac_close(doc)
            Reader.openError = Reader.pictureBook
            return nil
        }
        self.path = path
        self.state = state
        var at = ForzacLocator(chapter: min(chapter ?? 0, max(forzac_chapter_count(doc), 1) - 1), block: 0, offset: 0)
        if let state, chapter == nil { _ = forzac_state_position(state, doc, &at) }
        // Measurements use the defaults in Light.
        var settings = forzac_state_settings(state)
        if state == nil {
            let args = CommandLine.arguments
            settings.theme = args.firstIndex(of: "--theme").flatMap { Int32(args[$0 + 1]) } ?? 0
            settings.turning = args.contains("--scroll") ? 1 : 0
        }
        view = PageView(doc: doc, at: at, settings: settings, systemDark: systemIsDark())
        let title = String(cString: forzac_title(doc))
        // `--size WxH` for measurements: another window size.
        let size = CommandLine.arguments.firstIndex(of: "--size").flatMap { i in
            CommandLine.arguments.dropFirst(i + 1).first?.split(separator: "x").compactMap { Double($0) }
        }.flatMap { $0.count == 2 && state == nil ? NSSize(width: $0[0], height: $0[1]) : nil } ?? NSSize(width: 760, height: 980)
        // The content under the title bar from the start (the reading bar's toolbar is over the page): added later, it
        // resized the page and typeset its chapter once more, at a size thrown away.
        let titled: NSWindow.StyleMask = [.titled, .closable, .miniaturizable, .resizable]
        window = NSWindow(contentRect: NSWindow.frameRect(forContentRect: NSRect(origin: .zero, size: size), styleMask: titled),
                          styleMask: titled.union(.fullSizeContentView), backing: .buffered, defer: false)
        super.init()
        window.title = title.isEmpty ? tr("Forzac") : title
        window.representedURL = URL(fileURLWithPath: path)
        window.tabbingMode = .disallowed
        window.isReleasedWhenClosed = false
        place()
        container.wantsLayer = true
        window.contentView = container
        window.delegate = self
        view.frame = container.bounds
        view.autoresizingMask = [.width, .height]
        container.addSubview(view)
        help.frame = container.bounds
        container.addSubview(help)
        view.onCommand = { [weak self] in self?.run($0) }
        lastRead = at
        if forzac_can_read_aloud(), let book = forzac_book(doc) {
            voice = forzac_voice_of(book)
            forzac_book_release(book)
        }
        bar = ReadingBar(window: window, page: view, in: container, aloud: voice >= 0)
        bar.canShow = { [weak self] in self.map { !$0.panelOpen && $0.viewer == nil } ?? false }
        bar.onCommand = { [weak self] in self?.run($0) }
        bar.onBack = { [weak self] in self?.backToLibrary() }
        // A key, or a click on the page, hides the bar at once (the menu's Return then holds it again).
        barMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown]) { [weak self] e in
            if let self, e.window === self.window, e.type == .keyDown || !self.bar.overBar(e.locationInWindow) { self.bar.hide() }
            return e
        }
        if let state {
            forzac_state_load_bookmarks(state, doc)
            forzac_state_load_quotes(state, doc)
        }
        view.reloadBookmarks()
        view.reloadHighlights(redraw: true)
        view.onHighlights = { [weak self] in
            guard let self, let state = self.state else { return }
            if !forzac_state_save_quotes(state, self.view.doc) { fputs("cannot save the reading state\n", stderr) }
        }
        view.onBookmarks = { [weak self] in
            self?.bar.updateBookmark()
            guard let self, let state = self.state else { return }
            if !forzac_state_save_bookmarks(state, self.view.doc) { fputs("cannot save the reading state\n", stderr) }
            self.view.reloadBookmarks() // with what a sync brought meanwhile
        }
        view.panelOpen = { [weak self] in self?.panelOpen ?? false }
        view.menuOpen = { [weak self] in self?.menu?.isOpen ?? false }
        view.menuKey = { [weak self] e in self?.menu?.key(e) ?? false }
        view.onMoved = { [weak self] in
            guard let self else { return }
            self.logEvent(self.view.jumped ? 2 : 1)
            self.bar.updateBookmark()
            self.aloudMoved()
            self.savePositionSoon()
        }
        view.onEndPage = { [weak self] in
            guard let self, let state = self.state else { return }
            forzac_state_end_lines(state, self.view.doc, zoneOffset())
        }
        view.onSettings = { [weak self] in
            guard let self else { return }
            if let state = self.state { _ = withUnsafePointer(to: self.view.settings) { forzac_state_save_settings(state, $0) } }
            self.window.appearance = NSAppearance(named: themes[self.view.theme].paper < 0x808080 ? .darkAqua : .aqua)
            self.window.backgroundColor = nsColor(themes[self.view.theme].paper)
            self.viewer?.recolour()
            self.aloudBar?.recolour(self.view.palette)
        }
        window.appearance = NSAppearance(named: view.palette.paper < 0x808080 ? .darkAqua : .aqua)
        // The first frame is the theme's paper, never a white window (`library-sections`).
        window.backgroundColor = nsColor(view.palette.paper)
        savePosition() // an opened book is in the library, even if it is closed without turning a page
        if let state { _ = forzac_state_log(state, doc, false, true) } // its first opening (`reading-log`)
        NSDocumentController.shared.noteNewRecentDocumentURL(URL(fileURLWithPath: path))
        if state != nil { cacheCover(doc) }
        if state != nil {
            inputMonitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .leftMouseDown, .scrollWheel, .swipe]) { [weak self] e in
                if let self, e.window === self.window {
                    self.touch()
                    self.logEvent(0)
                }
                return e
            }
        }
    }

    /// Reading: the display stays awake for 10 minutes after this, while the window is in front.
    func touch() {
        guard window.isKeyWindow else { return }
        if activity == nil {
            activity = ProcessInfo.processInfo.beginActivity(options: [.idleDisplaySleepDisabled], reason: tr("Reading a book"))
        }
        awakeTimer?.invalidate()
        awakeTimer = Timer.scheduledTimer(withTimeInterval: 10 * 60, repeats: false) { [weak self] _ in self?.sleepAllowed() }
    }

    private func sleepAllowed() {
        awakeTimer?.invalidate()
        awakeTimer = nil
        if let activity { ProcessInfo.processInfo.endActivity(activity) }
        activity = nil
    }

    func windowDidBecomeKey(_ notification: Notification) {
        if state != nil { touch() }
        logEvent(0)
    }

    func windowDidResignKey(_ notification: Notification) {
        sleepAllowed()
        leave()
    }

    /// Counts a reader's event for the reading log (`reading-log`): 0 a key, click or scroll, 1 a move, 2 a jump, 3
    /// leaving.
    private func logEvent(_ kind: UInt32) {
        if state != nil { forzac_reading_event(view.doc, kind, view.locator, zoneOffset()) }
    }

    /// The window is left (another window, app or quitting): its reading goes into the log now.
    func leave() {
        guard let state else { return }
        logEvent(3)
        if !forzac_state_log(state, view.doc, true, false) { fputs("cannot write the reading log\n", stderr) }
    }

    func windowDidEndLiveResize(_ notification: Notification) { saveFrame() }
    func windowDidMove(_ notification: Notification) { saveFrame() }

    /// Book windows open where and as large as the last one was left (measurement runs: centred, their own size).
    private static let frameName = "Book"

    private func saveFrame() {
        if state != nil { window.saveFrame(usingName: Reader.frameName) }
    }

    /// The window's frame, final before the page is laid out in it: a size that changed later (the screen too small
    /// for it, a remembered frame) typeset the chapter once more.
    private func place() {
        let remembered = state != nil && window.setFrameUsingName(Reader.frameName)
        window.setFrame(window.constrainFrameRect(window.frame, to: window.screen ?? NSScreen.main), display: false)
        if !remembered {
            window.center()
        } else if let other = NSApp.windows.first(where: { $0 !== window && $0.isVisible && $0.delegate is Reader && $0.frame.origin == window.frame.origin }) {
            // Another book is open there: the new window steps down and right from it.
            window.setFrameTopLeftPoint(window.cascadeTopLeft(from: CGPoint(x: other.frame.minX, y: other.frame.maxY)))
        }
    }

    func show() {
        window.makeKeyAndOrderFront(nil)
        window.makeFirstResponder(view)
    }

    /// What the library's book menu asks of the window.
    func opened(_ then: OpenedBook) {
        switch then {
        case .place: break
        case .start:
            // A window opened just now is there already.
            let at = view.locator
            if (at.chapter, at.block, at.offset) != (0, 0, 0) { view.go(to: ForzacLocator(chapter: 0, block: 0, offset: 0)) }
        case .highlights:
            closePanels()
            run(.highlights)
        }
    }

    func run(_ command: Command) {
        if case .menu = command {} else { bar.hide() }
        switch command {
        case .settings:
            if settingsSheet == nil {
                let sheet = SettingsSheet(view: view)
                sheet.pin(in: container)
                sheet.isHidden = true
                settingsSheet = sheet
            }
            if let sheet = settingsSheet { toggle(sheet) { sheet.open() } }
        case .contents, .bookmarks, .highlights:
            let tab: ContentsTab = {
                switch command {
                case .bookmarks: return .bookmarks
                case .highlights: return .highlights
                default: return .contents
                }
            }()
            if contents == nil {
                let panel = ContentsPanel(view: view)
                container.addSubview(panel)
                let share = panel.widthAnchor.constraint(equalTo: container.widthAnchor, multiplier: 0.45)
                share.priority = NSLayoutConstraint.Priority(490) // below the window's own size: the panel never resizes it
                NSLayoutConstraint.activate([
                    panel.topAnchor.constraint(equalTo: container.topAnchor), panel.bottomAnchor.constraint(equalTo: container.bottomAnchor),
                    panel.trailingAnchor.constraint(equalTo: container.trailingAnchor), share,
                    panel.widthAnchor.constraint(greaterThanOrEqualToConstant: 280), panel.widthAnchor.constraint(lessThanOrEqualToConstant: 460),
                ])
                panel.isHidden = true
                contents = panel
            }
            guard let panel = contents else { return }
            // Open on another tab: that tab; else open or close, as `o` and `B` do.
            if !panel.isHidden && panel.tab != tab { panel.show(tab) } else { toggle(panel) { panel.open(tab) } }
        case .search:
            if search == nil {
                let panel = SearchPanel(view: view)
                container.addSubview(panel)
                let share = panel.widthAnchor.constraint(equalTo: container.widthAnchor, multiplier: 0.45)
                share.priority = NSLayoutConstraint.Priority(490) // below the window's own size: the panel never resizes it
                NSLayoutConstraint.activate([
                    panel.topAnchor.constraint(equalTo: container.topAnchor), panel.bottomAnchor.constraint(equalTo: container.bottomAnchor),
                    panel.trailingAnchor.constraint(equalTo: container.trailingAnchor), share,
                    panel.widthAnchor.constraint(greaterThanOrEqualToConstant: 280), panel.widthAnchor.constraint(lessThanOrEqualToConstant: 460),
                ])
                panel.isHidden = true
                search = panel
            }
            if let panel = search { toggle(panel) { panel.open() } }
        case .note(let id), .preview(let id):
            closePanels()
            var preview = false
            if case .preview = command { preview = true }
            guard let sheet = NoteSheet(view: view, id: id, preview: preview, windowSize: container.bounds.size) else { return }
            sheet.back = viewer
            sheet.pin(in: container)
            note = sheet
            window.makeFirstResponder(sheet)
        case .image(let id):
            openViewer(.image(id))
        case .table(let at):
            openViewer(.table(at))
        case .help:
            if help.isOpen { help.hide() } else { help.show(in: container, palette: view.palette) }
        case .closePanels:
            closePanels()
            window.makeFirstResponder(view)
        case .stats:
            (NSApp.delegate as? AppDelegate)?.openStats()
        case .menu:
            closePanels()
            if menu == nil {
                let m = ReaderMenu(view: view, in: container, below: help)
                m.onOpen = { [weak self] in
                    self?.bar.hold()
                    self?.aloudBar?.raise(ReaderMenu.bottomHeight)
                }
                m.onClose = { [weak self] in
                    self?.bar.release()
                    self?.aloudBar?.raise(0)
                }
                m.onSettings = { [weak self] in self?.run(.settings) }
                menu = m
            }
            menu?.open()
            window.makeFirstResponder(view)
        case .aloud(let key):
            aloudKey(key)
        }
    }

    // MARK: Reading aloud

    private func aloudKey(_ key: AloudKey) {
        guard let aloud else {
            if key == .toggle, voice >= 0 { startAloud() }
            return
        }
        switch key {
        case .toggle: following ? aloud.toggle() : backToReading()
        case .close: closeAloud()
        case .previous: aloud.skip(false)
        case .next: aloud.skip(true)
        case .slower: aloud.changeRate(-1)
        case .faster: aloud.changeRate(1)
        }
    }

    /// From the first sentence that begins on the page, or the one read last when it is there.
    private func startAloud() {
        // The end page has no text: nothing is left to read.
        guard let (from, to) = view.shownRange(), let book = forzac_book(view.doc) else { return }
        let a = ReadAloud(book: book, voice: UInt32(voice), from: from, to: to, resume: lastRead, rate: state.map { forzac_state_aloud_rate($0) } ?? 1)
        a.title = String(cString: forzac_title(view.doc))
        a.authors = String(cString: forzac_authors(view.doc))
        a.cover = NSImage(contentsOf: thumbnailURL(String(cString: forzac_book_id(view.doc))))
        let player = ReadAloudBar(aloud: a, palette: view.palette, in: container, above: view)
        player.onClose = { [weak self] in self?.closeAloud() }
        player.onBack = { [weak self] in self?.backToReading() }
        a.onClose = { [weak self] in self?.closeAloud() }
        a.onSentence = { [weak self] in self?.sentenceRead() }
        a.onChange = { [weak self] in self?.aloudChanged() }
        (aloud, aloudBar, following) = (a, player, true)
        if menu?.isOpen == true { player.raise(ReaderMenu.bottomHeight) }
        a.start()
    }

    func closeAloud() {
        guard let a = aloud else { return }
        savePosition() // the sentence's, before the page's counts again
        a.close()
        aloudBar?.remove()
        (aloud, aloudBar, following) = (nil, nil, true)
        view.speaking = nil
    }

    /// The voice came to another sentence: its highlight, the page after it while the page follows; the reader back
    /// where it is read is followed again.
    private func sentenceRead() {
        guard let a = aloud, let s = a.sentence else { return }
        lastRead = s.start
        a.chapter = String(cString: forzac_section(view.doc, s.start))
        view.speaking = s
        if following { view.follow(s, foot: aloudBar?.foot ?? 0) }
        aloudMoved()
        savePositionSoon()
    }

    /// The page moved, by the reader or after the voice.
    private func aloudMoved() {
        guard let s = aloud?.sentence, view.speaking != nil else { return }
        // A column still moving to the sentence follows it.
        following = view.sees(s) || (following && view.moving)
        if following { view.hold(s.start) }
        aloudBar?.showBack(!following)
    }

    private func backToReading() {
        guard let s = aloud?.sentence else { return }
        following = true
        view.follow(s, foot: aloudBar?.foot ?? 0)
        aloudMoved()
    }

    private func aloudChanged() {
        guard let a = aloud else { return }
        if let state, forzac_state_aloud_rate(state) != a.rate, !forzac_state_set_aloud_rate(state, a.rate) { fputs("cannot save the reading state\n", stderr) }
        aloudBar?.update()
    }

    /// "Back to library": the window closes (saving the position) and the library shows.
    private func backToLibrary() {
        let library = onLibrary
        window.performClose(nil)
        library?()
    }

    /// Shows an image or a table over the page, filling the window.
    private func openViewer(_ subject: Viewer.Subject) {
        closePanels()
        guard viewer == nil, let v = Viewer(page: view, subject: subject) else { return }
        v.frame = container.bounds
        v.autoresizingMask = [.width, .height]
        container.addSubview(v, positioned: .below, relativeTo: help)
        viewer = v
        window.makeFirstResponder(v)
        v.show()
    }

    /// Shows `panel` (closing the others), or closes it when it is open: `s`, `o` and `/` open and close their panels.
    private func toggle(_ panel: NSView, open: () -> Void) {
        let wasOpen = !panel.isHidden
        closePanels()
        if wasOpen { window.makeFirstResponder(view) } else { open() }
    }

    /// Whether a panel or the help is over the page: a click on the page then closes it.
    var panelOpen: Bool {
        [settingsSheet, contents, search].contains { $0?.isHidden == false } || note?.superview != nil || help.isOpen
    }

    private func closePanels() {
        menu?.close()
        help.hide()
        settingsSheet?.isHidden = true
        contents?.isHidden = true
        search?.isHidden = true
        note?.removeFromSuperview()
    }

    /// A key press as the keyboard would send it to what has the keys (`--keys`).
    func send(_ key: Character) {
        let codes: [Character: UInt16] = ["\t": 0x30, "\r": 0x24, "\u{1b}": 0x35, ",": 0x2B, "<": 0x2B, ".": 0x2F, ">": 0x2F]
        let text = String(key).lowercased()
        let shift = key.isUppercase || key == "<" || key == ">"
        guard let e = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: shift ? .shift : [], timestamp: 0, windowNumber: window.windowNumber,
                                       context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false, keyCode: codes[key] ?? 0xFFFF)
        else { return }
        // Through the app (its key monitors) when the window is key; else (a run in the background) to the window.
        if window.isKeyWindow { NSApp.sendEvent(e) } else { window.sendEvent(e) }
    }

    /// A mouse event at `(x, y)` of the page (y down) as the mouse would send it (`--mouse`): `down`, `drag`, `up`,
    /// `move` (the pointer moved, no button; outside the window it does nothing), or `click` (a press and a release,
    /// the `n`th click in a row).
    func mouse(_ kind: String, _ x: CGFloat, _ y: CGFloat, _ n: Int = 1) {
        let at = view.convert(CGPoint(x: x, y: view.bounds.height - y), to: nil)
        let types: [NSEvent.EventType] = kind == "down" ? [.leftMouseDown] : kind == "drag" ? [.leftMouseDragged] : kind == "up" ? [.leftMouseUp]
            : kind == "move" ? [.mouseMoved] : [.leftMouseDown, .leftMouseUp]
        for type in types {
            guard let e = NSEvent.mouseEvent(with: type, location: at, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
                                             context: nil, eventNumber: 0, clickCount: n, pressure: type == .leftMouseUp ? 0 : 1) else { continue }
            // The system sends a move to the pointer's tracking area, not through the window: as it would.
            if type == .mouseMoved {
                if view.bounds.contains(view.convert(at, from: nil)) { bar.mouseMoved(with: e) }
                continue
            }
            NSApp.sendEvent(e)
        }
    }

    /// The whole window as drawn, panels included (`--panel`).
    func savePNG(_ path: String) {
        guard let layer = container.layer ?? view.layer?.superlayer,
              let image = bitmap(container.bounds.size, scale: window.backingScaleFactor, background: nil, { layer.render(in: $0) }),
              let dest = CGImageDestinationCreateWithURL(URL(fileURLWithPath: path) as CFURL, "public.png" as CFString, 1, nil) else { return }
        CGImageDestinationAddImage(dest, image, nil)
        CGImageDestinationFinalize(dest)
        print("saved \(path)")
    }

    /// Takes the bookmarks and highlights from the state again (a sync may have changed them); the pages are drawn again
    /// only when the highlights changed.
    func reloadMarks() {
        guard let state else { return }
        forzac_state_load_bookmarks(state, view.doc)
        forzac_state_load_quotes(state, view.doc)
        let before = view.highlights
        view.reloadBookmarks()
        view.reloadHighlights()
        if view.highlights != before { view.reloadHighlights(redraw: true) }
        bar.updateBookmark()
    }

    /// Saves the place now if a move is waiting to be saved: an unmoved book keeps the time it was last read (`sync`).
    func savePendingPosition() {
        if saveTimer != nil { savePosition() }
    }

    private func savePositionSoon() {
        saveTimer?.invalidate()
        saveTimer = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in self?.savePosition() }
    }

    /// The place read, or the sentence the voice reads.
    func savePosition() {
        saveTimer?.invalidate()
        saveTimer = nil
        guard let state else { return }
        let spoken = aloud?.sentence?.start
        if !forzac_state_save_position(state, view.doc, spoken ?? view.locator, spoken == nil && view.finished) { fputs("cannot save the reading state\n", stderr) }
        _ = forzac_state_log(state, view.doc, false, false) // at most once a minute
    }

    func windowWillClose(_ notification: Notification) {
        saveFrame()
        if aloud != nil { closeAloud() } else { savePosition() }
        leave()
        sleepAllowed()
        if let inputMonitor { NSEvent.removeMonitor(inputMonitor) }
        if let barMonitor { NSEvent.removeMonitor(barMonitor) }
        onClose?(self)
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate, NSMenuDelegate {
    let args = CommandLine.arguments
    /// The reading state; nil for measurement runs, which neither read nor write it.
    var state: OpaquePointer?
    /// The same file for the background queue that copies books in and reads the Books folder; the main handle
    /// reloads after it.
    private var worker: OpaquePointer?
    private let importQueue = DispatchQueue(label: "forzac.import", qos: .userInitiated)
    /// Files being copied in: opening one again meanwhile does nothing.
    private var importing: Set<String> = []
    private var showingLibrary = false
    var readers: [Reader] = []
    var paged: [PagedReader] = []
    /// No book or PDF window is open.
    private var nothingOpen: Bool { readers.isEmpty && paged.isEmpty }
    var library: LibraryWindow?
    private var settings: SettingsWindow?
    private var checkingUpdate = false
    private var appearance: NSKeyValueObservation?

    func value(after flag: String) -> String? {
        guard let i = args.firstIndex(of: flag), i + 1 < args.count else { return nil }
        return args[i + 1]
    }

    var measuring: Bool { ["--measure", "--turns", "--png", "--chapter", "--page", "--panel", "--scroll", "--menus"].contains { args.contains($0) } }

    func applicationWillFinishLaunching(_ note: Notification) {
        if !measuring || args.contains("--library") || args.contains("--state") {
            let support = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            let path = value(after: "--state") ?? support.appendingPathComponent("Forzac/state").path
            state = forzac_state_open(path)
            VoiceRoom.folder = URL(fileURLWithPath: path).deletingLastPathComponent().appendingPathComponent("voices").path
            worker = forzac_state_open(path)
            // The reader's choice of language first (`settings`), before any window or menu asks for a string.
            forzac_choose_language(state, Locale.preferredLanguages.joined(separator: ","))
            forzac_set_device_name(computerName())
        }
        buildMenu()
    }

    func applicationDidFinishLaunching(_ note: Notification) {
        matchShortcutsInAnyLayout()
        // `--menus`: the menus' titles, to check the interface language, then quit.
        if args.contains("--menus") {
            for top in NSApp.mainMenu?.items ?? [] {
                print("\(top.submenu?.title ?? ""): " + (top.submenu?.items.map { $0.isSeparatorItem ? "|" : $0.title } ?? []).joined(separator: ", "))
            }
            exit(0)
        }
        let png = value(after: "--png")
        // Values of the flags that take one are not books.
        let values = Set(["--png", "--turns", "--chapter", "--page", "--panel", "--theme", "--keys", "--mouse", "--state", "--size", "--picture", "--query", "--click", "-AppleLanguages"].compactMap { value(after: $0) })
        if let path = args.dropFirst().first(where: { !$0.hasPrefix("-") && !values.contains($0) && UInt32($0) == nil }) {
            if measuring, forzac_path_is_pdf(path) || isPictureBook(path) {
                let opening = Date()
                guard let reader = openPaged(path, page: value(after: "--page").flatMap { Int($0) }) else {
                    fputs("\(path): not a readable book\n", stderr)
                    exit(2)
                }
                reader.measure(png: png, keys: Array(value(after: "--keys").map(unescape) ?? ""), turns: value(after: "--turns").flatMap { Int($0) } ?? 0, opening: opening)
            } else if measuring {
                let opening = Date()
                guard let reader = open(path, chapter: value(after: "--chapter").flatMap { UInt32($0) }) else {
                    fputs("\(path): not a readable book\n", stderr)
                    exit(2)
                }
                if args.contains("--measure") || args.contains("--turns") || png != nil { measure(reader, png: png, opening: opening) }
            } else {
                openBook(path)
            }
        }
        appearance = NSApp.observe(\.effectiveAppearance) { [weak self] _, _ in
            let dark = systemIsDark()
            self?.readers.forEach { $0.view.setSystemDark(dark) }
            self?.paged.forEach { $0.systemAppearanceChanged() }
        }
        if args.contains("--library"), let state {
            showLibrary(state) { [weak self] library in
                if let png { self?.measureLibrary(library, png: png) }
            }
        }
        // Leaving the app gives this Mac's reading away, coming back takes the other devices' (`sync`).
        if !measuring {
            for name in [NSApplication.didResignActiveNotification, NSApplication.didBecomeActiveNotification] {
                NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in self?.sync() }
            }
        }
        // Books from Finder arrive through `application(_:open:)`; without any, the library.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.nothingOpen, self.importing.isEmpty, self.library == nil, let state = self.state else { return }
            self.showLibrary(state)
        }
        NSApp.activate(ignoringOtherApps: true)
    }

    func application(_ application: NSApplication, open urls: [URL]) {
        for url in urls { openBook(url.path) }
    }

    /// Opens the book at `path`, wherever it is: copied into the Books folder first, on the background queue
    /// (`books-folder`); then does `then` in its window. Measurement runs open the file where it is.
    func openBook(_ path: String, then: OpenedBook = .place) {
        guard worker != nil else { open(path); return }
        guard !importing.contains(path) else { return }
        importing.insert(path)
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            var error: UInt32 = 5
            var copy: String?
            // A PDF the shell's engine refuses is not copied in: only the shell can tell.
            let problem = forzac_path_is_pdf(path) ? pdfProblem(path) : 0
            if problem != 0 {
                error = problem
            } else if forzac_books_folder(worker, home) != nil, let p = forzac_import(worker, path, &error) { copy = String(cString: p) }
            DispatchQueue.main.async {
                guard let self else { return }
                self.importing.remove(path)
                if let state = self.state { forzac_state_reload(state) }
                if let copy { self.open(copy, then: then) } else { self.cannotOpen(path, error) }
            }
        }
    }

    /// Opens a PDF or a book of picture pages in a window of its own, or brings its open window forward.
    @discardableResult
    func openPaged(_ path: String, page: Int? = nil) -> PagedReader? {
        if let reader = paged.first(where: { $0.path == path }) {
            reader.window.makeKeyAndOrderFront(nil)
            return reader
        }
        guard let reader = PagedReader(path: path, state: state, page: page) else {
            cannotOpen(path, PagedReader.openError)
            return nil
        }
        reader.onClose = { [weak self] r in
            self?.paged.removeAll { $0 === r }
            if self?.nothingOpen == true, let state = self?.state { DispatchQueue.main.async { self?.showLibrary(state) } }
        }
        reader.onLibrary = { [weak self] in
            guard let self, !self.nothingOpen, let state = self.state else { return }
            self.showLibrary(state)
        }
        paged.append(reader)
        reader.show()
        library?.window.close()
        return reader
    }

    @discardableResult
    func open(_ path: String, chapter: UInt32? = nil, then: OpenedBook = .place) -> Reader? {
        if forzac_path_is_pdf(path) {
            let reader = openPaged(path)
            if then == .start { reader?.goToStart() }
            return nil
        }
        if let reader = readers.first(where: { $0.path == path }) {
            reader.window.makeKeyAndOrderFront(nil)
            reader.opened(then)
            return reader
        }
        guard let reader = Reader(path: path, state: state, chapter: chapter) else {
            if Reader.openError == Reader.pictureBook {
                let reader = openPaged(path)
                if then == .start { reader?.goToStart() }
                return nil
            }
            cannotOpen(path, Reader.openError)
            return nil
        }
        reader.onClose = { [weak self] r in
            self?.readers.removeAll { $0 === r }
            if self?.readers.isEmpty == true { VoiceRoom.shared.unload() }
            if self?.nothingOpen == true, let state = self?.state { DispatchQueue.main.async { self?.showLibrary(state) } }
        }
        reader.onLibrary = { [weak self] in
            // With no book left, `onClose` shows them.
            guard let self, !self.nothingOpen, let state = self.state else { return }
            self.showLibrary(state)
        }
        readers.append(reader)
        reader.show()
        reader.opened(then)
        library?.window.close()
        return reader
    }

    private func isPictureBook(_ path: String) -> Bool {
        guard let doc = forzac_open(path, nil) else { return false }
        defer { forzac_close(doc) }
        return forzac_pictures(doc) > 0
    }

    /// Says why `path` cannot be opened (`code` as `forzac_open` gives it); then, when no book is open, the library.
    private func cannotOpen(_ path: String, _ code: UInt32) {
        // In the Android app's words.
        let reason = [1: tr("unsupported format — FB2, FB3, EPUB, TXT, Markdown or PDF needed"), 2: tr("the book has no text"),
                      3: tr("the book is DRM-protected and can't be opened"), 4: tr("the file is damaged"), 5: tr("the file is unavailable"), 6: tr("the file is protected with a password")][code] ?? tr("the file is damaged")
        let message = fill(tr("Couldn't open “{name}”: {reason}"), ["name": URL(fileURLWithPath: path).lastPathComponent, "reason": reason])
        fputs(message + "\n", stderr)
        // Also for a book that arrives with the launch (Finder, the Dock): after it, so the alert has an app to show in.
        if !measuring {
            DispatchQueue.main.async { [weak self] in
                let alert = NSAlert()
                alert.messageText = message
                alert.runModal()
                if let self, self.nothingOpen, let state = self.state { self.showLibrary(state) }
            }
        }
    }

    /// The library, or the open one brought forward (then `shown` is not called). The Books folder is read first, on
    /// the background queue; the first time, it is made and the remembered books are copied in. Measurement runs read
    /// the folder only if it was made.
    func showLibrary(_ state: OpaquePointer, then shown: ((LibraryWindow) -> Void)? = nil) {
        if let library {
            library.window.makeKeyAndOrderFront(nil)
            return
        }
        guard !showingLibrary, worker != nil else { return }
        showingLibrary = true
        let (home, measuring) = (FileManager.default.homeDirectoryForCurrentUser.path, measuring)
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            let folder = measuring ? nil : forzac_books_folder(worker, home).map { String(cString: $0) }
            // The other devices' reading first (`sync`).
            let moved = folder != nil && forzac_sync(worker) ? Self.moved(worker) : []
            let books = LibraryBook.list(worker)
            DispatchQueue.main.async {
                guard let self, let state = self.state else { return }
                self.showingLibrary = false
                forzac_state_reload(state)
                if !self.readers.isEmpty { self.synced(moved) }
                let library = LibraryWindow(state: state, books: books, folder: folder, remembersFrame: !measuring) { [weak self] path, then in self?.openBook(path, then: then) }
                self.library = library
                library.onAddFolder = { [weak self] path in self?.importFolder(path) }
                library.onChangeFolder = { [weak self] path, move in self?.changeBooksFolder(to: path, moving: move) }
                library.onSendToKindle = { [weak self] path, title in self?.sendToKindle(path, title: title) }
                if !measuring { self.checkUpdate(state) }
                // Closing the library with no book open quits (the app stays after its last book window: the library follows).
                NotificationCenter.default.addObserver(forName: NSWindow.willCloseNotification, object: library.window, queue: .main) { [weak self] _ in
                    if self?.library === library { self?.library = nil }
                    if self?.nothingOpen == true { NSApp.terminate(nil) }
                }
                shown?(library)
            }
        }
    }

    /// The standard About panel with the author and the support line; the site in it links to the site's support section.
    @objc func showAbout(_ sender: Any?) {
        let centred = NSMutableParagraphStyle()
        centred.alignment = .center
        let text = tr("Made by Denis Fedosov-Ledovskikh") + "\n\n" + tr("There could be an ad here. There isn’t, and there won’t be, so Forzac runs on your thanks 😀")
        let credits = NSMutableAttributedString(string: text, attributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize),
                                                                           .foregroundColor: NSColor.labelColor, .paragraphStyle: centred])
        if let thanks = text.range(of: tr("your thanks")) {
            credits.addAttribute(.link, value: URL(string: "https://forzac.app/#support")!, range: NSRange(thanks, in: text))
        }
        if forzac_can_read_aloud() {
            credits.append(NSAttributedString(string: "\n\n", attributes: [.font: NSFont.systemFont(ofSize: NSFont.smallSystemFontSize)]))
            let voice = voiceCredit(0)
            voice.addAttributes([.foregroundColor: NSColor.labelColor, .paragraphStyle: centred], range: NSRange(location: 0, length: voice.length))
            credits.append(voice)
        }
        NSApp.orderFrontStandardAboutPanel(options: [.credits: credits])
        NSApp.activate(ignoringOtherApps: true)
    }

    /// File › Add a Folder… (`folder-import`).
    @objc func addFolder(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        if panel.runModal() == .OK, let url = panel.url { importFolder(url.path) }
    }

    /// Adds the books of the folder at `path` to the Books folder on the background queue (`forzac_import_folder`),
    /// the library counting; then the library shows them, with a message when something was not added. The queue is
    /// serial, so a second folder waits for the first.
    func importFolder(_ path: String) {
        guard let state, !measuring else { return }
        guard let library else {
            showLibrary(state) { [weak self] _ in self?.importFolder(path) }
            return
        }
        library.addingStarted()
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        importQueue.async { [weak self, weak library] in
            guard let worker = self?.worker else { return }
            _ = forzac_books_folder(worker, home)
            let progress = AddingProgress { done, found in DispatchQueue.main.async { library?.addingProgress(done: done, found: found) } }
            let added = withExtendedLifetime(progress) {
                forzac_import_folder(worker, path, { ctx, done, found in
                    Unmanaged<AddingProgress>.fromOpaque(ctx!).takeUnretainedValue().report(Int(done), Int(found))
                }, Unmanaged.passUnretained(progress).toOpaque())
            }
            let message = forzac_added_message(worker, added, URL(fileURLWithPath: path).lastPathComponent).map { String(cString: $0) }
            let books = LibraryBook.list(worker)
            DispatchQueue.main.async {
                if let state = self?.state { forzac_state_reload(state) }
                guard let library else { return }
                library.addingEnded(books: books)
                if let message {
                    let alert = NSAlert()
                    alert.messageText = message
                    alert.beginSheetModal(for: library.window)
                }
            }
        }
    }

    /// File › Change the Books folder… (`books-folder-setting`): the library asks for the folder and what to do.
    @objc func changeBooksFolder(_ sender: Any?) {
        guard let state else { return }
        if let library { library.chooseBooksFolder() } else { showLibrary(state) { $0.chooseBooksFolder() } }
    }

    /// Makes `path` the Books folder on the background queue, moving the books when `moving`; the library then shows the
    /// new folder's books, with a message when some could not be moved or the folder cannot be used.
    func changeBooksFolder(to path: String, moving: Bool) {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            _ = forzac_books_folder(worker, home)
            var text: UnsafePointer<CChar>?
            let changed = forzac_change_books_folder(worker, path, moving, &text)
            let message = changed ? text.map { String(cString: $0) }
                : fill(tr("Couldn't open “{name}”: {reason}"), ["name": URL(fileURLWithPath: path).lastPathComponent, "reason": tr("the file is unavailable")])
            let folder = forzac_books_folder(worker, home).map { String(cString: $0) }
            let books = LibraryBook.list(worker)
            DispatchQueue.main.async {
                guard let self else { return }
                if let state = self.state { forzac_state_reload(state) }
                self.readSyncStatus()
                guard let library = self.library else { return }
                if changed { library.folderChanged(folder, books: books) }
                if let message {
                    let alert = NSAlert()
                    alert.messageText = message
                    alert.beginSheetModal(for: library.window)
                }
            }
        }
    }

    /// "Send to Kindle" (`send-to-kindle`) on the background queue, then the message in the library.
    func sendToKindle(_ path: String, title: String) {
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            let message = String(cString: forzac_send_to_kindle(worker, path, title))
            DispatchQueue.main.async {
                guard let library = self?.library else { return }
                let alert = NSAlert()
                alert.messageText = message
                alert.beginSheetModal(for: library.window)
            }
        }
    }

    /// File › Show the Books folder: opens it in Finder (made first when missing).
    @objc func showBooksFolder(_ sender: Any?) {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            let folder = forzac_books_folder(worker, home).map { String(cString: $0) }
            DispatchQueue.main.async {
                if let folder { NSWorkspace.shared.open(URL(fileURLWithPath: folder, isDirectory: true)) }
            }
        }
    }

    /// Forzac › Check for Updates… (`update-check`): asks at once and answers in a dialog.
    @objc func checkForUpdates(_ sender: Any?) {
        guard let state else { return }
        checkUpdate(state, asked: true)
    }

    /// The dialog after a check the reader asked for: `asked` is `forzac_update_asked`'s answer, -1 for no answer.
    private func showChecked(_ asked: Int32) {
        let alert = NSAlert()
        switch asked {
        case 1:
            let version = state.flatMap { forzac_update_notice($0) }.map { String(cString: $0) } ?? ""
            alert.messageText = fill(tr("Version {version} is out."), ["version": version])
            alert.addButton(withTitle: Installer.shared.phase == .failed ? tr("Download") : tr("Install"))
            alert.addButton(withTitle: tr("Later"))
        case 0:
            alert.messageText = fill(tr("Forzac {version} is the latest version."), ["version": String(cString: forzac_update_version())])
        default:
            alert.messageText = tr("Couldn't check for updates")
            alert.informativeText = tr("GitHub didn't answer. Try again later.")
        }
        NSApp.activate(ignoringOtherApps: true)
        guard alert.runModal() == .alertFirstButtonReturn, asked == 1 else { return }
        if Installer.shared.phase == .failed {
            NSWorkspace.shared.open(URL(string: String(cString: forzac_update_page()))!)
        } else {
            Installer.shared.install()
        }
    }

    /// Asks GitHub for the latest release when a check is due (`update-check`), or at once when the reader `asked`, in the
    /// background, with nothing about the reader, the books or the app's version; the library's line follows the answer.
    private func checkUpdate(_ state: OpaquePointer, asked: Bool = false) {
        guard !checkingUpdate, asked || forzac_update_due(state), let url = URL(string: String(cString: forzac_update_releases())) else { return }
        checkingUpdate = true
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue("Forzac", forHTTPHeaderField: "User-Agent")
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
        let session = URLSession(configuration: .ephemeral)
        session.dataTask(with: request) { data, response, _ in
            let answer = (response as? HTTPURLResponse)?.statusCode == 200 ? data.flatMap { String(data: $0, encoding: .utf8) } : nil
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.checkingUpdate = false
                guard let state = self.state else { return }
                if asked {
                    let result = answer.map { forzac_update_asked(state, $0) } ?? -1
                    self.library?.showUpdate()
                    return self.showChecked(result)
                }
                if let answer, forzac_update_record(state, answer) { self.library?.showUpdate() }
            }
        }.resume()
        session.finishTasksAndInvalidate()
    }

    /// `--library --png`: once the covers have arrived, the `--keys` 0.3 s apart, then the window saved, then quit.
    func measureLibrary(_ library: LibraryWindow, png: String) {
        library.onSettled = { [weak self] in
            print(String(format: "library: %d books, covers loaded %.1f ms", library.bookCount, Date().timeIntervalSince(processStart) * 1000))
            let keys = Array(self?.value(after: "--keys").map(unescape) ?? "")
            for (i, key) in keys.enumerated() {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5 + 0.3 * Double(i)) {
                    library.send(key)
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8 + 0.3 * Double(keys.count)) {
                // When a key showed the stats (`--picture PATH`: also their picture).
                let shown = self?.library ?? library
                shown.savePNG(png)
                if shown.section == 1, let path = self?.value(after: "--picture"), let state = self?.state {
                    let start = Date()
                    if let data = statsPicture(state, year: shown.stats.model?.year ?? 0, month: shown.stats.model?.month ?? 0, palette: shown.palette) {
                        try? data.write(to: URL(fileURLWithPath: path))
                        print(String(format: "picture: %.1f ms", Date().timeIntervalSince(start) * 1000))
                    }
                }
                NSApp.terminate(nil)
            }
        }
    }

    /// `opening`: when the book was asked for; the budget (`performance`) counts from there, AppKit's launch aside.
    func measure(_ reader: Reader, png: String?, opening: Date) {
        let parsed = Date().timeIntervalSince(processStart)
        reader.view.onFirstFrame = { v in
            if self.args.contains("--measure") {
                print(String(format: "startup: parsed %.1f ms, first page presented %.1f ms, pages in chapter %d; opening to the first page %.1f ms",
                             parsed * 1000, Date().timeIntervalSince(processStart) * 1000, v.pageCount, Date().timeIntervalSince(opening) * 1000))
            }
            if let p = self.value(after: "--page").flatMap({ UInt32($0) }) { v.page = v.left(min(p, v.pageCount - 1)) }
            if let n = self.value(after: "--turns").flatMap({ Int($0) }), n > 0 { return self.turnPages(v, n) }
            guard let png, let panel = self.value(after: "--panel") ?? (self.args.contains("--scroll") ? "" : nil) else {
                if let png { v.savePNG(png) }
                return NSApp.terminate(nil)
            }
            v.show(animated: 0)
            if !panel.isEmpty { reader.run(self.command(panel)) }
            let keys = Array(self.value(after: "--keys").map(unescape) ?? "")
            for (i, key) in keys.enumerated() {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5 + 0.3 * Double(i)) { reader.send(key) }
            }
            let events = (self.value(after: "--mouse") ?? "").split(separator: ";").map { $0.split(separator: " ").map(String.init) }.filter { $0.count >= 3 }
            let start = 0.5 + 0.3 * Double(keys.count)
            for (i, e) in events.enumerated() {
                DispatchQueue.main.asyncAfter(deadline: .now() + start + 0.15 * Double(i)) {
                    reader.mouse(e[0], CGFloat(Double(e[1]) ?? 0), CGFloat(Double(e[2]) ?? 0), e.count > 3 ? Int(e[3]) ?? 1 : 1)
                }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8 + 0.3 * Double(keys.count) + 0.15 * Double(events.count)) {
                reader.savePNG(png)
                NSApp.terminate(nil)
            }
        }
    }

    /// `--turns N`: N turns forward 0.4 s apart, then the display's frame intervals inside the turns' animations.
    private func turnPages(_ v: PageView, _ n: Int) {
        let meter = TurnMeter(v)
        for i in 0..<n {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5 + 0.4 * Double(i)) {
                v.turn(1)
                meter.turned(v.scrolling ? 0.15 : 0.2)
            }
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.8 + 0.4 * Double(n)) {
            meter.report()
            NSApp.terminate(nil)
        }
    }

    /// The command a `--panel` value names.
    private func command(_ panel: String) -> Command {
        let arg = String(panel.drop { $0 != ":" }.dropFirst())
        switch panel {
        case "settings": return .settings
        case "menu": return .menu
        case "help": return .help
        case "contents": return .contents
        case "bookmarks": return .bookmarks
        case "highlights": return .highlights
        case _ where panel.hasPrefix("image:"): return .image(arg)
        case _ where panel.hasPrefix("table:"):
            let n = arg.split(separator: ".").compactMap { UInt32($0) }
            return .table(ForzacLocator(chapter: n.first ?? 0, block: n.last ?? 0, offset: 0))
        default: return .note(arg)
        }
    }

    /// Not on its own: after the last book the library shows, and closing it quits (`showLibrary`).
    func applicationShouldTerminateAfterLastWindowClosed(_ app: NSApplication) -> Bool { false }

    func applicationWillTerminate(_ notification: Notification) {
        readers.forEach {
            $0.savePosition()
            $0.closeAloud()
            $0.leave()
        }
        // The voice's thread ends before what it uses goes with the process.
        VoiceRoom.shared.unload()
        forzac_speakers_finish()
        paged.forEach {
            $0.savePosition()
            $0.leave()
        }
        if !measuring, let worker { importQueue.sync { _ = forzac_sync(worker) } }
    }

    /// Syncs with the other devices (`sync`) after saving the open books' unsaved moves; an open book whose place came
    /// from another device goes there, keeping the place left for going back. The settings window shows how it ended.
    func sync() {
        guard worker != nil else { return }
        readers.forEach { $0.savePendingPosition() }
        paged.forEach { $0.savePendingPosition() }
        let starts = readers.map { ($0, $0.view.locator) }
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            let moved = forzac_sync(worker) ? Self.moved(worker) : nil
            DispatchQueue.main.async {
                if let moved { self?.synced(moved, starts: starts) }
                self?.readSyncStatus()
            }
        }
    }

    /// The settings window (`settings`), or the open one brought forward.
    func openSettings() {
        guard let state else { return }
        if settings == nil {
            let settings = SettingsWindow(state: state)
            settings.onChangeFolder = { [weak self] in self?.changeBooksFolder(nil) }
            settings.onSyncNow = { [weak self] in self?.sync() }
            settings.onTheme = { [weak self] theme in self?.applyTheme(theme) }
            settings.onShowFolder = { [weak self] in self?.showBooksFolder(nil) }
            settings.onClose = { [weak self] in self?.settings = nil }
            self.settings = settings
        }
        settings?.show()
        readSyncStatus()
    }

    /// The reading stats (`reading-stats`): the library window brought forward (or opened) on "Reading stats".
    func openStats() {
        guard let state else { return }
        showLibrary(state) { $0.show(section: 1) }
        library?.show(section: 1)
    }

    /// The theme chosen in the settings (`settings`): saved as the reading theme, and every window repainted.
    func applyTheme(_ theme: Int32) {
        guard let state else { return }
        var s = forzac_state_settings(state)
        s.theme = theme
        _ = withUnsafePointer(to: s) { forzac_state_save_settings(state, $0) }
        for reader in readers {
            var rs = reader.view.settings
            rs.theme = theme
            reader.view.apply(rs)
        }
        library?.recolour(themes[Int(forzac_settings_theme(&s, systemIsDark()))])
    }

    /// The settings window's sync status, read on the background queue (the other devices' files may be slow to read).
    private func readSyncStatus() {
        guard settings != nil else { return }
        let offset = Int32(TimeZone.current.secondsFromGMT())
        importQueue.async { [weak self] in
            guard let worker = self?.worker else { return }
            let text = String(cString: forzac_sync_status(worker, offset))
            DispatchQueue.main.async { self?.settings?.update(text) }
        }
    }

    /// The books whose place the last sync on `worker` set.
    static func moved(_ worker: OpaquePointer) -> Set<String> {
        Set(String(cString: forzac_synced(worker)).split(separator: "\n").map(String.init))
    }

    /// After a sync: the state again and the open books' marks; an open book whose place came from another device goes
    /// there, unless it was moved since the sync began (`starts`).
    func synced(_ moved: Set<String>, starts: [(Reader, ForzacLocator)] = []) {
        guard let state else { return }
        forzac_state_reload(state)
        for reader in readers {
            reader.reloadMarks()
            guard moved.contains(String(cString: forzac_book_id(reader.view.doc))) else { continue }
            if let start = starts.first(where: { $0.0 === reader })?.1, start != reader.view.locator { continue }
            var at = reader.view.locator
            if forzac_state_position(state, reader.view.doc, &at), at != reader.view.locator { reader.view.go(to: at) }
        }
    }

    // MARK: Menus

    private var key: Reader? { readers.first { $0.window.isKeyWindow } ?? readers.first }

    @objc func openDocument(_ sender: Any?) {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.allowedContentTypes = []
        panel.allowsOtherFileTypes = true
        panel.canChooseDirectories = true
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            if (try? url.resourceValues(forKeys: [.isDirectoryKey]))?.isDirectory == true { importFolder(url.path) } else { openBook(url.path) }
        }
    }

    /// Forzac › Settings… (`⌘,`): the reader's "Aa" in a book window, else the settings window.
    @objc func showSettings(_ sender: Any?) {
        if let reader = readers.first(where: { $0.window.isKeyWindow }) { reader.run(.settings) } else { openSettings() }
    }
    @objc func showContents(_ sender: Any?) { (paged.first { $0.window.isKeyWindow })?.run(.contents) ?? key?.run(.contents) }
    @objc func showBookmarks(_ sender: Any?) { key?.run(.bookmarks) }
    @objc func showHighlights(_ sender: Any?) { key?.run(.highlights) }
    @objc func toggleBookmark(_ sender: Any?) { key?.view.toggleBookmark() }
    /// Edit › Find: the book's search in a book window, the library's search field in the library.
    @objc func find(_ sender: Any?) {
        if let library, library.window.isKeyWindow {
            library.beginSearch()
        } else if let pdf = paged.first(where: { $0.window.isKeyWindow }) {
            pdf.run(.search)
        } else {
            key?.run(.search)
        }
    }
    @objc func findNext(_ sender: Any?) { key?.view.nextMatch(1) }
    @objc func findPrevious(_ sender: Any?) { key?.view.nextMatch(-1) }
    @objc func toggleScroll(_ sender: Any?) { key?.view.step(6, 1) }
    @objc func nextTheme(_ sender: Any?) { key?.view.step(0, 1) }
    @objc func biggerText(_ sender: Any?) { key?.view.step(2, 1) }
    @objc func smallerText(_ sender: Any?) { key?.view.step(2, -1) }
    @objc func defaultText(_ sender: Any?) {
        guard let v = key?.view else { return }
        var s = v.settings
        s.size = forzac_settings_default().size
        v.apply(s)
    }
    @objc func nextChapter(_ sender: Any?) { key?.view.jumpChapter(1) }
    @objc func previousChapter(_ sender: Any?) { key?.view.jumpChapter(-1) }
    @objc func goBack(_ sender: Any?) { key?.view.goBack() }
    @objc func showHelp(_ sender: Any?) {
        if let library, library.window.isKeyWindow { library.showHelp() } else { key?.run(.help) }
    }
    /// View › Books and View › Reading stats (`library-sections`).
    @objc func showBooks(_ sender: Any?) {
        if let library { library.show(section: 0); library.window.makeKeyAndOrderFront(nil) } else if let state { showLibrary(state) }
    }
    @objc func showStats(_ sender: Any?) { openStats() }
    @objc func openRecent(_ sender: NSMenuItem) { if let path = sender.representedObject as? String { openBook(path) } }

    /// Open Recent: the reading state's recent books.
    func menuNeedsUpdate(_ menu: NSMenu) {
        menu.removeAllItems()
        guard let state else { return }
        var n: UInt32 = 0
        let list = forzac_state_recent(state, 15, &n)!
        for i in 0..<Int(n) {
            let title = String(cString: list[i].title)
            let path = String(cString: list[i].path)
            let item = NSMenuItem(title: title.isEmpty ? URL(fileURLWithPath: path).lastPathComponent : title, action: #selector(openRecent(_:)), keyEquivalent: "")
            item.representedObject = path
            item.target = self
            menu.addItem(item)
        }
    }

    private func buildMenu() {
        let main = NSMenu()
        func submenu(_ title: String, _ items: [NSMenuItem]) {
            let item = NSMenuItem()
            let menu = NSMenu(title: title)
            items.forEach { menu.addItem($0) }
            item.submenu = menu
            main.addItem(item)
        }
        func item(_ title: String, _ action: Selector, _ key: String = "", _ modifiers: NSEvent.ModifierFlags = .command, target: AnyObject? = nil) -> NSMenuItem {
            let i = NSMenuItem(title: title, action: action, keyEquivalent: key)
            i.keyEquivalentModifierMask = modifiers
            i.target = target ?? self
            return i
        }
        submenu(tr("Forzac"), [
            item(tr("About Forzac"), #selector(showAbout(_:))),
            item(tr("Check for Updates…"), #selector(checkForUpdates(_:))),
            .separator(),
            item(tr("Settings…"), #selector(showSettings(_:)), ","),
            .separator(),
            item(tr("Hide Forzac"), #selector(NSApplication.hide(_:)), "h", target: NSApp),
            item(tr("Quit Forzac"), #selector(NSApplication.terminate(_:)), "q", target: NSApp),
        ])
        let recentItem = NSMenuItem(title: tr("Open Recent"), action: nil, keyEquivalent: "")
        let recentMenu = NSMenu(title: tr("Open Recent"))
        recentMenu.delegate = self
        recentItem.submenu = recentMenu
        let close = NSMenuItem(title: tr("Close"), action: #selector(NSWindow.performClose(_:)), keyEquivalent: "w")
        submenu(tr("File"), [item(tr("Open…"), #selector(openDocument(_:)), "o"), item(tr("Add a Folder…"), #selector(addFolder(_:)), "o", [.command, .shift]),
                             recentItem, item(tr("Show the Books folder"), #selector(showBooksFolder(_:))),
                             item(tr("Change the Books folder…"), #selector(changeBooksFolder(_:))),
                             .separator(), close])
        let copy = NSMenuItem(title: tr("Copy"), action: #selector(NSText.copy(_:)), keyEquivalent: "c")
        submenu(tr("Edit"), [
            copy, .separator(),
            item(tr("Find…"), #selector(find(_:)), "f"), item(tr("Find Next"), #selector(findNext(_:)), "g"),
            item(tr("Find Previous"), #selector(findPrevious(_:)), "g", [.command, .shift]),
        ])
        let fullScreen = NSMenuItem(title: tr("Enter Full Screen"), action: #selector(NSWindow.toggleFullScreen(_:)), keyEquivalent: "f")
        fullScreen.keyEquivalentModifierMask = [.control, .command]
        submenu(tr("View"), [
            item(tr("Contents"), #selector(showContents(_:))), item(tr("Bookmarks"), #selector(showBookmarks(_:))), item(tr("Highlights"), #selector(showHighlights(_:))),
            item(tr("Pages or Scroll"), #selector(toggleScroll(_:))), item(tr("Next Theme"), #selector(nextTheme(_:))),
            .separator(),
            item(tr("Bigger Text"), #selector(biggerText(_:)), "+"), item(tr("Smaller Text"), #selector(smallerText(_:)), "-"), item(tr("Default Size"), #selector(defaultText(_:)), "0"),
            .separator(),
            item(tr("Books"), #selector(showBooks(_:)), "1"), item(tr("Reading stats"), #selector(showStats(_:)), "2"),
            .separator(), fullScreen,
        ])
        submenu(tr("Go"), [
            item(tr("Next Chapter"), #selector(nextChapter(_:))), item(tr("Previous Chapter"), #selector(previousChapter(_:))),
            item(tr("Back"), #selector(goBack(_:)), "["),
            .separator(),
            item(tr("Bookmark"), #selector(toggleBookmark(_:)), "d"),
        ])
        let window = NSMenuItem()
        let windowMenu = NSMenu(title: tr("Window"))
        windowMenu.addItem(withTitle: tr("Minimize"), action: #selector(NSWindow.performMiniaturize(_:)), keyEquivalent: "m")
        window.submenu = windowMenu
        main.addItem(window)
        NSApp.windowsMenu = windowMenu
        submenu(tr("Help"), [item(tr("Keys"), #selector(showHelp(_:)), "?")])
        NSApp.mainMenu = main
    }
}

/// View › Books and Reading stats are ticked by the section the library shows.
extension AppDelegate: NSMenuItemValidation {
    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(showBooks(_:)) || item.action == #selector(showStats(_:)) {
            let shown = library.map { $0.window.isKeyWindow ? $0.section : -1 } ?? -1
            item.state = (item.action == #selector(showBooks(_:)) ? 0 : 1) == shown ? .on : .off
        }
        return true
    }
}

// The interface language: the user's preferred languages, first that Forzac has.
forzac_set_language(Locale.preferredLanguages.joined(separator: ","))
forzac_set_fallback(fallback)
forzac_set_assets(assetsDir)
let app = NSApplication.shared
app.setActivationPolicy(.regular)
let delegate = AppDelegate()
app.delegate = delegate
app.run()

/// The progress callback's context for `forzac_import_folder`.
final class AddingProgress {
    let report: (Int, Int) -> Void
    init(_ report: @escaping (Int, Int) -> Void) { self.report = report }
}

/// The display's frames while page turns animate (`--turns`): a display link's timestamps from the moment a turn is
/// committed to the end of its 0.2 s animation (`PageView.show(animated:)`). A frame later than 1.5 refresh intervals
/// after the previous one missed at least one vsync. The animation itself runs in the render server; a late callback
/// here means the main thread was busy, which can only overcount.
final class TurnMeter: NSObject {
    private var link: CADisplayLink?
    private var turns: [[CFTimeInterval]] = []
    private var until: CFTimeInterval = 0
    private var refresh: CFTimeInterval = 0

    init(_ view: NSView) {
        super.init()
        let l = view.displayLink(target: self, selector: #selector(tick(_:)))
        l.add(to: .main, forMode: .common)
        link = l
    }

    /// A turn that moves for `seconds`: the frames after it, with nothing moving, are not counted.
    func turned(_ seconds: CFTimeInterval = 0.2) {
        turns.append([])
        until = CACurrentMediaTime() + seconds
    }

    @objc private func tick(_ l: CADisplayLink) {
        refresh = l.targetTimestamp - l.timestamp
        if !turns.isEmpty, l.timestamp <= until { turns[turns.count - 1].append(l.timestamp) }
    }

    func report() {
        link?.invalidate()
        let intervals = turns.flatMap { t in zip(t, t.dropFirst()).map { ($1 - $0) * 1000 } }.sorted()
        guard !intervals.isEmpty, refresh > 0 else { return print("turns: no animation frames recorded") }
        let budget = refresh * 1000
        let missed = intervals.filter { $0 > budget * 1.5 }.count
        let pct = { (p: Double) in intervals[Int(Double(intervals.count - 1) * p)] }
        print(String(format: "turns: refresh %.2f ms (%.0f Hz), %d frames, missed %d, interval p50 %.2f ms, p95 %.2f ms, max %.2f ms",
                     budget, 1000 / budget, intervals.count, missed, pct(0.5), pct(0.95), pct(1)))
    }
}
