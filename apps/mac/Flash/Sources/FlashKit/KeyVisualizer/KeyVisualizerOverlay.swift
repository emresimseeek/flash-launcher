import AppKit
import ApplicationServices
import Carbon.HIToolbox
import Foundation

/// Translates AppKit `NSEvent` key-down events into normalized `KeystrokeInput` values (zero logging).
public enum KeyVisualizerEventMapper {
    /// Maps a hardware virtual `keyCode` + `modifierFlags` + `charactersIgnoringModifiers` to `KeystrokeInput`.
    public static func map(
        keyCode: UInt16,
        modifierFlags: NSEvent.ModifierFlags,
        charactersIgnoringModifiers: String?
    ) -> KeystrokeInput? {
        let flags = modifierFlags.intersection(.deviceIndependentFlagsMask)
        let cmd = flags.contains(.command)
        let opt = flags.contains(.option)
        let ctrl = flags.contains(.control)
        let shift = flags.contains(.shift)

        if let special = specialKeyName(for: keyCode) {
            return KeystrokeInput(
                keyName: special,
                command: cmd,
                option: opt,
                control: ctrl,
                shift: shift,
                isSpecialKey: true
            )
        }

        guard let chars = charactersIgnoringModifiers, let scalar = chars.unicodeScalars.first else {
            return nil
        }
        if CharacterSet.controlCharacters.contains(scalar) {
            return nil
        }
        let keyName = String(scalar).uppercased()
        guard !keyName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return nil
        }
        return KeystrokeInput(
            keyName: keyName,
            command: cmd,
            option: opt,
            control: ctrl,
            shift: shift,
            isSpecialKey: false
        )
    }

    /// Maps an `NSEvent` `.keyDown` event into `KeystrokeInput`.
    public static func map(event: NSEvent) -> KeystrokeInput? {
        guard event.type == .keyDown else { return nil }
        return map(
            keyCode: event.keyCode,
            modifierFlags: event.modifierFlags,
            charactersIgnoringModifiers: event.charactersIgnoringModifiers
        )
    }

    /// Returns the display glyph/name for special navigation, editing, and function virtual key codes.
    public static func specialKeyName(for keyCode: UInt16) -> String? {
        switch keyCode {
        case 53: "Esc"
        case 48: "Tab"
        case 36, 76: "\u{21A9}"
        case 51: "\u{232B}"
        case 117: "\u{2326}"
        case 49: "Space"
        case 123: "\u{2190}"
        case 124: "\u{2192}"
        case 125: "\u{2193}"
        case 126: "\u{2191}"
        case 115: "Home"
        case 119: "End"
        case 116: "PgUp"
        case 121: "PgDn"
        case 122: "F1"
        case 120: "F2"
        case 99: "F3"
        case 118: "F4"
        case 96: "F5"
        case 97: "F6"
        case 98: "F7"
        case 100: "F8"
        case 101: "F9"
        case 109: "F10"
        case 103: "F11"
        case 111: "F12"
        default: nil
        }
    }
}

/// Click-through, non-activating Space Black Matte bottom-center `NSPanel` displaying keystroke capsules
/// or the `[Protected]` privacy shield. Never accepts focus and passes all pointer events through.
@MainActor
public final class KeyVisualizerOverlayPanel: NSPanel {
    private let contentViewBox: KeyVisualizerContentView
    private let ordersOnScreen: Bool
    public private(set) var isShown = false
    public var screenFrameProvider: @MainActor () -> NSRect

