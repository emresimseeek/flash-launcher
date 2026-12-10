import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// Headless pasteboard recording plain copies, concealed copies, and temporary paste writes.
@MainActor
private final class HeadlessPasteboard: PasteboardAccess {
    var accessBehavior = PasteboardBehavior.alwaysAllow
    var changeCount = 1
    private(set) var copies: [String] = []
    private(set) var concealedCopies: [String] = []
    private(set) var writes: [(text: String, markers: [String])] = []
    var items: [SavedItem] = [SavedItem(entries: [("public.utf8-plain-text", Data("old".utf8))])]

    func items(keeping keep: (String) -> Bool, limit: Int) -> [SavedItem]? {
        items.map { SavedItem(entries: $0.entries.filter { keep($0.type) }) }
    }

    func write(_ text: String, markers: [String]) -> Int {
        writes.append((text, markers))
        items = [SavedItem(entries: [("public.utf8-plain-text", Data(text.utf8))] + markers.map { ($0, Data()) })]
        changeCount += 1
        return changeCount
    }

    @discardableResult
    func restore(_ items: [SavedItem]) -> Int {
        self.items = items
        changeCount += 1
        return changeCount
    }

    func copy(_ text: String) {
        copies.append(text)
        changeCount += 1
    }

    func copyConcealed(_ text: String) -> Int {
        concealedCopies.append(text)
        writes.append((text, [ClipMarkers.concealed, ClipMarkers.own]))
        changeCount += 1
        return changeCount
    }

    func writeClip(_ clip: ClipPayload) -> Int? {
        changeCount += 1
        return changeCount
    }
}

/// Boots a real `AppDelegate` backed by the real Rust `Core` (C FFI) with all Mac features
/// enabled, while keeping every OS side effect headless (`FakePresenter`, `HeadlessPasteboard`,
/// `FakePerformer`, `MemoryStore`, `--system-runner record`, `--watchers off`): zero windows shown,
/// zero mouse/keyboard/clipboard hijack.
@MainActor
private final class HeadlessAppFixture {
    let scratch: Scratch
    let harness: DelegateHarness
    let delegate: AppDelegate
    let timingURL: URL
    let performer: FakePerformer
    let pasteboard = HeadlessPasteboard()

    /// All Mac features that need no external helper binary or live radio.
    static let features: Core.Features = [
        .fallbacks, .seedWebSearches, .appActions, .fileActions, .clipActions,
        .mediaCommands, .appCommands, .hiddenFilesCommand, .darkModeCommand, .sync, .settingsPanes,
        .processes, .audioDevices, .timers, .selectedText, .windows, .windowLayouts,
        .rowControls, .colorPicker, .openWindows, .tertiaryKey, .menuItems, .linkEntries,
        .calculatorHistory, .integrations, .terminals, .monitor, .ipAddresses,
        .textRecords, .snippetExpansionModes, .clipTools, .qrDecode, .qrCodes,
        .pluginSecrets, .store, .pluginViews, .pluginCommands, .pluginRichUI,
        .fileSelection, .rates, .pluginMenuBar, .createPlugin,
        .frontTab, .nowPlaying, .browsers, .browserTabs, .webPanel, .pluginOAuth, .screenshots,
        .capture, .textInImages, .contacts, .calendar, .reminders, .appNotes, .appNoteCreate, .emoji,
        .smallWins, .notes, .pack16A, .pack16B, .pack16E, .pack16G, .devTools, .snippetTemplates, .arguments,
    ]

    /// Deterministic 32-byte key for in-process DevTools / template tests.
    private static let testRandomKey: [UInt8] = Array(0..<32)

    init(
        _ name: String,
        config: String = "",
        extraArgs: [String] = []
    ) throws {
        scratch = Scratch("headless-\(name)")
        let dataDir = scratch.url.appending(path: "data", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: dataDir, withIntermediateDirectories: true)
        if !config.isEmpty {
            try config.write(to: dataDir.appending(path: "config.toml"), atomically: true, encoding: .utf8)
        }
        timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch, roots: ["/Applications"])
        self.harness = harness
        let performer = FakePerformer()
        self.performer = performer

