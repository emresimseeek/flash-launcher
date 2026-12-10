import AppKit
import Foundation

/// Immutable snapshot of one floating pinned image overlay.
public struct PinOverlayItem: Equatable, Sendable {
    public let id: UUID
    /// Base content size at 1.0x scale (aspect-preserved and fitted to `defaultMaxEdge`).
    public let baseSize: NSSize
    /// Current zoom factor clamped to `[minScale, maxScale]`.
    public var scale: CGFloat
    /// Current window opacity clamped to `[minOpacity, maxOpacity]`.
    public var opacity: CGFloat

    public init(
        id: UUID = UUID(),
        baseSize: NSSize,
        scale: CGFloat = PinOverlayMetrics.defaultScale,
        opacity: CGFloat = PinOverlayMetrics.defaultOpacity
    ) {
        self.id = id
        self.baseSize = baseSize
        self.scale = Self.clampScale(scale)
        self.opacity = Self.clampOpacity(opacity)
    }

    /// Clamps `value` to `[PinOverlayMetrics.minScale, PinOverlayMetrics.maxScale]`.
    public static func clampScale(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return PinOverlayMetrics.defaultScale }
        return min(max(value, PinOverlayMetrics.minScale), PinOverlayMetrics.maxScale)
    }

    /// Clamps `value` to `[PinOverlayMetrics.minOpacity, PinOverlayMetrics.maxOpacity]`.
    public static func clampOpacity(_ value: CGFloat) -> CGFloat {
        guard value.isFinite else { return PinOverlayMetrics.defaultOpacity }
        return min(max(value, PinOverlayMetrics.minOpacity), PinOverlayMetrics.maxOpacity)
    }

    /// Computes the initial 1.0x panel size for an image, fitting within `maxEdge` while
    /// respecting `minEdge` and preserving aspect ratio.
    public static func initialContentSize(
        for imageSize: NSSize,
        maxEdge: CGFloat = PinOverlayMetrics.defaultMaxEdge,
        minEdge: CGFloat = PinOverlayMetrics.minEdge
    ) -> NSSize {
        let rawW = imageSize.width
        let rawH = imageSize.height
        guard rawW.isFinite, rawH.isFinite, rawW > 0, rawH > 0 else {
            return NSSize(width: PinOverlayMetrics.fallbackWidth, height: PinOverlayMetrics.fallbackHeight)
        }
        var width = rawW
        var height = rawH
        let longest = max(width, height)
        if longest > maxEdge {
            let ratio = maxEdge / longest
            width *= ratio
            height *= ratio
        }
        let shortest = min(width, height)
        if shortest < minEdge {
            let ratio = minEdge / shortest
            let scaledW = width * ratio
            let scaledH = height * ratio
            if max(scaledW, scaledH) <= maxEdge {
                width = scaledW
                height = scaledH
            } else {
                width = max(width, minEdge)
                height = max(height, minEdge)
            }
        }
        return NSSize(width: width.rounded(), height: height.rounded())
    }

    /// Current panel size at `scale`, never collapsing below `PinOverlayMetrics.minEdge`.
    public var scaledSize: NSSize {
        let scaledW = (baseSize.width * scale).rounded()
        let scaledH = (baseSize.height * scale).rounded()
        return NSSize(
            width: max(scaledW, PinOverlayMetrics.minEdge),
            height: max(scaledH, PinOverlayMetrics.minEdge)
        )
    }

    /// Formatted zoom percentage, e.g. `"100%"`.
    public var scaleText: String {
        let pct = Int((scale * PinOverlayMetrics.percentMultiplier).rounded())
        return "\(pct)%"
    }

    /// Formatted opacity percentage, e.g. `"80%"`.
    public var opacityText: String {
        let pct = Int((opacity * PinOverlayMetrics.percentMultiplier).rounded())
        return "\(pct)%"
    }

    /// Compact summary shown in the hover HUD badge.
    public var hudBadgeText: String {
        let opacityPct = Int((opacity * PinOverlayMetrics.percentMultiplier).rounded())
        let fullPct = Int(PinOverlayMetrics.percentMultiplier)
        if opacityPct >= fullPct {
            return scaleText
        }
        return "\(scaleText) \u{00B7} \(opacityText)"
    }

    public mutating func setScale(_ value: CGFloat) {
        scale = Self.clampScale(value)
    }

    public mutating func zoom(by delta: CGFloat) {
        scale = Self.clampScale(scale + delta)
    }

    public mutating func resetScale() {
        scale = PinOverlayMetrics.defaultScale
    }

    public mutating func setOpacity(_ value: CGFloat) {
        opacity = Self.clampOpacity(value)
    }

    public mutating func adjustOpacity(by delta: CGFloat) {
        opacity = Self.clampOpacity(opacity + delta)
    }

    public mutating func resetOpacity() {
        opacity = PinOverlayMetrics.defaultOpacity
    }

    /// Computes a centered, gently cascaded frame inside `visibleFrame` for the `slotIndex`-th pin.
    public static func cascadedFrame(size: NSSize, slotIndex: Int, visibleFrame: NSRect) -> NSRect {
        let clampedW = min(
            size.width, max(visibleFrame.width - PinOverlayMetrics.screenMargin, PinOverlayMetrics.minEdge))
        let clampedH = min(
            size.height, max(visibleFrame.height - PinOverlayMetrics.screenMargin, PinOverlayMetrics.minEdge))
        let step = CGFloat(slotIndex % PinOverlayMetrics.maxCount) * PinOverlayMetrics.cascadeStep
        let centerX = visibleFrame.midX - clampedW / PinOverlayMetrics.halfDivisor + step
        let centerY = visibleFrame.midY - clampedH / PinOverlayMetrics.halfDivisor - step
        let minX = visibleFrame.minX + PinOverlayMetrics.screenMargin / PinOverlayMetrics.halfDivisor
        let maxX = max(
            minX, visibleFrame.maxX - clampedW - PinOverlayMetrics.screenMargin / PinOverlayMetrics.halfDivisor)
        let minY = visibleFrame.minY + PinOverlayMetrics.screenMargin / PinOverlayMetrics.halfDivisor
        let maxY = max(
            minY, visibleFrame.maxY - clampedH - PinOverlayMetrics.screenMargin / PinOverlayMetrics.halfDivisor)
        let originX = min(max(centerX, minX), maxX).rounded()
        let originY = min(max(centerY, minY), maxY).rounded()
        return NSRect(x: originX, y: originY, width: clampedW, height: clampedH)
    }

    /// Computes a resized frame keeping `currentFrame`'s center anchored and clamped inside `visibleFrame`.
    public static func resizedFrame(from currentFrame: NSRect, newSize: NSSize, visibleFrame: NSRect) -> NSRect {
        let clampedW = min(
            newSize.width, max(visibleFrame.width - PinOverlayMetrics.screenMargin, PinOverlayMetrics.minEdge))
        let clampedH = min(
            newSize.height, max(visibleFrame.height - PinOverlayMetrics.screenMargin, PinOverlayMetrics.minEdge))
        let rawX = currentFrame.midX - clampedW / PinOverlayMetrics.halfDivisor
        let rawY = currentFrame.midY - clampedH / PinOverlayMetrics.halfDivisor
        let maxX = max(visibleFrame.minX, visibleFrame.maxX - clampedW)
        let maxY = max(visibleFrame.minY, visibleFrame.maxY - clampedH)
        let originX = min(max(rawX, visibleFrame.minX), maxX).rounded()
        let originY = min(max(rawY, visibleFrame.minY), maxY).rounded()
        return NSRect(x: originX, y: originY, width: clampedW, height: clampedH)
    }
}