    public init(
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true
    ) {
        self.screenFrameProvider = screenFrameProvider ?? Self.defaultVisibleFrame
        self.ordersOnScreen = ordersOnScreen
        let initialRect = NSRect(
            x: 0,
            y: 0,
            width: KeyVisualizerMetrics.hudWidth,
            height: KeyVisualizerMetrics.hudHeight
        )
        self.contentViewBox = KeyVisualizerContentView(frame: NSRect(origin: .zero, size: initialRect.size))
        super.init(
            contentRect: initialRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        appearance = NSAppearance(named: .darkAqua)
        isFloatingPanel = true
        level = .floating
        hidesOnDeactivate = false
        ignoresMouseEvents = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovable = false
        animationBehavior = .none
        setAccessibilityIdentifier("flash.keyvisualizer.panel")
        setAccessibilityLabel("Keystroke Visualizer HUD")
        contentView = contentViewBox
    }

    public override var canBecomeKey: Bool { false }
    public override var canBecomeMain: Bool { false }

    public override func constrainFrameRect(_ frameRect: NSRect, to screen: NSScreen?) -> NSRect {
        frameRect
    }

    /// Renders `snapshot`, docking bottom-center when visible or ordering out when empty.
    public func render(snapshot: KeyVisualizerSnapshot) {
        guard snapshot.hasVisibleContent else {
            hide()
            return
        }
        contentViewBox.render(snapshot: snapshot)
        let targetFrame = KeyVisualizerModel.bottomCenterFrame(in: screenFrameProvider())
        if frame != targetFrame {
            setFrame(targetFrame, display: false)
        }
        if ordersOnScreen {
            orderFrontRegardless()
        }
        isShown = true
    }

    /// Hides the floating HUD panel cleanly.
    public func hide() {
        guard isShown else { return }
        if ordersOnScreen {
            orderOut(nil)
        }
        isShown = false
    }

    /// Orders out and closes the panel when the visualizer is disabled or the app shuts down.
    public func tearDown() {
        isShown = false
        if ordersOnScreen {
            orderOut(nil)
            close()
        }
    }

    /// Labels currently rendered inside the floating HUD (for headless verification).
    public var renderedPillLabels: [String] {
        contentViewBox.renderedPillLabels
    }

    private static func defaultVisibleFrame() -> NSRect {
        let screen = NSScreen.main ?? NSScreen.screens.first
        return screen?.visibleFrame
            ?? NSRect(
                x: 0,
                y: 0,
                width: KeyVisualizerMetrics.fallbackScreenWidth,
                height: KeyVisualizerMetrics.fallbackScreenHeight
            )
    }
}

/// Space Black Matte rounded capsule strip rendering up to 4 keystroke pills or `[Protected]`.
@MainActor
private final class KeyVisualizerContentView: NSView {
    private var pillViews: [NSView] = []
    private(set) var renderedPillLabels: [String] = []

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = KeyVisualizerMetrics.panelCornerRadius
        layer?.borderWidth = KeyVisualizerMetrics.borderWidth
        layer?.backgroundColor = KeyVisualizerMetrics.panelBackground(for: self)
        layer?.borderColor = KeyVisualizerMetrics.panelBorder(for: self)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    func render(snapshot: KeyVisualizerSnapshot) {
        for pill in pillViews {
            pill.removeFromSuperview()
        }
        pillViews.removeAll(keepingCapacity: true)
        renderedPillLabels.removeAll(keepingCapacity: true)

        if snapshot.isProtectedActive {
            let text = KeyVisualizerModel.protectedBadge
            let pill = makePill(text: text, isShield: true)
            addSubview(pill)
            pillViews.append(pill)
            renderedPillLabels.append(text)
        } else {
            for capsule in snapshot.capsules {
                let text = capsule.formatDisplay()
                let pill = makePill(text: text, isShield: false)
                addSubview(pill)
                pillViews.append(pill)
                renderedPillLabels.append(text)
            }
        }
        layoutPills()
    }

    override func layout() {
        super.layout()
        layoutPills()
    }

