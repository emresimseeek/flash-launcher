import CFlash
import Darwin
import Foundation
import Synchronization
import Testing

@testable import FlashCore

/// A plugin folder under `parent` with a Node main that answers nothing; no test here starts it.
private func pluginFolder(
    in parent: URL, id: String, name: String, keyword: String, main: String = "export default {};\n"
) throws -> URL {
    let folder = parent.appending(path: id.replacingOccurrences(of: "/", with: "_"))
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let manifest = """
        {"id":"\(id)","name":"\(name)","version":"1.0.0","description":"A test plugin","api":"1.0",\
        "keyword":"\(keyword)","runtime":"node","main":"main.mts"}
        """
    try manifest.write(to: folder.appending(path: "plugin.json"), atomically: false, encoding: .utf8)
    try main.write(to: folder.appending(path: "main.mts"), atomically: false, encoding: .utf8)
    return folder
}

@Suite struct PluginsTests {
    @Test func theNumbersAndLayoutsMatchTheHeader() {
        #expect(MemoryLayout<FlashPluginRecord>.size == 64)
        #expect(MemoryLayout<FlashPluginActionEvent>.size == 56)
        #expect(MemoryLayout<FlashPluginActionEvent>.offset(of: \FlashPluginActionEvent.plugin) == 8)
        #expect(MemoryLayout<FlashPluginActionEvent>.offset(of: \FlashPluginActionEvent.action) == 24)
        #expect(FLASH_PLUGIN_EXTERNAL == 9)
        #expect(FLASH_PLUGIN_EXTERNAL_ROWS == 10)
        #expect(FLASH_PLUGIN_FLAG_RUNNING == 1)
        #expect(FLASH_PLUGIN_FLAG_SCRIPTS == 2)
        #expect(FLASH_PLUGIN_FLAG_BOX == 4)
        #expect(FLASH_RECORD_KIND_PLUGIN.rawValue == 8)
        #expect(FLASH_RECORD_KIND_PLUGIN_ITEM.rawValue == 9)
        #expect(FLASH_ACTION_KIND_OPEN_PLUGIN.rawValue == 14)
        #expect(FLASH_ACTION_KIND_SET_QUERY.rawValue == 15)
        #expect(FLASH_ACTION_KIND_PENDING.rawValue == 16)
        #expect(FLASH_ACTION_KIND_COPY_IMAGE.rawValue == 18)
        #expect(FLASH_ACTION_KIND_COPY_FILE.rawValue == 19)
        #expect(FLASH_EVENT_KIND_PLUGIN_ACTION.rawValue == 7)
        #expect(FLASH_EVENT_KIND_PLUGINS_CHANGED.rawValue == 8)
        #expect(FLASH_LIST_KIND_PLUGINS.rawValue == 12)
        #expect(SearchScope.plugin.rawValue == FLASH_SCOPE_PLUGIN.rawValue)
        let picks: [Pick] = [.action3, .action4, .action5, .action6, .action7, .action8]
        let native = [
            FLASH_PICK_ACTION3, FLASH_PICK_ACTION4, FLASH_PICK_ACTION5, FLASH_PICK_ACTION6, FLASH_PICK_ACTION7,
            FLASH_PICK_ACTION8,
        ]
        #expect(picks.map(\.rawValue) == native.map(\.rawValue))
    }

    @Test func everyStateNumberReadsAsItsState() {
        let states: [PluginState] = [
            .ready, .off, .crashed, .changed, .invalid, .noNode, .oldNode, .needsNewerFlash, .noBuildForOS,
            .duplicate, .loading, .preparing, .noBox, .needsSetup, .otherOS,
        ]
        #expect((0..<UInt32(states.count)).map { PluginState(raw: $0) } == states)
        #expect(FLASH_PLUGIN_STATE_LOADING.rawValue == 10)
        #expect(FLASH_PLUGIN_STATE_PREPARING.rawValue == 11)
        #expect(FLASH_PLUGIN_STATE_NO_BOX.rawValue == 12)
        #expect(FLASH_PLUGIN_STATE_NEEDS_SETUP.rawValue == 13)
        #expect(FLASH_PLUGIN_STATE_OTHER_OS.rawValue == 14)
        #expect(PluginState(raw: 99) == .invalid)
    }