/// Pure, ordered state store for all currently pinned overlays, enforcing the FIFO `maxCount` cap.
public struct PinOverlayModel: Equatable, Sendable {
    public let maxCount: Int
    public private(set) var items: [PinOverlayItem] = []

    public init(maxCount: Int = PinOverlayMetrics.maxCount) {
        self.maxCount = maxCount > 0 ? maxCount : PinOverlayMetrics.maxCount
    }

    public var count: Int { items.count }
    public var isEmpty: Bool { items.isEmpty }

    public func item(id: UUID) -> PinOverlayItem? {
        items.first { $0.id == id }
    }

    /// Adds a new pinned item for `imageSize`. Returns the created item and any evicted oldest ID.
    @discardableResult
    public mutating func add(imageSize: NSSize, id: UUID = UUID()) -> (added: PinOverlayItem, evictedID: UUID?) {
        var evictedID: UUID?
        if items.count >= maxCount {
            evictedID = items.removeFirst().id
        }
        let baseSize = PinOverlayItem.initialContentSize(for: imageSize)
        let item = PinOverlayItem(id: id, baseSize: baseSize)
        items.append(item)
        return (item, evictedID)
    }

    /// Removes the item with `id`; returns true when an item was removed.
    @discardableResult
    public mutating func remove(id: UUID) -> Bool {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return false }
        items.remove(at: index)
        return true
    }

    /// Removes all pinned items and returns their IDs in order.
    @discardableResult
    public mutating func removeAll() -> [UUID] {
        let removed = items.map(\.id)
        items.removeAll()
        return removed
    }

    @discardableResult
    public mutating func update(id: UUID, _ mutate: (inout PinOverlayItem) -> Void) -> PinOverlayItem? {
        guard let index = items.firstIndex(where: { $0.id == id }) else { return nil }
        mutate(&items[index])
        return items[index]
    }
}
