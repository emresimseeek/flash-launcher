import Foundation

/// Suggested ⌃⌥ hotkeys for the eighteen built-in window commands (avoiding macOS Fn-⌃ tiling keys).
public enum SuggestedWindowHotKeys {
    /// `(itemKey, canonicalCombo)` in built-in table order.
    public static let bindings: [(itemKey: String, combo: String)] = [
        ("windows:left_half", "ctrl+alt+ArrowLeft"),
        ("windows:right_half", "ctrl+alt+ArrowRight"),
        ("windows:top_half", "ctrl+alt+ArrowUp"),
        ("windows:bottom_half", "ctrl+alt+ArrowDown"),
        ("windows:top_left_quarter", "ctrl+alt+KeyU"),
        ("windows:top_right_quarter", "ctrl+alt+KeyI"),
        ("windows:bottom_left_quarter", "ctrl+alt+KeyJ"),
        ("windows:bottom_right_quarter", "ctrl+alt+KeyK"),
        ("windows:first_third", "ctrl+alt+KeyD"),
        ("windows:center_third", "ctrl+alt+KeyF"),
        ("windows:last_third", "ctrl+alt+KeyG"),
        ("windows:first_two_thirds", "ctrl+alt+KeyE"),
        ("windows:last_two_thirds", "ctrl+alt+KeyT"),
        ("windows:maximize", "ctrl+alt+Enter"),
        ("windows:center", "ctrl+alt+KeyC"),
        ("windows:next_display", "ctrl+alt+cmd+ArrowRight"),
        ("windows:previous_display", "ctrl+alt+cmd+ArrowLeft"),
        ("windows:restore", "ctrl+alt+Backspace"),
    ]

    /// Result of applying suggested hotkeys in one button press.
    public struct ApplyResult: Equatable, Sendable {
        public let bound: Int
        public let skippedExisting: Int
        public let skippedRefused: Int
        public let skippedByHolder: [String: Int]

        public var summary: String {
            var parts: [String] = []
            if bound > 0 { parts.append("Bound \(bound)") }
            for (name, count) in skippedByHolder.sorted(by: { $0.key < $1.key }) {
                parts.append("Skipped \(count): \(name) uses them")
            }
            if skippedRefused > 0 {
                parts.append("Skipped \(skippedRefused): already in use")
            }
            if parts.isEmpty {
                return "All suggested hotkeys are already set"
            }
            return parts.joined(separator: ". ")
        }
    }

    /// Binds every unbound suggested hotkey, skipping combos claimed by an installed known holder
    /// or refused by `bind`.
    public static func apply(
        existing: Set<String>,
        installedApps: [(id: String, name: String)],
        table: [KnownHotkeyHolder] = KnownHotkeyHolders.table,
        bind: (String, String) -> Bool
    ) -> ApplyResult {
        var bound = 0
        var skippedExisting = 0
        var skippedRefused = 0
        var skippedByHolder: [String: Int] = [:]

        for (itemKey, comboText) in bindings {
            if existing.contains(itemKey) {
                skippedExisting += 1
                continue
            }
            if let combo = try? Combo(parsing: comboText),
                let holderApp = KnownHotkeyHolders.holder(for: combo, installed: installedApps, table: table)
            {
                skippedByHolder[holderApp.name, default: 0] += 1
                continue
            }
            if bind(itemKey, comboText) {
                bound += 1
            } else {
                skippedRefused += 1
            }
        }
        return ApplyResult(
            bound: bound,
            skippedExisting: skippedExisting,
            skippedRefused: skippedRefused,
            skippedByHolder: skippedByHolder
        )
    }
}
