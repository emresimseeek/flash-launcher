import AppKit
@preconcurrency import ApplicationServices
import FlashCore
import Foundation

/// Pure coordinate conversions and screen predicates between AppKit (bottom-left origin) and
/// Accessibility (top-left origin of `NSScreen.screens[0]`).
public enum ScreenCoordinates {
    /// Converts AppKit `NSScreen` frames to AX top-left coordinates.
    public static func flipToAX(
        screens: [(frame: CGRect, visible: CGRect)]
    ) -> [WindowScreen] {
        guard let primaryMaxY = screens.first?.frame.maxY else { return [] }
        return screens.map { screen in
            WindowScreen(
                frame: flipRect(screen.frame, primaryMaxY: primaryMaxY),
                visible: flipRect(screen.visible, primaryMaxY: primaryMaxY),
                scale: 1.0
            )
        }
    }

    /// Flips one AppKit rectangle into AX top-left space using the primary screen's `maxY`.
    public static func flipRect(_ rect: CGRect, primaryMaxY: CGFloat) -> WindowRect {
        WindowRect(
            x: Double(rect.origin.x),
            y: Double(primaryMaxY - rect.maxY),
            width: Double(rect.size.width),
            height: Double(rect.size.height)
        )
    }

    /// Narrows each usable area by the Stage Manager strip, on the left or (Dock on the left) the
    /// right. Unchanged when the setting is off, Stage Manager is off, or its strip auto-hides.
    public static func applyingStageManagerInset(
        screens: [WindowScreen], enabled: Bool, stageManagerActive: Bool, autoHide: Bool, dockOnLeft: Bool,
        stripWidth: Double = WindowPlacementMetrics.stageManagerStripWidth
    ) -> [WindowScreen] {
        guard enabled, stageManagerActive, !autoHide, stripWidth > 0 else { return screens }
        return screens.map { screen in
            let inset = min(stripWidth, max(0, screen.visible.width - 1))
            var visible = screen.visible
            if !dockOnLeft { visible.x += inset }
            visible.width -= inset
            return WindowScreen(frame: screen.frame, visible: visible, scale: screen.scale)
        }
    }

    /// The screens in AX space with the Stage Manager inset applied when `respectStageManager`.
    @MainActor
    public static func liveScreens(respectStageManager: Bool = StageManagerState.respect) -> [WindowScreen] {
        let screens = flipToAX(screens: NSScreen.screens.map { ($0.frame, $0.visibleFrame) })
        guard respectStageManager else { return screens }
        let state = StageManagerState.read()
        return applyingStageManagerInset(
            screens: screens, enabled: true, stageManagerActive: state.isActive, autoHide: state.autoHide,
            dockOnLeft: state.dockOnLeft)
    }

    /// True when `window` spans a screen's full width (within 1 pt) and reaches more than 1 pt
    /// above that screen's usable top (into the menu bar strip). A maximized window lies inside
    /// `visible` and never matches, even when the menu bar and Dock auto-hide (`visible == frame`).
    public static func isFullScreen(window: WindowRect, screens: [WindowScreen]) -> Bool {
        let tolerance = 1.0
        return screens.contains { screen in
            let onScreenY =
                window.y >= screen.frame.y - tolerance
                && window.y < screen.frame.y + screen.frame.height
            let spansWidth =
                abs(window.width - screen.frame.width) <= tolerance
                && abs(window.x - screen.frame.x) <= tolerance
            let inMenuBarStrip = screen.visible.y - window.y > tolerance
            return onScreenY && spansWidth && inMenuBarStrip
        }
    }
}

/// Errors returned by `WindowAccess` calls.
public enum WindowAccessError: Error, Equatable, Sendable {
    case noWindow
    case fullScreen
    case notResponding
    case apiDisabled
    case minimumSize
    case cannotMove(Int32)

    /// User-facing status line for this failure.
    public var statusMessage: String {
        switch self {
        case .noWindow: return "No window to move"
        case .fullScreen: return "This window is in full screen"
        case .notResponding: return "That app isn't responding"
        case .apiDisabled: return "Accessibility access is needed"
        case .minimumSize: return "This window can't take that size"
        case .cannotMove: return "This window can't be moved"
        }
    }
}

