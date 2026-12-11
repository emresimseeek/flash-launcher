import CoreGraphics
import Foundation

/// How a frame was added to the Scrolling Capture Stitcher queue.
public enum ScrollFrameSourceKind: String, Equatable, Sendable {
    case clipboard
    case file
    case drop
    case capture
    case autoScroll

    public var label: String {
        switch self {
        case .clipboard:
            return "Clipboard"
        case .file:
            return "File"
        case .drop:
            return "Drop"
        case .capture:
            return "Capture"
        case .autoScroll:
            return "Auto-Scroll"
        }
    }
}

/// One queued frame held in memory (never stores file paths or clipboard strings).
public struct ScrollStitcherFrame: Identifiable, Sendable {
    public let id: UUID
    public let image: CGImage
    public let width: Int
    public let height: Int
    public let sourceKind: ScrollFrameSourceKind
    public var detectedOverlapPx: Int
    public var manualOverlapDeltaPx: Int
    public var confidencePercent: Int

    public init(
        id: UUID = UUID(),
        image: CGImage,
        sourceKind: ScrollFrameSourceKind,
        detectedOverlapPx: Int = 0,
        manualOverlapDeltaPx: Int = 0,
        confidencePercent: Int = 0
    ) {
        self.id = id
        self.image = image
        self.width = image.width
        self.height = image.height
        self.sourceKind = sourceKind
        self.detectedOverlapPx = max(0, detectedOverlapPx)
        self.manualOverlapDeltaPx = manualOverlapDeltaPx
        self.confidencePercent = confidencePercent
    }

    /// Effective vertical overlap applied to this frame when stitched below the preceding frame.
    public var effectiveOverlapPx: Int {
        max(0, detectedOverlapPx + manualOverlapDeltaPx)
    }
}

/// Lightweight UI summary for one queued frame (no raw paths or pixel buffers).
public struct ScrollStitcherFrameSummary: Equatable, Sendable, Identifiable {
    public let id: UUID
    public let index: Int
    public let width: Int
    public let height: Int
    public let sourceKind: ScrollFrameSourceKind
    public let effectiveOverlapPx: Int
    public let manualOverlapDeltaPx: Int
    public let confidencePercent: Int

    public init(
        id: UUID,
        index: Int,
        width: Int,
        height: Int,
        sourceKind: ScrollFrameSourceKind,
        effectiveOverlapPx: Int,
        manualOverlapDeltaPx: Int,
        confidencePercent: Int
    ) {
        self.id = id
        self.index = index
        self.width = width
        self.height = height
        self.sourceKind = sourceKind
        self.effectiveOverlapPx = effectiveOverlapPx
        self.manualOverlapDeltaPx = manualOverlapDeltaPx
        self.confidencePercent = confidencePercent
    }
}

/// Renderable snapshot handed from `ScrollStitcherController` to the overlay panel.
public struct ScrollStitcherSnapshot: Equatable, Sendable {
    public let isShown: Bool
    public let frames: [ScrollStitcherFrameSummary]
    public let selectedIndex: Int
    public let stickyHeaderPx: Int
    public let stickyFooterPx: Int
    public let estimatedWidth: Int
    public let estimatedHeight: Int
    public let totalOverlapPx: Int
    public let wasHeightClamped: Bool
    public let statusMessage: String?
    public let summaryText: String
    public let isAutoScrolling: Bool

    public init(
        isShown: Bool,
        frames: [ScrollStitcherFrameSummary],
        selectedIndex: Int,
        stickyHeaderPx: Int,
        stickyFooterPx: Int,
        estimatedWidth: Int,
        estimatedHeight: Int,
        totalOverlapPx: Int,
        wasHeightClamped: Bool,
        statusMessage: String?,
        summaryText: String,
        isAutoScrolling: Bool = false
    ) {
        self.isShown = isShown
        self.frames = frames
        self.selectedIndex = selectedIndex
        self.stickyHeaderPx = stickyHeaderPx
        self.stickyFooterPx = stickyFooterPx
        self.estimatedWidth = estimatedWidth
        self.estimatedHeight = estimatedHeight
        self.totalOverlapPx = totalOverlapPx
        self.wasHeightClamped = wasHeightClamped
        self.statusMessage = statusMessage
        self.summaryText = summaryText
        self.isAutoScrolling = isAutoScrolling
    }
}

