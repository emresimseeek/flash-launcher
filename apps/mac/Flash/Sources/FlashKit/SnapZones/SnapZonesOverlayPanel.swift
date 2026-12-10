import AppKit
import Carbon.HIToolbox
import Foundation

/// Borderless, transparent full-screen Space Black Matte `NSPanel` presenting all Snap Zones with
/// `1..9` shortcut badges and click-to-snap hit testing.
@MainActor
public final class SnapZonesOverlayPanel: NSPanel {
    public let canvasView: SnapZonesCanvasView

    public var onDismiss: (@MainActor () -> Void)?
    public var onSelectDigit: (@MainActor (Int) -> Void)?
    public var onSelectZone: (@MainActor (String) -> Void)?

    public init(contentRect: NSRect) {
        self.canvasView = SnapZonesCanvasView(frame: NSRect(origin: .zero, size: contentRect.size))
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
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        acceptsMouseMovedEvents = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.snapzones.panel")
        setAccessibilityLabel("Custom Snap Zones")
        contentView = canvasView

        canvasView.onSelectZone = { [weak self] id in self?.onSelectZone?(id) }
        canvasView.onDismiss = { [weak self] in self?.onDismiss?() }
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func render(model: SnapZonesModel) {
        canvasView.render(model: model)
    }

    public func releaseCallbacks() {
        onDismiss = nil
        onSelectDigit = nil
        onSelectZone = nil
        canvasView.releaseCallbacks()
    }

    public override func cancelOperation(_ sender: Any?) {
        onDismiss?()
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

    /// Handles Snap Zones shortcuts: `Esc` or `Cmd+W` dismisses, digits `1...9` snap to that zone.
    @discardableResult
    public func handleShortcut(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let keyCode = Int(event.keyCode)

        if keyCode == kVK_Escape && mods.isEmpty {
            onDismiss?()
            return true
        }
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""
        if chars == "w", mods == .command {
            onDismiss?()
            return true
        }
        if mods.isEmpty, let digit = Int(chars), digit >= 1, digit <= SnapZonesMetrics.maxShortcutCount {
            onSelectDigit?(digit)
            return true
        }
        return false
    }
}

/// Full-screen Space Black Matte canvas drawing Snap Zone tiles, `1..9` shortcut badges, and hover state.
@MainActor
public final class SnapZonesCanvasView: NSView {
    private struct RenderedTile {
        let zone: SnapZone
        let rect: CGRect
        let digit: Int?
    }

    private let hintPill = NSView()
    private let hintLabel = NSTextField(
        labelWithString: "Press 1-9 or click a zone to snap \u{00B7} Esc cancel"
    )

    private var model = SnapZonesModel()
    private var tiles: [RenderedTile] = []
    private var hoveredZoneID: String?
    private var trackingAreaRef: NSTrackingArea?

    public var onSelectZone: (@MainActor (String) -> Void)?
    public var onDismiss: (@MainActor () -> Void)?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setupHintPill()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    public func render(model: SnapZonesModel) {
        self.model = model
        rebuildTiles()
        if let hoveredZoneID, !tiles.contains(where: { $0.zone.id == hoveredZoneID }) {
            self.hoveredZoneID = nil
        }
        needsDisplay = true
    }

    public func releaseCallbacks() {
        onSelectZone = nil
        onDismiss = nil
    }

    public override func layout() {
        super.layout()
        rebuildTiles()
        layoutHintPill()
    }

    public override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = trackingAreaRef {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseMoved, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingAreaRef = area
    }

    public override func mouseMoved(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let hit = hitTestZone(at: point)?.id
        if hit != hoveredZoneID {
            hoveredZoneID = hit
            needsDisplay = true
        }
    }

    public override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let hit = hitTestZone(at: point) {
            onSelectZone?(hit.id)
        } else {
            onDismiss?()
        }
    }

    /// Returns the smallest zone containing `point` so compact overlays (such as PiP) remain clickable.
    public func hitTestZone(at point: CGPoint) -> SnapZone? {
        let matches = tiles.filter { $0.rect.contains(point) }
        guard !matches.isEmpty else { return nil }
        return matches.min { lhs, rhs in
            let lhsArea = lhs.rect.width * lhs.rect.height
            let rhsArea = rhs.rect.width * rhs.rect.height
            return lhsArea < rhsArea
        }?.zone
    }

    public override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        SnapZonesMetrics.backdropScrimColor.setFill()
        dirtyRect.fill()

        // Draw larger background zones first so smaller zones (such as PiP) stay legible on top.
        let ordered = tiles.sorted { ($0.rect.width * $0.rect.height) > ($1.rect.width * $1.rect.height) }
        for tile in ordered {
            drawTile(tile, isHovered: tile.zone.id == hoveredZoneID)
        }
    }

