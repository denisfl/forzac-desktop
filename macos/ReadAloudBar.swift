// The player at the page's foot while a book is read aloud (`read-aloud`), as the phone apps' in one row: speed, previous,
// play or pause, next, sleep timer, close. While there is no sound yet, a ring with a line beside it. After 4 s of
// reading without the pointer over it, it folds into a pill in the page number's place; the pointer or a click unfolds
// it. "Back to reading" stands over it while the reader is elsewhere in the book.

import AppKit
import QuartzCore

final class ReadAloudBar {
    private let aloud: ReadAloud
    private let card = Card(), pill = Card(), back: BarButton
    private let speed = BarButton(label("", interfaceFont(13, .medium), 0), tooltip: "\(tr("Speed")) (< >)")
    private let previous = BarButton(IconView(Icons.skipBack, size: 20), tooltip: "\(tr("Previous sentence")) (,)")
    private let toggle = BarButton(PlayIcon(size: 18), tooltip: "")
    private let next = BarButton(IconView(Icons.skipForward, size: 20), tooltip: "\(tr("Next sentence")) (.)")
    private let timer = BarButton(TimerFace(), tooltip: tr("Sleep timer"))
    private let close = BarButton(IconView(Icons.x, size: 18), tooltip: "\(tr("Stop reading aloud")) (A)")
    private let again = BarButton(label(tr("Try again"), interfaceFont(13, .medium), 0), tooltip: "")
    private let ring = LoadRing()
    private let message = label("", interfaceFont(13), 0)
    private let pillIcon = PlayIcon(size: 12), pillSpeed = label("", interfaceFont(13), 0)
    private var bottom: NSLayoutConstraint!
    private var palette: Palette
    private var folded = false
    private var folding: Timer?
    private var wasPlaying = false

    var onClose: (() -> Void)?
    var onBack: (() -> Void)?

    private static let height: CGFloat = 48, rest: CGFloat = 8

    /// How much of the window's foot the player takes ("Scroll" keeps the sentence above it).
    var foot: CGFloat { ReadAloudBar.height + 2 * ReadAloudBar.rest }