        harness.services.arguments =
            [
                "Flash",
                "--data-dir", dataDir.path(percentEncoded: false),
                "--cache-dir", scratch.sub("cache"),
                "--timing-file", timingURL.path(percentEncoded: false),
                "--system-runner", "record",
                "--settings-store", "memory",
                "--secret-store", "memory",
                "--no-login-item",
                "--watchers", "off",
                "--fda-override", "denied",
            ] + extraArgs
        harness.services.scheduler = MainScheduler()
        harness.services.performer = performer
        harness.services.pasteboard = pasteboard
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(
                dataDirectory: directory,
                decimalSeparator: .dot,
                features: Self.features,
                randomKey: Self.testRandomKey,
                onEvent: handler
            )
        }
        delegate = harness.start()
    }

    func tearDown() {
        delegate.applicationWillTerminate(Notification(name: NSApplication.willTerminateNotification))
    }

    var controller: LauncherController { delegate.controller! }
    var session: SearchSession { controller.session }
    var core: CoreClient { delegate.core! }

    func timingLines() -> [String] {
        delegate.probe.flush()
        guard let text = try? String(contentsOf: timingURL, encoding: .utf8) else { return [] }
        return text.split(separator: "\n").map(String.init)
    }

    func waitReady() async throws {
        let ready = await eventually(5) {
            self.timingLines().contains { $0.hasPrefix("ready ") }
        }
        #expect(ready, "headless app did not emit ready line")
    }

    func show() {
        controller.show()
    }

    func type(_ text: String) {
        controller.content.field.stringValue = text
        controller.controlTextDidChange(
            Notification(name: NSControl.textDidChangeNotification, object: controller.content.field))
    }

    func waitForTopRow(_ title: String) async {
        let ok = await eventually(3) {
            self.session.block?.row(at: 0)?.title == title
        }
        #expect(ok, "expected top row '\(title)', got '\(session.block?.row(at: 0)?.title ?? "<nil>")'")
    }

    func waitForRows(matching predicate: @escaping @MainActor ([ResultRow]) -> Bool) async -> [ResultRow] {
        var latest: [ResultRow] = []
        let ok = await eventually(3) {
            guard let block = self.session.block else { return false }
            latest = (0..<block.count).compactMap { block.row(at: $0) }
            return predicate(latest)
        }
        #expect(ok, "rows did not satisfy predicate; latest=\(latest.map(\.title))")
        return latest
    }

    func rows() -> [ResultRow] {
        guard let block = session.block else { return [] }
        return (0..<block.count).compactMap { block.row(at: $0) }
    }

    func pressEnter() {
        let field = controller.content.field
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        _ = controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertNewline(_:)))
    }

    func pressEscape() {
        let field = controller.content.field
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        _ = controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
    }

    func pressTab() {
        let field = controller.content.field
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        _ = controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.insertTab(_:)))
    }

    func pressUp() {
        let field = controller.content.field
        let editor = (field.currentEditor() as? NSTextView) ?? NSTextView()
        _ = controller.control(field, textView: editor, doCommandBy: #selector(NSResponder.moveUp(_:)))
    }

    func perform(_ command: PanelCommand) {
        _ = controller.panel.perform(command)
    }

    func waitForTimingLine(_ exact: String, after count: Int) async -> Bool {
        await eventually(3) {
            self.timingLines().dropFirst(count).contains(exact)
        }
    }

    func waitForTimingPrefix(_ prefix: String, after count: Int) async -> String? {
        var match: String?
        _ = await eventually(3) {
            match = self.timingLines().dropFirst(count).first { $0.hasPrefix(prefix) }
            return match != nil
        }
        return match
    }
}

