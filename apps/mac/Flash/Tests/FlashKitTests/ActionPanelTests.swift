import AppKit
import Carbon.HIToolbox
import FlashCore
import Testing

@testable import FlashKit

private let safari = ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind)
private let lock = ResultRow(title: "Lock Screen", iconKey: "system.lock", kind: ResultRow.commandKind)
private let mail = ResultRow(title: "Mail", iconKey: "com.apple.mail", kind: ResultRow.appKind)

private struct PinnedRows {
    var rows: [ResultRow] = [safari, lock, mail]
    var keys: [String] = ["apps:com.apple.Safari", "commands:system.lock", "apps:com.apple.mail"]
    var pins: [String] = ["apps:com.apple.Safari", "commands:system.lock"]
    var pinned: Int = 2
    var suggested: Int = 1
    var lists: [String: [RowAction]] = [
        "apps:com.apple.Safari": Scripted.appPinned, "commands:system.lock": Scripted.commandPinned,
        "apps:com.apple.mail": Scripted.appSuggested,
    ]
}

/// An empty window with Safari and Lock Screen pinned and Mail suggested, each with the list the
/// core gives that row there.
@MainActor
private func pinnedFixture(_ config: PinnedRows = PinnedRows()) -> ControllerFixture {
    let fixture = ControllerFixture()
    fixture.core.state.withLock {
        $0.homeRows = config.rows
        $0.homeSections = HomeSections(flashRows: 0, pinned: config.pinned, suggested: config.suggested)
        $0.itemKeys = config.keys
        $0.pins = config.pins
        $0.rowActions = config.lists
    }
    fixture.controller.core = fixture.core
    fixture.controller.show()
    return fixture
}

private func kinds(_ items: [PanelActionItem]) -> [RowActionKind] { items.map(\.action.kind) }

private func items(_ list: [RowAction]) -> [PanelActionItem] { list.map { PanelActionItem($0) } }

/// The keys and modifiers AppKit hands the panel for a core shortcut.
private func event(for shortcut: Shortcut) -> (String, NSEvent.ModifierFlags) {
    var flags: NSEvent.ModifierFlags = []
    if shortcut.hasPrimary { flags.insert(.command) }
    if shortcut.hasShift { flags.insert(.shift) }
    if shortcut.hasAlt { flags.insert(.option) }
    switch shortcut.key {
    case .enter: return ("\r", flags)
    case .backspace: return ("\u{7F}", flags)
    case .arrowUp: return ("\u{F700}", flags)
    case .arrowDown: return ("\u{F701}", flags)
    case .arrowLeft: return ("\u{F702}", flags)
    case .arrowRight: return ("\u{F703}", flags)
    case .bracketLeft: return ("[", flags)
    case .bracketRight: return ("]", flags)
    case .tab: return ("\t", flags)
    case .space: return (" ", flags)
    case .letter(let letter): return (String(letter).lowercased(), flags)
    case .digit(let digit): return ("\(digit)", flags)
    case .function(let n):
        let scalar = UnicodeScalar(Int(NSF1FunctionKey) + Int(n) - 1)!
        return (String(scalar), flags)
    }
}

/// Test-only aliases for common row shortcuts, exercising the unified `.rowShortcut` path.
extension PanelCommand {
    static let pin = PanelCommand.rowShortcut(Shortcut(.letter("P"), hasPrimary: true, hasShift: true))
    static let hideSuggestion = PanelCommand.rowShortcut(Shortcut(.letter("H"), hasPrimary: true, hasShift: true))
    static let moveUp = PanelCommand.rowShortcut(Shortcut(.arrowUp, hasPrimary: true, hasAlt: true))
    static let moveDown = PanelCommand.rowShortcut(Shortcut(.arrowDown, hasPrimary: true, hasAlt: true))
    static let copyName = PanelCommand.rowShortcut(Shortcut(.letter("C"), hasPrimary: true, hasShift: true))
    static let deleteItem = PanelCommand.rowShortcut(Shortcut(.backspace, hasPrimary: true))
    static let quickLook = PanelCommand.rowShortcut(Shortcut(.letter("Y"), hasPrimary: true))
}