    init(aloud: ReadAloud, palette: Palette, in container: NSView, above page: NSView) {
        self.aloud = aloud
        self.palette = palette
        back = BarButton(label(tr("Back to reading"), interfaceFont(14), 0), tooltip: "\(tr("Back to reading")) (a)")
        for v in [back, pill, card] as [NSView] {
            v.translatesAutoresizingMaskIntoConstraints = false
            container.addSubview(v, positioned: .above, relativeTo: page)
            v.centerXAnchor.constraint(equalTo: container.centerXAnchor).isActive = true
        }
        let width = card.widthAnchor.constraint(equalToConstant: 420)
        width.priority = NSLayoutConstraint.Priority(490) // below the window's own size: the player never resizes it
        bottom = card.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -ReadAloudBar.rest)
        let text = back.child.intrinsicContentSize
        NSLayoutConstraint.activate([
            width, card.widthAnchor.constraint(lessThanOrEqualTo: container.widthAnchor, constant: -24), card.heightAnchor.constraint(equalToConstant: ReadAloudBar.height), bottom,
            // Centred on the foot (half the bottom margin, 56 px), over the page number, as "← Back".
            pill.centerYAnchor.constraint(equalTo: container.bottomAnchor, constant: -28), pill.widthAnchor.constraint(equalToConstant: 88), pill.heightAnchor.constraint(equalToConstant: 32),
            back.bottomAnchor.constraint(equalTo: card.topAnchor, constant: -12), back.widthAnchor.constraint(equalToConstant: ceil(text.width) + 36),
            back.heightAnchor.constraint(equalToConstant: ceil(text.height) + 20),
        ])
        back.layer!.cornerRadius = (ceil(text.height) + 20) / 2
        (card.layer!.cornerRadius, pill.layer!.cornerRadius) = (18, 16)
        for b in [speed, timer, again] { b.layer!.cornerRadius = 16 }
        for b in [previous, next, close] { b.layer!.cornerRadius = 18 }
        toggle.layer!.cornerRadius = 20
        message.lineBreakMode = .byTruncatingTail
        [speed, previous, toggle, next, timer, close, again, ring, message].forEach(card.addSubview)
        [pillIcon, pillSpeed].forEach(pill.addSubview)
        card.place = { [unowned self] in place() }
        pill.place = { [unowned self] in
            let size = pillSpeed.intrinsicContentSize, x = (pill.bounds.width - 12 - 7 - size.width) / 2
            pillIcon.frame = CGRect(x: x, y: 10, width: 12, height: 12)
            pillSpeed.frame = pillSpeed.frame(forAlignmentRect: CGRect(x: x + 19, y: (32 - size.height) / 2, width: ceil(size.width), height: size.height))
        }
        // A click on the player keeps it unfolded 4 s more.
        for (button, act) in [(speed, { aloud.changeRate(0) }), (previous, { aloud.skip(false) }), (toggle, { aloud.toggle() }), (next, { aloud.skip(true) }),
                              (timer, { aloud.nextTimer() }), (again, { aloud.start() })] as [(BarButton, () -> Void)] {
            button.action = { [weak self] in
                act()
                self?.unfold()
            }
        }
        close.action = { [weak self] in self?.onClose?() }
        back.action = { [weak self] in self?.onBack?() }
        pill.onClick = { [weak self] in self?.unfold() }
        pill.onEnter = { [weak self] in self?.unfold() }
        pill.isHidden = true
        back.isHidden = true
        recolour(palette)
        card.alphaValue = 0
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.2
            card.animator().alphaValue = 1
        }
    }

    func remove() {
        folding?.invalidate()
        [card, pill, back].forEach { $0.removeFromSuperview() }
    }

    func recolour(_ p: Palette) {
        palette = p
        for v in [card, pill] {
            v.layer!.backgroundColor = color(p.sheet)
            v.layer!.borderColor = color(p.line)
        }
        for b in [speed, previous, next, timer, close, again] { b.colour(p) }
        for case let icon as IconView in [previous.child, next.child] { icon.tint = nsColor(p.ink) }
        (close.child as? IconView)?.tint = nsColor(p.muted)
        for case let text as NSTextField in [speed.child, again.child] { text.textColor = nsColor(p.ink) }
        (timer.child as? TimerFace)?.colour(p)
        for b in [speed, timer, again] {
            b.layer!.borderWidth = 1
            b.layer!.borderColor = color(p.line)
        }
        (toggle.child as? PlayIcon)?.tint = nsColor(p.ink)
        toggle.colour(p)
        pillIcon.tint = nsColor(p.ink)
        pillSpeed.textColor = nsColor(p.ink)
        message.textColor = nsColor(p.muted)
        ring.colour(p)
        back.layer!.backgroundColor = color(p.ink)
        (back.child as? NSTextField)?.textColor = nsColor(p.paper)
        back.keepsBackground = true
        update()
    }

    /// Over the open reading menu, which takes the window's foot; `lift` its height, 0 without it.
    func raise(_ lift: CGFloat) {
        bottom.constant = -ReadAloudBar.rest - lift
        if lift > 0 { unfold() }
    }

    /// "Back to reading" while the page does not follow the voice.
    func showBack(_ on: Bool) { back.isHidden = !on }

    /// Everything as the reader's state says.
    func update() {
        var text: String?
        var tryAgain = false
        switch aloud.phase {
        case .downloading(let bytes):
            let total = forzac_voice(aloud.voice).size
            text = fill(tr("Downloading the voice · {done} of {total} MB"), ["done": "\(bytes / 1_000_000)", "total": "\(total / 1_000_000)"])
            ring.show(.share(CGFloat(bytes) / CGFloat(total)))
        case .failed:
            (text, tryAgain) = (tr("The voice didn’t download."), true)
            ring.show(.share(0))
        case .preparing:
            text = tr("Preparing the voice…")
            ring.show(.turning)
        case .broken:
            (text, tryAgain) = (tr("The voice didn’t load."), true)
            ring.show(.share(0))
        case .ready:
            ring.show(.share(0))
        }
        message.stringValue = text ?? ""
        for v in [ring, message] as [NSView] { v.isHidden = text == nil }
        for v in [speed, previous, toggle, next, timer] { v.isHidden = text != nil }
        again.isHidden = !tryAgain
        // The Russian catalogue is on when it answers: a decimal comma.
        let rate = String(format: "%.1f×", aloud.rate).replacingOccurrences(of: ".", with: forzac_tr("Pause") == nil ? "." : ",")
        (speed.child as? NSTextField)?.stringValue = rate
        pillSpeed.stringValue = rate
        let playing = aloud.playing
        (toggle.child as? PlayIcon)?.playing = playing
        pillIcon.playing = playing
        toggle.toolTip = "\(tr(playing ? "Pause" : "Play")) (a)"
        let t = aloud.timer
        (timer.child as? TimerFace)?.text = t.set == 0 ? "" : t.set < 0 ? tr("chapter") : "\(t.left)"
        [speed, timer, card, pill].forEach { $0.needsLayout = true }
        // Unfolded while paused or waiting for the voice; 4 s after reading starts it folds.
        let reading = playing && aloud.phase == .ready
        if reading != wasPlaying {
            wasPlaying = reading
            unfold()
        }
    }

    private func place() {
        let (w, h) = (card.bounds.width, card.bounds.height)
        func put(_ v: NSView, _ x: CGFloat, _ width: CGFloat, _ height: CGFloat) { v.frame = CGRect(x: x, y: (h - height) / 2, width: width, height: height) }
        put(close, w - 10 - 36, 36, 36)
        put(speed, 12, 60, 32)
        put(timer, w - 10 - 36 - 6 - 74, 74, 32)
        // Between the chips, not under the window's middle: they are not as wide.
        let middle = (12 + 60 + w - 10 - 36 - 6 - 74) / 2
        put(toggle, middle - 20, 40, 40)
        put(previous, middle - 20 - 8 - 36, 36, 36)
        put(next, middle + 20 + 8, 36, 36)
        put(ring, 12, 32, 32)
        let word = ceil(again.child.intrinsicContentSize.width) + 28
        put(again, w - 10 - 36 - 6 - word, word, 32)
        put(message, 56, (again.isHidden ? w - 10 - 36 : w - 10 - 36 - 6 - word) - 56 - 8, message.intrinsicContentSize.height)
    }

    /// Unfolded now; folded after 4 s of reading with the pointer away.
    private func unfold() {
        fold(false)
        folding?.invalidate()
        guard wasPlaying else { return }
        folding = Timer.scheduledTimer(withTimeInterval: 4, repeats: false) { [weak self] _ in
            guard let self else { return }
            if card.pointerInside || bottom.constant < -ReadAloudBar.rest { unfold() } else { fold(true) }
        }
    }

    private func fold(_ on: Bool) {
        guard on != folded else { return }
        folded = on
        let (come, go) = on ? (pill, card) : (card, pill)
        come.alphaValue = 0
        come.isHidden = false
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.2
            come.animator().alphaValue = 1
            go.animator().alphaValue = 0
        }, completionHandler: { [weak self] in
            // Hidden, it gives its clicks to the page; not when it came back meanwhile.
            if let self, self.folded == on { go.isHidden = true }
        })
    }
}