/// Pure `@MainActor` state machine for the Scrolling Capture Stitcher HUD.
/// Enforces the `32`-frame and `16_384 px` OOM safety caps, automatically recalculates
/// pixel-accurate vertical overlaps on every edit, and exposes privacy-safe summaries.
@MainActor
public final class ScrollStitcherModel {
    public private(set) var isShown: Bool = false
    public private(set) var isAutoScrolling: Bool = false
    public private(set) var frames: [ScrollStitcherFrame] = []
    public private(set) var selectedIndex: Int = 0
    public private(set) var stickyHeaderPx: Int = 0
    public private(set) var stickyFooterPx: Int = 0
    public private(set) var statusMessage: String?

    public init() {}

    /// Privacy-safe menu summary (numeric counts only, never file paths or clipboard text).
    public var summaryText: String {
        guard !frames.isEmpty else { return "Scroll Stitcher" }
        let est = currentEstimate()
        let noun = frames.count == 1 ? "frame" : "frames"
        return "Scroll Stitcher \u{00B7} \(frames.count) \(noun) \u{00B7} \(est.height)px"
    }

    public func setShown(_ shown: Bool) {
        isShown = shown
    }

    public func setAutoScrolling(_ running: Bool) {
        isAutoScrolling = running
    }

    /// Appends a frame if under the `32`-frame OOM cap and runs overlap detection against the prior frame.
    @discardableResult
    public func appendFrame(_ image: CGImage, source: ScrollFrameSourceKind) -> Bool {
        guard frames.count < ScrollStitcherMetrics.maxFrames else {
            statusMessage = "Frame limit reached (\(ScrollStitcherMetrics.maxFrames) max)"
            return false
        }
        let match: ScrollOverlapMatch
        if let previous = frames.last {
            match = ScrollStitcherEngine.detectVerticalOverlap(
                top: previous.image,
                bottom: image,
                stickyHeaderPx: stickyHeaderPx,
                stickyFooterPx: stickyFooterPx
            )
        } else {
            match = ScrollOverlapMatch(overlapPx: 0, confidencePercent: ScrollStitcherMetrics.percentScale)
        }
        return appendFrame(image, source: source, precomputedMatch: match)
    }

    /// Appends a frame using an overlap match already computed off the main actor.
    @discardableResult
    public func appendFrame(
        _ image: CGImage,
        source: ScrollFrameSourceKind,
        precomputedMatch: ScrollOverlapMatch
    ) -> Bool {
        guard frames.count < ScrollStitcherMetrics.maxFrames else {
            statusMessage = "Frame limit reached (\(ScrollStitcherMetrics.maxFrames) max)"
            return false
        }
        let isFirst = frames.isEmpty
        let frame = ScrollStitcherFrame(
            image: image,
            sourceKind: source,
            detectedOverlapPx: isFirst ? 0 : precomputedMatch.overlapPx,
            manualOverlapDeltaPx: 0,
            confidencePercent: isFirst ? ScrollStitcherMetrics.percentScale : precomputedMatch.confidencePercent
        )
        frames.append(frame)
        selectedIndex = frames.count - 1
        let est = currentEstimate()
        if est.wasClamped {
            statusMessage = "Output height clamped to \(ScrollStitcherMetrics.maxOutputHeight) px"
        } else {
            statusMessage = "Added frame #\(frames.count) (\(image.width)\u{00D7}\(image.height))"
        }
        return true
    }

    /// Reorders frame at `index` up (`up == true`) or down (`up == false`) and recomputes overlaps.
    @discardableResult
    public func moveFrame(at index: Int, up: Bool) -> Bool {
        guard moveFrameDeferringOverlap(at: index, up: up) else { return false }
        recomputeAllOverlaps(resetManualDeltas: true)
        return true
    }