/// The panel command that runs an entry of `kind` picked with `pick`; nil for Enter itself, which
/// the field answers.
private func command(for action: RowAction) -> PanelCommand? {
    if action.kind == .activate {
        return action.pick == .alternate ? .alternate : nil
    }
    return action.shortcut.map(PanelCommand.rowShortcut)
}

@MainActor
@Suite struct ActionPanelTests {
    @Test func listShowsTheCoreActions() {
        let fixture = pinnedFixture()
        fixture.session.moveSelection(by: 2)
        fixture.controller.panel.perform(.actions)
        let list = fixture.controller.content.actionList
        #expect(
            list.shown.map(\.name) == [
                "Open Application", "Show in Finder", "Pin", "Remove from Suggestions", "Add Alias…", "Set Hotkey…",
                "Copy Name",
            ])
        #expect(list.shown.map(\.shortcut) == ["↵", "⌘↵", "⌘⇧P", "⌘⇧H", "", "", "⌘⇧C"])
        #expect(kinds(list.shown) == Scripted.appSuggested.map(\.kind))
        // A list the core sends is shown as sent: the app keeps no table of its own.
        fixture.controller.closeActions()
        fixture.core.state.withLock { $0.rowActions["apps:com.apple.mail"] = Scripted.whatsNewAtTop }
        fixture.controller.panel.perform(.actions)
        #expect(list.shown.map(\.name) == ["Show Release Notes", "Dismiss"])
        #expect(list.shown.map(\.shortcut) == ["↵", ""])
    }

    @Test func shortcutTextRendersTodaysStrings() {
        let cases: [(Shortcut?, String)] = [
            (Shortcut(.letter("P"), hasPrimary: true, hasShift: true), "⌘⇧P"),
            (Shortcut(.letter("H"), hasPrimary: true, hasShift: true), "⌘⇧H"),
            (Shortcut(.letter("C"), hasPrimary: true, hasShift: true), "⌘⇧C"),
            (Shortcut(.arrowUp, hasPrimary: true, hasAlt: true), "⌘⌥↑"),
            (Shortcut(.arrowDown, hasPrimary: true, hasAlt: true), "⌘⌥↓"),
            (Shortcut(.enter, hasPrimary: true), "⌘↵"), (Shortcut(.backspace, hasPrimary: true), "⌘⌫"),
            (Shortcut(.enter), "↵"), (Shortcut(.letter("p"), hasPrimary: true, hasShift: true, hasAlt: true), "⌘⇧⌥P"),
            (nil, ""),
        ]
        for (shortcut, text) in cases {
            #expect(ShortcutText.render(shortcut) == text)
        }
    }

    @Test func filterNarrowsCaseAndAccentInsensitive() {
        let all = items(Scripted.appPinned)
        #expect(kinds(filterActions(all, query: "MOVE")) == [.moveUp, .moveDown])
        #expect(filterActions(all, query: "fînder").map(\.name) == ["Show in Finder"])
        #expect(filterActions(all, query: "  ").count == all.count)
        #expect(filterActions(all, query: "zzz").isEmpty)
        let list = ActionListView(announcer: nil)
        list.show(all)
        list.field.stringValue = "pin"
        list.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: list.field))
        #expect(kinds(list.shown) == [.unpin])
        #expect(list.selection == 0)
        // The front app's name is part of the name the filter matches.
        let clip = Scripted.clip.map { PanelActionItem($0, frontApp: "TextEdit") }
        #expect(filterActions(clip, query: "textedit").map(\.name) == ["Paste to TextEdit"])
    }

    @Test func escapeClosesActionsNotLauncher() {
        let fixture = pinnedFixture()
        fixture.controller.panel.perform(.actions)
        #expect(fixture.controller.actionsAreOpen)
        let list = fixture.controller.content.actionList
        _ = list.control(list.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(!fixture.controller.actionsAreOpen)
        #expect(fixture.controller.isShown)
        // ⌘K toggles it too.
        fixture.controller.panel.perform(.actions)
        fixture.controller.panel.perform(.actions)
        #expect(!fixture.controller.actionsAreOpen)
    }

    @Test func enterRunsTheSelectedAction() {
        let fixture = pinnedFixture()
        fixture.controller.panel.perform(.actions)
        let list = fixture.controller.content.actionList
        list.moveSelection(by: 2)
        #expect(list.shown[list.selection].action.kind == .unpin)
        _ = list.control(list.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(fixture.core.calls.contains("removePin"))
        #expect(!fixture.controller.actionsAreOpen)
        #expect(fixture.controller.isShown, "a pin change keeps the launcher")
        // An activation entry activates the row with its pick: Run on Lock Screen.
        fixture.session.moveSelection(by: 1)
        fixture.controller.panel.perform(.actions)
        #expect(list.shown[list.selection].name == "Run Command")
        _ = list.control(list.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertNewline(_:)))
        #expect(fixture.core.state.withLock { $0.picks } == [.primary])
    }

    @Test func shortcutsWorkWithoutOpening() {
        let fixture = pinnedFixture()
        let panel = fixture.controller.panel
        // Safari, pinned: ⌘⇧P unpins.
        panel.perform(.pin)
        #expect(fixture.core.calls.filter { $0 == "removePin" }.count == 1)
        // Mail, suggested: ⌘⇧P pins at the end, ⌘⇧H hides.
        fixture.session.moveSelection(by: 2)
        panel.perform(.pin)
        #expect(fixture.core.state.withLock { $0.pinCalls.last?.0 } == "apps:com.apple.mail")
        #expect(fixture.core.state.withLock { $0.pinCalls.last?.1 } == .max)
        panel.perform(.hideSuggestion)
        #expect(fixture.core.state.withLock { $0.hidden } == ["apps:com.apple.mail"])
        // Lock Screen, the second pin: ⌘⌥↑ moves it to the top.
        fixture.core.state.withLock {
            $0.pins = ["apps:com.apple.Safari", "commands:system.lock"]
            $0.pinCalls = []
        }
        fixture.session.moveSelection(by: -1)
        panel.perform(.moveUp)
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.0) } == ["commands:system.lock"])
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.1) } == [0])
        #expect(!fixture.controller.actionsAreOpen)
        // ⌘⇧C runs only what the row's list names: a command lists neither Copy Name nor Copy Path.
        var copied: [String] = []
        fixture.controller.onCopy = { copied.append($0) }
        panel.perform(.copyName)
        #expect(copied == [])
    }

    // A second ⌘⇧P on the same row reads the list again, so it unpins what the first one pinned.
    @Test func pinShortcutTogglesOnTheSameBlock() {
        let fixture = pinnedFixture()
        fixture.session.moveSelection(by: 2)
        fixture.controller.panel.perform(.pin)
        #expect(fixture.core.calls.filter { $0 == "setPin" }.count == 1)
        fixture.core.state.withLock { $0.rowActions["apps:com.apple.mail"] = Scripted.appPinned }
        fixture.controller.panel.perform(.pin)
        #expect(fixture.core.calls.filter { $0 == "removePin" }.count == 1)
    }

    @Test func pinShortcutDoesNothingOnARowTheCoreCannotPin() {
        let fixture = pinnedFixture()
        var statuses: [String?] = []
        fixture.controller.onActionStatus = { statuses.append($0) }
        fixture.controller.content.field.stringValue = "notes"
        fixture.textChanged()
        fixture.core.state.withLock {
            $0.itemKeys = ["files:/tmp/notes.txt", "snippets:1"]
            $0.rowActions = ["files:/tmp/notes.txt": Scripted.file, "snippets:1": Scripted.snippet]
        }
        fixture.session.deliver(
            FakeBlock(
                queryNo: fixture.session.latestQueryNo,
                rows: [
                    ResultRow(title: "notes.txt", kind: ResultRow.fileKind),
                    ResultRow(title: "sig", kind: ResultRow.snippetKind),
                ]))
        fixture.controller.panel.perform(.pin)
        fixture.session.moveSelection(by: 1)
        fixture.controller.panel.perform(.pin)
        #expect(fixture.core.state.withLock { $0.pinCalls }.isEmpty, "a file or snippet row is never sent to the core")
        #expect(statuses.isEmpty, "and no pin-cap text appears")
    }

    @Test func removeFromSuggestionsOnlyOnSuggestedRows() {
        let fixture = pinnedFixture()
        // Safari is pinned: ⌘⇧H does nothing.
        fixture.controller.panel.perform(.hideSuggestion)
        #expect(!fixture.core.calls.contains("hideSuggestion"))
        // A search row is not a suggestion either.
        fixture.controller.content.field.stringValue = "mail"
        fixture.textChanged()
        fixture.core.state.withLock {
            $0.itemKeys = ["apps:com.apple.mail"]
            $0.rowActions["apps:com.apple.mail"] = Scripted.appSearch
        }
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, rows: [mail]))
        fixture.controller.panel.perform(.hideSuggestion)
        #expect(!fixture.core.calls.contains("hideSuggestion"))
    }

    /// After the first key the empty window's rows and headers stay on screen until that query's
    /// block arrives; the keys act on those rows, the ones the user sees, as Pin already does.
    @Test func hideAndMoveBeforeTheFirstBlockActOnTheShownEmptyWindow() {
        let fixture = pinnedFixture()
        let panel = fixture.controller.panel
        fixture.controller.content.field.stringValue = "m"
        fixture.textChanged()
        #expect(fixture.session.holdsHome && !fixture.session.showsHome, "the first key's block is still on its way")
        fixture.session.moveSelection(by: 2)
        panel.perform(.hideSuggestion)
        #expect(fixture.core.state.withLock { $0.hidden } == ["apps:com.apple.mail"])
        fixture.session.moveSelection(by: -1)
        panel.perform(.moveUp)
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.0) } == ["commands:system.lock"])
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.1) } == [0])
        // Once the block is in, its rows are search rows: neither key has a section to act in.
        fixture.core.state.withLock {
            $0.itemKeys = ["apps:com.apple.mail"]
            $0.rowActions["apps:com.apple.mail"] = Scripted.appSearch
            $0.pinCalls = []
        }
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, rows: [mail]))
        panel.perform(.hideSuggestion)
        panel.perform(.moveUp)
        #expect(fixture.core.state.withLock { $0.hidden } == ["apps:com.apple.mail"])
        #expect(fixture.core.state.withLock { $0.pinCalls }.isEmpty)
    }

    @Test func aliasAndHotkeyActionsOpenSettingsOnTheItem() {
        let fixture = pinnedFixture()
        var targets: [SettingsTarget] = []
        fixture.controller.onOpenSettings = { targets.append($0) }
        fixture.controller.runAction(Scripted.alias)
        #expect(targets == [.commands(itemKey: "apps:com.apple.Safari")])
        #expect(!fixture.controller.isShown, "the launcher hides for the settings window")
        fixture.controller.show()
        fixture.session.moveSelection(by: 1)
        fixture.controller.runAction(Scripted.hotkey)
        #expect(targets.last == .commands(itemKey: "commands:system.lock"))
        // Edit… on a quicklink opens its page.
        let quick = pinnedFixture(
            PinnedRows(
                rows: [ResultRow(title: "Docs", iconKey: "quicklinks:3", kind: ResultRow.quicklinkKind)],
                keys: ["quicklinks:3"], pins: ["quicklinks:3"], pinned: 1, suggested: 0,
                lists: ["quicklinks:3": Scripted.quicklinkPinned]))
        var edits: [SettingsTarget] = []
        quick.controller.onOpenSettings = { edits.append($0) }
        quick.controller.panel.perform(.actions)
        let list = quick.controller.content.actionList
        list.moveSelection(by: 2)
        #expect(list.shown[list.selection].name == "Edit…")
        list.runSelected()
        #expect(edits == [.quicklinks(itemKey: "quicklinks:3")])
        // ⌘, opens the General page.
        quick.controller.show()
        quick.controller.panel.perform(.settings)
        #expect(edits.last == .general)
    }

    @Test func actionKeysNeverCollideWithEditKeys() throws {
        let edit: [(String, NSEvent.ModifierFlags, PanelCommand)] = [
            ("x", .command, .cut), ("c", .command, .copy), ("v", .command, .paste), ("a", .command, .selectAll),
            ("z", .command, .undo), ("z", [.command, .shift], .redo), ("w", .command, .hide), ("h", .command, .hide),
            ("q", .command, .ignore),
        ]
        for (key, flags, command) in edit {
            #expect(PanelCommand.forKey(characters: key, modifiers: flags) == command, "\(key)")
        }
    }

    // Every shortcut the real core lists, over a sweep of row kinds and places, is a key the panel
    // answers with the command that runs that entry, and none takes an edit key.
    @Test func everyCoreShortcutIsAnsweredByThePanel() async throws {
        let lists = try await realCoreLists("actions-sweep")
        #expect(lists.count >= 10)
        let taken: Set<String> = ["⌘X", "⌘C", "⌘V", "⌘A", "⌘Z", "⌘⇧Z", "⌘W", "⌘H", "⌘Q", "⌘K", "⌘,"]
        for (name, list) in lists {
            for action in list {
                let rendered = ShortcutText.render(action.shortcut)
                #expect(!taken.contains(rendered), "\(name): \(rendered)")
                guard let shortcut = action.shortcut, let want = command(for: action) else { continue }
                let (characters, flags) = event(for: shortcut)
                #expect(PanelCommand.forKey(characters: characters, modifiers: flags) == want, "\(name): \(rendered)")
            }
        }
    }

    @Test func moveUpSkipsMissingNeighbours() {
        // The middle pin's app is not installed, so the empty window shows only Safari and Mail.
        let fixture = pinnedFixture(
            PinnedRows(
                rows: [safari, mail], keys: ["apps:com.apple.Safari", "apps:com.apple.mail"],
                pins: ["apps:com.apple.Safari", "apps:com.example.Gone", "apps:com.apple.mail"], pinned: 2,
                suggested: 0,
                lists: ["apps:com.apple.Safari": Scripted.appPinned, "apps:com.apple.mail": Scripted.appPinned]))
        fixture.session.moveSelection(by: 1)
        fixture.controller.runAction(Scripted.moves[0])
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.0) } == ["apps:com.apple.mail"])
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.1) } == [0], "past the missing pin to the top")
        fixture.core.state.withLock {
            $0.pins = ["apps:com.apple.Safari", "apps:com.example.Gone", "apps:com.apple.mail"]
            $0.pinCalls = []
        }
        fixture.session.moveSelection(by: -1)
        fixture.controller.panel.perform(.moveDown)
        // Without Safari the list is [Gone, Mail]; one past Mail is index 2.
        #expect(fixture.core.state.withLock { $0.pinCalls.map(\.1) } == [2])
    }

    @Test func moveAtTheEdgeDoesNothing() {
        let fixture = pinnedFixture()
        fixture.controller.runAction(Scripted.moves[0])
        fixture.session.moveSelection(by: 1)
        fixture.controller.runAction(Scripted.moves[1])
        #expect(fixture.core.state.withLock { $0.pinCalls.isEmpty })
        // A suggested row has no place among the pins.
        fixture.session.moveSelection(by: 1)
        fixture.controller.runAction(Scripted.moves[0])
        fixture.controller.panel.perform(.moveUp)
        #expect(fixture.core.state.withLock { $0.pinCalls.isEmpty })
    }

    @Test func pinErrorsShowTheirTextInTheStatusLine() {
        let fixture = pinnedFixture()
        var lines: [String?] = []
        fixture.controller.onActionStatus = { lines.append($0) }
        fixture.session.moveSelection(by: 2)
        fixture.core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "pins: at most 20")
        }
        fixture.controller.panel.perform(.pin)
        #expect(lines.last == "You can pin up to 20 items. Unpin one first.")
        fixture.controller.panel.perform(.pin)
        #expect(lines.last == .some(nil), "a success clears it")
    }

    @Test func voiceOverLabelsAndAnnouncements() throws {
        let announcer = RecordingAnnouncer()
        let list = ActionListView(announcer: announcer)
        #expect(list.accessibilityLabel() == "Actions")
        #expect(list.accessibilityIdentifier() == "flash.actions")
        #expect(list.table.accessibilityIdentifier() == "flash.actions.table")
        list.show(items(Scripted.appSearch))
        list.moveSelection(by: 1)
        list.moveSelection(by: 2)
        #expect(announcer.spoken == ["Show in Finder, ⌘↵", "Add Alias…"])
        // Section headers are named as sections and never selected; the hint reads its text.
        let fixture = pinnedFixture()
        let header = try #require(
            fixture.controller.tableView(fixture.controller.content.table, viewFor: nil, row: 0)
                as? SectionHeaderCellView)
        #expect(header.accessibilityLabel() == "Pinned, section")
        let cold = ControllerFixture()
        cold.controller.show()
        let hint = try #require(
            cold.controller.tableView(cold.controller.content.table, viewFor: nil, row: 1) as? HintCellView)
        #expect(hint.label.accessibilityLabel() == hint.label.stringValue)
        // The recorder speaks its state, never the combo.
        let monitor = FakeKeyMonitor()
        let recorder = ShortcutRecorder(center: nil, monitor: monitor, symbolic: { [] }, announcer: announcer)
        recorder.start { _ in }
        recorder.cancel()
        recorder.start { _ in }
        monitor.press(0x28, [.command, .option])
        #expect(
            announcer.spoken.suffix(4) == [
                "Recording shortcut", "Recording cancelled", "Recording shortcut", "Shortcut set",
            ])
    }
}