/// A rounded surface over the page that keeps its clicks.
private final class Card: NSView {
    var place: (() -> Void)?
    var onClick: (() -> Void)?
    var onEnter: (() -> Void)?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer!.borderWidth = 1
        layer!.shadowOpacity = 0.12
        layer!.shadowRadius = 8
        layer!.shadowOffset = CGSize(width: 0, height: -2)
    }

    required init?(coder: NSCoder) { fatalError() }

    override var isFlipped: Bool { true }

    var pointerInside: Bool {
        guard let window, window.isKeyWindow else { return false }
        return bounds.contains(convert(window.mouseLocationOutsideOfEventStream, from: nil))
    }

    override func layout() {
        super.layout()
        place?()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        if onEnter != nil { addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow], owner: self)) }
    }

    override func mouseEntered(with e: NSEvent) { onEnter?() }
    override func mouseDown(with e: NSEvent) {}
    override func mouseUp(with e: NSEvent) { onClick?() }
    override func scrollWheel(with e: NSEvent) {}
}

/// Play or pause, filled.
private final class PlayIcon: NSView {
    private let size: CGFloat
    var tint: NSColor = .labelColor { didSet { needsDisplay = true } }
    var playing = false { didSet { if playing != oldValue { needsDisplay = true } } }

    init(size: CGFloat) {
        self.size = size
        super.init(frame: NSRect(x: 0, y: 0, width: size, height: size))
    }