@MainActor
@Suite("Headless Real-Core UI Flows", .serialized)
struct HeadlessUIFlowTests {
    @Test("Typing, navigation, fixed frame, and query recall run end-to-end against real Core")
    func typingNavigationFixedFrameAndRecall() async throws {
        let f = try HeadlessAppFixture("typing-nav")
        defer { f.tearDown() }
        try await f.waitReady()

        f.show()
        let frameSetsAfterShow = f.controller.frameSets
        f.type("s")
        let initial = await f.waitForRows { $0.count > 1 }
        #expect(f.session.selection == 0)

        f.session.moveSelection(by: 1)
        #expect(f.session.selection == 1)

        // Section / page / emacs navigation keys never resize the panel.
        f.perform(.sectionDown)
        #expect(f.session.selection > 0 || initial.count <= 1)
        f.perform(.sectionUp)
        f.perform(.sectionUp)
        #expect(f.session.selection == 0)
        f.perform(.selectNext)
        #expect(f.session.selection == 1)
        f.perform(.selectPrevious)
        #expect(f.session.selection == 0)

        f.type("saf")
        await f.waitForTopRow("Safari")
        #expect(f.session.selection == 0)
        #expect(f.controller.frameSets == frameSetsAfterShow, "blocks never resized the panel while shown")

        // Activating Safari records query recall and opens through the performer.
        f.pressEnter()
        #expect(!f.controller.isShown)
        let opened = await eventually(2) { !f.performer.opened.isEmpty }
        #expect(opened)

        // Reopen empty root and press Up to recall "saf".
        f.show()
        f.pressUp()
        #expect(f.controller.content.field.stringValue == "saf")
    }

    @Test("All 20 system commands search through real Core and record via RecordingSystemRunner")
    func systemCommandsRouteToRecordingRunner() async throws {
        let f = try HeadlessAppFixture("sys-cmds")
        defer { f.tearDown() }
        try await f.waitReady()

        let commands: [(String, String)] = [
            ("Sleep", "sleep"), ("Lock Screen", "lock"), ("Empty Trash", "empty_trash"), ("Restart", "restart"),
            ("Shut Down", "shut_down"), ("Log Out", "log_out"), ("Sleep Displays", "sleep_displays"),
            ("Start Screen Saver", "screen_saver"), ("Eject All Disks", "eject_all"),
            ("Volume Up", "volume_up"), ("Volume Down", "volume_down"), ("Toggle Mute", "toggle_mute"),
            ("Play/Pause", "play_pause"), ("Next Track", "next_track"), ("Previous Track", "previous_track"),
            ("Quit All Apps", "quit_all_apps"), ("Show Desktop", "show_desktop"),
            ("Unhide All Apps", "unhide_all_apps"), ("Toggle Hidden Files", "toggle_hidden_files"),
            ("Toggle Dark Mode", "toggle_dark_mode"),
        ]
        for (title, name) in commands {
            let before = f.timingLines().count
            f.show()
            f.type(title.lowercased())
            await f.waitForTopRow(title)
            f.pressEnter()
            let recorded = await f.waitForTimingLine("system \(name)", after: before)
            #expect(recorded, "\(title) did not record 'system \(name)'")
            #expect(!f.controller.isShown, "panel stayed open after \(title)")
        }
    }