@MainActor
@Suite struct CommandHotKeyTests {
    private func commands(_ registrar: FakeRegistrar, fired: @escaping @MainActor (String) -> Void = { _ in })
        -> CommandHotKeys
    {
        CommandHotKeys(registrar: registrar, log: RecordingLogSink(), onFired: fired)
    }

    @Test func registrarGivesEachRegistrationItsOwnID() throws {
        // The real registrar on two combos no app uses: ⌃⌥⇧⌘F18 and ⌃⌥⇧⌘F19.
        let registrar = CarbonRegistrar()
        defer { registrar.removeHandler() }
        let mods = try Combo(parsing: "ctrl+alt+shift+cmd+F18").carbonModifiers
        let first = registrar.register(keyCode: 79, modifiers: mods, options: 0)
        let second = registrar.register(keyCode: 80, modifiers: mods, options: 0)
        let a = try #require(first.token)
        let b = try #require(second.token)
        #expect(a.id != b.id)
        #expect(a.id > 0 && b.id > a.id, "ids count up and are never reused")
        #expect(registrar.unregister(a) == noErr)
        #expect(registrar.unregister(b) == noErr)
        let third = registrar.register(keyCode: 79, modifiers: mods, options: 0)
        let c = try #require(third.token)
        #expect(c.id > b.id)
        _ = registrar.unregister(c)
    }

