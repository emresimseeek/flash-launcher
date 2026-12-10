import AppKit
import Carbon.HIToolbox
import Foundation

/// Borderless, always-on-top floating image overlay panel following the `FloatingPanel` pattern.
@MainActor
public final class PinOverlayPanel: NSPanel {
    public let overlayID: UUID
    public let overlayView: PinOverlayContentView

    public var onClose: (@MainActor () -> Void)?
    public var onCopy: (@MainActor () -> Void)?
    public var onZoomDelta: (@MainActor (CGFloat) -> Void)?
    public var onResetScale: (@MainActor () -> Void)?
    public var onOpacityDelta: (@MainActor (CGFloat) -> Void)?

    public init(id: UUID, image: NSImage, contentRect: NSRect) {
        self.overlayID = id
        self.overlayView = PinOverlayContentView(frame: NSRect(origin: .zero, size: contentRect.size), image: image)
        super.init(
            contentRect: contentRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        appearance = NSAppearance(named: .darkAqua)
        level = .floating
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.pin.overlay.\(id.uuidString)")
        setAccessibilityLabel("Pinned Image")
        contentView = overlayView

        overlayView.onClose = { [weak self] in self?.onClose?() }
        overlayView.onCopy = { [weak self] in self?.onCopy?() }
        overlayView.onZoomDelta = { [weak self] delta in self?.onZoomDelta?(delta) }
        overlayView.onResetScale = { [weak self] in self?.onResetScale?() }
        overlayView.onOpacityDelta = { [weak self] delta in self?.onOpacityDelta?(delta) }
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func apply(_ item: PinOverlayItem) {
        alphaValue = item.opacity
        overlayView.updateBadge(item.hudBadgeText)
    }

    /// Drops the backing image and callbacks so closing the overlay frees image memory immediately.
    public func releaseResources() {
        onClose = nil
        onCopy = nil
        onZoomDelta = nil
        onResetScale = nil
        onOpacityDelta = nil
        overlayView.releaseImage()
    }

    public override func cancelOperation(_ sender: Any?) {
        onClose?()
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if handleShortcut(event) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func keyDown(with event: NSEvent) {
        if handleShortcut(event) {
            return
        }
        super.keyDown(with: event)
    }

    /// Handles keyboard commands on a pinned overlay (`Esc`, `⌘W`, `⌘C`, `⌥↑`/`⌥↓`, `⌘+`/`⌘-`/`⌘0`).
    @discardableResult
    public func handleShortcut(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let keyCode = Int(event.keyCode)

        if keyCode == kVK_Escape && mods.isEmpty {
            onClose?()
            return true
        }

        if mods == .option {
            if keyCode == kVK_UpArrow {
                onOpacityDelta?(PinOverlayMetrics.opacityStep)
                return true
            }
            if keyCode == kVK_DownArrow {
                onOpacityDelta?(-PinOverlayMetrics.opacityStep)
                return true
            }
        }

        guard mods.contains(.command), !mods.contains(.control), !mods.contains(.option) else {
            return false
        }
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""
        switch chars {
        case "w":
            onClose?()
            return true
        case "c":
            onCopy?()
            return true
        case "+", "=":
            onZoomDelta?(PinOverlayMetrics.scaleStep)
            return true
        case "-":
            onZoomDelta?(-PinOverlayMetrics.scaleStep)
            return true
        case "0":
            onResetScale?()
            return true
        default:
            return false
        }
    }
}

/// Borderless Space Black Matte image container with hover HUD controls, double-click zoom reset,
/// and scroll-wheel zoom / option-scroll opacity adjustment.
@MainActor
public final class PinOverlayContentView: NSView {
    private let card = NSView()
    public let imageView = NSImageView()
    private let hud = NSView()
    private let zoomOutButton = PinOverlayIconButton(symbol: "minus", label: "Zoom Out", id: "flash.pin.zoomOut")
    private let badgeLabel = NSTextField(labelWithString: "")
    private let zoomInButton = PinOverlayIconButton(symbol: "plus", label: "Zoom In", id: "flash.pin.zoomIn")
    private let opacityDownButton = PinOverlayIconButton(
        symbol: "circle.lefthalf.filled", label: "Decrease Opacity", id: "flash.pin.opacityDown")
    private let opacityUpButton = PinOverlayIconButton(
        symbol: "circle.fill", label: "Increase Opacity", id: "flash.pin.opacityUp")
    private let copyButton = PinOverlayIconButton(symbol: "doc.on.doc", label: "Copy Image", id: "flash.pin.copy")
    private let closeButton = PinOverlayIconButton(symbol: "xmark", label: "Close Pinned Image", id: "flash.pin.close")
    private var isHovered = false

    public var onClose: (@MainActor () -> Void)?
    public var onCopy: (@MainActor () -> Void)?
    public var onZoomDelta: (@MainActor (CGFloat) -> Void)?
    public var onResetScale: (@MainActor () -> Void)?
    public var onOpacityDelta: (@MainActor (CGFloat) -> Void)?

    public var currentImage: NSImage? { imageView.image }
    public var badgeText: String { badgeLabel.stringValue }
    public var isHudVisible: Bool { !hud.isHidden }

    public override var isFlipped: Bool { true }

    public init(frame frameRect: NSRect, image: NSImage) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("flash.pin.overlay.content")

        card.wantsLayer = true
        card.layer?.cornerRadius = PinOverlayMetrics.cornerRadius
        card.layer?.borderWidth = PinOverlayMetrics.borderWidth
        card.layer?.masksToBounds = true
        addSubview(card)

        imageView.image = image
        imageView.imageScaling = .scaleProportionallyUpOrDown
        imageView.imageAlignment = .alignCenter
        imageView.setAccessibilityIdentifier("flash.pin.overlay.image")
        card.addSubview(imageView)

        hud.wantsLayer = true
        hud.layer?.cornerRadius = PinOverlayMetrics.hudCornerRadius
        hud.layer?.borderWidth = PinOverlayMetrics.borderWidth
        hud.layer?.masksToBounds = true
        hud.isHidden = true
        hud.setAccessibilityIdentifier("flash.pin.overlay.hud")
        card.addSubview(hud)

        badgeLabel.font = FlashFont.badge
        badgeLabel.textColor = FlashColor.textPrimary
        badgeLabel.alignment = .center
        badgeLabel.lineBreakMode = .byTruncatingTail
        badgeLabel.setAccessibilityIdentifier("flash.pin.overlay.badge")

        zoomOutButton.onClick = { [weak self] in self?.onZoomDelta?(-PinOverlayMetrics.scaleStep) }
        zoomInButton.onClick = { [weak self] in self?.onZoomDelta?(PinOverlayMetrics.scaleStep) }
        opacityDownButton.onClick = { [weak self] in self?.onOpacityDelta?(-PinOverlayMetrics.opacityStep) }
        opacityUpButton.onClick = { [weak self] in self?.onOpacityDelta?(PinOverlayMetrics.opacityStep) }
        copyButton.onClick = { [weak self] in self?.onCopy?() }
        closeButton.onClick = { [weak self] in self?.onClose?() }

        for control: NSView in [
            zoomOutButton, badgeLabel, zoomInButton, opacityDownButton, opacityUpButton, copyButton, closeButton,
        ] {
            hud.addSubview(control)
        }

        addTrackingArea(
            NSTrackingArea(
                rect: .zero,
                options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                owner: self,
                userInfo: nil
            )
        )
        resolveColors()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func updateBadge(_ text: String) {
        badgeLabel.stringValue = text
        needsLayout = true
    }

    public func releaseImage() {
        imageView.image = nil
        onClose = nil
        onCopy = nil
        onZoomDelta = nil
        onResetScale = nil
        onOpacityDelta = nil
    }

    public func setHudHovered(_ hovered: Bool) {
        isHovered = hovered
        hud.isHidden = !hovered
    }

    public override func mouseEntered(with event: NSEvent) {
        setHudHovered(true)
    }

    public override func mouseExited(with event: NSEvent) {
        setHudHovered(false)
    }

    public override func mouseDown(with event: NSEvent) {
        if event.clickCount == PinOverlayMetrics.doubleClickCount {
            onResetScale?()
            return
        }
        super.mouseDown(with: event)
    }

    public override func scrollWheel(with event: NSEvent) {
        let deltaY = event.scrollingDeltaY
        guard deltaY != 0 else { return }
        let mods = event.modifierFlags.intersection([.option, .command])
        if mods.contains(.option) {
            let step = deltaY > 0 ? PinOverlayMetrics.opacityStep : -PinOverlayMetrics.opacityStep
            onOpacityDelta?(step)
        } else {
            let delta = deltaY * PinOverlayMetrics.scrollScaleFactor
            onZoomDelta?(delta)
        }
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    public func resolveColors() {
        card.layer?.backgroundColor = FlashColor.cgColor(FlashColor.bgWindow, for: self)
        card.layer?.borderColor = FlashColor.cgColor(FlashColor.strokeOverlay, for: self)
        hud.layer?.backgroundColor = PinOverlayMetrics.hudBackground(for: self)
        hud.layer?.borderColor = FlashColor.cgColor(FlashColor.strokeOverlay, for: self)
    }

    public override func layout() {
        super.layout()
        card.frame = bounds
        imageView.frame = card.bounds

        let btn = PinOverlayMetrics.hudButtonSize
        let gap = PinOverlayMetrics.hudGap
        let padH = PinOverlayMetrics.hudPadH
        let badgeW = max(PinOverlayMetrics.hudBadgeMinWidth, RowLayout.textWidth(badgeLabel) + padH)
        let hudW = min(
            padH * PinOverlayMetrics.halfDivisor + PinOverlayMetrics.hudButtonCount * btn + badgeW
                + PinOverlayMetrics.hudGapCount * gap,
            max(bounds.width - PinOverlayMetrics.hudInset * PinOverlayMetrics.halfDivisor, 0)
        )
        let hudH = PinOverlayMetrics.hudHeight
        let hudX = max(bounds.width - PinOverlayMetrics.hudInset - hudW, PinOverlayMetrics.hudInset)
        hud.frame = NSRect(x: hudX, y: PinOverlayMetrics.hudInset, width: hudW, height: hudH)

        var cursorX = padH
        let btnY = RowLayout.centred(btn, in: hudH)
        let lineH = FlashFont.lineHeight(FlashFont.badge)
        let badgeY = RowLayout.centred(lineH, in: hudH)

        zoomOutButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
        cursorX = zoomOutButton.frame.maxX + gap
        badgeLabel.frame = NSRect(x: cursorX, y: badgeY, width: badgeW, height: lineH)
        cursorX = badgeLabel.frame.maxX + gap
        zoomInButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
        cursorX = zoomInButton.frame.maxX + gap
        opacityDownButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
        cursorX = opacityDownButton.frame.maxX + gap
        opacityUpButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
        cursorX = opacityUpButton.frame.maxX + gap
        copyButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
        cursorX = copyButton.frame.maxX + gap
        closeButton.frame = NSRect(x: cursorX, y: btnY, width: btn, height: btn)
    }
}

/// Compact template SF Symbol button used inside the Pin Overlay hover HUD.
@MainActor
public final class PinOverlayIconButton: NSView {
    private let iconView = NSImageView()
    private var isHovered = false
    public var onClick: (@MainActor () -> Void)?

    public override var isFlipped: Bool { true }

    public init(symbol: String, label: String, id: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = PinOverlayMetrics.previewPinRadius
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier(id)
        setAccessibilityLabel(label)

        let image = NSImage(systemSymbolName: symbol, accessibilityDescription: label)
        image?.isTemplate = true
        iconView.image = image
        iconView.imageScaling = .scaleProportionallyDown
        iconView.contentTintColor = FlashColor.textSecondary
        iconView.setAccessibilityElement(false)
        addSubview(iconView)

        addTrackingArea(
            NSTrackingArea(
                rect: .zero,
                options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                owner: self,
                userInfo: nil
            )
        )
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isHidden, frame.contains(point) else { return nil }
        return self
    }

    public override func mouseEntered(with event: NSEvent) {
        isHovered = true
        resolveColors()
    }

    public override func mouseExited(with event: NSEvent) {
        isHovered = false
        resolveColors()
    }

    public override func mouseDown(with event: NSEvent) {
        layer?.backgroundColor = FlashColor.cgColor(FlashColor.fillSelected, for: self)
    }

    public override func mouseUp(with event: NSEvent) {
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        resolveColors()
        if inside {
            onClick?()
        }
    }

    public override func accessibilityPerformPress() -> Bool {
        onClick?()
        return true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    private func resolveColors() {
        iconView.contentTintColor = isHovered ? FlashColor.textPrimary : FlashColor.textSecondary
        layer?.backgroundColor = isHovered ? FlashColor.cgColor(FlashColor.fillHover, for: self) : nil
    }

    public override func layout() {
        super.layout()
        let side = PinOverlayMetrics.hudButtonIconSize
        iconView.frame = NSRect(
            x: RowLayout.centred(side, in: bounds.width),
            y: RowLayout.centred(side, in: bounds.height),
            width: side,
            height: side
        )
    }
}
