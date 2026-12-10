import AppKit
import FlashCore
import Foundation

/// Testable seam over `NSColorSampler`.
@MainActor
public protocol ColorSampling: AnyObject {
    /// Shows the system colour sampler and invokes `done` on the main actor with the picked colour,
    /// or `nil` when cancelled.
    func sample(done: @MainActor @escaping (NSColor?) -> Void)
}

/// Real macOS colour sampler backed by `NSColorSampler`.
@MainActor
public final class SystemColorSampler: ColorSampling {
    public init() {}

    public func sample(done: @MainActor @escaping (NSColor?) -> Void) {
        let sampler = NSColorSampler()
        sampler.show { color in
            MainActor.assumeIsolated {
                done(color)
            }
        }
    }
}

/// Parses a `COLOR` row's 14-byte `color:rrggbbaa` icon key into a packed `0xRRGGBBAA` value.
public func parseColorSwatchKey(_ iconKey: String) -> UInt32? {
    guard iconKey.utf8.count == 14, iconKey.hasPrefix("color:") else { return nil }
    let hex = iconKey.dropFirst(6)
    guard
        hex.utf8.allSatisfy({ b in
            (b >= UInt8(ascii: "0") && b <= UInt8(ascii: "9"))
                || (b >= UInt8(ascii: "a") && b <= UInt8(ascii: "f"))
                || (b >= UInt8(ascii: "A") && b <= UInt8(ascii: "F"))
        })
    else { return nil }
    return UInt32(hex, radix: 16)
}

/// Coordinates `Pick Color`: hides the panel, opens `NSColorSampler` one main turn later, converts
/// the picked colour to sRGB, asks the core to format it, and dispatches the resulting copy action.
@MainActor
public final class ColorPickerCoordinator {
    private let sampler: any ColorSampling
    private let hidePanel: @MainActor () -> Void
    private let colorPicked: @MainActor (UInt32) throws(FlashError) -> FlashAction
    private let performAction: @MainActor (FlashAction) -> Void
    private let log: LogSink
    private let probe: TimingProbe?
    private let scheduleNextTurn: @MainActor (@MainActor @escaping () -> Void) -> Void

    public private(set) var isSampling = false
    public private(set) var droppedCount = 0

    public init(
        sampler: any ColorSampling = SystemColorSampler(),
        hidePanel: @escaping @MainActor () -> Void,
        colorPicked: @escaping @MainActor (UInt32) throws(FlashError) -> FlashAction,
        performAction: @escaping @MainActor (FlashAction) -> Void,
        log: LogSink,
        probe: TimingProbe? = nil,
        scheduleNextTurn: @escaping @MainActor (@MainActor @escaping () -> Void) -> Void = { work in
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        }
    ) {
        self.sampler = sampler
        self.hidePanel = hidePanel
        self.colorPicked = colorPicked
        self.performAction = performAction
        self.log = log
        self.probe = probe
        self.scheduleNextTurn = scheduleNextTurn
    }

    public func pick() {
        if isSampling {
            droppedCount += 1
            log.write(.info, "devtools pick result=dropped")
            probe?.write("devtools pick result=dropped ms=0")
            return
        }
        isSampling = true
        let started = uptimeNanoseconds()
        hidePanel()
        scheduleNextTurn { [weak self] in
            guard let self else { return }
            self.sampler.sample { [weak self] color in
                guard let self else { return }
                self.isSampling = false
                let elapsedMs = (uptimeNanoseconds() &- started) / 1_000_000
                guard let color else {
                    self.log.write(.info, "devtools pick result=cancelled")
                    self.probe?.write("devtools pick result=cancelled ms=\(elapsedMs)")
                    return
                }
                guard let rgba = FlashColor.packSRGB(color) else {
                    self.log.write(.warn, "devtools pick result=conversion_failed")
                    self.probe?.write("devtools pick result=conversion_failed ms=\(elapsedMs)")
                    return
                }
                do throws(FlashError) {
                    let action = try self.colorPicked(rgba)
                    self.performAction(action)
                    self.log.write(.info, "devtools pick result=copied")
                    self.probe?.write("devtools pick result=copied ms=\(elapsedMs)")
                } catch {
                    self.log.write(.error, "devtools pick failed: \(error.kind)")
                    self.probe?.write("devtools pick result=error ms=\(elapsedMs)")
                }
            }
        }
    }
}