    private func makePill(text: String, isShield: Bool) -> NSView {
        let container = NSView()
        container.wantsLayer = true
        container.layer?.cornerRadius = KeyVisualizerMetrics.capsuleCornerRadius
        container.layer?.borderWidth = KeyVisualizerMetrics.borderWidth
        container.layer?.backgroundColor =
            isShield
            ? KeyVisualizerMetrics.shieldBackground(for: self)
            : KeyVisualizerMetrics.capsuleBackground(for: self)
        container.layer?.borderColor =
            isShield
            ? KeyVisualizerMetrics.shieldBorder(for: self)
            : KeyVisualizerMetrics.panelBorder(for: self)

        let label = NSTextField(labelWithString: text)
        label.font = isShield ? KeyVisualizerMetrics.shieldFont : KeyVisualizerMetrics.capsuleFont
        label.textColor = isShield ? KeyVisualizerMetrics.shieldTextColor : KeyVisualizerMetrics.primaryTextColor
        label.alignment = .center
        label.lineBreakMode = .byTruncatingTail
        label.sizeToFit()

        let pillWidth = min(
            KeyVisualizerMetrics.maxCapsuleWidth,
            max(
                KeyVisualizerMetrics.minCapsuleWidth,
                label.frame.width + KeyVisualizerMetrics.capsulePadX * KeyVisualizerMetrics.halfDivisor
            )
        ).rounded()
        let pillHeight = KeyVisualizerMetrics.capsuleHeight
        container.frame = NSRect(x: 0, y: 0, width: pillWidth, height: pillHeight)
        let labelY = ((pillHeight - label.frame.height) / KeyVisualizerMetrics.halfDivisor).rounded()
        label.frame = NSRect(x: 0, y: labelY, width: pillWidth, height: label.frame.height)
        container.addSubview(label)
        return container
    }

    private func layoutPills() {
        guard !pillViews.isEmpty else { return }
        let gap = KeyVisualizerMetrics.capsuleGap
        let totalPillsWidth = pillViews.reduce(CGFloat.zero) { $0 + $1.frame.width }
        let totalGaps = CGFloat(max(0, pillViews.count - 1)) * gap
        let stripWidth = totalPillsWidth + totalGaps
        var cursorX = max(
            KeyVisualizerMetrics.paddingX,
            ((bounds.width - stripWidth) / KeyVisualizerMetrics.halfDivisor).rounded()
        )
        let pillY =
            ((bounds.height - KeyVisualizerMetrics.capsuleHeight) / KeyVisualizerMetrics.halfDivisor).rounded()
        for pill in pillViews {
            pill.frame = NSRect(
                x: cursorX,
                y: pillY,
                width: pill.frame.width,
                height: KeyVisualizerMetrics.capsuleHeight
            )
            cursorX += pill.frame.width + gap
        }
    }
}

/// Live macOS driver using `NSEvent.addGlobalMonitorForEvents`, `addLocalMonitorForEvents`,
/// `IsSecureEventInputEnabled()`, an Accessibility read of the front app's focused field, and a lazy
/// click-through `NSPanel`. Holds zero monitors, timers and panels while disabled, and runs the expiry
/// timer only while the HUD has something on screen.
@MainActor
public final class LiveKeyVisualizerDriver: KeyVisualizerDriver {
    public private(set) var panel: KeyVisualizerOverlayPanel?
    private var globalMonitor: Any?
    private var localMonitor: Any?
    private var expiryTimer: Timer?
    private var activeMonitoring = false
    // Keys from other apps wait here for a focus read that started after they arrived, so a key typed
    // right after focus moved into a password field is never judged by the field before it.
    private var keysAwaitingFocusRead: [PendingKey] = []
    private var isReadingFocus = false
    // The app the running focus read asks about; nil while no read runs.
    private var currentReadFront: FrontApp?
    // Bumped on stop, so an answer that comes back after monitoring ended is dropped.
    private var focusReadGeneration = 0

