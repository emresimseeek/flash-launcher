import CFlash
import Darwin
import Foundation
import Testing

@testable import FlashCore

/// How long a freed core's plugin process may take to be gone: the core's stop has a grace for a
/// polite exit before it kills, and the reap follows.
private let processGoneDeadline = Duration.seconds(5)

/// How long the plugin may take to write its pid: a Node cold start under a loaded gate.
private let pidFileDeadline = Duration.seconds(10)

/// The absolute Node.js 24.12 or newer the gate resolved. A relative or missing one fails the
/// test, so the core never falls back to the login-shell probe.
private func flashNode() throws -> String {
    let node = ProcessInfo.processInfo.environment["FLASH_NODE"] ?? ""
    try #require(node.hasPrefix("/"), "FLASH_NODE must be an absolute Node.js 24.12 or newer, got \"\(node)\"")
    return node
}

/// A text in double quotes with its backslashes and quotes escaped: a TOML basic string and a
/// JavaScript string alike.
private func quoted(_ text: String) -> String {
    "\"" + text.replacingOccurrences(of: "\\", with: "\\\\").replacingOccurrences(of: "\"", with: "\\\"") + "\""
}

/// A core in `data` whose plugins run on the gate's Node.
private func nodeCore(at data: URL, _ log: EventLog) throws -> Core {
    let core = try Core(dataDirectory: data) { event in log.record(event) }
    try core.setSetting("plugins.node", quoted(try flashNode()))
    return core
}

/// The block of the plugin's scope once it has answered: the first search finds no rows yet and
/// asks the plugin, whose reply marks the results stale, and the second search reads them.
private func answeredBlock(_ core: Core, _ log: EventLog, plugin: String) async throws -> ResultBlock {
    let first = try await log.block(try core.search("", scope: .plugin, plugin: plugin))
    #expect(first.count == 0, "the plugin had not answered yet")
    try await log.stale()
    return try await log.block(try core.search("", scope: .plugin, plugin: plugin))
}

private func itemKeys(_ core: Core, _ block: ResultBlock) throws -> [String] {
    try (0..<block.count).map { try core.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32($0)) }
}

/// A copy of `tests/fixtures/plugins/uuid` whose main also writes its pid into its working directory.
private func uuidCopy(_ name: String) throws -> URL {
    let repo = Scenarios.directory.deletingLastPathComponent().deletingLastPathComponent()
    let copy = testDataDirectory(name).appending(path: "uuid")
    try FileManager.default.copyItem(
        at: repo.appending(path: "tests/fixtures/plugins/uuid"), to: copy)
    let main = copy.appending(path: "main.ts")
    let text = try String(contentsOf: main, encoding: .utf8)
    let pidLine = "\nimport { writeFileSync } from \"node:fs\";\nwriteFileSync(\"pid\", String(process.pid));\n"
    try (text + pidLine).write(to: main, atomically: false, encoding: .utf8)
    return copy
}

/// The pid the plugin wrote, read as soon as the whole number is there.
private func readPid(_ file: URL) async throws -> pid_t {
    let deadline = ContinuousClock.now + pidFileDeadline
    while ContinuousClock.now < deadline {
        if let text = try? String(contentsOf: file, encoding: .utf8), let pid = pid_t(text) { return pid }
        try await Task.sleep(for: .milliseconds(10))
    }
    throw FlashError(kind: .timeout, message: "the plugin wrote no pid")
}

/// True once `kill(pid, 0)` gives ESRCH. A zombie still answers 0, so only ESRCH means the process
/// was reaped.
private func isGone(_ pid: pid_t) async throws -> Bool {
    let deadline = ContinuousClock.now + processGoneDeadline
    while ContinuousClock.now < deadline {
        if kill(pid, 0) != 0 && errno == ESRCH { return true }
        try await Task.sleep(for: .milliseconds(10))
    }
    return false
}

/// One plugin row with eight actions: every kind a row can carry, the two runs last.
private func eightActionMain(path: String) -> String {
    """
    const file = \(quoted(path));
    export default {
      query() {
        return [{ id: "r", title: "Eight", actions: [
          { kind: "copyText", title: "Copy", text: "one" },
          { kind: "pasteText", title: "Paste", text: "two" },
          { kind: "openUrl", title: "Open", url: "https://example.com/" },
          { kind: "openFile", title: "Open File", path: file },
          { kind: "revealFile", title: "Reveal", path: file },
          { kind: "setQuery", title: "Search", text: "q2" },
          { kind: "run", title: "Follow", id: "follow" },
          { kind: "run", title: "Again", id: "again" },
        ] }];
      },
      action(_row, act) {
        return act.id === "follow" ? { then: { kind: "copyText", text: "followed" } } : {};
      },
    };

    """
}