    @Test func handlerDispatchesByID() throws {
        let registrar = FakeRegistrar()
        var launcher = 0
        let center = HotKeyCenter(
            registrar: registrar, option: .exclusive, log: RecordingLogSink(), notificationCenter: NotificationCenter()
        ) { _ in
            launcher += 1
        }
        var fired: [String] = []
        let hotkeys = commands(registrar) { fired.append($0) }
        center.commands = hotkeys
        center.apply(try Combo(parsing: "alt+Space"))
        hotkeys.apply([
            ("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver"),
            ("ctrl+alt+shift+cmd+F16", "commands:system.sleep_displays"),
        ])
        let ids = registrar.liveIDs()
        #expect(ids.count == 3)
        registrar.fire(id: ids[2])
        registrar.fire(id: ids[0])
        registrar.fire(id: ids[1])
        #expect(launcher == 1)
        #expect(fired.count == 2)
        #expect(Set(fired) == ["ctrl+alt+shift+cmd+F17", "ctrl+alt+shift+cmd+F16"])
    }

    @Test func commandHotkeysRegisterExclusivelyFromTheList() {
        let registrar = FakeRegistrar()
        let hotkeys = commands(registrar)
        hotkeys.apply([
            ("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver"), ("alt+KeyT", "apps:com.apple.Terminal"),
        ])
        #expect(registrar.registrations.count == 2)
        #expect(registrar.registrations.allSatisfy { $0.options == UInt32(kEventHotKeyExclusive) })
        #expect(Set(registrar.registrations.map(\.keyCode)) == [64, 17])
        #expect(hotkeys.registered.count == 2)
        #expect(hotkeys.problems.isEmpty)
    }

