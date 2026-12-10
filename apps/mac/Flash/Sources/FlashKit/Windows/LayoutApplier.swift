import AppKit
@preconcurrency import ApplicationServices
import FlashCore
import Foundation

/// Minimal description of a running application needed by layout capture and apply.
public struct RunningAppInfo: Equatable, Sendable {
    public let pid: pid_t
    public let bundleID: String
    public let isRegular: Bool

    public init(pid: pid_t, bundleID: String, isRegular: Bool) {
        self.pid = pid
        self.bundleID = bundleID
        self.isRegular = isRegular
    }
}

/// Token keeping an active `AXObserver` window-created subscription alive until cancelled.
public protocol WindowCreationObservation: AnyObject, Sendable {
    func cancel()
}

/// Workspace and observer seam for `LayoutApplier` (faked in logic tests so nothing launches).
/// Outcome of subscribing to `kAXWindowCreatedNotification`.
public enum WindowSubscriptionResult: Sendable {
    case subscribed(WindowCreationObservation)
    case failed(AXError)
}

public protocol WindowWorkspace: Sendable {
    @MainActor func runningApplications() -> [RunningAppInfo]
    @MainActor func runningApplications(bundleID: String) -> [RunningAppInfo]
    @MainActor func applicationURL(bundleID: String) -> URL?
    @MainActor func openApplication(at url: URL, activates: Bool, completion: @escaping @Sendable (pid_t?) -> Void)
    /// Attempts to subscribe to `kAXWindowCreatedNotification` for `pid`.
    func subscribeWindowCreated(
        pid: pid_t,
        onCreated: @escaping @Sendable () -> Void
    ) -> WindowSubscriptionResult
}

private final class SystemWindowObservation: WindowCreationObservation, @unchecked Sendable {
    private let observer: AXObserver
    private let appElement: AXUIElement
    private let box: Unmanaged<CallbackBox>
    private let axQueue: DispatchQueue
    private var cancelled = false
    private let lock = NSLock()

    final class CallbackBox: @unchecked Sendable {
        let onCreated: @Sendable () -> Void
        init(_ onCreated: @escaping @Sendable () -> Void) { self.onCreated = onCreated }
    }

    init(observer: AXObserver, appElement: AXUIElement, box: Unmanaged<CallbackBox>, axQueue: DispatchQueue) {
        self.observer = observer
        self.appElement = appElement
        self.box = box
        self.axQueue = axQueue
    }

    deinit {
        cancel()
    }

    func cancel() {
        lock.lock()
        guard !cancelled else {
            lock.unlock()
            return
        }
        cancelled = true
        lock.unlock()
        let observer = self.observer
        let appElement = self.appElement
        let box = self.box
        let axQueue = self.axQueue
        DispatchQueue.main.async {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .defaultMode)
            box.release()
            axQueue.async {
                AXObserverRemoveNotification(observer, appElement, kAXWindowCreatedNotification as CFString)
            }
        }
    }
}

private func axWindowCreatedCallback(
    _: AXObserver, _: AXUIElement, _: CFString, refcon: UnsafeMutableRawPointer?
) {
    guard let refcon else { return }
    let box = Unmanaged<SystemWindowObservation.CallbackBox>.fromOpaque(refcon).takeUnretainedValue()
    box.onCreated()
}

/// Real AppKit + Accessibility implementation of `WindowWorkspace`.
public final class SystemWindowWorkspace: WindowWorkspace, @unchecked Sendable {
    private let axQueue: DispatchQueue

    public init(axQueue: DispatchQueue = DispatchQueue(label: "com.flash.windows.observer", qos: .utility)) {
        self.axQueue = axQueue
    }

    @MainActor
    public func runningApplications() -> [RunningAppInfo] {
        NSWorkspace.shared.runningApplications.compactMap { app in
            guard let bundleID = app.bundleIdentifier, !bundleID.isEmpty else { return nil }
            return RunningAppInfo(
                pid: app.processIdentifier,
                bundleID: bundleID,
                isRegular: app.activationPolicy == .regular
            )
        }
    }

    @MainActor
    public func runningApplications(bundleID: String) -> [RunningAppInfo] {
        NSRunningApplication.runningApplications(withBundleIdentifier: bundleID).map { app in
            RunningAppInfo(
                pid: app.processIdentifier,
                bundleID: bundleID,
                isRegular: app.activationPolicy == .regular
            )
        }
    }

