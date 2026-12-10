import AppKit
import CoreGraphics
import Foundation
import IOKit
import IOKit.graphics

/// Platform boundary for discovering attached displays, adjusting hardware brightness via public
/// IOKit (`IODisplaySetFloatParameter`), managing per-display click-through dimmer panels, and
/// presenting the HUD overlay.
@MainActor
public protocol MonitorBrightnessDriver: AnyObject {
    var isShown: Bool { get }
    var activeDimmerCount: Int { get }
    var onSelectIndex: (@MainActor (Int) -> Void)? { get set }
    var onSetBrightness: (@MainActor (UInt32, Int) -> Void)? { get set }
    var onStepBrightness: (@MainActor (Int) -> Void)? { get set }
    var onMoveSelection: (@MainActor (Bool) -> Void)? { get set }
    var onApplyPreset: (@MainActor (MonitorBrightnessPreset) -> Void)? { get set }
    var onToggleSync: (@MainActor () -> Void)? { get set }
    var onResetAll: (@MainActor () -> Void)? { get set }
    var onDisplaysChanged: (@MainActor () -> Void)? { get set }
    var onClose: (@MainActor () -> Void)? { get set }

    func listDisplays() -> [MonitorDisplayItem]
    func applyBrightness(for display: MonitorDisplayItem) -> Bool
    func syncDimmerPanels(for displays: [MonitorDisplayItem])
    func clearAllDimmers()
    func showOrUpdate(snapshot: MonitorBrightnessSnapshot)
    func hideOverlay()
    func tearDown()
}

/// Borderless, click-through Space Black Matte dimmer panel covering one external display.
/// Never takes focus and enforces `maxDimmerAlpha <= 0.75` (`minBrightness = 25%`).
@MainActor
public final class MonitorDimmerPanel: NSPanel {
    private let ordersOnScreen: Bool
    public private(set) var appliedAlpha: CGFloat = 0
    public private(set) var isShown = false