    /// Reorders frame at `index` without running overlap computation on the main actor.
    @discardableResult
    public func moveFrameDeferringOverlap(at index: Int, up: Bool) -> Bool {
        guard frames.indices.contains(index) else { return false }
        let destination = up ? index - 1 : index + 1
        guard frames.indices.contains(destination) else { return false }
        frames.swapAt(index, destination)
        selectedIndex = destination
        statusMessage = "Reordered frame to #\(destination + 1)"
        return true
    }

    /// Deletes a single queued frame and recomputes neighboring overlaps.
    @discardableResult
    public func removeFrame(at index: Int) -> Bool {
        guard removeFrameDeferringOverlap(at: index) else { return false }
        recomputeAllOverlaps(resetManualDeltas: false)
        return true
    }

    /// Deletes a single queued frame without running overlap computation on the main actor.
    @discardableResult
    public func removeFrameDeferringOverlap(at index: Int) -> Bool {
        guard frames.indices.contains(index) else { return false }
        frames.remove(at: index)
        if frames.isEmpty {
            selectedIndex = 0
        } else {
            selectedIndex = min(selectedIndex, frames.count - 1)
        }
        statusMessage = frames.isEmpty ? "Cleared all frames" : "Removed frame"
        return true
    }

    /// Applies manual `+/- 4 px` fine-tuning to the overlap of frame at `index` (`index >= 1`).
    @discardableResult
    public func adjustOverlap(at index: Int, deltaPx: Int) -> Bool {
        guard index > 0, frames.indices.contains(index) else { return false }
        let maxUsable = max(0, frames[index].height - stickyHeaderPx - 1)
        let current = frames[index].effectiveOverlapPx
        let target = min(max(0, current + deltaPx), maxUsable)
        frames[index].manualOverlapDeltaPx = target - frames[index].detectedOverlapPx
        statusMessage = "Frame #\(index + 1) overlap adjusted to \(target) px"
        return true
    }

    /// Adjusts sticky top header crop (`0...160 px`) and recomputes all pair overlaps.
    public func setStickyHeaderPx(_ pixels: Int) {
        guard setStickyHeaderDeferringOverlap(pixels) else { return }
        recomputeAllOverlaps(resetManualDeltas: false)
    }

    /// Adjusts sticky top header crop (`0...160 px`) without running overlap computation on main.
    @discardableResult
    public func setStickyHeaderDeferringOverlap(_ pixels: Int) -> Bool {
        let clamped = min(max(0, pixels), ScrollStitcherMetrics.maxStickyCropPx)
        guard clamped != stickyHeaderPx else { return false }
        stickyHeaderPx = clamped
        statusMessage = "Sticky header crop set to \(clamped) px"
        return true
    }

    /// Adjusts sticky bottom footer crop (`0...160 px`) and recomputes all pair overlaps.
    public func setStickyFooterPx(_ pixels: Int) {
        guard setStickyFooterDeferringOverlap(pixels) else { return }
        recomputeAllOverlaps(resetManualDeltas: false)
    }

    /// Adjusts sticky bottom footer crop (`0...160 px`) without running overlap computation on main.
    @discardableResult
    public func setStickyFooterDeferringOverlap(_ pixels: Int) -> Bool {
        let clamped = min(max(0, pixels), ScrollStitcherMetrics.maxStickyCropPx)
        guard clamped != stickyFooterPx else { return false }
        stickyFooterPx = clamped
        statusMessage = "Sticky footer crop set to \(clamped) px"
        return true
    }

    /// Applies overlap matches computed off the main actor to the current frame sequence.
    public func applyComputedOverlaps(_ matches: [ScrollOverlapMatch], resetManualDeltas: Bool) {
        guard !frames.isEmpty else { return }
        frames[0].detectedOverlapPx = 0
        frames[0].confidencePercent = ScrollStitcherMetrics.percentScale
        if resetManualDeltas {
            frames[0].manualOverlapDeltaPx = 0
        }
        guard frames.count > 1 else { return }
        for idx in 1..<frames.count {
            if idx < matches.count {
                frames[idx].detectedOverlapPx = matches[idx].overlapPx
                frames[idx].confidencePercent = matches[idx].confidencePercent
            } else {
                frames[idx].detectedOverlapPx = 0
                frames[idx].confidencePercent = 0
            }
            if resetManualDeltas {
                frames[idx].manualOverlapDeltaPx = 0
            }
        }
    }