    @MainActor
    public func applicationURL(bundleID: String) -> URL? {
        NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID)
    }

    @MainActor
    public func openApplication(at url: URL, activates: Bool, completion: @escaping @Sendable (pid_t?) -> Void) {
        let config = NSWorkspace.OpenConfiguration()
        config.activates = activates
        NSWorkspace.shared.openApplication(at: url, configuration: config) { app, _ in
            completion(app?.processIdentifier)
        }
    }

    public func subscribeWindowCreated(
        pid: pid_t,
        onCreated: @escaping @Sendable () -> Void
    ) -> WindowSubscriptionResult {
        var observerRef: AXObserver?
        let createErr = AXObserverCreate(pid, axWindowCreatedCallback, &observerRef)
        guard createErr == .success, let observer = observerRef else {
            return .failed(createErr)
        }
        let appElement = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(appElement, SystemWindowAccess.messagingTimeoutSeconds)
        let box = Unmanaged.passRetained(SystemWindowObservation.CallbackBox(onCreated))
        let addErr = AXObserverAddNotification(
            observer, appElement, kAXWindowCreatedNotification as CFString, box.toOpaque()
        )
        guard addErr == .success else {
            box.release()
            return .failed(addErr)
        }
        // Observer run loop source must be attached to a live run loop; main run loop delivers callbacks.
        DispatchQueue.main.sync {
            CFRunLoopAddSource(CFRunLoopGetMain(), AXObserverGetRunLoopSource(observer), .defaultMode)
        }
        return .subscribed(
            SystemWindowObservation(observer: observer, appElement: appElement, box: box, axQueue: axQueue)
        )
    }
}

/// Result of capturing current on-screen windows for a layout draft.
public struct LayoutCaptureResult: Equatable, Sendable {
    public let screens: [WindowScreen]
    public let windows: [WindowLayoutDraftWindow]
    public let totalFound: Int
}

/// Captures current windows into layouts and applies saved layouts across apps.
@MainActor
public final class LayoutApplier {
    /// Maximum wait for a newly launched app's first window.
    public static let windowWaitTimeout: Duration = .seconds(10)
    /// Interval between `AXObserverAddNotification` retries while an app finishes launching.
    public static let subscribeRetryInterval: Duration = .milliseconds(100)

    private let access: WindowAccess
    private let workspace: WindowWorkspace
    private let layoutsProvider: @Sendable () throws(FlashError) -> [WindowLayout]
    private let placeFn: @Sendable (WindowRequest) throws(FlashError) -> WindowPlacement
    private let screensProvider: @MainActor () -> [WindowScreen]
    private let ownPID: pid_t
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let sleepFn: @Sendable (Duration) async -> Void
    private let queue = DispatchQueue(label: "com.flash.windows.layout", qos: .utility)

    public var onMissingAccessibility: (@MainActor () -> Void)?
    public var onStatus: (@MainActor (_ text: String?, _ origin: ActionOrigin) -> Void)?

    public init(
        access: WindowAccess = SystemWindowAccess(),
        workspace: WindowWorkspace = SystemWindowWorkspace(),
        layouts: @escaping @Sendable () throws(FlashError) -> [WindowLayout],
        place: @escaping @Sendable (WindowRequest) throws(FlashError) -> WindowPlacement,
        screens: @escaping @MainActor () -> [WindowScreen] = {
            ScreenCoordinates.flipToAX(screens: NSScreen.screens.map { ($0.frame, $0.visibleFrame) })
        },
        ownPID: pid_t = ProcessInfo.processInfo.processIdentifier,
        recordMode: Bool = false,
        targetFileURL: URL? = nil,
        log: LogSink,
        timingLine: (@Sendable (String) -> Void)? = nil,
        sleep: @escaping @Sendable (Duration) async -> Void = { duration in
            try? await Task.sleep(for: duration)
        }
    ) {
        self.access = access
        self.workspace = workspace
        self.layoutsProvider = layouts
        self.placeFn = place
        self.screensProvider = screens
        self.ownPID = ownPID
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.log = log
        self.timingLine = timingLine
        self.sleepFn = sleep
    }