    private func drawTile(_ tile: RenderedTile, isHovered: Bool) {
        let path = NSBezierPath(
            roundedRect: tile.rect,
            xRadius: SnapZonesMetrics.zoneCornerRadius,
            yRadius: SnapZonesMetrics.zoneCornerRadius
        )
        let fillColor = isHovered ? SnapZonesMetrics.zoneHoveredFillColor : SnapZonesMetrics.zoneFillColor
        let borderColor = isHovered ? SnapZonesMetrics.zoneHoveredBorderColor : SnapZonesMetrics.zoneBorderColor
        fillColor.setFill()
        path.fill()
        borderColor.setStroke()
        path.lineWidth = isHovered ? SnapZonesMetrics.zoneHoveredBorderWidth : SnapZonesMetrics.zoneBorderWidth
        path.stroke()

        if let digit = tile.digit {
            let badgeRect = CGRect(
                x: tile.rect.minX + SnapZonesMetrics.badgeInset,
                y: tile.rect.maxY - SnapZonesMetrics.badgeInset - SnapZonesMetrics.badgeSize,
                width: SnapZonesMetrics.badgeSize,
                height: SnapZonesMetrics.badgeSize
            )
            let badgePath = NSBezierPath(
                roundedRect: badgeRect,
                xRadius: SnapZonesMetrics.badgeCornerRadius,
                yRadius: SnapZonesMetrics.badgeCornerRadius
            )
            let badgeFill = isHovered ? SnapZonesMetrics.badgeHoveredFillColor : SnapZonesMetrics.badgeFillColor
            badgeFill.setFill()
            badgePath.fill()

            let digitText = NSAttributedString(
                string: "\(digit)",
                attributes: [
                    .font: SnapZonesMetrics.badgeFont,
                    .foregroundColor: SnapZonesMetrics.badgeTextColor,
                ]
            )
            let digitSize = digitText.size()
            let digitOrigin = CGPoint(
                x: badgeRect.midX - digitSize.width / SnapZonesMetrics.halfDivisor,
                y: badgeRect.midY - digitSize.height / SnapZonesMetrics.halfDivisor
            )
            digitText.draw(at: digitOrigin)
        }

        let title = NSAttributedString(
            string: tile.zone.name,
            attributes: [
                .font: SnapZonesMetrics.zoneTitleFont,
                .foregroundColor: SnapZonesMetrics.zoneTitleColor,
            ]
        )
        let subtitle = NSAttributedString(
            string: tile.zone.percentSummary,
            attributes: [
                .font: SnapZonesMetrics.zoneSubtitleFont,
                .foregroundColor: SnapZonesMetrics.zoneSubtitleColor,
            ]
        )
        let titleSize = title.size()
        let subtitleSize = subtitle.size()
        let stackHeight = titleSize.height + SnapZonesMetrics.labelStackGap + subtitleSize.height
        let centerY = tile.rect.midY
        let titleOrigin = CGPoint(
            x: max(
                tile.rect.minX + SnapZonesMetrics.labelPadH,
                tile.rect.midX - titleSize.width / SnapZonesMetrics.halfDivisor),
            y: centerY + stackHeight / SnapZonesMetrics.halfDivisor - titleSize.height
        )
        let subtitleOrigin = CGPoint(
            x: max(
                tile.rect.minX + SnapZonesMetrics.labelPadH,
                tile.rect.midX - subtitleSize.width / SnapZonesMetrics.halfDivisor),
            y: centerY - stackHeight / SnapZonesMetrics.halfDivisor
        )
        title.draw(at: titleOrigin)
        subtitle.draw(at: subtitleOrigin)
    }

    private func rebuildTiles() {
        tiles = model.allZones.enumerated().map { index, zone in
            let digit = index < SnapZonesMetrics.maxShortcutCount ? (index + 1) : nil
            return RenderedTile(
                zone: zone,
                rect: zone.targetFrame(in: bounds, gap: model.gap),
                digit: digit
            )
        }
    }

    private func setupHintPill() {
        hintPill.wantsLayer = true
        hintPill.layer?.cornerRadius = SnapZonesMetrics.hintPillRadius
        hintPill.layer?.borderWidth = SnapZonesMetrics.hintBorderWidth
        hintPill.layer?.backgroundColor = SnapZonesMetrics.hintBackground(for: self)
        hintPill.layer?.borderColor = SnapZonesMetrics.hintBorder(for: self)

        hintLabel.font = SnapZonesMetrics.hintFont
        hintLabel.textColor = SnapZonesMetrics.zoneTitleColor
        hintLabel.alignment = .center
        hintPill.addSubview(hintLabel)
        addSubview(hintPill)
        layoutHintPill()
    }

    private func layoutHintPill() {
        hintLabel.sizeToFit()
        let width = hintLabel.frame.width + SnapZonesMetrics.hintPillPadH * SnapZonesMetrics.halfDivisor
        let height = SnapZonesMetrics.hintPillHeight
        let x = (bounds.width - width) / SnapZonesMetrics.halfDivisor
        let y = bounds.height - SnapZonesMetrics.hintPillTopMargin - height
        hintPill.frame = NSRect(x: x.rounded(), y: y.rounded(), width: width.rounded(), height: height)
        hintLabel.frame = NSRect(
            x: SnapZonesMetrics.hintPillPadH,
            y: ((height - hintLabel.frame.height) / SnapZonesMetrics.halfDivisor).rounded(),
            width: hintLabel.frame.width,
            height: hintLabel.frame.height
        )
    }
}