    @Test func commandHotkeysReRegisterOnCommandsChangeAsADiff() {
        let registrar = FakeRegistrar()
        let hotkeys = commands(registrar)
        hotkeys.apply([("alt+KeyT", "apps:a"), ("alt+KeyU", "apps:b")])
        let before = registrar.calls.count
        hotkeys.apply([("alt+KeyT", "apps:a"), ("alt+KeyY", "apps:c")])
        let change = Array(registrar.calls.dropFirst(before))
        #expect(change.filter { !$0.isRegistration }.map(\.keyCode) == [32], "only alt+KeyU goes")
        #expect(change.filter(\.isRegistration).map(\.keyCode) == [16], "only alt+KeyY comes")
        // The same combo on another item counts as a change.
        let again = registrar.calls.count
        hotkeys.apply([("alt+KeyT", "apps:z"), ("alt+KeyY", "apps:c")])
        #expect(registrar.calls.dropFirst(again).map(\.isRegistration) == [false, true])
    }

    @Test func firedHotkeyRunsTheExecutor() async throws {
        let harness = DelegateHarness(scratch: Scratch("hotkey-fired"))
        harness.core.state.withLock {
            $0.hotkeyList = [("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver")]
            $0.firedAnswers = [.success(.copyText("42"))]
        }
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        controller.show()
        let id = try #require(registrar(harness).last)
        harness.registrar.fire(id: id)
        #expect(harness.core.calls.contains("hotkeyFired"))
        #expect(harness.pasteboard.copies == ["42"])
        #expect(!controller.isShown, "the panel hides first")
        delegate.shutdown()
    }