    /// Captures standard, unminimized windows of regular running apps (excluding Flash) in
    /// `runningApplications` order, sending at most `flashWindowLayoutMaxDraftWindows` (64).
    public func captureCurrentWindows() async -> LayoutCaptureResult {
        let screens = screensProvider()
        let apps = workspace.runningApplications().filter { $0.isRegular && $0.pid != ownPID }
        let access = self.access
        return await withCheckedContinuation { continuation in
            queue.async {
                var all: [WindowLayoutDraftWindow] = []
                for app in apps {
                    for win in access.standardWindows(pid: app.pid, readTitles: false) {
                        if case .success(let frame) = access.readFrame(of: win) {
                            all.append(WindowLayoutDraftWindow(app: app.bundleID, frame: frame))
                        }
                    }
                }
                let capped = Array(all.prefix(flashWindowLayoutMaxDraftWindows))
                continuation.resume(
                    returning: LayoutCaptureResult(screens: screens, windows: capped, totalFound: all.count))
            }
        }
    }

    /// Applies saved layout `layoutID` and reports `"Placed X of Y windows"`.
    public func apply(
        layoutID: Int64,
        origin: ActionOrigin,
        completion: (@MainActor (_ placed: Int, _ total: Int) -> Void)? = nil
    ) {
        if !access.isTrusted() {
            onMissingAccessibility?()
            completion?(0, 0)
            return
        }
        guard let layouts = try? layoutsProvider(),
            let layout = layouts.first(where: { $0.id == layoutID })
        else {
            onStatus?("Layout not found", origin)
            completion?(0, 0)
            return
        }
        let screens = screensProvider()
        Task { @MainActor [weak self] in
            guard let self else { return }
            let (placed, total) = await self.runApply(layout: layout, screens: screens)
            let line = "Placed \(placed) of \(total) windows"
            self.log.write(.info, "window layout placed=\(placed) total=\(total)")
            self.onStatus?(line, origin)
            completion?(placed, total)
        }
    }

    private func runApply(layout: WindowLayout, screens: [WindowScreen]) async -> (Int, Int) {
        let total = layout.entries.count
        var placed = 0
        var usedScreens: Set<UInt32> = []
        var placedHandles: [WindowHandle] = []
        var consumedPerApp: [String: Int] = [:]
        let recordTarget = recordMode ? targetFileURL.flatMap(WindowRecordTarget.load(from:)) : nil

        for (index, entry) in layout.entries.enumerated() {
            let appIndex = consumedPerApp[entry.app, default: 0]
            consumedPerApp[entry.app] = appIndex + 1

            let pid = await resolveAppPID(bundleID: entry.app, opensApp: entry.opensApp)
            guard let pid else { continue }
            guard let handle = await resolveWindow(pid: pid, index: appIndex, recordTarget: recordTarget) else {
                continue
            }
            let didPlace = await placeEntry(
                layoutID: layout.id, entryIndex: UInt32(index),
                handle: handle, screens: screens, recordTarget: recordTarget
            )
            if let screenIdx = didPlace {
                placed += 1
                usedScreens.insert(screenIdx)
                placedHandles.append(handle)
            }
        }

        if layout.others == .minimize && !usedScreens.isEmpty {
            await minimizeOtherWindows(screens: screens, usedScreens: usedScreens, placedHandles: placedHandles)
        }
        return (placed, total)
    }

    private func resolveAppPID(bundleID: String, opensApp: Bool) async -> pid_t? {
        if let running = workspace.runningApplications(bundleID: bundleID).first {
            return running.pid
        }
        guard opensApp else { return nil }
        if recordMode {
            timingLine?("window layout launch skipped")
            return nil
        }
        guard let url = workspace.applicationURL(bundleID: bundleID) else { return nil }
        return await withCheckedContinuation { continuation in
            workspace.openApplication(at: url, activates: false) { pid in
                continuation.resume(returning: pid)
            }
        }
    }

    private func resolveWindow(pid: pid_t, index: Int, recordTarget: WindowRecordTarget?) async -> WindowHandle? {
        let windows = await readStandardWindows(pid: pid, readTitles: recordMode)
        if recordMode {
            if let recordTarget,
                let matching = windows.first(where: { recordTarget.matches(pid: $0.pid, title: $0.title) })
            {
                return matching
            }
            timingLine?("window layout place skipped")
            return nil
        }
        if index < windows.count {
            return windows[index]
        }
        return await waitForFirstWindow(pid: pid, neededIndex: index)
    }

