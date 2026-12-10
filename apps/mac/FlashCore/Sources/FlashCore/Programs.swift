import CFlash
import Foundation

/// How a core-managed program run ended; same numbers as `FlashProgramOutcome`.
public enum ProgramOutcome: UInt32, Sendable, Equatable {
    case exited = 0
    case signalled = 1
    case timedOut = 2
    case notStarted = 3
    case busy = 4
    case alreadyRunning = 5
    case cancelled = 6
    case outputCapped = 7

    /// Word used in timing files for this outcome.
    public var timingWord: String {
        switch self {
        case .exited: return "exited"
        case .signalled: return "signalled"
        case .timedOut: return "timed_out"
        case .notStarted: return "not_started"
        case .busy: return "busy"
        case .alreadyRunning: return "already_running"
        case .cancelled: return "cancelled"
        case .outputCapped: return "output_capped"
        }
    }
}

/// Completion event payload for `FLASH_EVENT_KIND_PROGRAM_DONE`.
public struct ProgramDone: Sendable, Equatable {
    public let outcome: ProgramOutcome
    public let runID: UInt64
    public let plugin: UInt32
    public let exitCode: Int32
    public let message: String

    public init(
        outcome: ProgramOutcome, runID: UInt64, plugin: UInt32, exitCode: Int32, message: String = ""
    ) {
        self.outcome = outcome
        self.runID = runID
        self.plugin = plugin
        self.exitCode = exitCode
        self.message = message
    }

    init(copying raw: FlashProgramDone) {
        self.outcome = ProgramOutcome(rawValue: raw.outcome) ?? .exited
        self.runID = raw.run_id
        self.plugin = raw.plugin
        self.exitCode = raw.exit_code
        if Int(raw.struct_size) >= MemoryLayout<FlashProgramDone>.size {
            self.message = string(raw.message)
        } else {
            self.message = ""
        }
    }
}

extension Core {
    /// Starts or coalesces an Apple Shortcuts catalog refresh. Returns immediately.
    public func refreshAppleShortcuts() throws(FlashError) {
        try check { err in flash_apple_shortcuts_refresh(handle, err) }
    }

    /// Starts the core-managed program for `itemKey` and returns its run id.
    @discardableResult
    public func runProgram(_ itemKey: String) throws(FlashError) -> UInt64 {
        var key = itemKey
        var runID: UInt64 = 0
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { err in
                flash_program_run(handle, bytes.baseAddress, bytes.count, &runID, err)
            }
        }
        return runID
    }

    /// Stops a live core-managed program run for `itemKey`, if one is running.
    public func cancelProgram(_ itemKey: String) throws(FlashError) {
        var key = itemKey
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { err in
                flash_program_cancel(handle, bytes.baseAddress, bytes.count, err)
            }
        }
    }

    /// Tells the core which scope the panel currently shows (entering, leaving, hiding, or refreshing).
    public func scopeShown(_ scope: SearchScope) throws(FlashError) {
        try check { err in flash_scope_shown(handle, scope.rawValue, err) }
    }

    /// Deletes every stored shell command history row while keeping `[shell] history` unchanged.
    public func clearShellHistory() throws(FlashError) {
        try check { err in flash_shell_history_clear(handle, err) }
    }

    /// Returns the `.openTerminal` action opening absolute `folder` in the preferred installed terminal.
    public func terminalOpenAction(folder: String) throws(FlashError) -> FlashAction {
        var folder = folder
        var action = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try folder.withTypedUTF8 { (bytes) throws(FlashError) in
            let str = FlashStr(ptr: bytes.baseAddress, len: bytes.count)
            try check { err in flash_terminal_open_action(handle, str, &action, err) }
        }
        return try FlashAction(taking: action)
    }

    /// Test hook: replaces the Apple Shortcuts runner with an in-memory canned list.
    /// Must be called before the first refresh.
    public func testSetAppleShortcutsFake(_ list: Data) throws(FlashError) {
        try list.withTypedUnsafeBytes { (raw) throws(FlashError) in
            let ptr = raw.baseAddress?.assumingMemoryBound(to: UInt8.self)
            try check { err in
                flash_test_set_apple_shortcuts_fake(handle, ptr, raw.count, err)
            }
        }
    }

    /// Test hook: replaces the shell runner with an in-memory canned output and exit code.
    public func testSetShellFake(_ output: Data, exitCode: Int32 = 0) throws(FlashError) {
        try output.withTypedUnsafeBytes { (raw) throws(FlashError) in
            let ptr = raw.baseAddress?.assumingMemoryBound(to: UInt8.self)
            try check { err in
                flash_test_set_shell_fake(handle, ptr, raw.count, exitCode, err)
            }
        }
    }

    /// Test hook: replaces the Homebrew runner with an in-memory JSON payload.
    public func testSetPackagesFake(_ payload: Data) throws(FlashError) {
        try payload.withTypedUnsafeBytes { (raw) throws(FlashError) in
            let ptr = raw.baseAddress?.assumingMemoryBound(to: UInt8.self)
            try check { err in
                flash_test_set_packages_fake(handle, ptr, raw.count, err)
            }
        }
    }

    /// Test hook: replaces the capture plugin's runner with an in-memory canned PNG payload.
    public func testSetCaptureFake(_ png: Data) throws(FlashError) {
        try png.withTypedUnsafeBytes { (raw) throws(FlashError) in
            let ptr = raw.baseAddress?.assumingMemoryBound(to: UInt8.self)
            try check { err in
                flash_test_set_capture_fake(handle, ptr, raw.count, err)
            }
        }
    }
}