/// An opaque window reference passed between `WindowMover`/`LayoutApplier` and `WindowAccess`.
public struct WindowHandle: @unchecked Sendable {
    /// Underlying AX element when backed by `SystemWindowAccess`.
    public let element: AXUIElement?
    /// Fake identifier used by unit tests.
    public let fakeID: UInt64
    /// Owning process id.
    public let pid: pid_t
    /// Window title, populated only when `--system-runner record` checks the target window.
    public let title: String?

    public init(element: AXUIElement?, fakeID: UInt64 = 0, pid: pid_t, title: String? = nil) {
        self.element = element
        self.fakeID = fakeID
        self.pid = pid
        self.title = title
    }

    /// Compares two handles without inserting into `WindowTokens`: uses `CFEqual` for live AX
    /// elements and `(pid, fakeID)` for test doubles.
    public func matches(_ other: WindowHandle) -> Bool {
        if let lhs = element, let rhs = other.element {
            return CFEqual(lhs, rhs)
        }
        return element == nil && other.element == nil && fakeID == other.fakeID && pid == other.pid
    }
}

/// Maps AX window elements to stable `UInt64` tokens using `CFEqual`, capped at
/// `flashWindowMemoryCap` (evicting the oldest entry).
public final class WindowTokens: @unchecked Sendable {
    private let capacity: Int
    private var entries: [(element: AXUIElement, token: UInt64)] = []
    private var nextToken: UInt64 = 1

    public init(capacity: Int = flashWindowMemoryCap) {
        self.capacity = max(1, capacity)
    }

    /// Returns the existing token for an element `CFEqual` to a held one, or assigns a new token.
    public func token(for element: AXUIElement) -> UInt64 {
        if let index = entries.firstIndex(where: { CFEqual($0.element, element) }) {
            let entry = entries.remove(at: index)
            entries.append(entry)
            return entry.token
        }
        let assigned = nextToken
        nextToken &+= 1
        if entries.count >= capacity {
            entries.removeFirst()
        }
        entries.append((element: element, token: assigned))
        return assigned
    }
}

/// One standard window read by `WindowAccess.listWindows(of:timeout:)`.
public struct ListedWindow: Sendable {
    public let handle: WindowHandle
    public let title: String
    public let isMinimized: Bool
    public let canMinimize: Bool
    public let canClose: Bool
    public let canFullScreen: Bool
    public let frame: WindowRect?

    public init(
        handle: WindowHandle,
        title: String,
        isMinimized: Bool = false,
        canMinimize: Bool = true,
        canClose: Bool = true,
        canFullScreen: Bool = true,
        frame: WindowRect? = nil
    ) {
        self.handle = handle
        self.title = title
        self.isMinimized = isMinimized
        self.canMinimize = canMinimize
        self.canClose = canClose
        self.canFullScreen = canFullScreen
        self.frame = frame
    }
}

/// Errors returned by open-window listing and action calls on `WindowAccess`.
public enum WindowOperationError: Error, Equatable, Sendable {
    case gone
    case unsupported
    case cannotComplete
    case notResponding
    case apiDisabled
    case failed(Int32)

    public var statusMessage: String {
        switch self {
        case .gone: return "That window is gone"
        case .unsupported: return "This window can't do that"
        case .cannotComplete, .notResponding: return "That app isn't responding"
        case .apiDisabled: return "Accessibility access is needed"
        case .failed: return "This window can't do that"
        }
    }
}

