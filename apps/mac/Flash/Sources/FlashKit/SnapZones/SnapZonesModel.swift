import CoreGraphics
import Foundation

/// One normalized window snap region in top-left screen fraction space (`0.0...1.0`).
/// `y = 0` sits at the top edge of the visible display; `targetFrame(in:gap:)` projects onto AppKit
/// bottom-left `NSScreen.visibleFrame` coordinates with pixel alignment and overflow protection.
public struct SnapZone: Identifiable, Codable, Sendable, Equatable {
    public let id: String
    public var name: String
    public var x: Double
    public var y: Double
    public var width: Double
    public var height: Double
    public let isBuiltIn: Bool

    public init(
        id: String,
        name: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double,
        isBuiltIn: Bool = false
    ) {
        let clampedW = Self.clampSize(width)
        let clampedH = Self.clampSize(height)
        let clampedX = Self.clampOrigin(x, size: clampedW)
        let clampedY = Self.clampOrigin(y, size: clampedH)

        self.id = id
        self.name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        self.x = clampedX
        self.y = clampedY
        self.width = clampedW
        self.height = clampedH
        self.isBuiltIn = isBuiltIn
    }

    /// Clamps a normalized width or height fraction to `[minZoneFraction, 1.0]`.
    public static func clampSize(_ value: Double) -> Double {
        guard value.isFinite else { return SnapZonesMetrics.minZoneFraction }
        return min(SnapZonesMetrics.maxZoneFraction, max(SnapZonesMetrics.minZoneFraction, value))
    }

    /// Clamps a normalized x or y origin to `[0.0, 1.0 - size]` so the zone never overflows the display.
    public static func clampOrigin(_ value: Double, size: Double) -> Double {
        guard value.isFinite else { return 0 }
        let maxOrigin = max(0, SnapZonesMetrics.maxZoneFraction - size)
        return min(maxOrigin, max(0, value))
    }

    /// Compact percentage dimensions label such as `60% x 100%`.
    public var percentSummary: String {
        let wPct = Int((width * SnapZonesMetrics.percentScale).rounded())
        let hPct = Int((height * SnapZonesMetrics.percentScale).rounded())
        return "\(wPct)% \u{00D7} \(hPct)%"
    }

    /// Projects this normalized zone onto `visibleFrame` (AppKit bottom-left coordinates) with pixel
    /// rounding, symmetric inner/outer gaps, and strict clamping inside `visibleFrame`.
    public func targetFrame(in visibleFrame: CGRect, gap: CGFloat = SnapZonesMetrics.defaultGap) -> CGRect {
        guard visibleFrame.width > 0, visibleFrame.height > 0 else {
            return .zero
        }
        let boundedGap = min(SnapZonesMetrics.maxGap, max(SnapZonesMetrics.minGap, gap.isFinite ? gap : 0))
        let halfGap = boundedGap / SnapZonesMetrics.halfDivisor
        let eps = SnapZonesMetrics.edgeEpsilon

        let leftInset: CGFloat = x <= eps ? boundedGap : halfGap
        let rightInset: CGFloat = (x + width) >= (SnapZonesMetrics.maxZoneFraction - eps) ? boundedGap : halfGap
        let topInset: CGFloat = y <= eps ? boundedGap : halfGap
        let bottomInset: CGFloat = (y + height) >= (SnapZonesMetrics.maxZoneFraction - eps) ? boundedGap : halfGap

        let rawMinX = visibleFrame.minX + CGFloat(x) * visibleFrame.width
        let rawWidth = CGFloat(width) * visibleFrame.width
        let rawTopOffset = CGFloat(y) * visibleFrame.height
        let rawHeight = CGFloat(height) * visibleFrame.height
        let rawMinY = visibleFrame.maxY - rawTopOffset - rawHeight

        let maxHInset = max(0, rawWidth - SnapZonesMetrics.minProjectedSize)
        let totalHInset = leftInset + rightInset
        let scaleH: CGFloat = totalHInset > maxHInset && totalHInset > 0 ? (maxHInset / totalHInset) : 1
        let effLeft = leftInset * scaleH
        let effRight = rightInset * scaleH

        let maxVInset = max(0, rawHeight - SnapZonesMetrics.minProjectedSize)
        let totalVInset = topInset + bottomInset
        let scaleV: CGFloat = totalVInset > maxVInset && totalVInset > 0 ? (maxVInset / totalVInset) : 1
        let effBottom = bottomInset * scaleV
        let effTop = topInset * scaleV

        let minX = (rawMinX + effLeft).rounded()
        let maxX = (rawMinX + rawWidth - effRight).rounded()
        let minY = (rawMinY + effBottom).rounded()
        let maxY = (rawMinY + rawHeight - effTop).rounded()

        let clampedMinX = min(max(minX, visibleFrame.minX), visibleFrame.maxX - SnapZonesMetrics.minProjectedSize)
        let clampedMinY = min(max(minY, visibleFrame.minY), visibleFrame.maxY - SnapZonesMetrics.minProjectedSize)
        let clampedMaxX = max(clampedMinX + SnapZonesMetrics.minProjectedSize, min(maxX, visibleFrame.maxX))
        let clampedMaxY = max(clampedMinY + SnapZonesMetrics.minProjectedSize, min(maxY, visibleFrame.maxY))

        return CGRect(
            x: clampedMinX,
            y: clampedMinY,
            width: clampedMaxX - clampedMinX,
            height: clampedMaxY - clampedMinY
        )
    }
}

