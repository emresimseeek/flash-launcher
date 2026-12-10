import Carbon.HIToolbox
import Foundation
import Testing

/// Runs `body` on the main thread: "TextInputSources API is not thread safe. If you are a UI
/// application, you must call TextInputSources API on the main thread."
func onMain<T: Sendable>(_ body: @MainActor () throws -> T) rethrows -> T {
    if Thread.isMainThread {
        return try MainActor.assumeIsolated(body)
    }
    return try DispatchQueue.main.sync { try MainActor.assumeIsolated(body) }
}

/// One installed input source, by its id.
struct InputSource: Sendable {
    let id: String
    let name: String

    @MainActor
    fileprivate static func property(_ source: TISInputSource, _ key: CFString) -> String? {
        guard let raw = TISGetInputSourceProperty(source, key) else { return nil }
        return Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() as String
    }

    @MainActor
    static func all(includeDisabled: Bool = true) -> [(InputSource, TISInputSource)] {
        let list = TISCreateInputSourceList(nil, includeDisabled)?.takeRetainedValue() as? [TISInputSource] ?? []
        return list.compactMap { source in
            guard let id = property(source, kTISPropertyInputSourceID) else { return nil }
            return (InputSource(id: id, name: property(source, kTISPropertyLocalizedName) ?? ""), source)
        }
    }

    @MainActor
    static func current() -> String? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue() else { return nil }
        return property(source, kTISPropertyInputSourceID)
    }

    @MainActor
    static func enabledIDs() -> Set<String> {
        Set(all(includeDisabled: false).map(\.0.id))
    }
}

/// Switches the keyboard layout for one step and always puts it back. Before it switches it writes
/// a state file (input source ids only), so a run killed in between is repaired by the recipe's exit
/// trap or the next run's preflight.
enum LayoutSwitcher {
    static var stateFile: URL {
        FileManager.default.homeDirectoryForCurrentUser.appending(path: "Library/Caches/flash/ui-test-layout.json")
    }

    struct State: Codable {
        var previous: String
        /// Sources this run enabled, to disable again on restore.
        var enabledSourceIDs: [String]
    }

    /// The installed layout whose name is "Turkish F" (the id `com.apple.keylayout.Turkish` only when
    /// its own name says F).
    @MainActor
    static func turkishF() -> InputSource? {
        let all = InputSource.all().map(\.0)
        if let named = all.first(where: { $0.name == "Turkish F" }) { return named }
        return all.first { $0.id == "com.apple.keylayout.Turkish" && $0.name.contains("F") }
    }

    /// The installed ABC or US layout, for switching back and forth in layout steps.
    @MainActor
    static func abcOrUS() -> InputSource? {
        let all = InputSource.all().map(\.0)
        if let abc = all.first(where: { $0.id == "com.apple.keylayout.ABC" }) { return abc }
        return all.first { $0.id == "com.apple.keylayout.US" }
    }

    /// Runs `body` under `target`, restoring the layout afterwards, also when `body` throws.
    static func with<T>(_ target: InputSource, _ body: () throws -> T) throws -> T {
        try onMain { try select(target) }
        defer { _ = onMain { restore() } }
        return try body()
    }

    /// Reads the existing session state if one is active, otherwise initializes one with the
    /// current layout as `previous`.
    @MainActor
    private static func loadOrCreateState() throws -> State {
        if let data = try? Data(contentsOf: stateFile), let existing = try? JSONDecoder().decode(State.self, from: data)
        {
            return existing
        }
        guard let previous = InputSource.current() else { throw UIFailure("the current layout cannot be read") }
        return State(previous: previous, enabledSourceIDs: [])
    }

    @MainActor
    private static func saveState(_ state: State) throws {
        try FileManager.default.createDirectory(
            at: stateFile.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(state).write(to: stateFile)
    }

    /// Enables `target` without selecting it and records it in the session state so restore disables it.
    @MainActor
    static func enable(_ target: InputSource) throws {
        var state = try loadOrCreateState()
        let enabled = InputSource.enabledIDs()
        if !enabled.contains(target.id) {
            if !state.enabledSourceIDs.contains(target.id) {
                state.enabledSourceIDs.append(target.id)
            }
            try saveState(state)
            guard let source = InputSource.all().first(where: { $0.0.id == target.id })?.1 else {
                throw UIFailure("the layout \(target.name) is not installed")
            }
            guard TISEnableInputSource(source) == noErr else { throw UIFailure("\(target.name) could not be enabled") }
        } else {
            try saveState(state)
        }
    }

    @MainActor
    static func select(_ target: InputSource) throws {
        var state = try loadOrCreateState()
        let enabled = InputSource.enabledIDs()
        let needsEnable = !enabled.contains(target.id)
        if needsEnable, !state.enabledSourceIDs.contains(target.id) {
            state.enabledSourceIDs.append(target.id)
        }
        try saveState(state)
        guard let source = InputSource.all().first(where: { $0.0.id == target.id })?.1 else {
            throw UIFailure("the layout \(target.name) is not installed")
        }
        if needsEnable {
            guard TISEnableInputSource(source) == noErr else { throw UIFailure("\(target.name) could not be enabled") }
        }
        guard TISSelectInputSource(source) == noErr else { throw UIFailure("\(target.name) could not be selected") }
        guard AXReader.wait({ InputSource.current() == target.id }) else {
            throw UIFailure("\(target.name) did not become the current layout")
        }
    }

    /// Puts the remembered layout back, disables what was enabled, and deletes the state file. A
    /// no-op without a state file.
    @MainActor
    @discardableResult
    static func restore() -> Bool {
        guard let data = try? Data(contentsOf: stateFile), let state = try? JSONDecoder().decode(State.self, from: data)
        else { return false }
        let all = InputSource.all()
        if let previous = all.first(where: { $0.0.id == state.previous })?.1 {
            TISSelectInputSource(previous)
        }
        for enabled in state.enabledSourceIDs {
            if let source = all.first(where: { $0.0.id == enabled })?.1 {
                TISDisableInputSource(source)
            }
        }
        try? FileManager.default.removeItem(at: stateFile)
        return true
    }
}

/// The restore the `mac-ui-test` recipe's exit trap runs, in its own suite outside the real-app scope,
/// so it never starts a Flash. Without a state file it does nothing.
@Suite struct LayoutRestoreTests {
    @Test func restoreLayout() {
        let restored = onMain { LayoutSwitcher.restore() }
        print("layout restore: \(restored ? "restored" : "nothing to restore")")
    }

    /// The proof of the trap: selects Turkish F, writes the state file and dies. Runs only when asked.
    @Test(.enabled(if: ProcessInfo.processInfo.environment["FLASH_UI_LAYOUT_PROOF"] == "1"))
    func switchThenDie() throws {
        let target = try #require(onMain { LayoutSwitcher.turkishF() })
        try onMain { try LayoutSwitcher.select(target) }
        exit(3)
    }
}