    @Test func anInstallListsThePluginAndEachChangeFiresPluginsChanged() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("plugins-install"))
        #expect(try core.plugins().isEmpty)
        let folder = try pluginFolder(
            in: testDataDirectory("plugins-install-folders"), id: "me/gadget", name: "Gadget Box", keyword: "gb")
        try core.installPlugin(folder: folder)
        try await log.pluginsChanged()
        let installed = InstalledPlugin(
            state: .ready, id: "me/gadget", name: "Gadget Box", keyword: "gb", description: "A test plugin",
            folder: folder.path(percentEncoded: false), version: "1.0.0")
        #expect(try core.plugins() == [installed])
        try core.setPluginEnabled("me/gadget", false)
        try await log.pluginsChanged()
        let off = try #require(try core.plugins().first)
        #expect(off.state == .off)
        #expect(off.detail == "Turned off")
        try core.setPluginEnabled("me/gadget", true)
        #expect(try core.plugins() == [installed])
        try core.removePlugin("me/gadget")
        try await log.pluginsChanged()
        #expect(try core.plugins().isEmpty)
        let again = #expect(throws: FlashError.self) { try core.removePlugin("me/gadget") }
        #expect(again?.kind == .notFound)
        let unknown = #expect(throws: FlashError.self) { try core.setPluginEnabled("me/none", true) }
        #expect(unknown?.kind == .notFound)
    }

    @Test func aRefusedInstallNamesTheFieldNeverThePath() throws {
        let (core, _) = try makeCore(at: testDataDirectory("plugins-refused"))
        let parent = testDataDirectory("plugins-refused-folders")
        let empty = #expect(throws: FlashError.self) { try core.installPlugin(folder: parent) }
        #expect(empty?.kind == .notFound)
        let folder = try pluginFolder(in: parent, id: "Not An Id", name: "Bad", keyword: "bad")
        let refused = #expect(throws: FlashError.self) { try core.installPlugin(folder: folder) }
        #expect(refused?.kind == .invalidArgument)
        #expect(refused?.message.contains("id") == true)
        #expect(refused?.message.contains(folder.path(percentEncoded: false)) == false)
        #expect(try core.plugins().isEmpty)
    }

    @Test func aPluginScopeSearchNeedsAPluginAndAnUnknownOneAnswersEmpty() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("plugins-scope"))
        let missing = #expect(throws: FlashError.self) { try core.search("x", scope: .plugin) }
        #expect(missing?.kind == .invalidArgument)
        let n = try core.search("x", scope: .plugin, plugin: "me/none")
        #expect(try await log.block(n).count == 0)
        // Other scopes ignore the field.
        let root = try core.search("x", plugin: "me/none")
        _ = try await log.block(root)
    }

    // Root-searched by its name, not its keyword, so nothing prewarms and no Node starts.
    @Test func anEntryRowFoundByNameOpensThePluginScope() async throws {
        let (core, log) = try makeCore(at: testDataDirectory("plugins-entry"))
        let folder = try pluginFolder(
            in: testDataDirectory("plugins-entry-folders"), id: "me/gadget", name: "Gadget Box", keyword: "gb")
        try core.installPlugin(folder: folder)
        let (block, rows) = try await rows(core, log, "gadget box")
        let index = try #require(rows.firstIndex { $0.title == "Gadget Box" })
        #expect(rows[index].kind == UInt16(FLASH_RECORD_KIND_PLUGIN.rawValue))
        #expect(rows[index].plugin == UInt16(FLASH_PLUGIN_EXTERNAL))
        #expect(rows[index].iconKey == "me/gadget")
        #expect(
            try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: UInt32(index))
                == .openPlugin(plugin: "me/gadget", text: ""))
        #expect(try core.plugins().first?.isRunning == false)
    }

    @Test func anOpenPluginArgumentSplitsAtTheFirstLineFeed() {
        #expect(FlashAction.openPlugin(arg: "me/x\nrust\nlang") == .openPlugin(plugin: "me/x", text: "rust\nlang"))
        #expect(FlashAction.openPlugin(arg: "me/x\n") == .openPlugin(plugin: "me/x", text: ""))
    }
}

