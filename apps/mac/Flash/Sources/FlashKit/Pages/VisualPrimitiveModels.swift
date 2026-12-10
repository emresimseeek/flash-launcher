import FlashCore
import Foundation

/// Parsed API 1.14 composable visual primitives for a plugin result block.
public struct PluginVisualsState: Equatable, Sendable {
    public struct Gauge: Equatable, Sendable {
        public let display: String
        public let label: String
        public let permille: UInt16
        public let angleDecideg: UInt16
        public let tone: UInt32
        public let isSpeedMbps: Bool
    }

    public struct RangeBar: Equatable, Sendable {
        public let startPermille: UInt16
        public let endPermille: UInt16
        public let lowLabel: String
        public let highLabel: String
        public let tone: UInt32
    }

    public struct Compass: Equatable, Sendable {
        public let degrees: UInt16
        public let label: String
        public let sublabel: String
        public let tone: UInt32
    }

    public struct ArcGauge: Equatable, Sendable {
        public let permille: UInt16
        public let label: String
        public let tone: UInt32
    }

    public struct StripItem: Equatable, Sendable {
        public let label: String
        public let value: String
        public let icon: String
        public let tone: UInt32
    }

    public struct Contrast: Equatable, Sendable {
        public let foregroundHex: String
        public let backgroundHex: String
        public let sample: String
        public let ratioX100: UInt32
        public let passFlags: UInt32

        public var passesAANormal: Bool { (passFlags & 1) != 0 }
        public var passesAALarge: Bool { (passFlags & 2) != 0 }
        public var passesAAANormal: Bool { (passFlags & 4) != 0 }
        public var passesAAALarge: Bool { (passFlags & 8) != 0 }

        public var formattedRatio: String {
            let whole = ratioX100 / 100
            let frac = ratioX100 % 100
            return String(format: "%u.%02u:1", whole, frac)
        }
    }

    public struct ImagePreview: Equatable, Sendable {
        public let src: String
        public let checkerboard: Bool
        public let caption: String
    }

    public struct Placement: Equatable, Sendable {
        public let x: UInt8
        public let y: UInt8
        public let w: UInt8
        public let h: UInt8
    }

    public struct Backdrop: Equatable, Sendable {
        public let tokenId: UInt32
        public let name: String
    }

    public struct Progress: Equatable, Sendable {
        public let permille: UInt16
        public let label: String
        public let tone: UInt32
    }

    public struct Timeline: Equatable, Sendable {
        public let startLabel: String
        public let endLabel: String
        public let permille: UInt16
        public let tone: UInt32
    }

    public struct Countdown: Equatable, Sendable {
        public let targetEpochMs: Int64
        public let totalSecs: UInt32
        public let label: String
        public let tone: UInt32

        /// Formats remaining time from `nowEpochMs` as `MM:SS` or `H:MM:SS` without plugin RPCs.
        public func formattedRemaining(nowEpochMs: Int64) -> String {
            let delta = targetEpochMs - nowEpochMs
            let remSecs = max(
                0,
                (delta + VisualPrimitiveMetrics.countdownRoundUpMs) / VisualPrimitiveMetrics.msPerSecond
            )
            let hours = remSecs / VisualPrimitiveMetrics.secondsPerHour
            let mins = (remSecs % VisualPrimitiveMetrics.secondsPerHour) / VisualPrimitiveMetrics.secondsPerMinute
            let secs = remSecs % VisualPrimitiveMetrics.secondsPerMinute
            if hours > 0 {
                return String(format: "%d:%02d:%02d", hours, mins, secs)
            }
            return String(format: "%02d:%02d", mins, secs)
        }
    }

    public struct DocumentPage: Equatable, Sendable {
        public let path: String
        public let page: UInt32
        public let totalPages: UInt32
        public let caption: String
    }

    public struct RowHierarchy: Equatable, Sendable {
        public let indent: UInt8
        public let disclosure: UInt32
    }

    public let gaugesByRow: [Int: Gauge]
    public let rangesByRow: [Int: RangeBar]
    public let compassesByRow: [Int: Compass]
    public let arcsByRow: [Int: ArcGauge]
    public let stripsByRow: [Int: [StripItem]]
    public let contrastsByRow: [Int: Contrast]
    public let imagesByRow: [Int: ImagePreview]
    public let placementsByRow: [Int: Placement]
    public let backdrop: Backdrop?
    public let progress: Progress?
    public let timelinesByRow: [Int: Timeline]
    public let countdownsByRow: [Int: Countdown]
    public let documentPagesByRow: [Int: DocumentPage]
    public let hierarchyByRow: [Int: RowHierarchy]

    public var isEmpty: Bool {
        gaugesByRow.isEmpty && rangesByRow.isEmpty && compassesByRow.isEmpty && arcsByRow.isEmpty
            && stripsByRow.isEmpty && contrastsByRow.isEmpty && imagesByRow.isEmpty
            && placementsByRow.isEmpty && backdrop == nil && progress == nil
            && timelinesByRow.isEmpty && countdownsByRow.isEmpty && documentPagesByRow.isEmpty
            && hierarchyByRow.isEmpty
    }