    @Test("Calculator evaluates math, units, timezones, rejects non-calc queries, and manages history")
    func calculatorUnitsZonesAndHistory() async throws {
        let f = try HeadlessAppFixture("calc")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. Basic arithmetic copies result.
        f.show()
        f.type("2+3")
        await f.waitForTopRow("5")
        f.pressEnter()
        #expect(f.pasteboard.copies.last == "5")
        #expect(!f.controller.isShown)

        // 2. Unit conversion + timezone.
        f.show()
        f.type("5 km in mi")
        await f.waitForTopRow("3.10685596119 mi")
        #expect(f.session.block?.row(at: 0)?.kind == ResultRow.calcKind)

        f.type("time in utc")
        let utcRows = await f.waitForRows {
            $0.first?.kind == ResultRow.calcKind && $0.first?.title.contains("(UTC)") == true
        }
        #expect(utcRows.first?.title.contains("(UTC)") == true)
        f.pressEnter()
        let clockPattern = #"^\d{1,2}:\d{2}( (AM|PM))?$"#
        #expect(f.pasteboard.copies.last?.range(of: clockPattern, options: .regularExpression) != nil)

        // 3. Non-calc queries produce zero Calculator rows.
        f.show()
        for nonCalc in ["time", "today", "3d"] {
            f.type(nonCalc)
            _ = await f.waitForRows { !$0.isEmpty }
            #expect(!f.rows().contains { $0.kind == ResultRow.calcKind }, "unexpected calc row for \(nonCalc)")
        }

        // 4. Calculator History stores 12*7 -> 84 and deletes via Cmd+Backspace.
        f.type("12*7")
        await f.waitForTopRow("84")
        f.pressEnter()
        #expect(f.pasteboard.copies.last == "84")

        f.show()
        f.type("calculator history")
        await f.waitForTopRow("Calculator History")
        f.pressEnter()
        let histRows = await f.waitForRows { $0.first?.title == "84" && $0.first?.subtitle == "12*7" }
        #expect(histRows.first?.title == "84")

        f.perform(.rowShortcut(Shortcut(.backspace, hasPrimary: true)))
        _ = await f.waitForRows { $0.first?.title != "84" }
    }

    @Test("DevTools generates v4 UUID, concealed password, and RGB color copy")
    func devToolsUuidPasswordAndColors() async throws {
        let f = try HeadlessAppFixture("devtools")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. UUID v4.
        f.show()
        f.type("uuid")
        await f.waitForTopRow("Generate UUID")
        f.pressEnter()
        let uuid = f.pasteboard.copies.last ?? ""
        #expect(uuid.count == 36)
        #expect(UUID(uuidString: uuid) != nil)
        #expect(uuid == uuid.lowercased())

        // 2. Concealed 20-char password.
        f.show()
        f.type("password 20")
        await f.waitForTopRow("Generate Password")
        f.pressEnter()
        let password = try #require(f.pasteboard.concealedCopies.last)
        #expect(password.count == 20)

        // 3. Color #f80 -> Down + Enter copies rgb(255, 136, 0).
        f.show()
        f.type("#f80")
        await f.waitForTopRow("#ff8800")
        f.session.moveSelection(by: 1)
        f.pressEnter()
        #expect(f.pasteboard.copies.last == "rgb(255, 136, 0)")
    }