/// Collects what the raw callback delivers, on the main actor.
private final class Delivered: Sendable {
    let events = Mutex<[FlashEvent]>([])
}

/// The plugin-action payload is borrowed: its bytes are overwritten right after the callback
/// returns, before the main-queue hop runs, and the delivered event must still hold the copy.
@Suite struct PluginEventTests {
    @Test @MainActor func aPluginActionIsCopiedBeforeTheHop() async {
        let delivered = Delivered()
        let box = Unmanaged.passRetained(HandlerBox { event in delivered.events.withLock { $0.append(event) } })
        defer { box.release() }
        var plugin = Array("me/x".utf8)
        var arg = Array("q2".utf8)
        plugin.withUnsafeBufferPointer { p in
            arg.withUnsafeBufferPointer { a in
                var event = FlashPluginActionEvent(
                    struct_size: UInt32(MemoryLayout<FlashPluginActionEvent>.size),
                    plugin: FlashStr(ptr: p.baseAddress, len: p.count),
                    action: CFlash.FlashAction(
                        kind: FLASH_ACTION_KIND_SET_QUERY.rawValue, arg: FlashStr(ptr: a.baseAddress, len: a.count)),
                    origin: 0)
                eventCallback(box.toOpaque(), FLASH_EVENT_KIND_PLUGIN_ACTION.rawValue, &event)
            }
        }
        for i in plugin.indices { plugin[i] = 0x5A }
        for i in arg.indices { arg[i] = 0x5A }
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        let got = delivered.events.withLock { $0 }
        #expect(got.count == 1)
        guard case .pluginAction(let id, let action, let origin) = got.first else {
            Issue.record("no plugin action was delivered")
            return
        }
        #expect(id == "me/x")
        #expect(action == .setQuery("q2"))
        #expect(origin == .scope)
    }

    @Test @MainActor func older48BytePluginActionEventDefaultsOriginWithoutOOBRead() async {
        let delivered = Delivered()
        let box = Unmanaged.passRetained(HandlerBox { event in delivered.events.withLock { $0.append(event) } })
        defer { box.release() }
        let plugin = Array("me/old".utf8)
        let arg = Array("hi".utf8)
        let buf = UnsafeMutableRawPointer.allocate(byteCount: 48, alignment: 8)
        defer { buf.deallocate() }
        buf.initializeMemory(as: UInt8.self, repeating: 0, count: 48)
        plugin.withUnsafeBufferPointer { p in
            arg.withUnsafeBufferPointer { a in
                buf.storeBytes(of: UInt32(48), toByteOffset: 0, as: UInt32.self)
                buf.storeBytes(
                    of: FlashStr(ptr: p.baseAddress, len: p.count),
                    toByteOffset: MemoryLayout<FlashPluginActionEvent>.offset(of: \.plugin)!,
                    as: FlashStr.self)
                buf.storeBytes(
                    of: CFlash.FlashAction(
                        kind: FLASH_ACTION_KIND_SET_QUERY.rawValue,
                        arg: FlashStr(ptr: a.baseAddress, len: a.count)),
                    toByteOffset: MemoryLayout<FlashPluginActionEvent>.offset(of: \.action)!,
                    as: CFlash.FlashAction.self)
                eventCallback(box.toOpaque(), FLASH_EVENT_KIND_PLUGIN_ACTION.rawValue, buf)
            }
        }
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        let got = delivered.events.withLock { $0 }
        #expect(got.count == 1)
        guard case .pluginAction(let id, let action, let origin) = got.first else {
            Issue.record("expected plugin action from 48-byte struct")
            return
        }
        #expect(id == "me/old")
        #expect(action == .setQuery("hi"))
        #expect(origin == .scope)
    }

