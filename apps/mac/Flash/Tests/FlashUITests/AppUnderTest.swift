import AppKit
import ApplicationServices
import Carbon.HIToolbox
import CoreGraphics
import Darwin
import Foundation

struct UIFailure: Error, CustomStringConvertible {
    let description: String

    init(_ description: String) {
        self.description = description
    }
}

/// A NUL-terminated C buffer as a string.
private func text(_ buffer: [CChar]) -> String {
    String(decoding: buffer.prefix { $0 != 0 }.map { UInt8(bitPattern: $0) }, as: UTF8.self)
}

/// Appends `line` plus a newline to `file`, creating it if needed.
func appendLine(_ line: String, to file: URL) {
    guard let data = (line + "\n").data(using: .utf8) else { return }
    let path = file.path(percentEncoded: false)
    if let handle = FileHandle(forWritingAtPath: path) {
        _ = try? handle.seekToEnd()
        try? handle.write(contentsOf: data)
        try? handle.close()
    } else {
        FileManager.default.createFile(atPath: path, contents: data)
    }
}

/// System Settings executable path suffix, shared by permission and settings-pane steps.
let systemSettingsExecutable = "/System Settings.app/Contents/MacOS/System Settings"

/// Quits any System Settings process started after `before` (those opened by a step).
func quitNewSystemSettings(before: Set<pid_t>) {
    for pid in RunningProcess.pids(ofExecutable: systemSettingsExecutable) where !before.contains(pid) {
        NSRunningApplication(processIdentifier: pid)?.terminate()
        _ = AXReader.wait(5) { kill(pid, 0) != 0 }
    }
}

/// One running process (libproc), for the preflight and to tell apps the test started.
struct RunningProcess: Equatable {
    /// `PROC_PIDPATHINFO_MAXSIZE` is `4 * MAXPATHLEN` (sys/proc_info.h).
    private static let pathBufferSize = 4 * Int(MAXPATHLEN)
    /// `proc_name` accepts a 256-byte buffer.
    private static let nameBufferSize = 256
    /// Headroom for processes spawned between the size query and the pid list fill.
    private static let pidListHeadroom = 32

    var pid: pid_t
    var path: String
    var name: String

    static func all() -> [RunningProcess] {
        let needed = proc_listpids(UInt32(PROC_ALL_PIDS), 0, nil, 0)
        guard needed > 0 else { return [] }
        var pids = [pid_t](repeating: 0, count: Int(needed) / MemoryLayout<pid_t>.size + pidListHeadroom)
        let filled = pids.withUnsafeMutableBytes {
            proc_listpids(UInt32(PROC_ALL_PIDS), 0, $0.baseAddress, Int32($0.count))
        }
        guard filled > 0 else { return [] }
        var path = [CChar](repeating: 0, count: pathBufferSize)
        var name = [CChar](repeating: 0, count: nameBufferSize)
        return pids.prefix(Int(filled) / MemoryLayout<pid_t>.size).filter { $0 > 0 }.map { pid in
            let pathLength = proc_pidpath(pid, &path, UInt32(path.count))
            let nameLength = proc_name(pid, &name, UInt32(name.count))
            return RunningProcess(
                pid: pid, path: pathLength > 0 ? text(path) : "",
                name: nameLength > 0 ? text(name) : "")
        }
    }

    /// Any Flash: a bundle's `/Contents/MacOS/Flash` or a bare `Flash` binary.
    var isFlash: Bool { path.hasSuffix("/Contents/MacOS/Flash") || name == "Flash" }

    /// The pids whose executable path ends in `executable` (for example
    /// `/Safari.app/Contents/MacOS/Safari`): `/Applications/Safari.app` is a firmlink into a cryptex,
    /// so the running path is not the path the app was opened from.
    static func pids(ofExecutable executable: String) -> [pid_t] {
        all().filter { $0.path.hasSuffix(executable) }.map(\.pid)
    }

    /// The bundle id of the app a pid runs from, read from that `.app`'s Info.plist.
    static func bundleID(of pid: pid_t) -> String? {
        guard let bundle = bundlePath(of: pid),
            let data = FileManager.default.contents(atPath: bundle + "/Contents/Info.plist"),
            let plist = try? PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        else { return nil }
        return plist["CFBundleIdentifier"] as? String
    }

    /// The `.app` folder a pid runs from.
    static func bundlePath(of pid: pid_t) -> String? {
        var path = [CChar](repeating: 0, count: pathBufferSize)
        guard proc_pidpath(pid, &path, UInt32(path.count)) > 0 else { return nil }
        let full = text(path)
        guard let range = full.range(of: ".app/") else { return nil }
        return String(full[..<range.lowerBound]) + ".app"
    }
}

/// The timing lines a Flash in timing mode writes.
struct TimingLog {
    /// Default timeout for waiting on a timing line.
    static let defaultWaitSeconds: Double = 10

    let url: URL

