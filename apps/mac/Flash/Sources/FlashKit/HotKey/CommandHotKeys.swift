import AppKit
import Carbon.HIToolbox

/// Why one command hotkey is not registered.
public enum CommandHotKeyProblem: Equatable, Sendable {
    /// Another app registered it exclusively.
    case usedByAnotherApp
    case failed(OSStatus)
    /// No Mac key has the code (F21-F24, Insert).
    case notSupported

    public var text: String {
        switch self {
        case .usedByAnotherApp: return "Used by another app"
        case .failed(let status): return "could not be registered (error \(status))"
        case .notSupported: return "not supported on Mac"
        }
    }
}

/// The per-item hotkeys of `[commands] hotkeys`, registered with Carbon exclusively like the
/// launcher's, so a press never runs two apps' actions. Only an exclusive holder elsewhere makes
/// a registration fail; a non-exclusive one is starved without an error.
@MainActor
public final class CommandHotKeys {
    private let registrar: HotKeyRegistrar
    private let log: LogSink
    private let onFired: @MainActor (_ combo: String) -> Void
    /// Canonical combo -> (token, item key).
    public private(set) var registered: [String: (token: HotKeyToken, itemKey: String)] = [:]
    /// Item key -> why its hotkey is not registered.
    public private(set) var problems: [String: CommandHotKeyProblem] = [:]
    private var wanted: [(combo: String, itemKey: String)] = []
    public private(set) var isPaused = false
    /// The number of hotkeys that could not be registered changed.
    public var onProblemsChange: (@MainActor (Int) -> Void)?

    public init(registrar: HotKeyRegistrar, log: LogSink, onFired: @escaping @MainActor (String) -> Void) {
        self.registrar = registrar
        self.log = log
        self.onFired = onFired
    }

    /// Registers `list` (canonical combo, item key) as a diff against what is registered: removed
    /// or changed combos go, new ones come.
    public func apply(_ list: [(combo: String, itemKey: String)]) {
        wanted = list
        guard !isPaused else { return }
        let target = Dictionary(list.map { ($0.combo, $0.itemKey) }, uniquingKeysWith: { first, _ in first })
        for (combo, entry) in registered where target[combo] != entry.itemKey {
            release(combo)
        }
        // Every listed hotkey that is not registered is tried again, so the problems are exactly
        // this round's.
        var problems: [String: CommandHotKeyProblem] = [:]
        for (combo, itemKey) in list where registered[combo]?.itemKey != itemKey {
            if let problem = register(combo, itemKey: itemKey) {
                problems[itemKey] = problem
            }
        }
        setProblems(problems)
    }

    /// Unregisters and registers everything again (wake, session active).
    public func reRegisterAll() {
        guard !isPaused else { return }
        releaseAll()
        apply(wanted)
    }

    public func pause() {
        guard !isPaused else { return }
        releaseAll()
        isPaused = true
    }

    public func resume() {
        guard isPaused else { return }
        isPaused = false
        apply(wanted)
    }

    /// Unregisters everything (quit).
    public func stop() {
        releaseAll()
        wanted = []
    }

    private func releaseAll() {
        for combo in Array(registered.keys) {
            release(combo)
        }
    }

    private func setProblems(_ problems: [String: CommandHotKeyProblem]) {
        let changed = problems.count != self.problems.count
        self.problems = problems
        if changed { onProblemsChange?(problems.count) }
    }

    private func release(_ combo: String) {
        guard let entry = registered.removeValue(forKey: combo) else { return }
        registrar.release(entry.token)
    }

    private func register(_ combo: String, itemKey: String) -> CommandHotKeyProblem? {
        guard let parsed = try? Combo(parsing: combo) else { return .notSupported }
        guard case .key(let keyCode) = parsed.key else { return .notSupported }
        let result = registrar.register(
            keyCode: keyCode, modifiers: parsed.carbonModifiers, options: UInt32(kEventHotKeyExclusive))
        guard result.status == noErr, let token = result.token else {
            // The status only: the combo and the item are the user's.
            log.write(.error, "command hotkey: RegisterEventHotKey failed with status \(result.status)")
            return result.status.isHotKeyTaken ? .usedByAnotherApp : .failed(result.status)
        }
        registered[combo] = (token, itemKey)
        registrar.setHandler({ [weak self] _ in self?.onFired(combo) }, forID: token.id)
        return nil
    }
}