    @Test @MainActor func pluginsChangedNeedsNoPayloadAndAnUnknownActionKindIsDropped() async {
        let delivered = Delivered()
        let box = Unmanaged.passRetained(HandlerBox { event in delivered.events.withLock { $0.append(event) } })
        defer { box.release() }
        var event = FlashPluginActionEvent(
            struct_size: UInt32(MemoryLayout<FlashPluginActionEvent>.size), plugin: FlashStr(ptr: nil, len: 0),
            action: CFlash.FlashAction(kind: 999, arg: FlashStr(ptr: nil, len: 0)),
            origin: 0)
        eventCallback(box.toOpaque(), FLASH_EVENT_KIND_PLUGIN_ACTION.rawValue, &event)
        eventCallback(box.toOpaque(), FLASH_EVENT_KIND_PLUGINS_CHANGED.rawValue, nil)
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        let got = delivered.events.withLock { $0 }
        #expect(got.count == 1)
        guard case .pluginsChanged = got.first else {
            Issue.record("plugins-changed was not delivered alone")
            return
        }
    }

    @Test @MainActor func pluginSecretsWantedPayloadIsCopiedAndDelivered() async {
        let delivered = Delivered()
        let box = Unmanaged.passRetained(HandlerBox { event in delivered.events.withLock { $0.append(event) } })
        defer { box.release() }
        var bytes = Array("demo/secret".utf8)
        bytes.withUnsafeMutableBufferPointer { buf in
            var raw = FlashStr(ptr: buf.baseAddress, len: buf.count)
            eventCallback(box.toOpaque(), FLASH_EVENT_KIND_PLUGIN_SECRETS_WANTED.rawValue, &raw)
        }
        // Mutate the original buffer immediately after the callback returns to verify a deep copy.
        bytes = Array(repeating: 0x5A, count: bytes.count)
        await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
        let got = delivered.events.withLock { $0 }
        guard case .pluginSecretsWanted(let id) = got.first else {
            Issue.record("pluginSecretsWanted was not delivered")
            return
        }
        #expect(id == "demo/secret")
    }

    @Test func reviewApproveSettingsSecretsAndEntriesRoundTrip() throws {
        let dir = heldDirectory("swift-plugin-trust")
        let folder = dir.appendingPathComponent("echo", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let manifest = """
            {
              "id": "demo/echo",
              "name": "Echo",
              "version": "2.0.0",
              "author": "Tester",
              "api": "1.0",
              "keyword": "ec",
              "runtime": "node",
              "main": "main.mjs",
              "settings": [
                {"key": "prefix", "title": "Prefix", "type": "text", "required": true},
                {"key": "token", "title": "Token", "type": "secret", "required": false}
              ]
            }
            """
        try Data(manifest.utf8).write(to: folder.appendingPathComponent("plugin.json"))
        try Data("export default {};\n".utf8).write(to: folder.appendingPathComponent("main.mjs"))

        let core = try Core(
            dataDirectory: heldDirectory("swift-plugin-trust-data"),
            features: [.pluginSecrets]
        ) { _ in }
        let review = try core.reviewPlugin(folder: folder)
        let hash = try #require(review.first { $0.part == .hash }?.text)
        #expect(hash.hasPrefix("blake3:"))

        try core.approvePlugin(folder: folder, hash: hash)
        let plugins = try core.plugins()
        #expect(plugins.count == 1)
        #expect(plugins[0].state == PluginState.needsSetup)
        #expect(plugins[0].version == "2.0.0")
        #expect(plugins[0].author == "Tester")
        #expect(plugins[0].source.isEmpty)

        let settings = try core.pluginSettings("demo/echo")
        #expect(settings.count == 2)
        #expect(settings[0].key == "prefix")
        #expect(settings[0].isRequired)
        #expect(!settings[0].isSet)

        try core.setPluginSetting("demo/echo", key: "prefix", value: "\"hello\"")
        try core.providePluginSecret("demo/echo", key: "token", value: "sec-12345678")

        let entries = try core.pluginEntries("demo/echo")
        #expect(entries.count == 1)
        #expect(entries[0].itemKey == "plugins:demo/echo")
        #expect(entries[0].title == "Echo")
    }
}
