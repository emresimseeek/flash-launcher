import CoreGraphics
import Foundation

/// Filtering mode for the privacy-first keystroke visualizer.
public enum KeyVisualizerMode: String, Equatable, Sendable, CaseIterable {
    /// Default privacy mode: displays only modifier shortcuts and special navigation/function keys.
    case shortcutsOnly = "shortcuts_only"
    /// Optional full mode: also displays printable keys while still masking all sensitive contexts.
    case allKeys = "all_keys"

    /// Human-readable mode title shown in menu bar and status lines.
    public var title: String {
        switch self {
        case .shortcutsOnly: "Shortcuts Only"
        case .allKeys: "All Keys"
        }
    }
}

/// One rendered keystroke capsule in the floating HUD (held only in RAM, never persisted or logged).
public struct KeyCapsule: Equatable, Sendable {
    public let keyLabel: String
    public let repeatCount: Int
    public let lastSeenMs: Int64

    public init(keyLabel: String, repeatCount: Int, lastSeenMs: Int64) {
        self.keyLabel = keyLabel
        self.repeatCount = repeatCount
        self.lastSeenMs = lastSeenMs
    }

    /// Formats as `"⌘C"` or `"⌘C ×3"` when repeated consecutively.
    public func formatDisplay() -> String {
        repeatCount > 1 ? "\(keyLabel) \u{00D7}\(repeatCount)" : keyLabel
    }
}

/// Normalized keyboard event delivered to `KeyVisualizerModel`.
public struct KeystrokeInput: Equatable, Sendable {
    public let keyName: String
    public let command: Bool
    public let option: Bool
    public let control: Bool
    public let shift: Bool
    public let isSpecialKey: Bool

    public init(
        keyName: String,
        command: Bool = false,
        option: Bool = false,
        control: Bool = false,
        shift: Bool = false,
        isSpecialKey: Bool = false
    ) {
        self.keyName = keyName
        self.command = command
        self.option = option
        self.control = control
        self.shift = shift
        self.isSpecialKey = isSpecialKey
    }
}

/// Foreground privacy context sampled after a keystroke arrives (never logged).
public struct KeyVisualizerContext: Equatable, Sendable {
    public let isSecureInputActive: Bool
    public let frontAppName: String?
    public let frontAppBundleID: String?
    public let windowTitle: String?
    /// The focused field is a password field, or the focused field could not be read at all; a field
    /// nobody could inspect may be a password field that sets no secure input.
    public let isFocusedFieldProtected: Bool

    public init(
        isSecureInputActive: Bool = false,
        frontAppName: String? = nil,
        frontAppBundleID: String? = nil,
        windowTitle: String? = nil,
        isFocusedFieldProtected: Bool = false
    ) {
        self.isSecureInputActive = isSecureInputActive
        self.frontAppName = frontAppName
        self.frontAppBundleID = frontAppBundleID
        self.windowTitle = windowTitle
        self.isFocusedFieldProtected = isFocusedFieldProtected
    }
}

/// Immutable state snapshot pushed to the click-through HUD panel and `AppModel`.
public struct KeyVisualizerSnapshot: Equatable, Sendable {
    public let isEnabled: Bool
    public let mode: KeyVisualizerMode
    public let isProtectedActive: Bool
    public let capsules: [KeyCapsule]

    public var hasVisibleContent: Bool {
        isEnabled && (isProtectedActive || !capsules.isEmpty)
    }

    public init(
        isEnabled: Bool,
        mode: KeyVisualizerMode,
        isProtectedActive: Bool,
        capsules: [KeyCapsule]
    ) {
        self.isEnabled = isEnabled
        self.mode = mode
        self.isProtectedActive = isProtectedActive
        self.capsules = capsules
    }
}

/// Platform driver seam for keyboard monitoring, expiry ticking, and click-through HUD rendering.
@MainActor
public protocol KeyVisualizerDriver: AnyObject {
    var isMonitoring: Bool { get }
    var isPanelShown: Bool { get }
    var onKeystroke: (@MainActor (KeystrokeInput, KeyVisualizerContext) -> Void)? { get set }
    var onExpiryTick: (@MainActor () -> Void)? { get set }

    func startMonitoring() -> Bool
    func render(snapshot: KeyVisualizerSnapshot)
    func stopMonitoring()
}

/// Pure Swift privacy-first keystroke filter, double privacy shield, repeat merger, and expiry engine.
/// Never persists or logs any keystroke, character, combo, app name, or window title.
@MainActor
public final class KeyVisualizerModel {
    /// Display badge shown whenever Secure Event Input or a sensitive app/window context is detected.
    public static let protectedBadge = "[Protected]"