/// Persistence seam for user-defined custom snap zones (backed by `KeyValueStore` or in-memory JSON in tests).
@MainActor
public protocol SnapZonesStorage: AnyObject {
    func loadCustomZones() -> [SnapZone]
    func saveCustomZones(_ zones: [SnapZone])
}

/// In-memory JSON storage double for headless tests; exercises the real `Codable` serialization path.
@MainActor
public final class InMemorySnapZonesStorage: SnapZonesStorage {
    public private(set) var rawJSON: Data?

    public init(initialZones: [SnapZone] = []) {
        if !initialZones.isEmpty {
            saveCustomZones(initialZones)
        }
    }

    public func loadCustomZones() -> [SnapZone] {
        guard let rawJSON else { return [] }
        return (try? SnapZonesModel.decodeCustomZonesJSON(rawJSON)) ?? []
    }

    public func saveCustomZones(_ zones: [SnapZone]) {
        rawJSON = try? SnapZonesModel.encodeCustomZonesJSON(zones)
    }
}

/// `KeyValueStore`-backed JSON persistence for custom snap zones.
@MainActor
public final class KeyValueSnapZonesStorage: SnapZonesStorage {
    public static let storeKey = "snap_zones.custom_json"

    private let store: KeyValueStore

    public init(store: KeyValueStore) {
        self.store = store
    }

    public func loadCustomZones() -> [SnapZone] {
        guard let text = store.string(forKey: Self.storeKey),
            let data = text.data(using: .utf8)
        else {
            return []
        }
        return (try? SnapZonesModel.decodeCustomZonesJSON(data)) ?? []
    }

    public func saveCustomZones(_ zones: [SnapZone]) {
        guard let data = try? SnapZonesModel.encodeCustomZonesJSON(zones),
            let text = String(data: data, encoding: .utf8)
        else {
            return
        }
        store.set(text, forKey: Self.storeKey)
    }
}

/// Pure value-type state managing the 7 built-in pro snap zones, up to 24 custom zones,
/// `1...9` digit shortcuts, and JSON round-trip encoding/decoding.
public struct SnapZonesModel: Sendable, Equatable {
    /// Seven built-in pro window layouts covering standard, ultrawide, PiP, and focus workflows.
    public static let builtInZones: [SnapZone] = SnapZonesMetrics.builtInZoneSpecs.map { spec in
        SnapZone(
            id: spec.id,
            name: spec.name,
            x: spec.x,
            y: spec.y,
            width: spec.width,
            height: spec.height,
            isBuiltIn: true
        )
    }

    public private(set) var customZones: [SnapZone]
    public var gap: CGFloat

    public init(customZones: [SnapZone] = [], gap: CGFloat = SnapZonesMetrics.defaultGap) {
        self.customZones = Self.sanitizeCustomZones(customZones)
        self.gap = min(SnapZonesMetrics.maxGap, max(SnapZonesMetrics.minGap, gap.isFinite ? gap : 0))
    }