    required init?(coder: NSCoder) { fatalError() }

    override var intrinsicContentSize: NSSize { NSSize(width: size, height: size) }

    override func draw(_ dirtyRect: NSRect) {
        tint.setFill()
        let s = size / 18
        if playing {
            for x in [3, 11] as [CGFloat] { NSBezierPath(roundedRect: CGRect(x: x * s, y: s, width: 4 * s, height: 16 * s), xRadius: s, yRadius: s).fill() }
        } else {
            let path = NSBezierPath()
            path.move(to: CGPoint(x: 4 * s, y: s))
            path.line(to: CGPoint(x: 17 * s, y: 9 * s))
            path.line(to: CGPoint(x: 4 * s, y: 17 * s))
            path.close()
            path.fill()
        }
    }
}

/// The sleep timer's moon, with the minutes left or "chapter" while it is on.
private final class TimerFace: NSView {
    private let moon = IconView(Icons.moon, size: 15), left = label("", interfaceFont(13, .medium), 0)
    var text = "" {
        didSet {
            guard text != oldValue else { return }
            left.stringValue = text
            invalidateIntrinsicContentSize()
            needsLayout = true
        }
    }

    init() {
        super.init(frame: .zero)
        [moon, left].forEach(addSubview)
    }

    required init?(coder: NSCoder) { fatalError() }

    func colour(_ p: Palette) {
        moon.tint = nsColor(p.ink)
        left.textColor = nsColor(p.ink)
    }

    override var isFlipped: Bool { true }
    override var intrinsicContentSize: NSSize {
        text.isEmpty ? NSSize(width: 15, height: 17) : NSSize(width: 15 + 4 + ceil(left.intrinsicContentSize.width), height: max(17, left.intrinsicContentSize.height))
    }

    override func layout() {
        super.layout()
        moon.frame = CGRect(x: 0, y: (bounds.height - 15) / 2, width: 15, height: 15)
        left.frame = left.frame(forAlignmentRect: CGRect(x: 19, y: 0, width: max(0, bounds.width - 19), height: bounds.height))
    }
}

/// In the play button's place while there is no sound: the share downloaded, or turning (in the window server) while the
/// voice is prepared.
private final class LoadRing: NSView {
    enum Face: Equatable { case share(CGFloat), turning }

    private let track = CAShapeLayer(), arc = CAShapeLayer()
    private var face: Face?

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        for l in [track, arc] {
            l.fillColor = nil
            l.lineWidth = 3
            l.actions = ["strokeEnd": NSNull(), "strokeColor": NSNull(), "position": NSNull(), "bounds": NSNull(), "path": NSNull()]
            layer!.addSublayer(l)
        }
        arc.lineCap = .round
    }

    required init?(coder: NSCoder) { fatalError() }

    func colour(_ p: Palette) {
        track.strokeColor = color(p.line)
        arc.strokeColor = color(p.ink)
    }

    func show(_ new: Face) {
        guard new != face else { return }
        face = new
        arc.removeAnimation(forKey: "turn")
        switch new {
        case .share(let s):
            arc.isHidden = s == 0
            arc.strokeEnd = s
        case .turning:
            arc.isHidden = false
            arc.strokeEnd = 0.25
            let spin = CABasicAnimation(keyPath: "transform.rotation.z")
            spin.fromValue = 0
            spin.toValue = -2 * CGFloat.pi
            spin.duration = 1
            spin.repeatCount = .infinity
            arc.add(spin, forKey: "turn")
        }
    }

    override func layout() {
        super.layout()
        let path = CGMutablePath()
        // Clockwise from the top (layers are y up).
        path.addArc(center: .zero, radius: (min(bounds.width, bounds.height) - 4) / 2, startAngle: .pi / 2, endAngle: -1.5 * .pi, clockwise: true)
        for l in [track, arc] {
            l.frame = CGRect(x: bounds.midX, y: bounds.midY, width: 0, height: 0)
            l.path = path
        }
    }
}