    private let accessibilityCheck: @MainActor () -> Bool
    private let secureInputCheck: @MainActor () -> Bool
    private let frontApp: @MainActor () -> FrontApp?
    private let focusReader: any KeyVisualizerFocusReader
    private let ownFieldIsSensitive: @MainActor () -> Bool
    private let screenFrameProvider: (@MainActor () -> NSRect)?
    private let ordersOnScreen: Bool
    private let installsSystemMonitors: Bool
    private let startsTimer: Bool

    public var onKeystroke: (@MainActor (KeystrokeInput, KeyVisualizerContext) -> Void)?
    public var onExpiryTick: (@MainActor () -> Void)?

    public var isMonitoring: Bool {
        activeMonitoring
    }

    public var isPanelShown: Bool {
        panel?.isShown == true
    }

    public var hasActiveTimer: Bool {
        expiryTimer != nil
    }

    public var hasSystemMonitors: Bool {
        globalMonitor != nil || localMonitor != nil
    }

    /// `ownFieldIsSensitive` tells whether a key typed into Flash's own window goes into a field that takes
    /// a secret but is not an `NSSecureTextField` (which is detected here on its own).
    public init(
        accessibilityCheck: @escaping @MainActor () -> Bool = { AXIsProcessTrusted() },
        secureInputCheck: @escaping @MainActor () -> Bool = { IsSecureEventInputEnabled() },
        frontApp: @escaping @MainActor () -> FrontApp? = { FrontApp.frontmost() },
        focusReader: (any KeyVisualizerFocusReader)? = nil,
        ownFieldIsSensitive: @escaping @MainActor () -> Bool = { false },
        screenFrameProvider: (@MainActor () -> NSRect)? = nil,
        ordersOnScreen: Bool = true,
        installsSystemMonitors: Bool = true,
        startsTimer: Bool = true
    ) {
        self.accessibilityCheck = accessibilityCheck
        self.secureInputCheck = secureInputCheck
        self.frontApp = frontApp
        self.focusReader = focusReader ?? SystemKeyVisualizerFocusReader()
        self.ownFieldIsSensitive = ownFieldIsSensitive
        self.screenFrameProvider = screenFrameProvider
        self.ordersOnScreen = ordersOnScreen
        self.installsSystemMonitors = installsSystemMonitors
        self.startsTimer = startsTimer
    }

    public func startMonitoring() -> Bool {
        if activeMonitoring {
            return true
        }
        guard accessibilityCheck() else {
            return false
        }
        if installsSystemMonitors {
            globalMonitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { [weak self] event in
                MainActor.assumeIsolated {
                    self?.handleRawEvent(event, isOwnApp: false)
                }
            }
            localMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
                MainActor.assumeIsolated {
                    self?.handleRawEvent(event, isOwnApp: true)
                }
                return event
            }
        }
        activeMonitoring = true
        return true
    }

    public func render(snapshot: KeyVisualizerSnapshot) {
        guard snapshot.hasVisibleContent else {
            panel?.hide()
            stopExpiryTimer()
            return
        }
        let target: KeyVisualizerOverlayPanel
        if let existing = panel {
            target = existing
        } else {
            let created = KeyVisualizerOverlayPanel(
                screenFrameProvider: screenFrameProvider,
                ordersOnScreen: ordersOnScreen
            )
            panel = created
            target = created
        }
        target.render(snapshot: snapshot)
        startExpiryTimerIfNeeded()
    }

    public func stopMonitoring() {
        activeMonitoring = false
        if let globalMonitor {
            NSEvent.removeMonitor(globalMonitor)
            self.globalMonitor = nil
        }
        if let localMonitor {
            NSEvent.removeMonitor(localMonitor)
            self.localMonitor = nil
        }
        stopExpiryTimer()
        keysAwaitingFocusRead.removeAll()
        isReadingFocus = false
        currentReadFront = nil
        focusReadGeneration += 1
        panel?.tearDown()
        panel = nil
    }