    @Test func hotkeyLaunchWhileHiddenRebuildsTheEmptyWindow() throws {
        let harness = DelegateHarness(scratch: Scratch("hotkey-hidden"))
        harness.core.state.withLock {
            $0.hotkeyList = [("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver")]
            $0.firedAnswers = [.success(.copyText("42"))]
        }
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        harness.scheduler.advance(by: .zero)
        #expect(!controller.isShown)
        let before = harness.core.homeCalls
        let id = try #require(registrar(harness).last)
        harness.registrar.fire(id: id)
        harness.scheduler.advance(by: .zero)
        // The launch was recorded as a use, so Suggested may have changed under the hidden panel.
        #expect(harness.core.homeCalls == before + 1, "the next show lists the launched item")
        delegate.shutdown()
    }

    private func registrar(_ harness: DelegateHarness) -> [UInt32] { harness.registrar.liveIDs() }

    @Test func goneItemShowsTheStatus() throws {
        let harness = DelegateHarness(scratch: Scratch("hotkey-gone"))
        harness.core.state.withLock {
            $0.hotkeyList = [("ctrl+alt+shift+cmd+F17", "apps:com.example.Gone")]
            $0.firedAnswers = [.failure(FlashError(kind: .notFound, message: "gone")), .success(.copyText("x"))]
        }
        let delegate = harness.start()
        let id = try #require(harness.registrar.liveIDs().last)
        harness.registrar.fire(id: id)
        #expect(delegate.model.statusLine == "That shortcut's item is gone")
        harness.registrar.fire(id: id)
        #expect(delegate.model.statusLine == nil, "the next successful run clears it")
        delegate.shutdown()
    }

