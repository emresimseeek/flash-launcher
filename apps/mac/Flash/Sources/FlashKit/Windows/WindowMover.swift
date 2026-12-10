import AppKit
import FlashCore
import Foundation

/// Target window filter read from `--window-test-target-file` under `--system-runner record`:
/// line 1 is the process id, lines 2..N are exact scratch window titles (one per line).
public struct WindowRecordTarget: Equatable, Sendable {
    public let pid: pid_t
    public let titles: [String]
    /// First listed title; preserved for callers expecting a single scratch window.
    public var title: String { titles.first ?? "" }

    public init(pid: pid_t, title: String) {
        self.pid = pid
        self.titles = [title]
    }

    public init(pid: pid_t, titles: [String]) {
        self.pid = pid
        self.titles = titles
    }

    /// Reads the target file (pid on line 1, one or more non-empty titles on lines 2..N).
    public static func load(from url: URL) -> WindowRecordTarget? {
        guard let text = try? String(contentsOf: url, encoding: .utf8) else { return nil }
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        guard lines.count >= 2,
            let pid = pid_t(lines[0].trimmingCharacters(in: .whitespacesAndNewlines))
        else {
            return nil
        }
        let titles = lines.dropFirst()
            .map { String($0).trimmingCharacters(in: .newlines) }
            .filter { !$0.isEmpty }
        guard !titles.isEmpty else { return nil }
        return WindowRecordTarget(pid: pid, titles: titles)
    }

    public func matches(pid: pid_t, title: String?) -> Bool {
        guard self.pid == pid, let title else { return false }
        return titles.contains(title)
    }
}

/// Result of one window placement attempt, used by logic tests and status reporting.
public enum WindowMoveOutcome: Equatable, Sendable {
    case placed
    case unchanged
    case noOtherScreen
    case nothingToRestore
    case skipped
    case missingAccessibility
    case failed(WindowAccessError)

    public var statusLine: String? {
        switch self {
        case .placed, .unchanged, .skipped, .missingAccessibility: return nil
        case .noOtherScreen: return "There is no other display"
        case .nothingToRestore: return "Nothing to restore"
        case .failed(let err): return err.statusMessage
        }
    }

    var logKind: String {
        switch self {
        case .placed: return "placed"
        case .unchanged: return "unchanged"
        case .noOtherScreen: return "no-other-screen"
        case .nothingToRestore: return "nothing-to-restore"
        case .skipped: return "skipped"
        case .missingAccessibility: return "missing-accessibility"
        case .failed(let err):
            switch err {
            case .noWindow: return "no-window"
            case .fullScreen: return "full-screen"
            case .notResponding: return "not-responding"
            case .apiDisabled: return "api-disabled"
            case .minimumSize: return "minimum-size"
            case .cannotMove(let code): return "cannot-move(\(code))"
            }
        }
    }
}

/// Evaluates read-back geometry after a frame set against the target frame.
public func evaluateWindowReadBack(target: WindowRect, actual: WindowRect) -> WindowAccessError? {
    let tolerance = 1.0
    if actual.width > target.width + tolerance || actual.height > target.height + tolerance {
        return .minimumSize
    }
    if abs(actual.x - target.x) > tolerance || abs(actual.y - target.y) > tolerance {
        return .cannotMove(0)
    }
    return nil
}

/// Coordinates reading screens and frontmost app on main, running AX calls on one serial utility
/// queue, and applying the core's placement decision.
@MainActor
public final class WindowMover {
    /// Deadline for strategy B panel hide hand-over before giving up on the front app.
    public static let frontAppHandoverTimeout: Duration = .milliseconds(500)

    /// True when firing a window command from the launcher panel needs to wait for `NSApp.hide`
    /// front-app handover (Strategy B activating presenter).
    public static func needsHandover(origin: ActionOrigin, strategy: ActivationStrategy?) -> Bool {
        origin == .panel && strategy == .b
    }
    private static let builtInIDs: Set<String> = [
        "left_half", "right_half", "top_half", "bottom_half",
        "top_left_quarter", "top_right_quarter", "bottom_left_quarter", "bottom_right_quarter",
        "first_third", "center_third", "last_third", "first_two_thirds", "last_two_thirds",
        "maximize", "center", "next_display", "previous_display", "restore",
    ]

    private let access: WindowAccess
    private let placeFn: @Sendable (WindowRequest) throws(FlashError) -> WindowPlacement
    private let screensProvider: @MainActor () -> [WindowScreen]
    private let frontPIDProvider: @MainActor () -> pid_t
    private let ownPID: pid_t
    private let recordMode: Bool
    private let targetFileURL: URL?
    private let log: LogSink
    private let timingLine: (@Sendable (String) -> Void)?
    private let queue = DispatchQueue(label: "com.flash.windows.ax", qos: .utility)

    /// Called on main when Accessibility permission is missing (`AXIsProcessTrusted` false or `apiDisabled`).
    public var onMissingAccessibility: (@MainActor () -> Void)?
    /// Called on main with the status line (nil clears) and origin after each move.
    public var onStatus: (@MainActor (_ text: String?, _ origin: ActionOrigin) -> Void)?