    // Written in folded form (see `foldForMatching`): lower case, no accents, every separator one space.
    // The sign-in and password words of the Windows app's list, so both apps hide the same windows.
    private static let sensitiveKeywords: [String] = [
        "1password",
        "bitwarden",
        "keychain",
        "keepass",
        "password",
        "passcode",
        "credential",
        "sign in",
        "signin",
        "log in",
        "login",
        "log on",
        "logon",
        "incognito",
        "inprivate",
        "private",
        "sudo",
        "vault",
        "authenticator",
        "security",
        "passkey",
        "dashlane",
        "lastpass",
        "enpass",
        "giris yap",
        "oturum ac",
        "sifre",
        "parola",
        "anmelden",
        "anmeldung",
        "kennwort",
        "passwort",
        "connexion",
        "se connecter",
        "mot de passe",
        "iniciar sesion",
        "contrasena",
    ]

    private static let keywordSeparators = CharacterSet.whitespacesAndNewlines
        .union(.punctuationCharacters)
        .union(.symbols)

    /// True when the visualizer is enabled (always defaults to `false`).
    public private(set) var isEnabled = false
    /// Active capture mode (defaults to `.shortcutsOnly`).
    public private(set) var mode: KeyVisualizerMode = .shortcutsOnly
    /// True while the most recent keystroke occurred inside Secure Input or a sensitive app/window.
    public private(set) var isProtectedActive = false
    /// Timestamp (ms) when `[Protected]` automatically fades out.
    public private(set) var protectedUntilMs: Int64 = 0
    /// Active keystroke capsules in RAM (at most 4, oldest to newest).
    public private(set) var capsules: [KeyCapsule] = []

    public init() {}

    /// True when the HUD currently has capsules or the `[Protected]` shield to show.
    public var hasVisibleContent: Bool {
        isEnabled && (isProtectedActive || !capsules.isEmpty)
    }

    /// Concise status line without ever leaking keystrokes or app names.
    public var summaryText: String {
        guard isEnabled else {
            return "Key HUD \u{00B7} Off"
        }
        if isProtectedActive {
            return "Key HUD \u{00B7} \(mode.title) \u{00B7} \(Self.protectedBadge)"
        }
        return "Key HUD \u{00B7} \(mode.title)"
    }

    /// Produces an immutable snapshot of current HUD state.
    public func snapshot() -> KeyVisualizerSnapshot {
        KeyVisualizerSnapshot(
            isEnabled: isEnabled,
            mode: mode,
            isProtectedActive: isProtectedActive,
            capsules: capsules
        )
    }

    /// Privacy shield: true when macOS Secure Event Input (`IsSecureEventInputEnabled()`) is active, when
    /// the focused field is a password field or unreadable, or when the frontmost app name, bundle
    /// identifier, or window title matches a password manager, private browsing, sign-in, or `sudo` keyword.
    public static func isSensitiveContext(_ context: KeyVisualizerContext) -> Bool {
        if context.isSecureInputActive || context.isFocusedFieldProtected {
            return true
        }
        return isSensitiveText(context.frontAppName)
            || isSensitiveText(context.frontAppBundleID)
            || isSensitiveText(context.windowTitle)
    }