/// The single seam that reads and modifies other apps' windows through macOS Accessibility.
public protocol WindowAccess: Sendable {
    /// True when the current process is trusted for Accessibility calls (`AXIsProcessTrusted`).
    func isTrusted() -> Bool
    /// Picks the target standard, unminimized window of `pid` (focused window, or main window
    /// when focused is a sheet/panel). Returns `.noWindow` for `ownPID` or non-standard windows.
    func frontWindow(pid: pid_t, ownPID: pid_t, readTitle: Bool) -> Result<WindowHandle, WindowAccessError>
    /// Reads the current AX frame (position + size) of `window`.
    func readFrame(of window: WindowHandle) -> Result<WindowRect, WindowAccessError>
    /// Sets `target` on `window` in the required sequence: size, position, size.
    func setFrame(_ target: WindowRect, on window: WindowHandle) -> Result<Void, WindowAccessError>
    /// Returns standard, unminimized windows of `pid` in `kAXWindowsAttribute` order.
    func standardWindows(pid: pid_t, readTitles: Bool) -> [WindowHandle]
    /// Minimizes `window` by setting `kAXMinimizedAttribute` to true.
    func minimize(_ window: WindowHandle) -> Bool
    /// Returns a stable opaque token for `window`.
    func token(for window: WindowHandle) -> UInt64
    /// Lists standard windows of `pid` (including minimized ones) in one batched AX read per window.
    func listWindows(of pid: pid_t, timeout: Float) -> Result<[ListedWindow], WindowOperationError>
    /// Unminimizes (if requested), marks main, and raises `window`.
    func raiseWindow(_ window: WindowHandle, unminimize: Bool, timeout: Float) -> Result<Void, WindowOperationError>
    /// Checks `kAXFrontmostAttribute` settability and sets it to true on `pid`'s app element.
    func setFrontmost(pid: pid_t, timeout: Float) -> Result<Void, WindowOperationError>
    /// Minimizes `window` with explicit `timeout` and typed error reporting.
    func minimizeWindow(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError>
    /// Presses `window`'s `kAXFullScreenButtonAttribute` element.
    func pressFullScreen(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError>
    /// Presses `window`'s `kAXCloseButtonAttribute` element.
    func pressClose(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError>
    /// Returns true if `window` is still a valid accessibility element.
    func windowExists(_ window: WindowHandle, timeout: Float) -> Bool
    /// Reads `kAXTitleAttribute` of `window` for record-mode target checks.
    func readTitle(of window: WindowHandle, timeout: Float) -> String?
}

extension WindowAccess {
    public func listWindows(of pid: pid_t, timeout: Float) -> Result<[ListedWindow], WindowOperationError> {
        .success([])
    }

    public func raiseWindow(
        _ window: WindowHandle, unminimize: Bool, timeout: Float
    ) -> Result<Void, WindowOperationError> {
        .success(())
    }

    public func setFrontmost(pid: pid_t, timeout: Float) -> Result<Void, WindowOperationError> {
        .failure(.unsupported)
    }

    public func minimizeWindow(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        minimize(window) ? .success(()) : .failure(.unsupported)
    }

    public func pressFullScreen(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        .failure(.unsupported)
    }

    public func pressClose(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        .failure(.unsupported)
    }

    public func windowExists(_ window: WindowHandle, timeout: Float) -> Bool {
        false
    }

    public func readTitle(of window: WindowHandle, timeout: Float) -> String? {
        window.title
    }
}

/// Real macOS Accessibility implementation of `WindowAccess`.
public final class SystemWindowAccess: WindowAccess, @unchecked Sendable {
    /// Messaging timeout in seconds applied to each app element and each copied window element.
    public static let messagingTimeoutSeconds: Float = 1.0
    /// Per-element messaging timeout for list reads so a hung app never stalls the whole list,
    /// while giving live apps finishing a window animation enough headroom to answer.
    public static let listReadTimeoutSeconds: Float = 0.25
    /// Shared serial utility queue for all window Accessibility calls.
    public static let sharedQueue = DispatchQueue(label: "com.flash.windows.ax", qos: .utility)

    private let tokens = WindowTokens()
    private let tokensLock = NSLock()

    public init() {}

    public func isTrusted() -> Bool {
        AXIsProcessTrusted()
    }

    public func frontWindow(pid: pid_t, ownPID: pid_t, readTitle: Bool) -> Result<WindowHandle, WindowAccessError> {
        if pid <= 0 || pid == ownPID {
            return .failure(.noWindow)
        }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, Self.messagingTimeoutSeconds)
        switch copyWindow(from: app, attribute: kAXFocusedWindowAttribute as CFString) {
        case .success(let focused):
            AXUIElementSetMessagingTimeout(focused, Self.messagingTimeoutSeconds)
            if isStandardWindow(focused) {
                return validateAndWrap(focused, pid: pid, readTitle: readTitle)
            }
            // Focused window is a sheet or panel: fall back to main window.
            switch copyWindow(from: app, attribute: kAXMainWindowAttribute as CFString) {
            case .success(let mainWin):
                AXUIElementSetMessagingTimeout(mainWin, Self.messagingTimeoutSeconds)
                guard isStandardWindow(mainWin) else { return .failure(.noWindow) }
                return validateAndWrap(mainWin, pid: pid, readTitle: readTitle)
            case .failure(let err):
                return .failure(err)
            }
        case .failure(.noWindow):
            switch copyWindow(from: app, attribute: kAXMainWindowAttribute as CFString) {
            case .success(let mainWin):
                AXUIElementSetMessagingTimeout(mainWin, Self.messagingTimeoutSeconds)
                guard isStandardWindow(mainWin) else { return .failure(.noWindow) }
                return validateAndWrap(mainWin, pid: pid, readTitle: readTitle)
            case .failure(let err):
                return .failure(err)
            }
        case .failure(let err):
            return .failure(err)
        }
    }

    public func readFrame(of window: WindowHandle) -> Result<WindowRect, WindowAccessError> {
        guard let element = window.element else { return .failure(.noWindow) }
        var posRef: CFTypeRef?
        let posErr = AXUIElementCopyAttributeValue(element, kAXPositionAttribute as CFString, &posRef)
        if let mapped = mapError(posErr) { return .failure(mapped) }
        var sizeRef: CFTypeRef?
        let sizeErr = AXUIElementCopyAttributeValue(element, kAXSizeAttribute as CFString, &sizeRef)
        if let mapped = mapError(sizeErr) { return .failure(mapped) }
        guard let posVal = posRef, CFGetTypeID(posVal) == AXValueGetTypeID(),
            let sizeVal = sizeRef, CFGetTypeID(sizeVal) == AXValueGetTypeID()
        else {
            return .failure(.cannotMove(AXError.illegalArgument.rawValue))
        }
        var point = CGPoint.zero
        var size = CGSize.zero
        let okPos = AXValueGetValue(posVal as! AXValue, .cgPoint, &point)
        let okSize = AXValueGetValue(sizeVal as! AXValue, .cgSize, &size)
        guard okPos && okSize else {
            return .failure(.cannotMove(AXError.illegalArgument.rawValue))
        }
        return .success(
            WindowRect(
                x: Double(point.x), y: Double(point.y),
                width: Double(size.width), height: Double(size.height)
            )
        )
    }

    public func setFrame(_ target: WindowRect, on window: WindowHandle) -> Result<Void, WindowAccessError> {
        guard let element = window.element else { return .failure(.noWindow) }
        var size = CGSize(width: target.width, height: target.height)
        var point = CGPoint(x: target.x, y: target.y)
        guard let sizeVal1 = AXValueCreate(.cgSize, &size),
            let posVal = AXValueCreate(.cgPoint, &point),
            let sizeVal2 = AXValueCreate(.cgSize, &size)
        else {
            return .failure(.cannotMove(AXError.failure.rawValue))
        }
        // Size, position, then size again so a window crossing screen edges can expand to the
        // target size once moved onto the destination display.
        if let err = mapError(AXUIElementSetAttributeValue(element, kAXSizeAttribute as CFString, sizeVal1)) {
            return .failure(err)
        }
        if let err = mapError(AXUIElementSetAttributeValue(element, kAXPositionAttribute as CFString, posVal)) {
            return .failure(err)
        }
        if let err = mapError(AXUIElementSetAttributeValue(element, kAXSizeAttribute as CFString, sizeVal2)) {
            return .failure(err)
        }
        return .success(())
    }

    public func standardWindows(pid: pid_t, readTitles: Bool) -> [WindowHandle] {
        guard pid > 0 else { return [] }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, Self.messagingTimeoutSeconds)
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &ref)
        guard err == .success, let list = ref as? [AXUIElement] else { return [] }
        var out: [WindowHandle] = []
        for element in list {
            AXUIElementSetMessagingTimeout(element, Self.messagingTimeoutSeconds)
            guard isStandardWindow(element), !isMinimized(element) else { continue }
            let title = readTitles ? readTitleOf(element) : nil
            out.append(WindowHandle(element: element, pid: pid, title: title))
        }
        return out
    }

