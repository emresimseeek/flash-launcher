import AppKit
import QuartzCore

/// Subtle Midnight Sapphire atmospheric sheen drawn behind the launcher's search row.
@MainActor
final class PanelSheenView: NSView {
    var isNightly = AppReleaseChannel.current.isNightly {
        didSet {
            if isNightly != oldValue {
                needsDisplay = true
            }
        }
    }
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func makeBackingLayer() -> CALayer {
        let gradient = CAGradientLayer()
        gradient.type = .radial
        gradient.startPoint = PanelChromeMetrics.sheenStartPoint
        gradient.endPoint = PanelChromeMetrics.sheenEndPoint
        gradient.locations = PanelChromeMetrics.sheenLocations
        return gradient
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func updateLayer() {
        applyGradient()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    func applyGradient() {
        guard let gradient = layer as? CAGradientLayer else { return }
        gradient.type = .radial
        gradient.startPoint = PanelChromeMetrics.sheenStartPoint
        gradient.endPoint = PanelChromeMetrics.sheenEndPoint
        gradient.locations = PanelChromeMetrics.sheenLocations
        gradient.colors = isNightly ? FlashColor.nightlySheenColors(for: self) : FlashColor.panelSheenColors(for: self)
    }
}

/// Ultra-thin 1.5 pt horizontal amber top-edge reflection shown only on Nightly builds (Option A).
@MainActor
final class NightlyTopEdgeView: NSView {
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func makeBackingLayer() -> CALayer {
        let gradient = CAGradientLayer()
        gradient.type = .axial
        gradient.startPoint = PanelChromeMetrics.nightlyEdgeStartPoint
        gradient.endPoint = PanelChromeMetrics.nightlyEdgeEndPoint
        gradient.locations = PanelChromeMetrics.nightlyEdgeLocations
        return gradient
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func updateLayer() {
        guard let gradient = layer as? CAGradientLayer else { return }
        gradient.colors = FlashColor.nightlyEdgeColors(for: self)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}

/// 1.5 pt conic sapphire-white border beam gliding around the rounded window perimeter.
/// Paused while the panel is hidden or when Reduce Motion is active so idle CPU stays zero.
@MainActor
final class PanelBeamView: NSView {
    private static let spinKey = "flash.beam.spin"
    let conicLayer = CAGradientLayer()
    private let ringMask = CAShapeLayer()
    private var lastLayoutBounds: NSRect = .zero
    private(set) var isAnimating = false

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
        conicLayer.type = .conic
        conicLayer.startPoint = PanelChromeMetrics.beamStartPoint
        conicLayer.endPoint = PanelChromeMetrics.beamEndPoint
        conicLayer.locations = PanelChromeMetrics.beamLocations
        ringMask.fillColor = nil
        ringMask.strokeColor = FlashColor.beamMaskStroke
        ringMask.lineWidth = PanelChromeMetrics.beamWidth
        layer?.addSublayer(conicLayer)
        layer?.mask = ringMask
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func layout() {
        super.layout()
        let rect = bounds
        guard rect != lastLayoutBounds else { return }
        lastLayoutBounds = rect
        let side = hypot(rect.width, rect.height)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        conicLayer.bounds = CGRect(x: 0, y: 0, width: side, height: side)
        conicLayer.position = CGPoint(x: rect.midX, y: rect.midY)
        let inset = PanelChromeMetrics.beamInset
        let strokeRect = rect.insetBy(dx: inset, dy: inset)
        let radius = max(PanelMetrics.cornerRadius - inset, 0)
        ringMask.frame = rect
        ringMask.path = CGPath(roundedRect: strokeRect, cornerWidth: radius, cornerHeight: radius, transform: nil)
        CATransaction.commit()
        applyColors()
    }

    override func updateLayer() {
        applyColors()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    func applyColors() {
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        conicLayer.colors = FlashColor.panelBeamColors(for: self)
        CATransaction.commit()
    }

    /// Starts or stops the continuous conic rotation; hidden while the panel is off-screen so
    /// the first visible frame avoids an off-screen conic + shape-mask compositing pass.
    func setAnimating(_ active: Bool) {
        if !active {
            isHidden = true
            isAnimating = false
            conicLayer.removeAnimation(forKey: Self.spinKey)
            return
        }
        isHidden = false
        let shouldSpin = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        if shouldSpin {
            if !isAnimating {
                isAnimating = true
                let spin = CABasicAnimation(keyPath: "transform.rotation.z")
                spin.fromValue = PanelChromeMetrics.beamStaticAngle
                spin.toValue = PanelChromeMetrics.beamStaticAngle + PanelChromeMetrics.beamFullTurn
                spin.duration = PanelChromeMetrics.beamDuration
                spin.repeatCount = .infinity
                spin.isRemovedOnCompletion = false
                conicLayer.add(spin, forKey: Self.spinKey)
            }
        } else {
            isAnimating = false
            conicLayer.removeAnimation(forKey: Self.spinKey)
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            conicLayer.transform = CATransform3DMakeRotation(PanelChromeMetrics.beamStaticAngle, 0, 0, 1)
            CATransaction.commit()
        }
    }
}

/// Bottom vertical fade scrim dissolving scrolling rows smoothly behind the floating action capsule.
@MainActor
final class BottomFadeScrimView: NSView {
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func makeBackingLayer() -> CALayer {
        let gradient = CAGradientLayer()
        gradient.type = .axial
        gradient.startPoint = PanelChromeMetrics.bottomScrimStartPoint
        gradient.endPoint = PanelChromeMetrics.bottomScrimEndPoint
        gradient.locations = PanelChromeMetrics.bottomScrimLocations
        return gradient
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func updateLayer() {
        applyGradient()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    func applyGradient() {
        guard let gradient = layer as? CAGradientLayer else { return }
        gradient.type = .axial
        gradient.startPoint = PanelChromeMetrics.bottomScrimStartPoint
        gradient.endPoint = PanelChromeMetrics.bottomScrimEndPoint
        gradient.locations = PanelChromeMetrics.bottomScrimLocations
        gradient.colors = FlashColor.bottomScrimColors(for: self)
    }
}

/// Floating frosted-glass pill backdrop framing the bottom-right primary action and Actions controls.
@MainActor
final class ActionCapsuleView: NSView {
    private var lastShadowBounds: NSRect = .zero
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func layout() {
        super.layout()
        updateShadowPath()
    }

    override func updateLayer() {
        applyStyle()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    func applyStyle() {
        guard let layer else { return }
        layer.backgroundColor = FlashColor.capsuleBackground(for: self)
        layer.borderColor = FlashColor.capsuleBorder(for: self)
        layer.borderWidth = PanelChromeMetrics.dividerWidth
        layer.cornerRadius = PanelChromeMetrics.capsuleCornerRadius
        layer.shadowColor = FlashColor.floatingShadowColor(for: self)
        layer.shadowOpacity = PanelChromeMetrics.capsuleShadowOpacity
        layer.shadowRadius = PanelChromeMetrics.capsuleShadowRadius
        layer.shadowOffset = CGSize(width: 0, height: PanelChromeMetrics.capsuleShadowOffsetY)
        updateShadowPath()
    }

    private func updateShadowPath() {
        guard let layer, bounds.width > 0, bounds.height > 0 else { return }
        guard bounds != lastShadowBounds else { return }
        lastShadowBounds = bounds
        let radius = min(PanelChromeMetrics.capsuleCornerRadius, bounds.height / 2)
        layer.shadowPath = CGPath(roundedRect: bounds, cornerWidth: radius, cornerHeight: radius, transform: nil)
    }
}

/// The panel's content, clipped to the rounded corners with the overlay stroke and conic border
/// beam on top. The material's `maskImage` "does not also mask subviews" (NSVisualEffectView.h),
/// so without this the list keeps square corners. The layer is changed only in `updateLayer`.
@MainActor
final class PanelClipView: NSView {
    let sheenView = PanelSheenView()
    let beamView = PanelBeamView()
    let nightlyEdgeView = NightlyTopEdgeView()
    var isNightly = AppReleaseChannel.current.isNightly {
        didSet {
            sheenView.isNightly = isNightly
            nightlyEdgeView.isHidden = !isNightly
            needsDisplay = true
        }
    }
    private var lastLayoutBounds: NSRect = .zero

    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        nightlyEdgeView.isHidden = !isNightly
        addSubview(sheenView)
        addSubview(nightlyEdgeView)
        addSubview(beamView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Keeps the Nightly top edge and conic border beam above every content subview, with
    /// `beamView` always last.
    func keepBeamOnTop() {
        nightlyEdgeView.removeFromSuperview()
        addSubview(nightlyEdgeView)
        if subviews.last !== beamView {
            beamView.removeFromSuperview()
            addSubview(beamView)
        }
    }

    override func layout() {
        super.layout()
        guard bounds != lastLayoutBounds else { return }
        lastLayoutBounds = bounds
        sheenView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: PanelChromeMetrics.sheenHeight)
        nightlyEdgeView.frame = NSRect(
            x: PanelMetrics.cornerRadius, y: 0,
            width: max(bounds.width - PanelMetrics.cornerRadius * 2, 0),
            height: PanelChromeMetrics.nightlyEdgeHeight)
        beamView.frame = bounds
    }

    override func updateLayer() {
        guard let layer else { return }
        layer.cornerRadius = PanelMetrics.cornerRadius
        layer.masksToBounds = true
        // "composited above the layer's content and sublayers" (CALayer.h), so no subview hides it.
        layer.borderWidth = PanelMetrics.dividerWidth
        layer.borderColor =
            isNightly
            ? FlashColor.nightlyBorder(for: self)
            : FlashColor.cgColor(FlashColor.strokeOverlay, for: self)
        // Above the material (this view sits in the effect view) and below the content, which the
        // effect view's own drawing must not be overridden for.
        layer.backgroundColor = FlashColor.materialTint(for: self)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}