    var lines: [String] {
        ((try? String(contentsOf: url, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
    }

    func lines(prefix: String) -> [String] {
        lines.filter { $0.hasPrefix(prefix) }
    }

    /// Parses the `key=value` tokens of a timing line (skipping the leading tag token).
    static func fields(_ line: String) -> [String: String] {
        Dictionary(
            line.split(separator: " ").dropFirst().compactMap { pair -> (String, String)? in
                let parts = pair.split(separator: "=", maxSplits: 1)
                return parts.count == 2 ? (String(parts[0]), String(parts[1])) : nil
            }, uniquingKeysWith: { _, last in last })
    }

    /// How many lines read exactly `line`. A prefix would let "system sleep" match the line of
    /// "system sleep_displays".
    func count(exactly line: String) -> Int {
        lines.filter { $0 == line }.count
    }

    func waitForExactLine(_ line: String, after count: Int, seconds: Double = defaultWaitSeconds) -> Bool {
        AXReader.wait(seconds) { self.count(exactly: line) > count }
    }

    func waitForLine(_ prefix: String, after count: Int = 0, seconds: Double = defaultWaitSeconds) -> String? {
        var found: String?
        _ = AXReader.wait(seconds) {
            let matching = lines(prefix: prefix)
            if matching.count > count {
                found = matching[count]
                return true
            }
            return false
        }
        return found
    }
}

/// One Flash the test launched.
struct LaunchedFlash {
    let pid: pid_t
    let timing: TimingLog
    let dataDirectory: URL
    let hotkeyStatus: Int32
    /// The `key=value` fields of the ready line.
    let ready: [String: String]

    var config: URL { dataDirectory.appending(path: "config.toml") }

    /// Replaces config.toml with a `[commands]` table naming `combo`: a hand edit the core applies
    /// live, then sends SETTINGS_CHANGED("commands").
    func setLauncherHotkey(_ combo: String) throws {
        try "[commands]\nlauncher_hotkey = \"\(combo)\"\n".write(to: config, atomically: true, encoding: .utf8)
    }

    /// Replaces config.toml by hand, as a user editing it would.
    func writeConfig(_ text: String) throws {
        try text.write(to: config, atomically: true, encoding: .utf8)
    }

    var configText: String { (try? String(contentsOf: config, encoding: .utf8)) ?? "" }

    /// The quoted strings of the array `key` in config.toml (a single- or multi-line array).
    func configArray(_ key: String) -> [String] {
        let text = configText
        guard let start = text.range(of: #"(?m)^\#(key)\s*=\s*\["#, options: .regularExpression),
            let end = text[start.upperBound...].firstIndex(of: "]")
        else { return [] }
        let body = text[start.upperBound..<end]
        return body.split(separator: "\"", omittingEmptySubsequences: false).enumerated()
            .filter { $0.offset % 2 == 1 }.map { String($0.element) }
    }
}

/// The config the suite starts Flash with: two command hotkeys on combos no app uses, so the idle
/// check runs with them registered.
func baseConfig(launcher: String = "alt+Space", home: String = "") -> String {
    """
    [commands]
    launcher_hotkey = "\(launcher)"
    hotkeys = { "commands:system.screen_saver" = "ctrl+alt+shift+cmd+F17", "commands:system.sleep_displays" = "ctrl+alt+shift+cmd+F16" }
    \(home)
    """
}

/// Every item of the clipboard with every type, saved before the first step that writes it and
/// put back at the end, also after a failure.
struct ClipboardSnapshot: Sendable {
    let items: [[(type: String, data: Data)]]

    static func take() -> ClipboardSnapshot {
        let items = NSPasteboard.general.pasteboardItems ?? []
        return ClipboardSnapshot(
            items: items.map { item in
                item.types.compactMap { type in item.data(forType: type).map { (type.rawValue, $0) } }
            })
    }

    func restore() {
        let board = NSPasteboard.general
        board.clearContents()
        let objects = items.map { entries -> NSPasteboardItem in
            let item = NSPasteboardItem()
            for entry in entries {
                item.setData(entry.data, forType: NSPasteboard.PasteboardType(entry.type))
            }
            return item
        }
        if !objects.isEmpty {
            board.writeObjects(objects)
        }
    }
}

/// Preflight, launch and teardown of the app under test.
enum AppUnderTest {
    /// Timeouts for launch ready line, start-up settle, and graceful SIGTERM exit.
    static let readyTimeoutSeconds: Double = 10
    static let settleTimeoutSeconds: Double = 30
    static let terminateTimeoutSeconds: Double = 5

    static var appPath: String? { ProcessInfo.processInfo.environment["FLASH_UI_APP"] }
    static var countFile: String? { ProcessInfo.processInfo.environment["FLASH_UI_COUNT_FILE"] }
    static var isEnabled: Bool { appPath != nil }

    /// Fails, never skips, with the cause the person can fix.
    static func preflight() throws {
        guard AXIsProcessTrusted(), CGPreflightPostEventAccess() else {
            throw UIFailure(
                "the terminal running the tests needs the Accessibility grant: System Settings > Privacy & Security > Device Control and Data Access (macOS 27.0; from 27.3 beta 2 the Accessibility setting)"
            )
        }
        if RunningProcess.all().contains(where: { $0.isFlash }) {
            throw UIFailure("another Flash is running: quit it (menu bar > Quit Flash) and rerun")
        }
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
            let raw = TISGetInputSourceProperty(source, kTISPropertyInputSourceID)
        else { throw UIFailure("the current keyboard layout cannot be read") }
        let layout = Unmanaged<CFString>.fromOpaque(raw).takeUnretainedValue() as String
        guard ["com.apple.keylayout.ABC", "com.apple.keylayout.US"].contains(layout) else {
            throw UIFailure(
                "the keyboard layout is \(layout); switch to ABC or U.S. (letters are posted by key position)")
        }
        // The suite saves and restores the clipboard; a read under any other setting could raise
        // the "Paste from Other Apps" alert in the middle of the run.
        guard NSPasteboard.general.accessBehavior == .alwaysAllow else {
            throw UIFailure(
                "the terminal that runs the UI tests must be allowed to read the clipboard: System Settings > Privacy & Security"
            )
        }
        guard !IsSecureEventInputEnabled() else {
            throw UIFailure(
                "secure keyboard input is on: unlock the screen, close password fields and turn off a terminal's Secure Keyboard Entry"
            )
        }
    }

    /// `open -n -g -F <app> --args ...`: LaunchServices starts Flash as its own process, so it has
    /// no grant from the terminal, which is what makes "Flash needs no permission" testable.
    static func launch(data: URL, cache: URL, timing: URL, extra: [String] = []) throws -> LaunchedFlash {
        guard let appPath else { throw UIFailure("FLASH_UI_APP is not set") }
        try? FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
        // No pid is known until the ready line, so a launch that fails before it would leave its Flash
        // holding Option+Space, and the next preflight would name the wrong cause. Only processes of
        // this build that were not running before are ours.
        let executable = appPath + "/Contents/MacOS/Flash"
        let before = Set(RunningProcess.all().filter { $0.path == executable }.map(\.pid))
        var launched = false
        defer {
            if !launched {
                for entry in RunningProcess.all() where entry.path == executable && !before.contains(entry.pid) {
                    terminate(entry.pid)
                }
            }
        }
        try runOpen(
            [
                "-n", "-g", "-F", appPath, "--args", "--data-dir", data.path(percentEncoded: false), "--cache-dir",
                cache.path(percentEncoded: false), "--timing-file", timing.path(percentEncoded: false),
            ] + extra)
        let log = TimingLog(url: timing)
        guard let ready = log.waitForLine("ready ", seconds: readyTimeoutSeconds) else {
            throw UIFailure("Flash wrote no ready line within \(Int(readyTimeoutSeconds)) s")
        }
        let fields = TimingLog.fields(ready)
        guard let pid = fields["pid"].flatMap({ pid_t($0) }) else { throw UIFailure("the ready line has no pid") }
        launched = true
        return LaunchedFlash(
            pid: pid, timing: log, dataDirectory: data, hotkeyStatus: fields["hotkey"].flatMap { Int32($0) } ?? -1,
            ready: fields)
    }

    /// Creates `data`, writes optional `config`, launches Flash, checks `hotkeyStatus == 0` when
    /// `requireHotkey`, and waits for `settled` when `waitForSettled`.
    static func start(
        data: URL, config: String? = nil, cache: URL, timing: URL, extra: [String] = [],
        requireHotkey: Bool = true, waitForSettled: Bool = true
    ) throws -> LaunchedFlash {
        try FileManager.default.createDirectory(at: data, withIntermediateDirectories: true)
        if let config {
            try config.write(to: data.appending(path: "config.toml"), atomically: true, encoding: .utf8)
        }
        let flash = try launch(data: data, cache: cache, timing: timing, extra: extra)
        if requireHotkey, flash.hotkeyStatus != 0 {
            terminate(flash.pid)
            throw UIFailure("hotkey registration failed with status \(flash.hotkeyStatus)")
        }
        if waitForSettled, flash.timing.waitForLine("settled", seconds: settleTimeoutSeconds) == nil {
            terminate(flash.pid)
            throw UIFailure("Flash did not settle within \(Int(settleTimeoutSeconds)) s")
        }
        return flash
    }

    /// Terminates `old`, verifies it exited, and starts a replacement on the same data directory.
    static func relaunch(
        old: LaunchedFlash, cache: URL, timing: URL, extra: [String] = [], waitForSettled: Bool = true
    ) throws -> LaunchedFlash {
        terminate(old.pid)
        guard kill(old.pid, 0) != 0 else { throw UIFailure("previous Flash \(old.pid) did not exit") }
        return try start(
            data: old.dataDirectory, cache: cache, timing: timing, extra: extra, waitForSettled: waitForSettled)
    }

    /// SIGTERM to a Flash the test started, then up to `terminateTimeoutSeconds` for it to go.
    static func terminate(_ pid: pid_t) {
        guard kill(pid, SIGTERM) == 0 else { return }
        _ = AXReader.wait(terminateTimeoutSeconds) { kill(pid, 0) != 0 }
    }

    /// Appends a passed step to the count file the recipe checks.
    static func record(_ line: String) {
        guard let countFile else { return }
        appendLine(line, to: URL(filePath: countFile))
    }
}