    public func minimize(_ window: WindowHandle) -> Bool {
        guard let element = window.element else { return false }
        return AXUIElementSetAttributeValue(element, kAXMinimizedAttribute as CFString, kCFBooleanTrue) == .success
    }

    public func token(for window: WindowHandle) -> UInt64 {
        guard let element = window.element else { return window.fakeID }
        tokensLock.lock()
        defer { tokensLock.unlock() }
        return tokens.token(for: element)
    }

    private func validateAndWrap(
        _ element: AXUIElement, pid: pid_t, readTitle: Bool
    ) -> Result<WindowHandle, WindowAccessError> {
        if isMinimized(element) {
            return .failure(.noWindow)
        }
        let title = readTitle ? readTitleOf(element) : nil
        return .success(WindowHandle(element: element, pid: pid, title: title))
    }

    private func copyWindow(from app: AXUIElement, attribute: CFString) -> Result<AXUIElement, WindowAccessError> {
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(app, attribute, &ref)
        if err == .noValue || err == .attributeUnsupported {
            return .failure(.noWindow)
        }
        if let mapped = mapError(err) {
            return .failure(mapped)
        }
        guard let ref, CFGetTypeID(ref) == AXUIElementGetTypeID() else {
            return .failure(.noWindow)
        }
        return .success(ref as! AXUIElement)
    }