    public init(records: [LayoutRecord] = []) {
        var gauges: [Int: Gauge] = [:]
        var ranges: [Int: RangeBar] = [:]
        var compasses: [Int: Compass] = [:]
        var arcs: [Int: ArcGauge] = [:]
        var strips: [Int: [StripItem]] = [:]
        var contrasts: [Int: Contrast] = [:]
        var images: [Int: ImagePreview] = [:]
        var placements: [Int: Placement] = [:]
        var backdrop: Backdrop?
        var progress: Progress?
        var timelines: [Int: Timeline] = [:]
        var countdowns: [Int: Countdown] = [:]
        var docPages: [Int: DocumentPage] = [:]
        var hierarchy: [Int: RowHierarchy] = [:]

        for rec in records {
            let row = Int(rec.row)
            switch rec.kind {
            case .gauge:
                gauges[row] = Gauge(
                    display: rec.text,
                    label: rec.imageRef,
                    permille: UInt16(min(rec.count & 0xFFFF, 1000)),
                    angleDecideg: UInt16(min((rec.count >> 16) & 0xFFFF, 3600)),
                    tone: rec.flags & 0xFF,
                    isSpeedMbps: ((rec.flags >> 8) & 0xFF) == 1
                )
            case .rangeBar:
                ranges[row] = RangeBar(
                    startPermille: UInt16(min((rec.count >> 16) & 0xFFFF, 1000)),
                    endPermille: UInt16(min(rec.count & 0xFFFF, 1000)),
                    lowLabel: rec.text,
                    highLabel: rec.imageRef,
                    tone: rec.flags
                )
            case .compass:
                compasses[row] = Compass(
                    degrees: UInt16(rec.count % 360),
                    label: rec.text,
                    sublabel: rec.imageRef,
                    tone: rec.flags
                )
            case .arcGauge:
                arcs[row] = ArcGauge(
                    permille: UInt16(min(rec.count, 1000)),
                    label: rec.text,
                    tone: rec.flags
                )
            case .strip:
                let parts = rec.text.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
                let lbl = parts.first.map(String.init) ?? ""
                let val = parts.count > 1 ? String(parts[1]) : ""
                strips[row, default: []].append(
                    StripItem(label: lbl, value: val, icon: rec.imageRef, tone: rec.flags)
                )
            case .contrast:
                let parts = rec.text.split(separator: "\t", maxSplits: 1, omittingEmptySubsequences: false)
                let fg = parts.first.map(String.init) ?? "#FFFFFF"
                let bg = parts.count > 1 ? String(parts[1]) : "#000000"
                contrasts[row] = Contrast(
                    foregroundHex: fg,
                    backgroundHex: bg,
                    sample: rec.imageRef.isEmpty ? "Aa" : rec.imageRef,
                    ratioX100: rec.count,
                    passFlags: rec.flags
                )
            case .imagePreview:
                images[row] = ImagePreview(
                    src: rec.imageRef,
                    checkerboard: (rec.flags & 1) != 0,
                    caption: rec.text
                )
            case .placement:
                placements[row] = Placement(
                    x: UInt8((rec.flags >> 8) & 0xFF),
                    y: UInt8(rec.flags & 0xFF),
                    w: UInt8((rec.count >> 8) & 0xFF),
                    h: UInt8(rec.count & 0xFF)
                )
            case .backdrop:
                backdrop = Backdrop(tokenId: rec.flags, name: rec.text)
            case .progress:
                progress = Progress(
                    permille: UInt16(min(rec.count, 1000)),
                    label: rec.text,
                    tone: rec.flags
                )
            case .timeline:
                timelines[row] = Timeline(
                    startLabel: rec.text,
                    endLabel: rec.imageRef,
                    permille: UInt16(min(rec.count, 1000)),
                    tone: rec.flags
                )
            case .countdown:
                let target = Int64(rec.text) ?? 0
                countdowns[row] = Countdown(
                    targetEpochMs: target,
                    totalSecs: rec.count,
                    label: rec.imageRef,
                    tone: rec.flags
                )
            case .documentPage:
                docPages[row] = DocumentPage(
                    path: rec.imageRef,
                    page: rec.count,
                    totalPages: rec.flags,
                    caption: rec.text
                )
            case .rowHierarchy:
                hierarchy[row] = RowHierarchy(
                    indent: UInt8(min(rec.count, 8)),
                    disclosure: rec.flags
                )
            default:
                break
            }
        }

        self.gaugesByRow = gauges
        self.rangesByRow = ranges
        self.compassesByRow = compasses
        self.arcsByRow = arcs
        self.stripsByRow = strips
        self.contrastsByRow = contrasts
        self.imagesByRow = images
        self.placementsByRow = placements
        self.backdrop = backdrop
        self.progress = progress
        self.timelinesByRow = timelines
        self.countdownsByRow = countdowns
        self.documentPagesByRow = docPages
        self.hierarchyByRow = hierarchy
    }
}