    /// Returns true when `text` contains any sensitive privacy keyword after `foldForMatching`.
    public static func isSensitiveText(_ text: String?) -> Bool {
        guard let text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            return false
        }
        let folded = foldForMatching(text)
        return sensitiveKeywords.contains { folded.contains($0) }
    }

    /// Lower case without accents, with every run of separators, punctuation and symbols as one space, so
    /// "Sign-In", "SIGN IN" and the accented Turkish spelling of "giris yap" all match their keywords.
    public static func foldForMatching(_ text: String) -> String {
        // The system locale (nil) and `lowercased()` keep the rules locale-free: under a Turkish
        // locale "SIGN IN" would lower to a dotless i and never match.
        let plain = text.folding(options: .diacriticInsensitive, locale: nil).lowercased()
        var folded = String.UnicodeScalarView()
        var pendingSpace = false
        for scalar in plain.unicodeScalars {
            if keywordSeparators.contains(scalar) {
                pendingSpace = !folded.isEmpty
                continue
            }
            if pendingSpace {
                folded.append(" ")
                pendingSpace = false
            }
            // The dotless i has no accent to strip, so diacritic folding leaves it alone.
            folded.append(scalar == "\u{0131}" ? "i" : scalar)
        }
        return String(folded)
    }

    /// Marks the visualizer enabled without synthesizing any capsules.
    public func setEnabled(_ enabled: Bool) {
        isEnabled = enabled
        if !enabled {
            clearInMemoryState()
        }
    }

    /// Switches between `.shortcutsOnly` and `.allKeys`.
    @discardableResult
    public func toggleMode() -> KeyVisualizerMode {
        mode = mode == .shortcutsOnly ? .allKeys : .shortcutsOnly
        return mode
    }

    /// Sets the capture mode explicitly.
    public func setMode(_ newMode: KeyVisualizerMode) {
        mode = newMode
    }

    /// Immediately wipes all in-memory capsules and protected shield state.
    public func clearInMemoryState() {
        capsules.removeAll(keepingCapacity: false)
        isProtectedActive = false
        protectedUntilMs = 0
    }

    /// Processes a live keystroke enforcing `mode` and the double privacy shield (`isSensitiveContext`).
    /// Returns `true` if visible HUD state changed.
    @discardableResult
    public func recordKey(
        _ input: KeystrokeInput,
        context: KeyVisualizerContext,
        nowMs: Int64
    ) -> Bool {
        let trimmedKey = input.keyName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard isEnabled, !trimmedKey.isEmpty else {
            return false
        }

        if Self.isSensitiveContext(context) {
            capsules.removeAll(keepingCapacity: false)
            isProtectedActive = true
            protectedUntilMs = nowMs + KeyVisualizerMetrics.fadeDurationMs
            return true
        }

        // Option and Shift type characters on a printable key (Option+L is @ on a German layout), so only
        // Command or Control turn it into a shortcut; special keys always count.
        let isShortcut = input.isSpecialKey || input.command || input.control
        if mode == .shortcutsOnly && !isShortcut {
            return false
        }

        isProtectedActive = false
        protectedUntilMs = 0
        let normalized = KeystrokeInput(
            keyName: trimmedKey,
            command: input.command,
            option: input.option,
            control: input.control,
            shift: input.shift,
            isSpecialKey: input.isSpecialKey
        )
        let label = Self.formatCombo(normalized)

        if let last = capsules.last, last.keyLabel == label {
            let nextCount = min(last.repeatCount + 1, KeyVisualizerMetrics.maxRepeatCount)
            capsules[capsules.count - 1] = KeyCapsule(
                keyLabel: label,
                repeatCount: nextCount,
                lastSeenMs: nowMs
            )
        } else {
            if capsules.count >= KeyVisualizerMetrics.maxCapsules {
                capsules.removeFirst()
            }
            capsules.append(KeyCapsule(keyLabel: label, repeatCount: 1, lastSeenMs: nowMs))
        }
        return true
    }

    /// Prunes capsules and `[Protected]` shield older than `KeyVisualizerMetrics.fadeDurationMs` (`1,600 ms`).
    /// Returns `true` if visible HUD state changed.
    @discardableResult
    public func pruneExpired(nowMs: Int64) -> Bool {
        var changed = false
        if isProtectedActive, nowMs >= protectedUntilMs {
            isProtectedActive = false
            protectedUntilMs = 0
            changed = true
        }
        let before = capsules.count
        capsules.removeAll { nowMs - $0.lastSeenMs >= KeyVisualizerMetrics.fadeDurationMs }
        if capsules.count != before {
            changed = true
        }
        return changed
    }

    /// Formats a macOS-native shortcut string in standard `⌃⌥⇧⌘` order (e.g. `"⌘C"`, `"⇧⌘P"`, `"Esc"`).
    public static func formatCombo(_ input: KeystrokeInput) -> String {
        var prefix = ""
        if input.control {
            prefix += "\u{2303}"
        }
        if input.option {
            prefix += "\u{2325}"
        }
        if input.shift && (input.command || input.option || input.control || input.isSpecialKey) {
            prefix += "\u{21E7}"
        }
        if input.command {
            prefix += "\u{2318}"
        }
        return prefix + input.keyName
    }

    /// Computes bottom-center docked AppKit HUD bounds inside `visibleFrame`.
    public static func bottomCenterFrame(in visibleFrame: NSRect) -> NSRect {
        let width = min(
            KeyVisualizerMetrics.hudWidth,
            max(KeyVisualizerMetrics.minHudWidth, visibleFrame.width - KeyVisualizerMetrics.horizontalMargin)
        )
        let height = KeyVisualizerMetrics.hudHeight
        let x =
            (visibleFrame.minX + ((visibleFrame.width - width) / KeyVisualizerMetrics.halfDivisor)).rounded()
        let y = (visibleFrame.minY + KeyVisualizerMetrics.bottomMargin).rounded()
        return NSRect(x: x, y: y, width: width.rounded(), height: height)
    }
}
