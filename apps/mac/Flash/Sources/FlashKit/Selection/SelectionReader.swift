import AppKit
import Foundation

/// The app that held focus when Flash was invoked.
public struct FrontApp: Equatable, Sendable {
    public var pid: pid_t
    public var name: String
    public var bundleID: String?

    public init(pid: pid_t, name: String, bundleID: String? = nil) {
        self.pid = pid
        self.name = name
        self.bundleID = bundleID
    }

    /// Captures the current frontmost application on the main actor.
    @MainActor
    public static func frontmost() -> FrontApp? {
        guard let app = NSWorkspace.shared.frontmostApplication else { return nil }
        return FrontApp(
            pid: app.processIdentifier,
            name: app.localizedName ?? "",
            bundleID: app.bundleIdentifier
        )
    }
}

/// Which route obtained the selected text.
public enum SelectionRoute: String, Equatable, Sendable {
    case ax
    case copy
}

/// Why a selection read produced no text; raw values are the timing-probe words.
public enum SelectionMiss: String, Equatable, Sendable {
    case nothingSelected = "nothing_selected"
    case unavailable
    case notAnswering = "not_answering"
    case secure
    case tooLong = "too_long"
    case multiple
    case noAccess = "no_access"
    case ownApp = "own_app"
    case copyTimeout = "copy_timeout"
    case noText = "no_text"
    case readsBlocked = "reads_blocked"
    case clipboardTooBig = "clipboard_too_big"
}

/// Result of reading the front app's selection.
public enum SelectionRead: Equatable, Sendable {
    case text(String, route: SelectionRoute, editable: Bool?)
    case miss(SelectionMiss)

    public var probeResultWord: String {
        switch self {
        case .text: return "text"
        case .miss(let miss): return miss.rawValue
        }
    }

    public var editable: Bool? {
        switch self {
        case .text(_, _, let editable): return editable
        case .miss: return nil
        }
    }
}

/// Forced route override for deterministic real-app tests (timing mode only).
public enum ForcedSelectionRoute: String, Sendable {
    case ax
    case copy
}

/// Returns true when the user's preferred languages include Turkish (`tr`) or Azerbaijani (`az`).
public func prefersTurkishCase(languages: [String] = Locale.preferredLanguages) -> Bool {
    languages.contains { lang in
        let lower = lang.lowercased()
        return lower == "tr" || lower.hasPrefix("tr-") || lower.hasPrefix("tr_")
            || lower == "az" || lower.hasPrefix("az-") || lower.hasPrefix("az_")
    }
}

/// Reads the front app's selected text; faked in unit tests.
@MainActor
public protocol SelectionReading: AnyObject {
    func read(front: FrontApp, allowCopy: Bool, done: @escaping @MainActor (SelectionRead) -> Void)
}

/// Composes the AX route and the optional copy fallback route.
@MainActor
public final class SelectionReader: SelectionReading {
    private let ax: AXSelectionReader
    private let copy: CopySelectionReader
    public var forcedRoute: ForcedSelectionRoute?
    /// Invoked when the AX route returns `unavailable` and the copy route is about to run.
    /// When the panel is currently shown, this hides it (and in activating mode waits for `front`
    /// to become frontmost again) before invoking `proceed`.
    public var prepareForCopy: (@MainActor (FrontApp, @escaping @MainActor (Bool) -> Void) -> Void)?

    public init(ax: AXSelectionReader, copy: CopySelectionReader) {
        self.ax = ax
        self.copy = copy
    }

    public func read(
        front: FrontApp,
        allowCopy: Bool,
        done: @escaping @MainActor (SelectionRead) -> Void
    ) {
        if forcedRoute == .copy {
            runCopy(front: front, allowCopy: allowCopy, fallbackMiss: .unavailable, done: done)
            return
        }
        ax.read(front: front) { [weak self] axResult in
            guard let self else { return }
            if case .miss(.unavailable) = axResult, allowCopy, self.forcedRoute != .ax {
                self.runCopy(front: front, allowCopy: allowCopy, fallbackMiss: .unavailable, done: done)
                return
            }
            done(axResult)
        }
    }

    private func runCopy(
        front: FrontApp,
        allowCopy: Bool,
        fallbackMiss: SelectionMiss,
        done: @escaping @MainActor (SelectionRead) -> Void
    ) {
        guard allowCopy else {
            done(.miss(fallbackMiss))
            return
        }
        if let prepare = prepareForCopy {
            prepare(front) { [weak self] ready in
                guard let self else { return }
                guard ready else {
                    done(.miss(.notAnswering))
                    return
                }
                self.copy.read(fallbackMiss: fallbackMiss, done: done)
            }
        } else {
            copy.read(fallbackMiss: fallbackMiss, done: done)
        }
    }
}
