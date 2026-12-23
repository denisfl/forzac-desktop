// The bookmark ribbon in "Scroll", as Android's `Ribbon(slot = true)`: it comes out of a slot cut at the top of the marked
// line — none of it above the slot, where the paper's edge shades it — wholly in the right margin. It slides out and back
// in Core Animation; the slot shows and goes with it.

import AppKit

/// A marked line: its chapter and the top of the line in the chapter's column.
struct SlotKey: Hashable {
    let chapter: UInt32
    let y: Float
}

final class SlotRibbon: CALayer {
    /// Whether the ribbon is there, or going to be once it is out.
    private(set) var marked = false
    /// What is below the slot: the strip slides in it.
    private let below = CALayer()
    private let strip = CAShapeLayer()
    /// The paper's edge's shade on the strip, and the slot itself.
    private let shade = CAGradientLayer()
    private let cut = CAShapeLayer()
    private var width: CGFloat = 0

    override init() {
        super.init()
        isGeometryFlipped = true // y down inside, as the geometry is Android's
        below.masksToBounds = true
        strip.shadowOpacity = 0.3
        strip.shadowRadius = 1.5
        strip.shadowOffset = CGSize(width: 0, height: 1.5)
        below.addSublayer(strip)
        shade.colors = [CGColor(gray: 0, alpha: 0.28), CGColor(gray: 0, alpha: 0)]
        [below, shade, cut].forEach(addSublayer)
        let still = Dictionary(uniqueKeysWithValues: ["position", "bounds", "hidden", "opacity", "path", "shadowPath", "fillColor", "transform"].map { ($0, NSNull() as CAAction) })
        for l in [self, below, strip, shade, cut] { l.actions = still }
    }

    override init(layer: Any) { super.init(layer: layer) }

    required init?(coder: NSCoder) { fatalError() }

    /// Hangs from (`x`, `y`) in its superlayer (y up), the top of the marked line, `w` wide.
    func hang(x: CGFloat, y: CGFloat, width w: CGFloat, dark: Bool) {
        frame = CGRect(x: x - w / 2, y: y - ribbonLength, width: w, height: ribbonLength)
        strip.fillColor = color(dark ? ribbonDark : ribbonLight)
        cut.fillColor = CGColor(gray: 0, alpha: dark ? 0.75 : 0.45)
        guard w != width else { return }
        width = w
        below.frame = CGRect(x: -w, y: 0, width: 3 * w, height: 2 * ribbonLength)
        strip.frame = CGRect(x: w, y: 0, width: w, height: ribbonLength)
        let tail = CGMutablePath()
        tail.addLines(between: [CGPoint(x: 0, y: 0), CGPoint(x: w, y: 0), CGPoint(x: w, y: ribbonLength),
                                CGPoint(x: w / 2, y: ribbonLength - w * 0.5625), CGPoint(x: 0, y: ribbonLength)])
        tail.closeSubpath()
        strip.path = tail
        strip.shadowPath = tail
        shade.frame = CGRect(x: 0, y: 0, width: w, height: 4)
        // A lens a little wider than the strip, 1.8 pt thick in the middle, coming to nothing at its ends.
        let (lip, half): (CGFloat, CGFloat) = (3, 0.9)
        let lens = CGMutablePath()
        lens.move(to: CGPoint(x: -lip, y: 0))
        lens.addQuadCurve(to: CGPoint(x: w + lip, y: 0), control: CGPoint(x: w / 2, y: -2 * half))
        lens.addQuadCurve(to: CGPoint(x: -lip, y: 0), control: CGPoint(x: w / 2, y: 2 * half))
        cut.path = lens
    }

    /// There or not: `animated`, it slides out of the slot (260 ms, easing out) or back into it (200 ms, easing in); `done`
    /// when it has gone.
    func set(marked: Bool, animated: Bool, done: (() -> Void)? = nil) {
        self.marked = marked
        for l in [strip, shade, cut] { l.removeAllAnimations() }
        guard animated else {
            done?()
            return
        }
        CATransaction.begin()
        if !marked { CATransaction.setCompletionBlock(done) }
        let timing = marked ? CAMediaTimingFunction(controlPoints: 0.4, 0, 0.2, 1) : CAMediaTimingFunction(controlPoints: 0.4, 0, 1, 1)
        func animate(_ l: CALayer, _ key: String, hidden: CGFloat, shown: CGFloat) {
            let a = CABasicAnimation(keyPath: key)
            (a.fromValue, a.toValue) = marked ? (hidden, shown) : (shown, hidden)
            a.duration = marked ? 0.26 : 0.2
            a.timingFunction = timing
            a.fillMode = .forwards
            a.isRemovedOnCompletion = marked
            l.add(a, forKey: "slide")
        }
        animate(strip, "transform.translation.y", hidden: -ribbonLength, shown: 0)
        for l in [shade, cut] { animate(l, "opacity", hidden: 0, shown: 1) }
        CATransaction.commit()
    }
}
