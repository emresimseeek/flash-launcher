import CoreGraphics
import Foundation

/// The paste keys one app gets (`[paste] app_shortcuts`).
public enum AppPasteMode: String, CaseIterable, Equatable, Sendable {
    case cmdV = "cmd_v"
    /// Paste and match style.
    case cmdShiftV = "cmd_shift_v"
    /// Terminals and editors that bind ⌘V elsewhere.
    case ctrlShiftV = "ctrl_shift_v"
    /// Typed as key events; the clipboard is never touched.
    case type

    public var flags: CGEventFlags {
        switch self {
        case .cmdV, .type: .maskCommand
        case .cmdShiftV: [.maskCommand, .maskShift]
        case .ctrlShiftV: [.maskControl, .maskShift]
        }
    }

    public var title: String {
        switch self {
        case .cmdV: "\u{2318}V"
        case .cmdShiftV: "\u{2318}\u{21E7}V (match style)"
        case .ctrlShiftV: "\u{2303}\u{21E7}V"
        case .type: "Type text"
        }
    }

    /// The mode for `bundleID` under `rules`; unknown values and unlisted apps get ⌘V.
    public static func resolve(rules: [String: String], bundleID: String?) -> AppPasteMode {
        guard let bundleID, let raw = rules[bundleID] else { return .cmdV }
        return AppPasteMode(rawValue: raw) ?? .cmdV
    }
}

extension EventPaster {
    /// Longer text is pasted with ⌘V instead: typing it would hold the user's keys back too long.
    public static let typeScalarLimit = 1_000

    static func canType(_ text: String) -> Bool {
        !text.isEmpty && text.unicodeScalars.count <= typeScalarLimit
    }

    func pasteMode() -> AppPasteMode {
        pasteModeResolver?() ?? .cmdV
    }

    /// The down/up pair for the front app's paste keys, with the layout's V.
    func pasteKeys() -> [PostedKey] {
        PostedKey.press(keyCode: layout.pasteKey(), flags: pasteMode().flags, tap: .cgSessionEventTap)
    }

    /// One key down and up per scalar carrying that scalar, as snippet expansion types; explicit empty
    /// flags keep a held modifier out of the text.
    func typeDirectly(_ text: String, with typer: InjectorPoster) {
        for scalar in text.unicodeScalars {
            let units = Array(String(scalar).utf16)
            typer.post(virtualKey: 0, keyDown: true, unicode: units, flags: [])
            typer.post(virtualKey: 0, keyDown: false, unicode: units, flags: [])
        }
    }
}