    public init(contentRect: NSRect, ordersOnScreen: Bool = true) {
        self.ordersOnScreen = ordersOnScreen
        super.init(
            contentRect: contentRect,
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .screenSaver
        hidesOnDeactivate = false
        ignoresMouseEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.monitorbrightness.dimmer")
        setAccessibilityLabel("Display Brightness Dimmer")
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    public func apply(alpha: CGFloat, frame newFrame: NSRect) {
        let clamped = min(max(alpha, 0), MonitorBrightnessMetrics.maxDimmerAlpha)
        appliedAlpha = clamped
        if frame != newFrame {
            setFrame(newFrame, display: false)
        }
        backgroundColor = MonitorBrightnessMetrics.dimmerColor(alpha: clamped)
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    public func tearDown() {
        appliedAlpha = 0
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
        }
        close()
    }
}

/// Live macOS driver using `NSScreen.screens`, public `CoreGraphics`, public `IOKit`
/// (`IODisplayGetFloatParameter` / `IODisplaySetFloatParameter`), and click-through dimmer panels
/// for external displays without hardware IOKit brightness support. Uses zero private frameworks.
@MainActor
public final class LiveMonitorBrightnessDriver: MonitorBrightnessDriver {
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let usesSystemDisplays: Bool
    private var overlay: MonitorBrightnessOverlayPanel?
    private var dimmerPanels: [UInt32: MonitorDimmerPanel] = [:]
    private var screenParamsObserver: (any NSObjectProtocol)?

    /// Exposes the HUD panel for zero-resource lifecycle tests (`nil` while hidden).
    public var hudPanel: MonitorBrightnessOverlayPanel? {
        overlay
    }

    public var isShown: Bool {
        overlay?.isShown == true
    }

    public var activeDimmerCount: Int {
        dimmerPanels.count
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onSetBrightness: (@MainActor (UInt32, Int) -> Void)?
    public var onStepBrightness: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?
    public var onApplyPreset: (@MainActor (MonitorBrightnessPreset) -> Void)?
    public var onToggleSync: (@MainActor () -> Void)?
    public var onResetAll: (@MainActor () -> Void)?
    public var onDisplaysChanged: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        usesSystemDisplays: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.usesSystemDisplays = usesSystemDisplays
    }

    public func listDisplays() -> [MonitorDisplayItem] {
        guard usesSystemDisplays else { return [] }
        let screens = NSScreen.screens
        var builtInCounter = 0
        var externalCounter = 0
        var items: [MonitorDisplayItem] = []

        for (offset, screen) in screens.enumerated() {
            let numberKey = NSDeviceDescriptionKey("NSScreenNumber")
            let rawID = (screen.deviceDescription[numberKey] as? NSNumber)?.uint32Value ?? UInt32(offset + 1)
            let displayID = CGDirectDisplayID(rawID)
            let isBuiltIn = CGDisplayIsBuiltin(displayID) != 0
            let isMain = CGDisplayIsMain(displayID) != 0

            let slotIdx: Int
            if isBuiltIn {
                builtInCounter += 1
                slotIdx = builtInCounter
            } else {
                externalCounter += 1
                slotIdx = externalCounter
            }

            let displayIdx = offset + 1
            let slotKey = MonitorBrightnessModel.slotKey(isBuiltIn: isBuiltIn, displayIndex: slotIdx)
            let widthPx = Int(CGDisplayPixelsWide(displayID))
            let heightPx = Int(CGDisplayPixelsHigh(displayID))
            let resW = widthPx > 0 ? widthPx : Int(screen.frame.width.rounded())
            let resH = heightPx > 0 ? heightPx : Int(screen.frame.height.rounded())
            let resolutionLabel = "\(resW)\u{00D7}\(resH)"

            let hardwareLevel = Self.readHardwareBrightness(for: displayID)
            let mode: MonitorBrightnessMode = hardwareLevel != nil ? .hardware : .softwareDimmer
            let brightness = hardwareLevel ?? MonitorBrightnessMetrics.maxBrightnessPercent
            let defaultName = isBuiltIn ? "Built-in Display" : "External Display \(externalCounter)"
            let screenName = screen.localizedName.trimmingCharacters(in: .whitespacesAndNewlines)
            let label = screenName.isEmpty ? defaultName : screenName

            items.append(
                MonitorDisplayItem(
                    displayID: rawID,
                    slotKey: slotKey,
                    displayIndex: displayIdx,
                    displayName: label,
                    resolutionLabel: resolutionLabel,
                    isBuiltIn: isBuiltIn,
                    isMain: isMain,
                    controlMode: mode,
                    brightnessPercent: brightness,
                    screenFrame: screen.frame
                )
            )
        }

        return items
    }

    public func applyBrightness(for display: MonitorDisplayItem) -> Bool {
        if display.controlMode == .hardware {
            guard usesSystemDisplays else { return true }
            return Self.writeHardwareBrightness(
                for: CGDirectDisplayID(display.displayID),
                percent: display.brightnessPercent
            )
        }
        applyDimmerPanel(for: display)
        return true
    }

    public func syncDimmerPanels(for displays: [MonitorDisplayItem]) {
        let activeIDs = Set(displays.map(\.displayID))
        for existingID in Array(dimmerPanels.keys) where !activeIDs.contains(existingID) {
            dimmerPanels.removeValue(forKey: existingID)?.tearDown()
        }
        for display in displays {
            applyDimmerPanel(for: display)
        }
        syncScreenParametersObserver()
    }

    public func clearAllDimmers() {
        for panel in dimmerPanels.values {
            panel.tearDown()
        }
        dimmerPanels.removeAll()
        syncScreenParametersObserver()
    }

    public func showOrUpdate(snapshot: MonitorBrightnessSnapshot) {
        let hud: MonitorBrightnessOverlayPanel
        if let existing = overlay {
            hud = existing
        } else {
            let created = MonitorBrightnessOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            created.onSelectIndex = { [weak self] idx in self?.onSelectIndex?(idx) }
            created.onSetBrightness = { [weak self] id, pct in self?.onSetBrightness?(id, pct) }
            created.onStepBrightness = { [weak self] delta in self?.onStepBrightness?(delta) }
            created.onMoveSelection = { [weak self] down in self?.onMoveSelection?(down) }
            created.onApplyPreset = { [weak self] preset in self?.onApplyPreset?(preset) }
            created.onToggleSync = { [weak self] in self?.onToggleSync?() }
            created.onResetAll = { [weak self] in self?.onResetAll?() }
            created.onClose = { [weak self] in self?.onClose?() }
            overlay = created
            hud = created
        }
        hud.showOrUpdate(snapshot: snapshot)
        syncScreenParametersObserver()
    }

    public func hideOverlay() {
        overlay?.hidePanel()
        overlay?.close()
        overlay = nil
        syncScreenParametersObserver()
    }

    public func tearDown() {
        removeScreenParametersObserver()
        clearAllDimmers()
        hideOverlay()
    }

    private func syncScreenParametersObserver() {
        let shouldObserve = usesSystemDisplays && (isShown || !dimmerPanels.isEmpty)
        if shouldObserve, screenParamsObserver == nil {
            screenParamsObserver = Self.observeScreenParameters { [weak self] in
                Task { @MainActor [weak self] in
                    self?.onDisplaysChanged?()
                }
            }
        } else if !shouldObserve {
            removeScreenParametersObserver()
        }
    }

    private func removeScreenParametersObserver() {
        if let observer = screenParamsObserver {
            NotificationCenter.default.removeObserver(observer)
            screenParamsObserver = nil
        }
    }

    private nonisolated static func observeScreenParameters(
        onChange: @escaping @Sendable () -> Void
    ) -> any NSObjectProtocol {
        NotificationCenter.default.addObserver(
            forName: NSApplication.didChangeScreenParametersNotification,
            object: nil,
            queue: nil
        ) { _ in
            onChange()
        }
    }

    private func applyDimmerPanel(for display: MonitorDisplayItem) {
        let alpha = display.dimmerAlpha
        guard alpha > 0, display.screenFrame.width > 0, display.screenFrame.height > 0 else {
            dimmerPanels.removeValue(forKey: display.displayID)?.tearDown()
            return
        }
        let panel: MonitorDimmerPanel
        if let existing = dimmerPanels[display.displayID] {
            panel = existing
        } else {
            let created = MonitorDimmerPanel(contentRect: display.screenFrame, ordersOnScreen: ordersOnScreen)
            dimmerPanels[display.displayID] = created
            panel = created
        }
        panel.apply(alpha: alpha, frame: display.screenFrame)
    }

    private static func matchingIOService(for displayID: CGDirectDisplayID) -> io_service_t {
        var iterator: io_iterator_t = 0
        guard
            IOServiceGetMatchingServices(
                kIOMainPortDefault,
                IOServiceMatching("IODisplayConnect"),
                &iterator
            ) == KERN_SUCCESS
        else {
            return 0
        }
        defer { IOObjectRelease(iterator) }

        let targetVendor = CGDisplayVendorNumber(displayID)
        let targetProduct = CGDisplayModelNumber(displayID)

        var service = IOIteratorNext(iterator)
        while service != 0 {
            if let info = IODisplayCreateInfoDictionary(service, IOOptionBits(kIODisplayOnlyPreferredName))?
                .takeRetainedValue() as? [String: Any],
                let vendor = (info[kDisplayVendorID] as? NSNumber)?.uint32Value,
                let product = (info[kDisplayProductID] as? NSNumber)?.uint32Value,
                vendor == targetVendor,
                product == targetProduct
            {
                return service
            }
            IOObjectRelease(service)
            service = IOIteratorNext(iterator)
        }
        return 0
    }

    private static func readHardwareBrightness(for displayID: CGDirectDisplayID) -> Int? {
        let service = matchingIOService(for: displayID)
        guard service != 0 else { return nil }
        defer { IOObjectRelease(service) }
        var raw: Float = 0
        let status = IODisplayGetFloatParameter(service, 0, kIODisplayBrightnessKey as CFString, &raw)
        guard status == kIOReturnSuccess else { return nil }
        let percent = Int((raw * MonitorBrightnessMetrics.floatPercentDivisor).rounded())
        return MonitorBrightnessModel.clampBrightness(percent)
    }

    private static func writeHardwareBrightness(for displayID: CGDirectDisplayID, percent: Int) -> Bool {
        let service = matchingIOService(for: displayID)
        guard service != 0 else { return false }
        defer { IOObjectRelease(service) }
        let clamped = MonitorBrightnessModel.clampBrightness(percent)
        let normalized = Float(clamped) / MonitorBrightnessMetrics.floatPercentDivisor
        let scalar = min(
            max(normalized, MonitorBrightnessMetrics.minHardwareScalar),
            MonitorBrightnessMetrics.maxHardwareScalar
        )
        return IODisplaySetFloatParameter(service, 0, kIODisplayBrightnessKey as CFString, scalar) == kIOReturnSuccess
    }
}

/// Deterministic headless driver for tests and `--system-runner record` runs.
/// Never touches real displays, IOKit services, or screen dimmer panels.
@MainActor
public final class RecordingMonitorBrightnessDriver: MonitorBrightnessDriver {
    public struct ApplyCall: Equatable, Sendable {
        public let displayID: UInt32
        public let mode: MonitorBrightnessMode
        public let brightnessPercent: Int
        public let dimmerAlpha: CGFloat
    }

    public var stubDisplays: [MonitorDisplayItem]
    public private(set) var isShown: Bool = false
    public private(set) var dimmerAlphasByDisplayID: [UInt32: CGFloat] = [:]
    public private(set) var listCount: Int = 0
    public private(set) var applyCalls: [ApplyCall] = []
    public private(set) var clearDimmersCount: Int = 0
    public private(set) var showCount: Int = 0
    public private(set) var hideCount: Int = 0
    public private(set) var tearDownCount: Int = 0
    public private(set) var lastSnapshot: MonitorBrightnessSnapshot?

    public var activeDimmerCount: Int {
        dimmerAlphasByDisplayID.count
    }

    public var onSelectIndex: (@MainActor (Int) -> Void)?
    public var onSetBrightness: (@MainActor (UInt32, Int) -> Void)?
    public var onStepBrightness: (@MainActor (Int) -> Void)?
    public var onMoveSelection: (@MainActor (Bool) -> Void)?
    public var onApplyPreset: (@MainActor (MonitorBrightnessPreset) -> Void)?
    public var onToggleSync: (@MainActor () -> Void)?
    public var onResetAll: (@MainActor () -> Void)?
    public var onDisplaysChanged: (@MainActor () -> Void)?
    public var onClose: (@MainActor () -> Void)?

    public init(stubDisplays: [MonitorDisplayItem] = []) {
        self.stubDisplays = stubDisplays
    }

    public func listDisplays() -> [MonitorDisplayItem] {
        listCount += 1
        return stubDisplays
    }

    public func simulateDisplayHotplug(_ nextDisplays: [MonitorDisplayItem]) {
        stubDisplays = nextDisplays
        onDisplaysChanged?()
    }

    public func applyBrightness(for display: MonitorDisplayItem) -> Bool {
        applyCalls.append(
            ApplyCall(
                displayID: display.displayID,
                mode: display.controlMode,
                brightnessPercent: display.brightnessPercent,
                dimmerAlpha: display.dimmerAlpha
            )
        )
        if display.dimmerAlpha > 0 {
            dimmerAlphasByDisplayID[display.displayID] = display.dimmerAlpha
        } else {
            dimmerAlphasByDisplayID.removeValue(forKey: display.displayID)
        }
        return true
    }

    public func syncDimmerPanels(for displays: [MonitorDisplayItem]) {
        var next: [UInt32: CGFloat] = [:]
        for display in displays where display.dimmerAlpha > 0 {
            next[display.displayID] = display.dimmerAlpha
        }
        dimmerAlphasByDisplayID = next
    }

    public func clearAllDimmers() {
        clearDimmersCount += 1
        dimmerAlphasByDisplayID.removeAll()
    }

    public func showOrUpdate(snapshot: MonitorBrightnessSnapshot) {
        isShown = true
        showCount += 1
        lastSnapshot = snapshot
    }

    public func hideOverlay() {
        isShown = false
        hideCount += 1
    }

    public func tearDown() {
        clearAllDimmers()
        isShown = false
        tearDownCount += 1
    }
}