    /// All active zones in display order (built-in presets followed by user-defined custom zones).
    public var allZones: [SnapZone] {
        Self.builtInZones + customZones
    }

    /// Finds a zone by its stable identifier.
    public func zone(id: String) -> SnapZone? {
        allZones.first { $0.id == id }
    }

    /// Maps a 1-based digit shortcut (`1...9`) to its corresponding zone, or nil when out of range.
    public func zone(forShortcut digit: Int) -> SnapZone? {
        guard digit >= 1, digit <= SnapZonesMetrics.maxShortcutCount else { return nil }
        let index = digit - 1
        let zones = allZones
        guard index < zones.count else { return nil }
        return zones[index]
    }

    /// Returns the 1-based digit shortcut (`1...9`) assigned to `zoneID`, or nil if none.
    public func shortcutDigit(forZoneID zoneID: String) -> Int? {
        guard let index = allZones.firstIndex(where: { $0.id == zoneID }) else { return nil }
        let digit = index + 1
        return digit <= SnapZonesMetrics.maxShortcutCount ? digit : nil
    }

    /// Adds a custom snap zone when under `maxCustomZones` and `name` is non-empty.
    @discardableResult
    public mutating func addCustomZone(
        id: String? = nil,
        name: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double
    ) -> SnapZone? {
        guard customZones.count < SnapZonesMetrics.maxCustomZones else { return nil }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let resolvedID = id ?? "custom.\(UUID().uuidString.lowercased())"
        guard !Self.builtInZones.contains(where: { $0.id == resolvedID }),
            !customZones.contains(where: { $0.id == resolvedID })
        else {
            return nil
        }
        let zone = SnapZone(
            id: resolvedID,
            name: trimmed,
            x: x,
            y: y,
            width: width,
            height: height,
            isBuiltIn: false
        )
        customZones.append(zone)
        return zone
    }

    /// Updates an existing custom zone in place; built-in presets cannot be modified.
    @discardableResult
    public mutating func updateCustomZone(
        id: String,
        name: String,
        x: Double,
        y: Double,
        width: Double,
        height: Double
    ) -> SnapZone? {
        guard let index = customZones.firstIndex(where: { $0.id == id }) else { return nil }
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        let updated = SnapZone(
            id: id,
            name: trimmed,
            x: x,
            y: y,
            width: width,
            height: height,
            isBuiltIn: false
        )
        customZones[index] = updated
        return updated
    }

    /// Removes a custom zone by id; built-in presets are protected and return false.
    @discardableResult
    public mutating func deleteCustomZone(id: String) -> Bool {
        guard let index = customZones.firstIndex(where: { $0.id == id }) else { return false }
        customZones.remove(at: index)
        return true
    }

    /// Removes all custom zones, leaving only the 7 built-in presets.
    public mutating func resetCustomZones() {
        customZones.removeAll()
    }

    // MARK: JSON Serialization

    public func encodeCustomZonesJSON() throws -> Data {
        try Self.encodeCustomZonesJSON(customZones)
    }

    public static func encodeCustomZonesJSON(_ zones: [SnapZone]) throws -> Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.sortedKeys]
        return try encoder.encode(sanitizeCustomZones(zones))
    }

    public static func decodeCustomZonesJSON(_ data: Data) throws -> [SnapZone] {
        let decoded = try JSONDecoder().decode([SnapZone].self, from: data)
        return sanitizeCustomZones(decoded)
    }

    private static func sanitizeCustomZones(_ zones: [SnapZone]) -> [SnapZone] {
        let builtInIDs = Set(builtInZones.map(\.id))
        var seen: Set<String> = []
        var clean: [SnapZone] = []
        clean.reserveCapacity(min(zones.count, SnapZonesMetrics.maxCustomZones))
        for raw in zones {
            guard clean.count < SnapZonesMetrics.maxCustomZones else { break }
            let trimmed = raw.name.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, !raw.id.isEmpty, !builtInIDs.contains(raw.id), !seen.contains(raw.id) else {
                continue
            }
            seen.insert(raw.id)
            clean.append(
                SnapZone(
                    id: raw.id,
                    name: trimmed,
                    x: raw.x,
                    y: raw.y,
                    width: raw.width,
                    height: raw.height,
                    isBuiltIn: false
                )
            )
        }
        return clean
    }
}
