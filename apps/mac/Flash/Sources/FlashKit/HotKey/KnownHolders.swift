/// An app that registers a combo by default. Carbon gives Flash's exclusive registration `noErr`
/// against a non-exclusive holder and silently starves it, so the only way to warn is to know who
/// holds which combo out of the box.
public struct KnownHotkeyHolder: Sendable, Equatable {
    /// A short id for the "shown once" key.
    public let entry: String
    /// `CFBundleIdentifier` prefixes, compared without case like the catalog's keys.
    public let bundlePrefixes: [String]
    /// The catalog name the app is known by (a prefix, as "Alfred 5" is still Alfred).
    public let namePrefix: String
    /// The name alone is not enough: the bundle id must also start with one of these.
    public let nameNeedsPrefix: String?
    /// Default combos in the core's grammar.
    public let combos: [String]

    public init(
        entry: String, bundlePrefixes: [String], namePrefix: String, nameNeedsPrefix: String? = nil,
        combos: [String]
    ) {
        self.entry = entry
        self.bundlePrefixes = bundlePrefixes
        self.namePrefix = namePrefix
        self.nameNeedsPrefix = nameNeedsPrefix
        self.combos = combos
    }

    /// Whether the app (`id`, `name`) is this holder: by bundle id, or by name when its id is not
    /// documented.
    public func matches(id: String, name: String) -> Bool {
        let lowered = id.lowercased()
        if bundlePrefixes.contains(where: { lowered.hasPrefix($0.lowercased()) }) { return true }
        guard name.lowercased().hasPrefix(namePrefix.lowercased()) else { return false }
        if let nameNeedsPrefix { return lowered.hasPrefix(nameNeedsPrefix.lowercased()) }
        return true
    }
}

/// One note to show.
public struct KnownHolderNote: Equatable, Sendable {
    public let text: String
    /// The `KeyValueStore` key that records it as shown, per app and combo.
    public let storeKey: String
}

public enum KnownHotkeyHolders {
    /// Every default is quoted from the vendor's own page; the order decides which app a note names
    /// when several are installed.
    public static let table: [KnownHotkeyHolder] = [
        // gemini.google/us/mac: "Press Option + Space to open the mini chat, or Option + Shift +
        // Space for the full chat experience". No Google page names the bundle id, so the name has
        // to match together with a Google id; com.google.GeminiMacOS is the id software catalogs list.
        KnownHotkeyHolder(
            entry: "gemini", bundlePrefixes: ["com.google.GeminiMacOS"], namePrefix: "Gemini",
            nameNeedsPrefix: "com.google.", combos: ["alt+Space", "alt+shift+Space"]),
        // alfredapp.com/help/getting-started/cheatsheet: "⌥spacebar | Show Alfred".
        KnownHotkeyHolder(
            entry: "alfred", bundlePrefixes: ["com.runningwithcrayons.Alfred"], namePrefix: "Alfred",
            combos: ["alt+Space"]),
        // github.com/rxhanson/Rectangle (Rectangle/WindowAction/WindowAction.swift, alternateDefault
        // and spectacleDefault sets; registers non-exclusively through MASShortcut).
        KnownHotkeyHolder(
            entry: "rectangle", bundlePrefixes: ["com.knollsoft.Rectangle"], namePrefix: "Rectangle",
            nameNeedsPrefix: "com.knollsoft.",
            combos: [
                // alternateDefault (⌃⌥)
                "ctrl+alt+ArrowLeft", "ctrl+alt+ArrowRight", "ctrl+alt+ArrowUp", "ctrl+alt+ArrowDown",
                "ctrl+alt+KeyU", "ctrl+alt+KeyI", "ctrl+alt+KeyJ", "ctrl+alt+KeyK",
                "ctrl+alt+KeyD", "ctrl+alt+KeyF", "ctrl+alt+KeyG",
                "ctrl+alt+KeyE", "ctrl+alt+KeyT",
                "ctrl+alt+Enter", "ctrl+alt+KeyC",
                "ctrl+alt+cmd+ArrowRight", "ctrl+alt+cmd+ArrowLeft",
                "ctrl+alt+Backspace", "ctrl+alt+Minus", "ctrl+alt+Equal",
                // spectacleDefault (⌥⌘ / ⌃⌥⌘ / ⇧⌘)
                "alt+cmd+ArrowLeft", "alt+cmd+ArrowRight", "alt+cmd+ArrowUp", "alt+cmd+ArrowDown",
                "ctrl+cmd+ArrowLeft", "ctrl+cmd+ArrowRight", "ctrl+shift+cmd+ArrowLeft", "ctrl+shift+cmd+ArrowRight",
                "alt+cmd+KeyF", "alt+cmd+KeyC", "alt+cmd+KeyZ",
                "ctrl+alt+shift+ArrowRight", "ctrl+alt+shift+ArrowLeft",
            ]),
    ]

    /// The first installed known holder that claims `combo` by default, with its installed app name.
    public static func holder(
        for combo: Combo, installed: [(id: String, name: String)],
        table: [KnownHotkeyHolder] = KnownHotkeyHolders.table
    ) -> (holder: KnownHotkeyHolder, name: String)? {
        for entry in table {
            // `Combo` equality includes the text as written, and "shift+alt" is the same keys as "alt+shift".
            let uses = entry.combos.contains { text in
                guard let other = try? Combo(parsing: text) else { return false }
                return other.key == combo.key && other.carbonModifiers == combo.carbonModifiers
            }
            guard uses, let app = installed.first(where: { entry.matches(id: $0.id, name: $0.name) }) else {
                continue
            }
            return (entry, app.name)
        }
        return nil
    }

    /// The note for the registered `combo`, given the installed apps (stable id, name), or nil
    /// when none of them uses it by default.
    public static func note(
        for combo: Combo, installed: [(id: String, name: String)],
        table: [KnownHotkeyHolder] = KnownHotkeyHolders.table
    ) -> KnownHolderNote? {
        guard let matched = holder(for: combo, installed: installed, table: table) else { return nil }
        return KnownHolderNote(
            text: "\(matched.name) also uses \(combo.display). Choose another shortcut in one of them.",
            storeKey: "knownHotkeyNote.\(matched.holder.entry).\(combo.code).\(combo.carbonModifiers)")
    }
}