    private func isStandardWindow(_ element: AXUIElement) -> Bool {
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXSubroleAttribute as CFString, &ref)
        guard err == .success, let subrole = ref as? String else { return false }
        return subrole == (kAXStandardWindowSubrole as String)
    }

    private func isMinimized(_ element: AXUIElement) -> Bool {
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXMinimizedAttribute as CFString, &ref)
        guard err == .success, let flag = ref as? Bool else { return false }
        return flag
    }

    private func readTitleOf(_ element: AXUIElement) -> String? {
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXTitleAttribute as CFString, &ref)
        guard err == .success else { return nil }
        return ref as? String
    }

    private func mapError(_ err: AXError) -> WindowAccessError? {
        switch err {
        case .success: return nil
        case .apiDisabled: return .apiDisabled
        case .cannotComplete: return .notResponding
        case .noValue, .invalidUIElement: return .noWindow
        default: return .cannotMove(err.rawValue)
        }
    }

    public func listWindows(of pid: pid_t, timeout: Float) -> Result<[ListedWindow], WindowOperationError> {
        guard pid > 0 else { return .success([]) }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeout)
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(app, kAXWindowsAttribute as CFString, &ref)
        if err == .noValue || err == .attributeUnsupported {
            return .success([])
        }
        if err != .success {
            return .failure(mapOperationError(err))
        }
        guard let list = ref as? [AXUIElement] else { return .success([]) }
        let attrs: [CFString] = [
            kAXTitleAttribute as CFString,
            kAXSubroleAttribute as CFString,
            kAXMinimizedAttribute as CFString,
            kAXMinimizeButtonAttribute as CFString,
            kAXCloseButtonAttribute as CFString,
            kAXFullScreenButtonAttribute as CFString,
            kAXPositionAttribute as CFString,
            kAXSizeAttribute as CFString,
        ]
        let cfAttrs = attrs as CFArray
        var out: [ListedWindow] = []
        for element in list {
            AXUIElementSetMessagingTimeout(element, timeout)
            var valuesRef: CFArray?
            let multiErr = AXUIElementCopyMultipleAttributeValues(element, cfAttrs, [], &valuesRef)
            if multiErr != .success {
                continue
            }
            guard let values = valuesRef as? [AnyObject], values.count == attrs.count else { continue }
            let isMinimized = (validSlot(values[2]) as? Bool) ?? false
            let subrole = validSlot(values[1]) as? String
            // AppKit reports a minimized standard window's subrole as `AXDialog` while it sits in
            // the Dock, so minimized windows must pass the standard-window filter too.
            guard subrole == (kAXStandardWindowSubrole as String) || isMinimized else {
                continue
            }
            let title = (validSlot(values[0]) as? String) ?? ""
            let canMinimize = isAXElement(validSlot(values[3]))
            let canClose = isAXElement(validSlot(values[4]))
            let canFullScreen = isAXElement(validSlot(values[5]))
            let frame = decodeFrame(posRef: validSlot(values[6]), sizeRef: validSlot(values[7]))
            let handle = WindowHandle(element: element, pid: pid, title: title)
            out.append(
                ListedWindow(
                    handle: handle,
                    title: title,
                    isMinimized: isMinimized,
                    canMinimize: canMinimize,
                    canClose: canClose,
                    canFullScreen: canFullScreen,
                    frame: frame
                )
            )
        }
        return .success(out)
    }

    public func raiseWindow(
        _ window: WindowHandle, unminimize: Bool, timeout: Float
    ) -> Result<Void, WindowOperationError> {
        guard let element = window.element else { return .failure(.gone) }
        AXUIElementSetMessagingTimeout(element, timeout)
        if unminimize {
            let err = AXUIElementSetAttributeValue(element, kAXMinimizedAttribute as CFString, kCFBooleanFalse)
            if err != .success && err != .attributeUnsupported {
                return .failure(mapOperationError(err))
            }
        }
        let mainErr = AXUIElementSetAttributeValue(element, kAXMainAttribute as CFString, kCFBooleanTrue)
        if mainErr == .invalidUIElement || mainErr == .apiDisabled {
            return .failure(mapOperationError(mainErr))
        }
        let raiseErr = AXUIElementPerformAction(element, kAXRaiseAction as CFString)
        if raiseErr != .success && raiseErr != .cannotComplete {
            return .failure(mapOperationError(raiseErr))
        }
        return .success(())
    }

    public func setFrontmost(pid: pid_t, timeout: Float) -> Result<Void, WindowOperationError> {
        guard pid > 0 else { return .failure(.gone) }
        let app = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(app, timeout)
        var settable = DarwinBoolean(false)
        let checkErr = AXUIElementIsAttributeSettable(app, kAXFrontmostAttribute as CFString, &settable)
        if checkErr != .success {
            return .failure(mapOperationError(checkErr))
        }
        guard settable.boolValue else { return .failure(.unsupported) }
        let setErr = AXUIElementSetAttributeValue(app, kAXFrontmostAttribute as CFString, kCFBooleanTrue)
        if setErr != .success {
            return .failure(mapOperationError(setErr))
        }
        return .success(())
    }

    public func minimizeWindow(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        guard let element = window.element else { return .failure(.gone) }
        AXUIElementSetMessagingTimeout(element, timeout)
        let err = AXUIElementSetAttributeValue(element, kAXMinimizedAttribute as CFString, kCFBooleanTrue)
        return err == .success ? .success(()) : .failure(mapOperationError(err))
    }

    public func pressFullScreen(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        pressButton(on: window, attribute: kAXFullScreenButtonAttribute as CFString, timeout: timeout)
    }

    public func pressClose(_ window: WindowHandle, timeout: Float) -> Result<Void, WindowOperationError> {
        pressButton(on: window, attribute: kAXCloseButtonAttribute as CFString, timeout: timeout)
    }

    public func windowExists(_ window: WindowHandle, timeout: Float) -> Bool {
        guard let element = window.element else { return false }
        AXUIElementSetMessagingTimeout(element, timeout)
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, kAXRoleAttribute as CFString, &ref)
        return err != .invalidUIElement && err != .apiDisabled
    }

    public func readTitle(of window: WindowHandle, timeout: Float) -> String? {
        guard let element = window.element else { return window.title }
        AXUIElementSetMessagingTimeout(element, timeout)
        return readTitleOf(element)
    }

    private func pressButton(
        on window: WindowHandle, attribute: CFString, timeout: Float
    ) -> Result<Void, WindowOperationError> {
        guard let element = window.element else { return .failure(.gone) }
        AXUIElementSetMessagingTimeout(element, timeout)
        var ref: CFTypeRef?
        let err = AXUIElementCopyAttributeValue(element, attribute, &ref)
        if err == .noValue || err == .attributeUnsupported {
            return .failure(.unsupported)
        }
        if err != .success {
            return .failure(mapOperationError(err))
        }
        guard let ref, CFGetTypeID(ref) == AXUIElementGetTypeID() else {
            return .failure(.unsupported)
        }
        let button = ref as! AXUIElement
        AXUIElementSetMessagingTimeout(button, timeout)
        let pressErr = AXUIElementPerformAction(button, kAXPressAction as CFString)
        return pressErr == .success ? .success(()) : .failure(mapOperationError(pressErr))
    }

    private func validSlot(_ slot: AnyObject) -> AnyObject? {
        if slot is NSNull { return nil }
        let cf: CFTypeRef = slot
        if CFGetTypeID(cf) == AXValueGetTypeID(), AXValueGetType(cf as! AXValue) == .axError {
            return nil
        }
        return slot
    }

    private func isAXElement(_ slot: AnyObject?) -> Bool {
        guard let slot else { return false }
        return CFGetTypeID(slot as CFTypeRef) == AXUIElementGetTypeID()
    }

    private func decodeFrame(posRef: AnyObject?, sizeRef: AnyObject?) -> WindowRect? {
        guard let posVal = posRef, CFGetTypeID(posVal as CFTypeRef) == AXValueGetTypeID(),
            let sizeVal = sizeRef, CFGetTypeID(sizeVal as CFTypeRef) == AXValueGetTypeID()
        else {
            return nil
        }
        var point = CGPoint.zero
        var size = CGSize.zero
        guard AXValueGetValue(posVal as! AXValue, .cgPoint, &point),
            AXValueGetValue(sizeVal as! AXValue, .cgSize, &size)
        else {
            return nil
        }
        return WindowRect(
            x: Double(point.x), y: Double(point.y),
            width: Double(size.width), height: Double(size.height)
        )
    }

    private func mapOperationError(_ err: AXError) -> WindowOperationError {
        switch err {
        case .invalidUIElement: return .gone
        case .attributeUnsupported, .actionUnsupported, .noValue: return .unsupported
        case .cannotComplete: return .cannotComplete
        case .apiDisabled: return .apiDisabled
        default: return .failed(err.rawValue)
        }
    }
}