    @Test func existsErrorMarksTheRowAndCountsInMenu() throws {
        let harness = DelegateHarness(scratch: Scratch("hotkey-exists"))
        harness.core.state.withLock {
            $0.hotkeyList = [
                ("alt+KeyT", "apps:com.apple.Terminal"), ("ctrl+alt+shift+cmd+F24", "commands:system.lock"),
            ]
        }
        // The launcher registers first, then Terminal's hotkey is held by another app.
        harness.registrar.scripted = [noErr, OSStatus(eventHotKeyExistsErr)]
        let delegate = harness.start()
        let hotkeys = try #require(delegate.commandHotKeys)
        #expect(hotkeys.problems["apps:com.apple.Terminal"] == .usedByAnotherApp)
        #expect(hotkeys.problems["commands:system.lock"] == .notSupported, "F24 has no Mac key")
        #expect(delegate.model.statusLine == "2 shortcuts could not be registered")
        delegate.openSettings(.commands(itemKey: nil))
        let model = try #require(delegate.settingsModel)
        #expect(model.commandRows.first { $0.key == "apps:com.apple.Terminal" }?.problem == "Used by another app")
        #expect(model.commandRows.first { $0.key == "commands:system.lock" }?.problem == "not supported on Mac")
        #expect(harness.log.count { $0.contains("Terminal") || $0.contains("KeyT") } == 0)
        delegate.shutdown()
    }

