import FlashCore

/// How the panel writes a core shortcut: modifiers first, then the key's glyph. Control leads the
/// modifier order (⌃, ⌘, ⇧, ⌥); ⌘, ⇧, ⌥ is the order the panel has always shown, kept so the
/// strings people learned stay the same.
public enum ShortcutText {
    /// Keycap text for a tertiary entry that carries no shortcut of its own.
    public static let tertiary = "⌥↵"

    public static func render(_ shortcut: Shortcut?) -> String {
        guard let shortcut else { return "" }
        var text = ""
        if shortcut.hasControl { text += "⌃" }
        if shortcut.hasPrimary { text += "⌘" }
        if shortcut.hasShift { text += "⇧" }
        if shortcut.hasAlt { text += "⌥" }
        switch shortcut.key {
        case .enter: text += "↵"
        case .backspace: text += "⌫"
        case .arrowUp: text += "↑"
        case .arrowDown: text += "↓"
        case .arrowLeft: text += "←"
        case .arrowRight: text += "→"
        case .bracketLeft: text += "["
        case .bracketRight: text += "]"
        case .tab: text += "⇥"
        case .space: text += "␣"
        case .letter(let letter): text += letter.uppercased()
        case .digit(let digit): text += "\(digit)"
        case .function(let number): text += "F\(number)"
        }
        return text
    }
}
