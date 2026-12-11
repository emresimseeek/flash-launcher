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

    // `updateLayer` runs only after a `needsDisplay`, so a scrim shown before anything invalidates
    // it would have no colours and fade nothing; it takes them at creation and on joining a window.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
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

/// macOS 26 Liquid Glass with a theme fill inside it. Regular glass adapts its brightness to what
/// lies behind the window, so the fill (the glass's `contentView`) keeps the theme's polarity and
/// the text's contrast; the tint only nudges the refraction toward the theme. It never takes the
/// mouse: the controls drawn over it do.
@MainActor
final class GlassBackdropView: NSView {
    let glass = NSGlassEffectView()
    let fill = NSView()
    /// Present when the fill deepens from top to bottom: the top lets the desktop glow through,
    /// the bottom keeps the rows' contrast.
    private let gradient: CAGradientLayer?
    /// A faint veil over the fill, so dark glass over a black desktop still reads as glass.
    private let liftLayer = CALayer()
    private let fillColor: @MainActor (NSView) -> CGColor
    private let bottomFillColor: (@MainActor (NSView) -> CGColor)?
    private let tintColor: @MainActor (NSView) -> NSColor?
    private let liftColor: @MainActor (NSView) -> CGColor?

    init(
        cornerRadius: CGFloat, fill fillColor: @escaping @MainActor (NSView) -> CGColor,
        bottomFill bottomFillColor: (@MainActor (NSView) -> CGColor)? = nil,
        tint tintColor: @escaping @MainActor (NSView) -> NSColor? = { _ in nil },
        lift liftColor: @escaping @MainActor (NSView) -> CGColor? = { _ in nil }
    ) {
        self.fillColor = fillColor
        self.bottomFillColor = bottomFillColor
        self.gradient = bottomFillColor == nil ? nil : CAGradientLayer()
        self.tintColor = tintColor
        self.liftColor = liftColor
        super.init(frame: .zero)
        setAccessibilityElement(false)
        glass.style = .regular
        glass.cornerRadius = cornerRadius
        fill.wantsLayer = true
        glass.contentView = fill
        addSubview(glass)
        applyColors()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    var cornerRadius: CGFloat {
        get { glass.cornerRadius }
        set { glass.cornerRadius = newValue }
    }

    override var isFlipped: Bool { true }

    override func hitTest(_ point: NSPoint) -> NSView? {
        nil
    }

    override func layout() {
        super.layout()
        glass.frame = bounds
        fill.frame = glass.bounds
        if let gradient, let layer = fill.layer {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            if gradient.superlayer !== layer { layer.insertSublayer(gradient, at: 0) }
            gradient.frame = layer.bounds
            let flipped = layer.contentsAreFlipped()
            gradient.startPoint = PanelChromeMetrics.bottomFadeStart(flipped: flipped)
            gradient.endPoint = PanelChromeMetrics.bottomFadeEnd(flipped: flipped)
            CATransaction.commit()
        }
        if let layer = fill.layer, liftLayer.superlayer === layer {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            liftLayer.frame = layer.bounds
            CATransaction.commit()
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        applyColors()
    }

    /// Layer colours are fixed `CGColor`s, so a theme switch at run time calls this again.
    func applyColors() {
        let top = fillColor(self)
        if let gradient, let bottomFillColor {
            fill.layer?.backgroundColor = nil
            let bottom = bottomFillColor(self)
            gradient.colors = [top, bottom]
            resolvedBottomFill = bottom
        } else {
            fill.layer?.backgroundColor = top
        }
        resolvedFill = top
        glass.tintColor = tintColor(self)
        let lift = liftColor(self)
        if let lift, let layer = fill.layer {
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            liftLayer.backgroundColor = lift
            if liftLayer.superlayer !== layer { layer.addSublayer(liftLayer) }
            liftLayer.frame = layer.bounds
            CATransaction.commit()
        } else if liftLayer.superlayer != nil {
            liftLayer.removeFromSuperlayer()
        }
        resolvedLift = lift
    }

    /// The veil over the fill, nil when there is none; for the tests.
    private(set) var resolvedLift: CGColor?

    /// The fill's current colour (the top stop of a gradient fill), for the tests.
    private(set) var resolvedFill: CGColor?

    /// The gradient's bottom stop, nil for a solid fill; for the tests.
    private(set) var resolvedBottomFill: CGColor?
}

/// Where rows dissolve into the glass at the bottom of the panel: an alpha mask on each scrolling
/// surface, opaque down to the fade band and clear at the panel's bottom edge, so no dark band is
/// ever drawn over the glass.
@MainActor
enum BottomFadeMask {
    /// Masks `view` so it fades out between `fadeTop` and `fadeBottom`, both measured from the top
    /// of `view`; clears the mask when `enabled` is false or the band misses the view.
    static func apply(to view: NSView, fadeTop: CGFloat, fadeBottom: CGFloat, enabled: Bool) {
        let height = view.bounds.height
        guard enabled, height > 0, fadeTop < height else {
            if view.layer?.mask != nil { view.layer?.mask = nil }
            return
        }
        view.wantsLayer = true
        guard let layer = view.layer else { return }
        let mask = (layer.mask as? CAGradientLayer) ?? CAGradientLayer()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        mask.frame = layer.bounds
        mask.colors = FlashColor.bottomFadeMaskColors
        let start = max(fadeTop, 0) / height
        let end = min(max(fadeBottom, fadeTop + 1), height) / height
        mask.locations = [0, NSNumber(value: Double(start)), NSNumber(value: Double(end))]
        let flipped = layer.contentsAreFlipped()
        mask.startPoint = PanelChromeMetrics.bottomFadeStart(flipped: flipped)
        mask.endPoint = PanelChromeMetrics.bottomFadeEnd(flipped: flipped)
        if layer.mask !== mask { layer.mask = mask }
        CATransaction.commit()
    }
}

/// The floating Liquid Glass capsule behind the bottom-right primary action and Actions controls.
@MainActor
final class ActionCapsuleView: NSView {
    let backdrop = GlassBackdropView(
        cornerRadius: PanelChromeMetrics.capsuleCornerRadius, fill: { LauncherGlass.capsuleFill(for: $0) },
        tint: { LauncherGlass.capsuleTint(for: $0) })
    private var lastShadowBounds: NSRect = .zero
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        setAccessibilityElement(false)
        addSubview(backdrop)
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
        let radius = min(PanelChromeMetrics.capsuleCornerRadius, bounds.height / 2)
        backdrop.cornerRadius = radius
        backdrop.frame = bounds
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
        layer.backgroundColor = FlashColor.clearCGColor
        layer.borderColor = FlashColor.capsuleBorder(for: self)
        layer.borderWidth = PanelChromeMetrics.dividerWidth
        layer.cornerRadius = PanelChromeMetrics.capsuleCornerRadius
        layer.cornerCurve = .continuous
        layer.shadowColor = FlashColor.floatingShadowColor(for: self)
        layer.shadowOpacity = PanelChromeMetrics.capsuleShadowOpacity
        layer.shadowRadius = PanelChromeMetrics.capsuleShadowRadius
        layer.shadowOffset = CGSize(width: 0, height: PanelChromeMetrics.capsuleShadowOffsetY)
        backdrop.applyColors()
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

/// The panel's content over its Liquid Glass, clipped to the rounded corners with the rim stroke on
/// top. The glass is this view's backmost subview, so the clip and the rim frame it too.
@MainActor
final class PanelClipView: NSView {
    let glassView = GlassBackdropView(
        cornerRadius: PanelMetrics.cornerRadius, fill: { LauncherGlass.panelFillTop(for: $0) },
        bottomFill: { LauncherGlass.panelFillBottom(for: $0) },
        tint: { LauncherGlass.panelTint(for: $0) }, lift: { LauncherGlass.lift(for: $0) })
    let sheenView = PanelSheenView()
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
        addSubview(glassView)
        addSubview(sheenView)
        addSubview(nightlyEdgeView)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Keeps the Nightly top edge above every content subview.
    func keepNightlyEdgeOnTop() {
        if subviews.last !== nightlyEdgeView {
            nightlyEdgeView.removeFromSuperview()
            addSubview(nightlyEdgeView)
        }
    }

    override func layout() {
        super.layout()
        guard bounds != lastLayoutBounds else { return }
        lastLayoutBounds = bounds
        glassView.frame = bounds
        sheenView.frame = NSRect(x: 0, y: 0, width: bounds.width, height: PanelChromeMetrics.sheenHeight)
        nightlyEdgeView.frame = NSRect(
            x: PanelMetrics.cornerRadius, y: 0,
            width: max(bounds.width - PanelMetrics.cornerRadius * 2, 0),
            height: PanelChromeMetrics.nightlyEdgeHeight)
    }

    override func updateLayer() {
        guard let layer else { return }
        layer.cornerRadius = PanelMetrics.cornerRadius
        layer.cornerCurve = .continuous
        layer.masksToBounds = true
        // "composited above the layer's content and sublayers" (CALayer.h), so no subview hides it.
        layer.borderWidth = PanelMetrics.dividerWidth
        layer.borderColor =
            isNightly
            ? FlashColor.nightlyBorder(for: self)
            : FlashColor.panelRim(for: self)
        // The glass is the surface; the layer itself paints nothing under it.
        layer.backgroundColor = FlashColor.clearCGColor
        glassView.applyColors()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}