    public init(
        access: WindowAccess = SystemWindowAccess(),
        place: @escaping @Sendable (WindowRequest) throws(FlashError) -> WindowPlacement,
        screens: @escaping @MainActor () -> [WindowScreen] = {
            ScreenCoordinates.flipToAX(screens: NSScreen.screens.map { ($0.frame, $0.visibleFrame) })
        },
        frontPID: @escaping @MainActor () -> pid_t = {
            NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
        },
        ownPID: pid_t = ProcessInfo.processInfo.processIdentifier,
        recordMode: Bool = false,
        targetFileURL: URL? = nil,
        log: LogSink,
        timingLine: (@Sendable (String) -> Void)? = nil
    ) {
        self.access = access
        self.placeFn = place
        self.screensProvider = screens
        self.frontPIDProvider = frontPID
        self.ownPID = ownPID
        self.recordMode = recordMode
        self.targetFileURL = targetFileURL
        self.log = log
        self.timingLine = timingLine
    }

    /// Places the front window for command `id`, waiting briefly for front-app handover when
    /// `waitForHandover` is true (strategy B fallback).
    public func place(
        _ id: String,
        origin: ActionOrigin,
        waitForHandover: Bool = false,
        clock: @escaping @MainActor () async -> Void = {
            try? await Task.sleep(for: .milliseconds(10))
        },
        now: @escaping @MainActor () -> ContinuousClock.Instant = { ContinuousClock.now },
        completion: (@MainActor (WindowMoveOutcome) -> Void)? = nil
    ) {
        if !access.isTrusted() {
            onMissingAccessibility?()
            recordLog(id: id, outcome: .missingAccessibility, ms: 0)
            completion?(.missingAccessibility)
            return
        }
        if waitForHandover && frontPIDProvider() == ownPID {
            Task { @MainActor [weak self] in
                guard let self else { return }
                let deadline = now().advanced(by: Self.frontAppHandoverTimeout)
                while self.frontPIDProvider() == self.ownPID && now() < deadline {
                    await clock()
                }
                self.dispatchMove(id: id, origin: origin, completion: completion)
            }
            return
        }
        dispatchMove(id: id, origin: origin, completion: completion)
    }

    private func dispatchMove(
        id: String,
        origin: ActionOrigin,
        completion: (@MainActor (WindowMoveOutcome) -> Void)?
    ) {
        let screens = screensProvider()
        let pid = frontPIDProvider()
        let start = ContinuousClock.now
        let access = self.access
        let placeFn = self.placeFn
        let ownPID = self.ownPID
        let recordMode = self.recordMode
        let targetFileURL = self.targetFileURL

        queue.async { [weak self] in
            let outcome = Self.performOnQueue(
                id: id, screens: screens, pid: pid, ownPID: ownPID,
                access: access, placeFn: placeFn, recordMode: recordMode, targetFileURL: targetFileURL
            )
            let elapsedMs = Self.elapsedMilliseconds(since: start)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if case .failed(.apiDisabled) = outcome {
                    self.onMissingAccessibility?()
                } else {
                    self.onStatus?(outcome.statusLine, origin)
                }
                self.recordLog(id: id, outcome: outcome, ms: elapsedMs)
                completion?(outcome)
            }
        }
    }

    private nonisolated static func performOnQueue(
        id: String,
        screens: [WindowScreen],
        pid: pid_t,
        ownPID: pid_t,
        access: WindowAccess,
        placeFn: @Sendable (WindowRequest) throws(FlashError) -> WindowPlacement,
        recordMode: Bool,
        targetFileURL: URL?
    ) -> WindowMoveOutcome {
        guard !screens.isEmpty else { return .failed(.noWindow) }
        let handle: WindowHandle
        switch access.frontWindow(pid: pid, ownPID: ownPID, readTitle: recordMode) {
        case .success(let h): handle = h
        case .failure(let err): return .failed(err)
        }
        let currentFrame: WindowRect
        switch access.readFrame(of: handle) {
        case .success(let f): currentFrame = f
        case .failure(let err): return .failed(err)
        }
        if ScreenCoordinates.isFullScreen(window: currentFrame, screens: screens) {
            return .failed(.fullScreen)
        }
        let token = access.token(for: handle)
        let placement: WindowPlacement
        do {
            placement = try placeFn(
                WindowRequest(screens: screens, window: currentFrame, windowToken: token, command: id)
            )
        } catch {
            return .failed(.cannotMove(0))
        }
        if placement.flags.contains(.noOtherScreen) {
            return .noOtherScreen
        }
        if placement.flags.contains(.nothingToRestore) {
            return .nothingToRestore
        }
        if placement.flags.contains(.unchanged) {
            return .unchanged
        }
        if recordMode {
            guard let url = targetFileURL,
                let target = WindowRecordTarget.load(from: url),
                target.matches(pid: handle.pid, title: handle.title)
            else {
                return .skipped
            }
        }
        if case .failure(let err) = access.setFrame(placement.frame, on: handle) {
            return .failed(err)
        }
        switch access.readFrame(of: handle) {
        case .success(let actual):
            if let err = evaluateWindowReadBack(target: placement.frame, actual: actual) {
                return .failed(err)
            }
            return .placed
        case .failure(let err):
            return .failed(err)
        }
    }

    nonisolated static func elapsedMilliseconds(
        since start: ContinuousClock.Instant,
        to end: ContinuousClock.Instant = ContinuousClock.now
    ) -> Int {
        let elapsed = start.duration(to: end)
        let seconds = Double(elapsed.components.seconds)
        let atto = Double(elapsed.components.attoseconds) / 1e18
        return max(0, Int(((seconds + atto) * 1000.0).rounded()))
    }

    private func recordLog(id: String, outcome: WindowMoveOutcome, ms: Int) {
        let safeID = Self.builtInIDs.contains(id) ? id : "custom"
        log.write(.info, "window \(safeID) \(outcome.logKind) ms=\(ms)")
        timingLine?("window \(safeID) \(outcome.logKind) ms=\(ms)")
    }
}