    /// A key typed into Flash's own window. The launcher panel never activates Flash, so the front app is
    /// still the one behind it: its fields say nothing about this key, but its name still raises the shield
    /// while a password manager sits behind the launcher.
    func receiveOwnKeystroke(_ input: KeystrokeInput) {
        guard activeMonitoring else { return }
        let keyWindow = NSApplication.shared.keyWindow
        let isProtectedField = ownFieldIsSensitive() || Self.isSecureResponder(keyWindow?.firstResponder)
        let front = frontApp()
        let context = KeyVisualizerContext(
            isSecureInputActive: secureInputCheck(),
            frontAppName: front?.name,
            frontAppBundleID: front?.bundleID,
            windowTitle: keyWindow?.title,
            isFocusedFieldProtected: isProtectedField
        )
        onKeystroke?(input, context)
    }

    /// A key typed into another app; shown only after a focus read of that app has answered for it.
    func receiveOtherAppKeystroke(_ input: KeystrokeInput) {
        guard activeMonitoring else { return }
        keysAwaitingFocusRead.append(PendingKey(input: input, isProtected: isProtectedOnArrival()))
        readFocusIfIdle()
    }

    // The focus read that answers for a key may start only after the user has left the app that took it,
    // so the facts that are cheap to read on the main thread (secure input and the front app) are judged
    // when the key arrives. A key that reaches another app than the one a running read asks about is
    // protected too: that read never looked at its field, and focus may move on before the next one.
    private func isProtectedOnArrival() -> Bool {
        if secureInputCheck() {
            return true
        }
        guard let front = frontApp() else {
            return true
        }
        let appContext = KeyVisualizerContext(frontAppName: front.name, frontAppBundleID: front.bundleID)
        if KeyVisualizerModel.isSensitiveContext(appContext) {
            return true
        }
        if let readFront = currentReadFront, readFront.pid != front.pid {
            return true
        }
        return false
    }

    /// True for an `NSSecureTextField` and for the field editor that types into one.
    static func isSecureResponder(_ responder: NSResponder?) -> Bool {
        if responder is NSSecureTextField {
            return true
        }
        // While a text field is being edited the window's field editor is first responder, with the
        // field itself as its delegate.
        guard let editor = responder as? NSTextView, editor.isFieldEditor else {
            return false
        }
        return editor.delegate is NSSecureTextField
    }

    private func handleRawEvent(_ event: NSEvent, isOwnApp: Bool) {
        guard let input = KeyVisualizerEventMapper.map(event: event) else {
            return
        }
        if isOwnApp {
            receiveOwnKeystroke(input)
        } else {
            receiveOtherAppKeystroke(input)
        }
    }

    // One read at a time: fast typing costs one read per batch, and keys that arrive during a read wait
    // for the next one.
    private func readFocusIfIdle() {
        guard activeMonitoring, !isReadingFocus, !keysAwaitingFocusRead.isEmpty else {
            return
        }
        let batch = keysAwaitingFocusRead
        keysAwaitingFocusRead.removeAll()
        let isSecureInput = secureInputCheck()
        guard let front = frontApp() else {
            let unknown = KeyVisualizerContext(isSecureInputActive: isSecureInput, isFocusedFieldProtected: true)
            deliver(batch, context: unknown)
            return
        }
        isReadingFocus = true
        currentReadFront = front
        let generation = focusReadGeneration
        focusReader.read(pid: front.pid) { [weak self] reading in
            self?.finishFocusRead(
                batch,
                front: front,
                isSecureInput: isSecureInput,
                reading: reading,
                generation: generation
            )
        }
    }