/// Stage Manager's own preferences (`com.apple.WindowManager`) and the Dock side, read per move.
public struct StageManagerState: Equatable, Sendable {
    /// `[windows] respect_stage_manager`, set by the app when the section loads.
    @MainActor public static var respect = true

    public var isActive: Bool
    public var autoHide: Bool
    public var dockOnLeft: Bool

    public init(isActive: Bool, autoHide: Bool, dockOnLeft: Bool) {
        self.isActive = isActive
        self.autoHide = autoHide
        self.dockOnLeft = dockOnLeft
    }

    public static func read() -> StageManagerState {
        let domain = "com.apple.WindowManager" as CFString
        // Another process writes these; without a sync the cached values can be stale.
        CFPreferencesAppSynchronize(domain)
        CFPreferencesAppSynchronize("com.apple.dock" as CFString)
        func bool(_ key: String, _ app: CFString) -> Bool {
            (CFPreferencesCopyAppValue(key as CFString, app) as? NSNumber)?.boolValue ?? false
        }
        let orientation = CFPreferencesCopyAppValue("orientation" as CFString, "com.apple.dock" as CFString) as? String
        return StageManagerState(
            isActive: bool("GloballyEnabled", domain), autoHide: bool("AutoHide", domain),
            dockOnLeft: orientation == "left")
    }
}