/// Real plugin processes on Node, one test at a time.
@Suite(.serialized) struct NodePluginTests {
    @Test func nodeTheUuidPluginAnswersItsScopeAndCopiesAUuid() async throws {
        let data = testDataDirectory("node-uuid")
        let log = EventLog()
        // The only reference, so setting it to nil frees the core.
        var core: Core? = try nodeCore(at: data, log)
        let folder = try uuidCopy("node-uuid-folder")
        try #require(core).installPlugin(folder: folder)
        let pid: pid_t
        do {
            let live = try #require(core)
            let block = try await answeredBlock(live, log, plugin: "flash/uuid")
            pid = try await readPid(data.appending(path: "plugins/data/flash_uuid/pid"))
            #expect(try titles(block) == ["New UUID", "New ULID-style id"])
            let row = try block.record(at: 0)
            #expect(row.kind == UInt16(FLASH_RECORD_KIND_PLUGIN_ITEM.rawValue))
            #expect(row.plugin == UInt16(FLASH_PLUGIN_EXTERNAL_ROWS))
            #expect(row.iconKey == "flash/uuid")
            let keys = try itemKeys(live, block)
            #expect(keys == ["pluginrows:flash/uuid#uuid", "pluginrows:flash/uuid#ulid"])
            let action = try live.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
            guard case .copyText(let uuid) = action else {
                Issue.record("pick 0 gave \(action), not a copy")
                return
            }
            #expect(uuid.split(separator: "-").map(\.count) == [8, 4, 4, 4, 12], "\(uuid)")
            // The same text again within the same-text window sends nothing: the snapshot keeps
            // each row's key.
            let third = try await log.block(try live.search("", scope: .plugin, plugin: "flash/uuid"))
            #expect(try itemKeys(live, third) == keys)
        }
        core = nil
        #expect(try await isGone(pid), "plugin process \(pid) outlived the core")
    }

    @Test func nodeAnEightActionRowListsEveryPickAndARunFollowUpArrives() async throws {
        let log = EventLog()
        let core = try nodeCore(at: testDataDirectory("node-eight"), log)
        let parent = testDataDirectory("node-eight-folder")
        let target = parent.appending(path: "target.txt")
        try "target".write(to: target, atomically: false, encoding: .utf8)
        let folder = parent.appending(path: "eight")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let manifest = """
            {"id":"me/eight","name":"Eight","version":"1.0.0","api":"1.0","keyword":"eight","runtime":"node",\
            "main":"main.mts"}
            """
        try manifest.write(to: folder.appending(path: "plugin.json"), atomically: false, encoding: .utf8)
        let path = target.path(percentEncoded: false)
        try eightActionMain(path: path).write(
            to: folder.appending(path: "main.mts"), atomically: false, encoding: .utf8)
        try core.installPlugin(folder: folder)
        let block = try await answeredBlock(core, log, plugin: "me/eight")
        #expect(try titles(block) == ["Eight"])
        let entries = try core.rowActions(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
        let picks: [Pick] = [.primary, .alternate, .action3, .action4, .action5, .action6, .action7, .action8]
        #expect(entries.count == 9)
        #expect(entries.prefix(8).map(\.kind) == Array(repeating: .activate, count: 8))
        #expect(entries[8].kind == .configurePlugin)
        #expect(entries.prefix(8).map(\.pick) == picks)
        let want: [FlashCore.FlashAction] = [
            .copyText("one"), .pasteText("two"), .openURL("https://example.com/"), .openFile(path),
            .revealFile(path), .setQuery("q2"), .pending,
        ]
        for (pick, action) in zip(picks, want) {
            #expect(try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0, pick: pick) == action)
        }
        let followUp = try #require(try await log.pluginAction())
        #expect(followUp.plugin == "me/eight")
        #expect(followUp.action == .copyText("followed"))
        #expect(try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0, pick: .action8) == .pending)
    }

    @Test func scriptCommandRunsEndToEndAndDeliversShowMessage() async throws {
        let log = EventLog()
        let core = try Core(dataDirectory: testDataDirectory("script-e2e")) { event in log.record(event) }
        let folder = testDataDirectory("script-e2e-folder").appending(path: "hello")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let script = folder.appending(path: "hello.sh")
        let body = """
            #!/bin/sh
            # @flash.schemaVersion 1
            # @flash.title Say Hello
            # @flash.mode compact
            # @flash.keyword sayhello
            echo script-wrapper-ok
            """
        try body.write(to: script, atomically: false, encoding: .utf8)
        try FileManager.default.setAttributes(
            [.posixPermissions: 0o755], ofItemAtPath: script.path(percentEncoded: false))

        try core.installScripts(folder: folder)
        let list = try core.plugins()
        #expect(list.count == 1)
        #expect(list[0].isScripts)

        let block = try await log.block(try core.search("sayhello"))
        #expect(try titles(block) == ["Say Hello"])
        let row = try block.record(at: 0)
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_SCRIPT.rawValue))

        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0)
        #expect(action == .pending)
        let followUp = try #require(try await log.pluginAction())
        #expect(followUp.action == .showMessage("script-wrapper-ok"))
    }
}