    private func finishFocusRead(
        _ batch: [PendingKey],
        front: FrontApp,
        isSecureInput: Bool,
        reading: KeyVisualizerFocusReading,
        generation: Int
    ) {
        guard generation == focusReadGeneration else {
            return
        }
        isReadingFocus = false
        currentReadFront = nil
        let context: KeyVisualizerContext
        switch reading {
        case .readable(let isSecureField, let windowTitle):
            context = KeyVisualizerContext(
                isSecureInputActive: isSecureInput || secureInputCheck(),
                frontAppName: front.name,
                frontAppBundleID: front.bundleID,
                windowTitle: windowTitle,
                isFocusedFieldProtected: isSecureField
            )
        case .unreadable:
            context = KeyVisualizerContext(
                isSecureInputActive: isSecureInput || secureInputCheck(),
                frontAppName: front.name,
                frontAppBundleID: front.bundleID,
                isFocusedFieldProtected: true
            )
        }
        // Keys queued while this read ran may have gone into the field it just found sensitive, so they
        // keep that verdict even when the next read finds a clean field.
        if KeyVisualizerModel.isSensitiveContext(context) {
            for index in keysAwaitingFocusRead.indices {
                keysAwaitingFocusRead[index].isProtected = true
            }
        }
        deliver(batch, context: context)
        readFocusIfIdle()
    }

    private func deliver(_ batch: [PendingKey], context: KeyVisualizerContext) {
        let protectedContext = Self.protecting(context)
        for key in batch where activeMonitoring {
            onKeystroke?(key.input, key.isProtected ? protectedContext : context)
        }
    }

    /// `context` with the focused field marked protected, which raises the shield for the key it goes with.
    private static func protecting(_ context: KeyVisualizerContext) -> KeyVisualizerContext {
        KeyVisualizerContext(
            isSecureInputActive: context.isSecureInputActive,
            frontAppName: context.frontAppName,
            frontAppBundleID: context.frontAppBundleID,
            windowTitle: context.windowTitle,
            isFocusedFieldProtected: true
        )
    }

    private func startExpiryTimerIfNeeded() {
        guard startsTimer, activeMonitoring, expiryTimer == nil else {
            return
        }
        expiryTimer = Timer.scheduledTimer(
            withTimeInterval: KeyVisualizerMetrics.tickIntervalSeconds,
            repeats: true
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.onExpiryTick?()
            }
        }
    }

    private func stopExpiryTimer() {
        expiryTimer?.invalidate()
        expiryTimer = nil
    }

    /// A key from another app waiting for a focus read, with whether it must be shielded whatever that
    /// read says.
    private struct PendingKey: Sendable {
        let input: KeystrokeInput
        var isProtected: Bool
    }
}

/// Headless recording driver used in `--system-runner record` and Swift Testing suites without OS monitors.
@MainActor
public final class RecordingKeyVisualizerDriver: KeyVisualizerDriver {
    public var canStart = true
    public private(set) var isMonitoring = false
    public private(set) var isPanelShown = false
    public private(set) var startCount = 0
    public private(set) var stopCount = 0
    public private(set) var renderCount = 0
    public private(set) var lastSnapshot: KeyVisualizerSnapshot?

    public var onKeystroke: (@MainActor (KeystrokeInput, KeyVisualizerContext) -> Void)?
    public var onExpiryTick: (@MainActor () -> Void)?

    public init() {}

    public func startMonitoring() -> Bool {
        guard canStart else { return false }
        isMonitoring = true
        startCount += 1
        return true
    }

    public func render(snapshot: KeyVisualizerSnapshot) {
        renderCount += 1
        lastSnapshot = snapshot
        isPanelShown = snapshot.hasVisibleContent
    }

    public func stopMonitoring() {
        isMonitoring = false
        isPanelShown = false
        stopCount += 1
    }

    /// Injects a synthetic keystroke through the driver seam for headless tests.
    public func simulateKeystroke(_ input: KeystrokeInput, context: KeyVisualizerContext = KeyVisualizerContext()) {
        guard isMonitoring else { return }
        onKeystroke?(input, context)
    }

    /// Fires one synthetic expiry tick through the driver seam for headless tests.
    public func simulateExpiryTick() {
        guard isMonitoring else { return }
        onExpiryTick?()
    }
}