    private func waitForFirstWindow(pid: pid_t, neededIndex: Int) async -> WindowHandle? {
        let deadline = ContinuousClock.now.advanced(by: Self.windowWaitTimeout)
        var observation: WindowCreationObservation?
        defer { observation?.cancel() }

        let signal = AsyncFlag()
        while ContinuousClock.now < deadline {
            if observation == nil {
                let result: WindowSubscriptionResult = await withCheckedContinuation { cont in
                    queue.async { [workspace] in
                        cont.resume(returning: workspace.subscribeWindowCreated(pid: pid) { signal.fire() })
                    }
                }
                if case .subscribed(let obs) = result {
                    observation = obs
                    // Re-read once after subscribing so a window created before subscribe is not missed.
                    let windows = await readStandardWindows(pid: pid, readTitles: false)
                    if neededIndex < windows.count { return windows[neededIndex] }
                }
            }
            if signal.consume() {
                let windows = await readStandardWindows(pid: pid, readTitles: false)
                if neededIndex < windows.count { return windows[neededIndex] }
            }
            await sleepFn(Self.subscribeRetryInterval)
            let windows = await readStandardWindows(pid: pid, readTitles: false)
            if neededIndex < windows.count { return windows[neededIndex] }
        }
        return nil
    }

    private func readStandardWindows(pid: pid_t, readTitles: Bool) async -> [WindowHandle] {
        await withCheckedContinuation { cont in
            queue.async { [access] in
                cont.resume(returning: access.standardWindows(pid: pid, readTitles: readTitles))
            }
        }
    }

    private func placeEntry(
        layoutID: Int64,
        entryIndex: UInt32,
        handle: WindowHandle,
        screens: [WindowScreen],
        recordTarget: WindowRecordTarget?
    ) async -> UInt32? {
        await withCheckedContinuation { cont in
            queue.async { [access, placeFn, recordMode, timingLine] in
                guard case .success(let current) = access.readFrame(of: handle) else {
                    cont.resume(returning: nil)
                    return
                }
                let token = access.token(for: handle)
                guard
                    let placement = try? placeFn(
                        WindowRequest(
                            screens: screens, window: current, windowToken: token,
                            command: "", layoutID: layoutID, entry: entryIndex
                        )
                    )
                else {
                    cont.resume(returning: nil)
                    return
                }
                if placement.flags.contains(.unchanged) {
                    cont.resume(returning: placement.screen)
                    return
                }
                if recordMode {
                    guard let recordTarget, recordTarget.matches(pid: handle.pid, title: handle.title) else {
                        timingLine?("window layout place skipped")
                        cont.resume(returning: nil)
                        return
                    }
                }
                guard case .success = access.setFrame(placement.frame, on: handle),
                    case .success(let actual) = access.readFrame(of: handle),
                    evaluateWindowReadBack(target: placement.frame, actual: actual) == nil
                else {
                    cont.resume(returning: nil)
                    return
                }
                cont.resume(returning: placement.screen)
            }
        }
    }

    private func minimizeOtherWindows(
        screens: [WindowScreen],
        usedScreens: Set<UInt32>,
        placedHandles: [WindowHandle]
    ) async {
        if recordMode {
            timingLine?("window layout minimize skipped")
            return
        }
        let apps = workspace.runningApplications().filter { $0.isRegular && $0.pid != ownPID }
        await withCheckedContinuation { (cont: CheckedContinuation<Void, Never>) in
            queue.async { [access] in
                for app in apps {
                    for win in access.standardWindows(pid: app.pid, readTitles: false) {
                        if placedHandles.contains(where: { $0.matches(win) }) { continue }
                        guard case .success(let frame) = access.readFrame(of: win) else { continue }
                        let screenIdx = Self.screenIndex(for: frame, screens: screens)
                        if usedScreens.contains(screenIdx) {
                            _ = access.minimize(win)
                        }
                    }
                }
                cont.resume()
            }
        }
    }

    private nonisolated static func screenIndex(for window: WindowRect, screens: [WindowScreen]) -> UInt32 {
        var best = 0
        var bestArea = 0.0
        for (idx, screen) in screens.enumerated() {
            let x0 = max(window.x, screen.frame.x)
            let y0 = max(window.y, screen.frame.y)
            let x1 = min(window.x + window.width, screen.frame.x + screen.frame.width)
            let y1 = min(window.y + window.height, screen.frame.y + screen.frame.height)
            let area = (x1 > x0 && y1 > y0) ? (x1 - x0) * (y1 - y0) : 0.0
            if area > bestArea {
                bestArea = area
                best = idx
            }
        }
        return UInt32(best)
    }
}

private final class AsyncFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var raised = false

    func fire() {
        lock.lock()
        raised = true
        lock.unlock()
    }

    func consume() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        let was = raised
        raised = false
        return was
    }
}