    @discardableResult
    public func selectIndex(_ index: Int) -> Bool {
        guard frames.indices.contains(index) else { return false }
        selectedIndex = index
        return true
    }

    /// Builds the final vertically stitched `CGImage` from the queued frames.
    public func buildStitchedOutput() -> ScrollStitchOutput? {
        guard !frames.isEmpty else { return nil }
        let images = frames.map(\.image)
        let overlaps = frames.enumerated().map { idx, frame in
            idx == 0 ? 0 : frame.effectiveOverlapPx
        }
        return ScrollStitcherEngine.stitchFrames(
            images,
            overlaps: overlaps,
            stickyHeaderPx: stickyHeaderPx,
            stickyFooterPx: stickyFooterPx
        )
    }

    public func clearFrames() {
        frames.removeAll()
        selectedIndex = 0
        statusMessage = "Cleared all frames"
    }

    public func setStatus(_ message: String?) {
        statusMessage = message
    }

    public func clearForShutdown() {
        isShown = false
        isAutoScrolling = false
        frames.removeAll()
        selectedIndex = 0
        statusMessage = nil
    }

    public func snapshot() -> ScrollStitcherSnapshot {
        let est = currentEstimate()
        let summaries = frames.enumerated().map { idx, frame in
            ScrollStitcherFrameSummary(
                id: frame.id,
                index: idx,
                width: frame.width,
                height: frame.height,
                sourceKind: frame.sourceKind,
                effectiveOverlapPx: idx == 0 ? 0 : frame.effectiveOverlapPx,
                manualOverlapDeltaPx: idx == 0 ? 0 : frame.manualOverlapDeltaPx,
                confidencePercent: idx == 0 ? ScrollStitcherMetrics.percentScale : frame.confidencePercent
            )
        }
        return ScrollStitcherSnapshot(
            isShown: isShown,
            frames: summaries,
            selectedIndex: selectedIndex,
            stickyHeaderPx: stickyHeaderPx,
            stickyFooterPx: stickyFooterPx,
            estimatedWidth: est.width,
            estimatedHeight: est.height,
            totalOverlapPx: est.totalOverlapPx,
            wasHeightClamped: est.wasClamped,
            statusMessage: statusMessage,
            summaryText: summaryText,
            isAutoScrolling: isAutoScrolling
        )
    }

    private func currentEstimate() -> (width: Int, height: Int, totalOverlapPx: Int, wasClamped: Bool) {
        let sizes = frames.map { (width: $0.width, height: $0.height) }
        let overlaps = frames.enumerated().map { idx, frame in
            idx == 0 ? 0 : frame.effectiveOverlapPx
        }
        return ScrollStitcherEngine.estimatedDimensions(
            frameSizes: sizes,
            overlaps: overlaps,
            stickyHeaderPx: stickyHeaderPx,
            stickyFooterPx: stickyFooterPx
        )
    }

    private func recomputeAllOverlaps(resetManualDeltas: Bool) {
        guard !frames.isEmpty else { return }
        frames[0].detectedOverlapPx = 0
        frames[0].confidencePercent = ScrollStitcherMetrics.percentScale
        if resetManualDeltas {
            frames[0].manualOverlapDeltaPx = 0
        }
        guard frames.count > 1 else { return }
        for idx in 1..<frames.count {
            let match = ScrollStitcherEngine.detectVerticalOverlap(
                top: frames[idx - 1].image,
                bottom: frames[idx].image,
                stickyHeaderPx: stickyHeaderPx,
                stickyFooterPx: stickyFooterPx
            )
            frames[idx].detectedOverlapPx = match.overlapPx
            frames[idx].confidencePercent = match.confidencePercent
            if resetManualDeltas {
                frames[idx].manualOverlapDeltaPx = 0
            }
        }
    }
}