    @Test func pauseAndResumeAllRestoreOnFailure() throws {
        let registrar = FakeRegistrar()
        let center = HotKeyCenter(
            registrar: registrar, option: .exclusive, log: RecordingLogSink(), notificationCenter: NotificationCenter()
        ) { _ in }
        let hotkeys = commands(registrar)
        center.commands = hotkeys
        let combo = try Combo(parsing: "alt+Space")
        center.apply(combo)
        hotkeys.apply([("alt+KeyT", "apps:a")])
        center.pauseAll()
        #expect(registrar.liveIDs().isEmpty, "nothing is registered while recording")
        #expect(center.isPaused && hotkeys.isPaused)
        // Another app took the launcher combo meanwhile.
        registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
        center.resumeAll()
        #expect(center.state == .taken(combo), "the failure has its message")
        #expect(hotkeys.registered.keys.sorted() == ["alt+KeyT"], "the others are back")
        #expect(!center.isPaused && !hotkeys.isPaused)
        // Once the other app lets go, a wake registers it again.
        center.reRegister()
        #expect(center.state == .registered(combo))
    }

    @Test func wakeReRegistersCommandHotkeys() throws {
        let harness = DelegateHarness(scratch: Scratch("hotkey-wake"))
        harness.core.state.withLock { $0.hotkeyList = [("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver")] }
        let delegate = harness.start()
        let before = harness.registrar.registrations.filter { $0.keyCode == 64 }.count
        harness.notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
        #expect(harness.registrar.registrations.filter { $0.keyCode == 64 }.count == before + 1)
        #expect(harness.registrar.unregistrations.contains { $0.keyCode == 64 })
        harness.notifications.post(name: NSWorkspace.sessionDidBecomeActiveNotification, object: nil)
        #expect(harness.registrar.registrations.filter { $0.keyCode == 64 }.count == before + 2)
        delegate.shutdown()
    }

    @Test func noReRegistrationWhilePaused() throws {
        let registrar = FakeRegistrar()
        let center = HotKeyCenter(
            registrar: registrar, option: .exclusive, log: RecordingLogSink(), notificationCenter: NotificationCenter()
        ) { _ in }
        let hotkeys = commands(registrar)
        center.commands = hotkeys
        center.apply(try Combo(parsing: "alt+Space"))
        hotkeys.apply([("alt+KeyT", "apps:a")])
        center.pauseAll()
        let paused = registrar.registrations.count
        hotkeys.apply([("alt+KeyY", "apps:b")])
        center.reRegister()
        hotkeys.reRegisterAll()
        center.apply(settingFragment: "\"ctrl+Space\"")
        #expect(registrar.registrations.count == paused, "a change while paused waits")
        center.resumeAll()
        let resumed = registrar.registrations.dropFirst(paused).map(\.keyCode)
        #expect(resumed.count == 2, "applied once on resume")
        #expect(hotkeys.registered.keys.sorted() == ["alt+KeyY"])
        #expect(center.registered == (try Combo(parsing: "ctrl+Space")))
    }
}