    @Test("Cmd+K pin/unpin, Cmd+2 digit activation, Esc chain, and Search Files fallback work end-to-end")
    func commandKPinDigitFallbackAndEscChain() async throws {
        let f = try HeadlessAppFixture("cmdk-esc")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. Cmd+K on Sleep Displays lists exact actions; Pin moves it into Pinned.
        f.show()
        f.type("sleep displays")
        await f.waitForTopRow("Sleep Displays")
        f.perform(.actions)
        #expect(f.controller.actionsAreOpen)
        let actionNames = f.controller.content.actionList.shown.map(\.name)
        #expect(
            actionNames == ["Run Command", "Pin", "Add Alias…", "Set Hotkey…", "Disable", "Reset Ranking", "Copy Link"])
        // ActionPanel intercepts Cmd+2 while open (ActionPanel.performKeyEquivalent swallows it).
        let beforeSys = f.timingLines().count
        let cmd2 = try #require(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: 0, context: nil,
                characters: "2", charactersIgnoringModifiers: "2", isARepeat: false, keyCode: UInt16(kVK_ANSI_2)))
        _ = f.controller.actionsWindow.performKeyEquivalent(with: cmd2)
        #expect(f.timingLines().dropFirst(beforeSys).filter { $0.hasPrefix("system ") }.isEmpty)

        // Closing action list leaves the launcher panel open with query intact.
        f.controller.closeActions()
        #expect(!f.controller.actionsAreOpen)
        #expect(f.controller.isShown)

        // Pin via shortcut, clear query, verify Sleep Displays is pinned.
        f.perform(.rowShortcut(Shortcut(.letter("P"), hasPrimary: true, hasShift: true)))
        f.pressEscape()
        #expect(f.controller.content.field.stringValue == "")
        let pinned = await eventually(3) {
            f.rows().contains { $0.title == "Sleep Displays" }
        }
        #expect(pinned)

        // 2. Unknown query falls back to Search Files carrying text; Esc clears -> leaves -> hides.
        f.type("xqzvjk")
        await f.waitForTopRow("Search Files")
        f.pressEnter()
        #expect(f.session.scope == .files)
        #expect(f.controller.content.field.stringValue == "xqzvjk")

        f.pressEscape()
        #expect(f.session.scope == .files)
        #expect(f.controller.content.field.stringValue == "")

        f.pressEscape()
        #expect(f.session.scope == .root)
        #expect(f.controller.isShown)

        f.pressEscape()
        #expect(!f.controller.isShown)

        // 3. Cmd+2 activates row 2 when Cmd+K is closed.
        f.controller.panel.setFrame(
            NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height), display: false)
        f.show()
        f.type("sleep")
        let sleepRows = await f.waitForRows {
            $0.count >= 2 && $0[0].title == "Sleep" && $0[1].title == "Sleep Displays"
        }
        #expect(sleepRows.count >= 2)
        f.controller.content.layoutSubtreeIfNeeded()
        let beforeDigit = f.timingLines().count
        f.perform(.openRow(2))
        let ranSecond = await f.waitForTimingLine("system sleep_displays", after: beforeDigit)
        #expect(ranSecond)
    }

    @Test("Clipboard scope pins, filters by kind, resets on re-enter, and quicklinks & snippets work end-to-end")
    func clipboardQuicklinksAndSnippetsFlows() async throws {
        let f = try HeadlessAppFixture("clip-ql-snip")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. Record two text clips + one PNG clip directly into real Core.
        try f.core.clipboardChanged(.text("flash-headless-pin-older"), sourceApp: "com.apple.TextEdit")
        try f.core.clipboardChanged(.text("flash-headless-pin-newer"), sourceApp: "com.apple.TextEdit")
        let pngBytes = Data([
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
            0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
            0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
            0x44, 0xAE, 0x42, 0x60, 0x82,
        ])
        try f.core.clipboardChanged(.image(png: pngBytes), sourceApp: "com.apple.Preview")

        // Open clipboard scope, filter to older clip, pin via Cmd+Shift+P, verify it leads.
        f.show()
        f.pressTab()
        #expect(f.session.scope == .clipboard)
        f.type("pin-older")
        await f.waitForTopRow("flash-headless-pin-older")
        f.perform(.rowShortcut(Shortcut(.letter("P"), hasPrimary: true, hasShift: true)))
        f.pressEscape()
        let clipRows = await f.waitForRows { $0.first?.title == "flash-headless-pin-older" }
        #expect(clipRows.first?.title == "flash-headless-pin-older")

        // Filter to Images excludes text clips; leaving and re-entering resets filter.
        f.session.setClipKinds(.image)
        let imgRows = await f.waitForRows {
            !$0.isEmpty && !$0.contains { $0.title == "flash-headless-pin-older" }
        }
        #expect(!imgRows.isEmpty)
        f.pressEscape()
        #expect(f.session.scope == .root)
        f.pressTab()
        let resetRows = await f.waitForRows { $0.first?.title == "flash-headless-pin-older" }
        #expect(resetRows.first?.title == "flash-headless-pin-older")
        f.pressEscape()

        // 2. Quicklink created in Core becomes searchable and records open_url https.
        let beforeQL = f.timingLines().count
        _ = try f.core.addQuicklink(name: "flqlheadless", urlTemplate: "https://example.com/headless")
        f.type("flqlheadless")
        await f.waitForTopRow("flqlheadless")
        f.pressEnter()
        #expect(await f.waitForTimingLine("open_url https", after: beforeQL))

        // 3. Snippets CRUD, prefix clash refusal, template rendering, and Search Snippets scope.
        _ = try f.core.addSnippet(
            name: "Date Template", keyword: "hhdt", text: "D:{date format=\"yyyy-MM-dd\"}[{cursor}]")
        #expect(throws: FlashError.self) {
            _ = try f.core.addSnippet(name: "Clash", keyword: "hhd", text: "never")
        }
        let rendered = try f.core.renderSnippet(
            "D:{date format=\"yyyy-MM-dd\"}[{cursor}]", request: SnippetRenderRequest())
        #expect(rendered.text.hasPrefix("D:"))
        #expect(rendered.text.hasSuffix("[]"))
        #expect(rendered.cursorAt == rendered.text.index(before: rendered.text.endIndex))

        try f.core.clipboardChanged(.text("Kasım 29"), sourceApp: "com.apple.TextEdit")
        let clipRendered = try f.core.renderSnippet("<{clipboard}>", request: SnippetRenderRequest())
        #expect(clipRendered.text == "<Kasım 29>")

        f.show()
        f.type("search snippets")
        await f.waitForTopRow("Search Snippets")
        f.pressEnter()
        #expect(f.session.scope == .snippets)
        let snipRows = await f.waitForRows { $0.contains { $0.title == "Date Template" } }
        #expect(snipRows.contains { $0.title == "Date Template" })
    }

    @Test("Settings panes, processes, audio, timers, pomodoro, and keep awake work end-to-end")
    func systemToolsPanesProcessesAudioAndTimers() async throws {
        let f = try HeadlessAppFixture("sys-tools")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. Settings pane records open_url x-apple.systempreferences.
        let beforePane = f.timingLines().count
        f.show()
        f.type("bluetooth")
        await f.waitForTopRow("Bluetooth")
        f.pressEnter()
        #expect(await f.waitForTimingLine("open_url x-apple.systempreferences", after: beforePane))

        // 2. Processes scope matches injected port.
        try f.core.setProcesses([
            ProcessRecord(
                pid: 42424, startUs: 1_000_000, footprintBytes: 64 * 1024 * 1024,
                name: "test-server", ports: [45678])
        ])
        f.show()
        f.session.enter(.processes)
        f.type("45678")
        await f.waitForTopRow("test-server")
        f.pressEscape()
        f.pressEscape()

        // 3. Audio scope marks current output device.
        try f.core.setAudioDevices([
            AudioDeviceRecord(
                uid: "dev-1", name: "Studio Speakers", directions: .output, transport: .builtIn,
                flags: .defaultOutput),
            AudioDeviceRecord(uid: "dev-2", name: "Headphones", directions: .output, transport: .bluetooth),
        ])
        f.session.enter(.audioOutput)
        let audioRows = await f.waitForRows { $0.contains { $0.title == "Studio Speakers" } }
        #expect(audioRows.first { $0.title == "Studio Speakers" }?.accessory.contains("Current") == true)
        f.pressEscape()

        // 4. Timers, Pomodoro, and Keep Awake state transitions.
        let beforeNotify = f.timingLines().count
        f.type("timer 25m")
        await f.waitForTopRow("Start Timer for 25 min")
        f.pressEnter()
        #expect(await f.waitForTimingPrefix("notify schedule ", after: beforeNotify) != nil)

        f.show()
        f.type("pomodoro")
        await f.waitForTopRow("Start Pomodoro")
        f.pressEnter()

        f.show()
        f.type("pomodoro")
        await f.waitForTopRow("Pause Pomodoro")
        f.pressEscape()

        let beforeKeep = f.timingLines().count
        f.type("keep awake 1h")
        await f.waitForTopRow("Keep Awake for 1 h")
        f.pressEnter()
        #expect(await f.waitForTimingPrefix("keep_awake on timeout_s=3600", after: beforeKeep) != nil)

        f.show()
        f.type("stop keeping awake")
        await f.waitForTopRow("Stop Keeping Awake")
        f.pressEnter()

        f.show()
        f.type("stop pomodoro")
        await f.waitForTopRow("Stop Pomodoro")
        f.pressEnter()
    }

    @Test("Selected text transforms, deep links, open windows, menu items, terminals, and Store work end-to-end")
    func selectionLinksWindowsMenusAndStore() async throws {
        let f = try HeadlessAppFixture("sel-links-store")
        defer { f.tearDown() }
        try await f.waitReady()

        // 1. Selected Text scope transforms: snake_case and Format JSON.
        try f.core.setTextInput("hello world", source: .selection, flags: [])
        f.show()
        f.session.enter(.text)
        f.type("snake")
        await f.waitForTopRow("snake_case")
        f.pressEnter()
        let snakePasted = await eventually(2) {
            f.pasteboard.writes.contains { $0.text == "hello_world" }
        }
        #expect(snakePasted)

        try f.core.setTextInput(#"{"a":1,"b":[true]}"#, source: .selection, flags: [])
        f.show()
        f.session.enter(.text)
        f.type("format json")
        await f.waitForTopRow("Format JSON")
        f.pressEnter()
        let expectedJSON = "{\n  \"a\": 1,\n  \"b\": [\n    true\n  ]\n}"
        let jsonPasted = await eventually(2) {
            f.pasteboard.writes.contains { $0.text == expectedJSON }
        }
        #expect(jsonPasted)
        try f.core.clearTextInput()

        // 2. Deep links through real Core parser: item link + search link.
        let beforeLock = f.timingLines().count
        f.delegate.application(NSApplication.shared, open: [URL(string: "flash://item/commands%3Asystem.lock")!])
        #expect(f.controller.isShown)
        #expect(f.session.isLinkBlock)
        #expect(f.session.selectedRow?.title == "Lock Screen")
        f.pressEnter()
        #expect(await f.waitForTimingLine("system lock", after: beforeLock))

        f.delegate.application(NSApplication.shared, open: [URL(string: "flash://search?text=budget&scope=files")!])
        #expect(f.session.scope == .files)
        #expect(f.controller.content.field.stringValue == "budget")
        #expect(f.session.isUnselected)
        f.pressEnter()
        #expect(f.controller.isShown, "Enter while unselected is a no-op")
        f.pressEscape()
        f.pressEscape()
        f.pressEscape()

        // 3. Switch Windows & Search Menu Items scopes via real Core snapshots.
        try f.core.setOpenWindows([
            OpenWindowRecord(
                token: "w1", title: "flash-sw-first.txt", appName: "TextEdit", iconKey: "com.apple.TextEdit"),
            OpenWindowRecord(
                token: "w2", title: "flash-sw-second.txt", appName: "TextEdit", iconKey: "com.apple.TextEdit"),
        ])
        f.show()
        f.session.enter(.openWindows)
        f.type("sw-first")
        await f.waitForTopRow("flash-sw-first.txt")
        f.pressEscape()
        f.pressEscape()

        try f.core.setMenuItems(
            iconKey: "com.apple.TextEdit",
            [
                MenuItemRecord(token: "m0", title: "Edit", flags: .submenu),
                MenuItemRecord(token: "m1", title: "Select All", shortcut: "⌘A", parent: 0),
            ])
        f.session.enter(.menuItems)
        f.type("select all")
        let menuRows = await f.waitForRows { $0.first?.title == "Select All" }
        #expect(menuRows.first?.subtitle == "Edit")
        #expect(menuRows.first?.accessory == "⌘A")
        f.pressEscape()
        f.pressEscape()

        // 4. Terminals route records terminal_open (register Terminal.app in Core first).
        try f.core.appsChanged(
            added: [
                AppRecord(
                    stableID: "com.apple.Terminal", name: "Terminal",
                    launch: "/System/Applications/Utilities/Terminal.app")
            ],
            removed: [])
        let beforeTerm = f.timingLines().count
        f.type("new terminal tab")
        await f.waitForTopRow("New Terminal Tab")
        f.pressEnter()
        #expect(await f.waitForTimingPrefix("terminal_open kind=tab", after: beforeTerm) != nil)

        // 5. Store marketplace scope opens from root and exits back cleanly.
        f.show()
        f.type("store")
        await f.waitForTopRow("Store")
        f.pressEnter()
        #expect(f.session.scope == .store)
        f.pressEscape()
        #expect(f.session.scope == .root)
        f.pressEscape()
    }

    @Test("Retired built-in Translate, Define Word, and Speed Test never appear in root or fallbacks")
    func retiredBuiltinsAreAbsent() async throws {
        let f = try HeadlessAppFixture("retired-builtins")
        defer { f.tearDown() }
        try await f.waitReady()

        f.show()
        f.type("hello world")
        let rows = await f.waitForRows { $0.contains { $0.title == "Search Files" } }
        #expect(!rows.contains { $0.title == "Translate" || $0.title == "Define Word" })

        f.type("speed test")
        let speedRows = await f.waitForRows { $0.contains { $0.title == "Search Files" } }
        #expect(!speedRows.contains { $0.title == "Speed Test" })
    }

    @Test(
        "Multi-command plugin inherits top-level keyword, opens without missing-plugin error, and renders Dashboard layout"
    )
    func multiCommandPluginEndToEnd() async throws {
        let f = try HeadlessAppFixture("multi-cmd-e2e")
        defer { f.tearDown() }
        try await f.waitReady()

        // Create a real multi-command plugin on disk with top-level keyword "palette".
        let pluginDir = f.scratch.url.appending(path: "color-palette", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: pluginDir, withIntermediateDirectories: true)
        let manifest = """
            {
              "id": "flash/color-palette",
              "name": "Color Palette Studio",
              "version": "1.0.0",
              "description": "Color scale and contrast studio",
              "author": "Flash",
              "api": "1.0",
              "keyword": "palette",
              "runtime": "node",
              "main": "main.mts",
              "commands": [
                {
                  "id": "palette-scale",
                  "title": "Color Scale Studio",
                  "subtitle": "Generate tonal color scales",
                  "mode": "view"
                }
              ]
            }
            """
        try manifest.write(to: pluginDir.appending(path: "plugin.json"), atomically: true, encoding: .utf8)
        try "export default {};\n".write(to: pluginDir.appending(path: "main.mts"), atomically: true, encoding: .utf8)

        try f.core.installPlugin(folder: pluginDir)
        let installed = await eventually(3) {
            f.controller.plugins.contains { $0.id == "flash/color-palette" }
        }
        #expect(installed)

        // Root search with inherited top-level keyword + argument opens `<pluginId>#<cmdId>` scope.
        f.show()
        f.type("palette #635845")
        await f.waitForTopRow("Color Scale Studio")
        f.pressEnter()

        let entered = await eventually(2) {
            f.session.scope == .plugin("flash/color-palette#palette-scale")
        }
        #expect(entered)
        #expect(f.session.pluginStatus == nil)
        #expect(!f.session.rowsCovered)
        #expect(f.controller.content.field.placeholderAttributedString?.string == "Search Color Palette Studio")
        #expect(f.controller.content.field.stringValue == "#635845")

        // Feed a real Dashboard + Hero + Metric + Sparkline query reply and verify Core blockLayout + rows!
        let dashboardJSON = """
            {
              "layout": { "kind": "dashboard", "columns": 3 },
              "hero": "lum",
              "rows": [
                {
                  "id": "lum",
                  "title": "Luminance",
                  "subtitle": "Warm Taupe",
                  "metric": { "value": "11.4%", "progress": 0.45, "tone": "accent", "series": [10, 20, 35, 50, 75] }
                }
              ]
            }
            """
        let realCore = try #require(f.core as? Core)
        try realCore.testPluginFeed(plugin: "flash/color-palette#palette-scale", kind: "query", json: dashboardJSON)
        let delivered = await eventually(2) {
            guard let block = f.session.block, block.count == 1 else { return false }
            guard let (info, records) = try? f.core.blockLayout(queryNo: block.queryNo, blockNo: block.blockNo) else {
                return false
            }
            return info.kind == .dashboard && !records.isEmpty
        }
        #expect(delivered)

        // Follow-up action carrying base plugin id still applies to active `<pluginId>#<cmdId>` scope.
        f.controller.performPluginAction(.setQuery("#224466"), from: "flash/color-palette")
        #expect(f.controller.content.field.stringValue == "#224466")
    }
}
