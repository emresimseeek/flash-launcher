import AppKit
import Carbon.HIToolbox
import FlashCore
import ServiceManagement
import SwiftUI
import Synchronization
import Testing

@testable import FlashKit

/// A recorder over a fake key monitor and a hotkey center over a fake registrar.
@MainActor
final class RecorderFixture {
    let registrar = FakeRegistrar()
    let monitor = FakeKeyMonitor()
    let center: HotKeyCenter
    var symbolic: [SymbolicHotKey] = []
    private(set) var recorder: ShortcutRecorder!
    private(set) var outcomes: [RecorderOutcome] = []

    init() {
        center = HotKeyCenter(
            registrar: registrar, option: .exclusive, log: RecordingLogSink(), notificationCenter: NotificationCenter()
        ) { _ in }
        recorder = ShortcutRecorder(center: center, monitor: monitor, symbolic: { [unowned self] in self.symbolic })
    }

    func record() {
        recorder.start { [unowned self] in self.outcomes.append($0) }
    }
}

@MainActor
@Suite struct RecorderTests {
    @Test func keyCodeAndFlagsBecomeTheCanonicalCombo() {
        let all: NSEvent.ModifierFlags = [.command, .shift, .option, .control, .capsLock]
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_K), flags: all) == .success("ctrl+alt+shift+cmd+KeyK"))
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_Space), flags: .option) == .success("alt+Space"))
        #expect(
            RecorderCombo.combo(keyCode: UInt16(kVK_F17), flags: [.control, .option, .shift, .command])
                == .success("ctrl+alt+shift+cmd+F17"))
        #expect(
            RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_1), flags: [.command, .control]) == .success("ctrl+cmd+Digit1")
        )
        // Every canonical combo parses back to the same key and modifiers.
        if case .success(let text) = RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_K), flags: [.option, .command]) {
            let combo = try? Combo(parsing: text)
            #expect(combo?.key == .key(UInt32(kVK_ANSI_K)))
            #expect(combo?.carbonModifiers == UInt32(optionKey | cmdKey))
        }
    }

    @Test func comboWithoutModifierIsRefusedUnlessFKey() {
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_K), flags: []) == .failure(.needsModifier))
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_K), flags: .shift) == .failure(.needsModifier))
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_F5), flags: []) == .success("F5"))
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_F19), flags: .shift) == .success("shift+F19"))
        #expect(RecorderCombo.combo(keyCode: 0x7F, flags: .command) == .failure(.unsupportedKey))
        #expect(RecorderRefusal.needsModifier.text == "Add Control, Option or Command (only F1-F24 work alone)")
        #expect(RecorderRefusal.unsupportedKey.text == "This key is not supported")
    }

    @Test func reservedCombosAreRefused() {
        let reserved: [(Int, NSEvent.ModifierFlags)] = [
            (kVK_ANSI_C, .command), (kVK_ANSI_V, .command), (kVK_ANSI_X, .command), (kVK_ANSI_Z, .command),
            (kVK_ANSI_Z, [.command, .shift]), (kVK_ANSI_A, .command), (kVK_ANSI_Q, .command), (kVK_ANSI_W, .command),
            (kVK_ANSI_H, .command), (kVK_ANSI_Comma, .command), (kVK_ANSI_K, .command),
            (kVK_ANSI_Q, [.command, .control]), (kVK_Tab, .command), (kVK_Space, .command),
            (kVK_ANSI_1, .command), (kVK_ANSI_2, .command), (kVK_ANSI_3, .command), (kVK_ANSI_4, .command),
            (kVK_ANSI_5, .command), (kVK_ANSI_6, .command), (kVK_ANSI_7, .command), (kVK_ANSI_8, .command),
            (kVK_ANSI_9, .command),
            (kVK_UpArrow, .command), (kVK_DownArrow, .command), (kVK_UpArrow, .option), (kVK_DownArrow, .option),
            (kVK_Return, .option), (kVK_ANSI_N, .control), (kVK_ANSI_P, .control), (kVK_ANSI_J, .control),
            (kVK_ANSI_K, .control),
        ]
        #expect(reserved.count == RecorderCombo.reserved.count)
        for (key, flags) in reserved {
            #expect(RecorderCombo.combo(keyCode: UInt16(key), flags: flags) == .failure(.reserved), "\(key) \(flags)")
        }
        #expect(RecorderRefusal.reserved.text == "Flash or macOS needs this shortcut")
    }

    @Test func recorderRefusesCoreShortcutsAsUsedByFlash() {
        let flash = Set(Scripted.shortcuts.map(\.combo))
        let used: [(Int, NSEvent.ModifierFlags)] = [
            (kVK_ANSI_Y, .command), (kVK_Delete, .command), (kVK_ANSI_P, [.command, .shift]),
            (kVK_Return, .command), (kVK_UpArrow, [.command, .option]),
        ]
        for (key, flags) in used {
            #expect(
                RecorderCombo.combo(keyCode: UInt16(key), flags: flags, flashShortcuts: flash)
                    == .failure(.usedByFlash),
                "\(key) \(flags)")
        }
        // The edit keys stay the app's own refusal, checked first.
        let copy = RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_C), flags: .command, flashShortcuts: flash)
        #expect(copy == .failure(.reserved))
        #expect(RecorderRefusal.usedByFlash.text == "Used by Flash")
        // Without the core's list nothing of it is refused.
        #expect(RecorderCombo.combo(keyCode: UInt16(kVK_ANSI_Y), flags: .command) == .success("cmd+KeyY"))
        // Through the recorder: a press of ⌘Y ends the recording with the refusal.
        let monitor = FakeKeyMonitor()
        let recorder = ShortcutRecorder(center: nil, monitor: monitor, symbolic: { [] }, flashShortcuts: { flash })
        var outcome: RecorderOutcome?
        recorder.start { outcome = $0 }
        recorder.handle(keyCode: UInt16(kVK_ANSI_Y), flags: .command)
        #expect(outcome == .refused(.usedByFlash))
    }

    @Test func escCancelsDeleteClears() {
        let f = RecorderFixture()
        f.record()
        f.monitor.press(kVK_Escape)
        f.record()
        f.monitor.press(kVK_Delete)
        f.record()
        f.monitor.press(kVK_ForwardDelete)
        #expect(f.outcomes == [.cancelled, .cleared, .cleared])
        // With a modifier they are combos like any other key.
        f.record()
        f.monitor.press(kVK_Delete, [.command, .option])
        #expect(f.outcomes.last == .combo("alt+cmd+Backspace", warning: nil))
    }

    @Test func recordingPausesAndResumesHotkeys() throws {
        let f = RecorderFixture()
        f.center.apply(try Combo(parsing: "alt+Space"))
        f.record()
        #expect(f.center.isPaused)
        #expect(f.registrar.liveIDs().isEmpty, "the current combo is captured, not fired")
        f.monitor.press(kVK_ANSI_J, [.control, .option])
        #expect(!f.center.isPaused)
        #expect(f.registrar.liveIDs().count == 1)
        #expect(f.center.registered == (try Combo(parsing: "alt+Space")))
    }

    enum RecorderProblemCase: Sendable, CaseIterable {
        case coreRefusal
        case exclusiveHolder
        case symbolicHit
    }

    @Test(arguments: RecorderProblemCase.allCases)
    func recorderProblemHasItsMessage(_ problem: RecorderProblemCase) {
        let core = FakeCore()
        let f = RecorderFixture()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: f.recorder)
        let control = SettingsControl.hotkey("commands:system.lock")
        switch problem {
        case .coreRefusal:
            core.state.withLock {
                $0.failNextWrite = FlashError(kind: .invalidArgument, message: "ctrl+alt+KeyJ is already used")
            }
            model.startRecording(control)
            f.monitor.press(kVK_ANSI_J, [.control, .option])
            #expect(model.errors[control] == "ctrl+alt+KeyJ is already used")
        case .exclusiveHolder:
            f.registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
            model.startRecording(control)
            f.monitor.press(kVK_ANSI_U, [.control, .option])
            #expect(model.errors[control] == "Used by another app")
        case .symbolicHit:
            f.symbolic = [SymbolicHotKey(keyCode: UInt32(kVK_ANSI_Y), modifiers: UInt32(controlKey | optionKey))]
            model.startRecording(control)
            f.monitor.press(kVK_ANSI_Y, [.control, .option])
            #expect(model.errors[control] == nil)
            #expect(model.warnings[control] == "macOS also uses this shortcut")
            #expect(core.state.withLock { $0.hotkeyList.map(\.combo) } == ["ctrl+alt+KeyY"])
        }
    }

    @Test func recorderChecksBeforeTheCoreWrite() {
        let core = FakeCore()
        let f = RecorderFixture()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: f.recorder)
        let writes = { core.calls.filter { $0 == "setHotkey" || $0 == "setSetting" }.count }
        model.startRecording(.hotkey("apps:a"))
        f.monitor.press(kVK_ANSI_V, .command)
        model.startRecording(.hotkey("apps:a"))
        f.monitor.press(kVK_ANSI_K, [])
        f.registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
        model.startRecording(.launcherShortcut)
        f.monitor.press(kVK_ANSI_U, [.control, .option])
        #expect(writes() == 0)
        // The trial registration is released at once.
        #expect(f.registrar.liveIDs().isEmpty)
        model.startRecording(.hotkey("apps:a"))
        f.monitor.press(kVK_ANSI_U, [.control, .option])
        #expect(writes() == 1)
        let trial = f.registrar.registrations.last { $0.keyCode == UInt32(kVK_ANSI_U) }
        #expect(trial?.options == UInt32(kEventHotKeyExclusive))
    }

    @Test func monitorIsRemovedExactlyOnce() {
        let f = RecorderFixture()
        f.record()
        f.monitor.press(kVK_ANSI_J, [.control, .option])
        f.recorder.cancel()
        f.recorder.abandon()
        #expect(f.monitor.starts == 1 && f.monitor.stops == 1)
        f.record()
        f.recorder.cancel()
        f.recorder.cancel()
        #expect(f.monitor.stops == 2)
        f.record()
        f.recorder.abandon()
        f.recorder.cancel()
        #expect(f.monitor.stops == 3)
        #expect(f.center.isPaused, "a quit does not register anything again")
    }

    @Test func launcherComboIsWrittenAsAnEscapedTomlString() {
        #expect(SettingsModel.tomlString("alt+Space") == "\"alt+Space\"")
        #expect(SettingsModel.tomlString("a\"b\\c") == "\"a\\\"b\\\\c\"")
        let core = FakeCore()
        let f = RecorderFixture()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: f.recorder)
        model.startRecording(.launcherShortcut)
        f.monitor.press(kVK_ANSI_J, [.control, .option])
        #expect(core.state.withLock { $0.setSettings.last?.0 } == "commands.launcher_hotkey")
        #expect(core.state.withLock { $0.setSettings.last?.1 } == "\"ctrl+alt+KeyJ\"")
        // Delete puts the default back.
        model.startRecording(.launcherShortcut)
        f.monitor.press(kVK_Delete)
        #expect(core.state.withLock { $0.setSettings.last?.1 } == "\"alt+Space\"")
        // A command's Delete removes its hotkey.
        core.state.withLock { $0.hotkeyList = [("alt+KeyT", "apps:t")] }
        model.startRecording(.hotkey("apps:t"))
        f.monitor.press(kVK_Delete)
        #expect(core.state.withLock { $0.hotkeyList.isEmpty })
    }

    @Test func closeOrResignOrPageChangeCancels() {
        let f = RecorderFixture()
        let model = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: f.recorder)
        model.startRecording(.launcherShortcut)
        model.page = .commands
        #expect(!f.recorder.isRecording)
        #expect(model.recordingTarget == nil)
        model.startRecording(.launcherShortcut)
        model.windowWillGoAway()
        #expect(!f.recorder.isRecording)
        #expect(!f.center.isPaused, "a cancel resumes the hotkeys")
        #expect(f.monitor.stops == 2)
    }
}

@MainActor
@Suite struct SettingsTests {
    @Test func settingsModelReadsAndWritesEveryControlOfTheTable() {
        let core = FakeCore()
        core.state.withLock {
            $0.settings.merge(
                [
                    "commands.launcher_hotkey": "\"ctrl+Space\"", "ui.appearance": "\"dark\"",
                    "ui.window_mode": "\"compact\"", "ui.suggestions": "false", "ui.suggestion_count": "9",
                    "home.hidden": "[\"apps:x\"]", "core.learning": "false", "core.developer_mode": "true",
                    "calculator.decimal_separator": "\",\"",
                ], uniquingKeysWith: { _, new in new })
            $0.pins = ["commands:system.lock", "apps:com.example.Gone"]
            $0.quicklinkList = [Quicklink(id: 3, name: "Docs", urlTemplate: "https://d/{query}")]
            $0.aliasList = [("ss", "commands:system.screen_saver")]
            $0.hotkeyList = [("alt+KeyT", "apps:com.apple.Terminal")]
        }
        let login = FakeLoginItem()
        let model = SettingsModel(
            core: core, loginItem: login, store: MemoryStore(), recorder: nil,
            sources: SettingsSources(appTitle: { $0 == "com.apple.Terminal" ? "Terminal" : nil }))
        #expect(model.launcherCombo == "ctrl+Space")
        #expect(model.appearance == "dark" && model.windowMode == "compact")
        #expect(!model.showsSuggestions && model.suggestionCount == 9 && model.hasHidden)
        #expect(!model.isLearning && model.isDeveloperMode && model.decimalSeparator == ",")
        #expect(model.pins.map(\.title) == ["Lock Screen", "Not installed"])
        #expect(model.pins.map(\.isMissing) == [false, true])
        #expect(model.quicklinks.map(\.name) == ["Docs"])
        let rows = model.commandRows
        #expect(rows.prefix(Scripted.commands.count).map(\.key) == Scripted.commands.map(\.itemKey))
        #expect(rows.first { $0.key == "quicklinks:3" }?.title == "Docs")
        #expect(rows.first { $0.key == "commands:system.screen_saver" }?.aliases == ["ss"])
        let terminal = rows.first { $0.key == "apps:com.apple.Terminal" }
        #expect(terminal?.title == "Terminal" && terminal?.hotkey == "alt+KeyT" && terminal?.isUnknown == false)
        #expect(model.loginState == .off)

        model.setAppearance("light")
        model.setWindowMode("expanded")
        model.setSuggestions(true)
        model.setSuggestionCount(40)
        model.setLearning(true)
        model.setDecimalSeparator(".")
        model.setDeveloperMode(false)
        let written = core.state.withLock { $0.setSettings }.map { "\($0.0)=\($0.1)" }
        #expect(
            written == [
                "ui.appearance=\"light\"", "ui.window_mode=\"expanded\"", "ui.suggestions=true",
                "ui.suggestion_count=12", "core.learning=true", "calculator.decimal_separator=\".\"",
                "core.developer_mode=false",
            ])
        model.setLoginItem(true)
        #expect(login.calls == [true] && model.loginState == .on)
        model.removePin("apps:com.example.Gone")
        model.movePin("commands:system.lock", up: true)
        model.resetHidden()
        model.clearHistory()
        model.addAlias("tt", for: "apps:com.apple.Terminal")
        model.removeAlias("ss", for: "commands:system.screen_saver")
        model.addQuicklink(name: "Maps", url: "https://m/{query}")
        model.updateQuicklink(id: 3, name: "Docs 2", url: "https://d2/{query}")
        model.removeQuicklink(id: 3)
        let calls = core.calls.filter { $0 != "setSetting" }
        for name in [
            "removePin", "unhideAllSuggestions", "clearLearnedHistory", "addAlias", "removeAlias", "addQuicklink",
            "updateQuicklink", "removeQuicklink",
        ] {
            #expect(calls.contains(name), "\(name)")
        }
        #expect(!calls.contains("setPin"), "the only pin is at the top already")
        #expect(!model.hasHidden)
    }

    @Test func handEditRefreshesTheOpenWindow() throws {
        let harness = DelegateHarness(scratch: Scratch("settings-hand-edit"))
        let delegate = harness.start()
        delegate.openSettings(.general)
        let model = try #require(delegate.settingsModel)
        #expect(model.windowMode == "expanded")
        harness.core.state.withLock {
            $0.settings["ui.window_mode"] = "\"compact\""
            $0.pins = ["commands:system.sleep"]
        }
        delegate.handle(.settingsChanged(section: "ui"))
        delegate.handle(.settingsChanged(section: "home"))
        #expect(model.windowMode == "compact")
        #expect(model.pins.map(\.title) == ["Sleep"])
        #expect(delegate.controller?.session.isExpanded == false)
        delegate.shutdown()
    }

    /// A hidden panel answers no stale event itself, so the app delegate must rebuild the empty
    /// window for RESULTS_STALE and for a `[home]` or `[ui]` change, or the next show is stale.
    @Test func staleAndHomeEventsRebuildTheHiddenEmptyWindow() throws {
        let harness = DelegateHarness(scratch: Scratch("stale-hidden"))
        let delegate = harness.start()
        let controller = try #require(delegate.controller)
        #expect(!controller.isShown)
        harness.scheduler.advance(by: .zero)
        var before = harness.core.homeCalls
        delegate.handle(.resultsStale)
        harness.scheduler.advance(by: .zero)
        #expect(harness.core.homeCalls == before + 1, "RESULTS_STALE")
        for section in ["home", "ui"] {
            before = harness.core.homeCalls
            delegate.handle(.settingsChanged(section: section))
            harness.scheduler.advance(by: .zero)
            #expect(harness.core.homeCalls == before + 1, "[\(section)] changed")
        }
        delegate.shutdown()
    }

    @Test func coreErrorShowsUnderItsControl() {
        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        core.state.withLock {
            $0.failNextWrite = FlashError(kind: .invalidArgument, message: "suggestion_count must be 1-12")
        }
        model.setSuggestionCount(5)
        #expect(model.errors[.suggestions] == "suggestion_count must be 1-12")
        #expect(model.errors[.appearance] == nil)
        model.setSuggestionCount(5)
        #expect(model.errors[.suggestions] == nil, "the next success clears it")
        core.state.withLock {
            $0.failNextWrite = FlashError(
                kind: .configInvalid, message: "config.toml", details: "line 7: expected a value")
        }
        model.setLearning(false)
        #expect(model.errors[.learning] == "Your settings file has an error on line 7. Fix it, then try again.")
        let login = FakeLoginItem()
        login.nextError = "Flash could not change this (error 3)"
        let other = SettingsModel(core: core, loginItem: login, store: MemoryStore(), recorder: nil)
        other.setLoginItem(true)
        #expect(other.errors[.loginItem] == "Flash could not change this (error 3)")
        #expect(other.loginState == .off)
    }

    @Test func closingDropsWindowAndModel() async throws {
        let harness = DelegateHarness(scratch: Scratch("settings-close"))
        let delegate = harness.start()
        weak var model: SettingsModel?
        weak var window: HostedWindow?
        // The SwiftUI side too: the hosting controller and its view hold the whole page tree.
        weak var host: NSViewController?
        weak var hostView: NSView?
        autoreleasepool {
            delegate.openSettings(.general)
            model = delegate.settingsModel
            window = delegate.settingsWindow?.window
            host = window?.contentViewController
            hostView = host?.view
        }
        #expect(model != nil && window != nil && host != nil && hostView != nil)
        #expect(harness.ordered == ["flash.settings"])
        autoreleasepool { delegate.settingsWindow?.close() }
        #expect(delegate.settingsModel == nil)
        #expect(window == nil)
        // The full suite runs in parallel and keeps the main actor busy, so SwiftUI can take over a
        // second to let go; a real leak still fails after the 5 s default.
        #expect(await eventually { model == nil })
        #expect(await eventually { host == nil && hostView == nil })
        // Opening again builds a new one.
        delegate.openSettings(.commands(itemKey: nil))
        #expect(delegate.settingsModel?.page == .commands)
        delegate.shutdown()
    }

    @Test func windowKeyEquivalentsCloseAndEdit() {
        let window = HostedWindow(
            contentRect: NSRect(x: 0, y: 0, width: 100, height: 100), styleMask: [.titled, .closable],
            backing: .buffered,
            defer: true)
        window.isReleasedWhenClosed = false
        let responder = RecordingResponder(frame: NSRect(x: 0, y: 0, width: 10, height: 10))
        window.contentView?.addSubview(responder)
        #expect(window.makeFirstResponder(responder))
        for command in [PanelCommand.paste, .copy, .cut, .selectAll, .undo, .redo] {
            #expect(window.perform(command))
        }
        #expect(responder.actions == ["paste:", "copy:", "cut:", "selectAll:", "undo:", "redo:"])
        #expect(window.perform(.ignore), "⌘Q does nothing")
        let delegate = CloseRecorder()
        window.delegate = delegate
        #expect(window.perform(.hide))
        #expect(delegate.closed == 1, "⌘W closes")
    }

    private func controller(
        _ activator: FakeActivator, _ scheduler: ManualScheduler, keyAfter: String?,
        registry: HostedWindows = HostedWindows()
    ) -> HostedWindowController {
        let controller = HostedWindowController(
            spec: HostedWindowSpec(
                title: "T", identifier: "flash.test", size: NSSize(width: 200, height: 100), autosaveName: nil),
            activator: activator, scheduler: scheduler, probe: nil, registry: registry)
        controller.orderFront = { _ in }
        controller.isKey = { _ in keyAfter.map { activator.calls.contains($0) } ?? false }
        return controller
    }

    /// A window with a saved frame opens where the user left it; only a first open is centred.
    @Test func aSavedFrameIsUsedAndOnlyAFirstOpenIsCentred() throws {
        // A throwaway autosave name, removed again, so the real Flash's saved frame is never touched.
        let name = "FlashTestFrame-\(UUID().uuidString)"
        defer { NSWindow.removeFrame(usingName: name) }
        let make = {
            let made = HostedWindowController(
                spec: HostedWindowSpec(
                    title: "T", identifier: "flash.test", size: NSSize(width: 300, height: 200), autosaveName: name),
                activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
            made.orderFront = { _ in }
            made.isKey = { _ in true }
            return made
        }
        let first = make()
        first.show(Text("x"), model: nil)
        let centred = try #require(first.window).frame
        // Without a centring step a first open sits at the screen's origin: naming an autosave
        // neither saves nor restores a frame by itself. A scratch window of the same size, centred by
        // AppKit, gives the expected place; it is never ordered on screen.
        let reference = NSWindow(
            contentRect: NSRect(origin: .zero, size: centred.size), styleMask: [.titled], backing: .buffered,
            defer: true)
        reference.isReleasedWhenClosed = false
        reference.setFrame(NSRect(origin: .zero, size: centred.size), display: false)
        reference.center()
        #expect(centred.origin == reference.frame.origin, "a first open is centred")
        #expect(centred.origin != .zero)
        let moved = NSRect(x: centred.minX - 40, y: centred.minY - 30, width: 340, height: 230)
        try #require(first.window).setFrame(moved, display: false)
        try #require(first.window).saveFrame(usingName: name)
        first.close()

        let second = make()
        second.show(Text("x"), model: nil)
        #expect(try #require(second.window).frame == moved, "the saved frame, not the centre")
        second.close()
    }

    /// A frame saved by an earlier build, smaller than today's token size, opens at the token size
    /// where it was left.
    @Test func aSavedFrameSmallerThanTheTokenGrowsToIt() throws {
        let name = "FlashTestFrame-\(UUID().uuidString)"
        defer { NSWindow.removeFrame(usingName: name) }
        let token = NSSize(width: 400, height: 300)
        let old = NSRect(x: 120, y: 140, width: 300, height: 200)
        let scratch = NSWindow(
            contentRect: old, styleMask: [.titled, .resizable], backing: .buffered, defer: true)
        scratch.isReleasedWhenClosed = false
        scratch.setFrame(old, display: false)
        scratch.saveFrame(usingName: name)
        let hosted = HostedWindowController(
            spec: HostedWindowSpec(title: "T", identifier: "flash.test", size: token, autosaveName: name),
            activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
        hosted.orderFront = { _ in }
        hosted.isKey = { _ in true }
        hosted.show(Text("x"), model: nil)
        let frame = try #require(hosted.window).frame
        #expect(frame.size == token, "opened at \(frame.size)")
        #expect(frame.minX == old.minX, "where it was left")
        hosted.close()
    }

    /// A window without a saved frame re-centres on every show, so a move since the last
    /// open never leaves it off-centre.
    @Test func aWindowWithoutAutosaveNameRecentresOnEveryShow() throws {
        let hosted = controller(FakeActivator(), ManualScheduler(), keyAfter: "activate")
        hosted.show(Text("x"), model: nil)
        let window = try #require(hosted.window)
        let centred = window.frame.origin
        window.setFrameOrigin(NSPoint(x: centred.x + 40, y: centred.y + 30))
        hosted.show(Text("x"), model: nil)
        #expect(window.frame.origin == centred, "re-shown at the centre, not where it was left")
        hosted.close()
    }

    @Test func showsInDockPromotesImmediatelyAndRevertsWhenLastDockWindowCloses() {
        let activator = FakeActivator()
        let scheduler = ManualScheduler()
        let registry = HostedWindows()
        let first = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Settings", identifier: "flash.test.dock1", size: NSSize(width: 300, height: 200),
                autosaveName: nil, showsInDock: true),
            activator: activator, scheduler: scheduler, probe: nil, registry: registry)
        first.orderFront = { _ in }
        first.isKey = { _ in true }
        let second = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Calendar", identifier: "flash.test.dock2", size: NSSize(width: 300, height: 200),
                autosaveName: nil, showsInDock: true),
            activator: activator, scheduler: scheduler, probe: nil, registry: registry)
        second.orderFront = { _ in }
        second.isKey = { _ in true }

        first.show(Text("a"), model: nil)
        #expect(activator.calls.contains("regular"))
        #expect(!activator.calls.contains("accessory"))

        second.show(Text("b"), model: nil)
        first.close()
        #expect(!activator.calls.contains("accessory"), "stays in Dock while Calendar is still open")

        second.close()
        #expect(activator.calls.last == "accessory", "returns to accessory once last Dock window closes")
    }

    @Test func activationFallsBackToRegularPolicyWhenNotKey() {
        let first = FakeActivator()
        let scheduler = ManualScheduler()
        let honoured = controller(first, scheduler, keyAfter: "activate")
        honoured.show(Text("x"), model: nil)
        #expect(honoured.route == .activate)
        #expect(scheduler.pending == 0)
        honoured.close()

        let second = FakeActivator()
        let ignoring = controller(second, scheduler, keyAfter: "ignoring")
        ignoring.show(Text("x"), model: nil)
        #expect(ignoring.route == nil)
        scheduler.advance(by: .milliseconds(499))
        #expect(second.calls == ["activate"])
        scheduler.advance(by: .milliseconds(1))
        #expect(ignoring.route == .ignoring)
        ignoring.close()

        let third = FakeActivator()
        let regular = controller(third, scheduler, keyAfter: "regular")
        regular.show(Text("x"), model: nil)
        scheduler.advance(by: .milliseconds(500))
        scheduler.advance(by: .milliseconds(500))
        #expect(third.calls == ["activate", "ignoring", "regular", "activate"])
        #expect(regular.route == .regular)
        regular.close()
    }

    @Test func aPageTitleNeverReplacesTheWindowTitle() throws {
        let scheduler = ManualScheduler()
        let hosted = controller(FakeActivator(), scheduler, keyAfter: "activate")
        let model = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: RecorderFixture().recorder)
        model.page = .advanced
        hosted.show(SettingsView(model: model), model: model)
        let window = try #require(hosted.window)
        window.contentView?.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        RunLoop.main.run(mode: .default, before: .distantPast)
        #expect(window.title == "T", "the window keeps its own title, not \(window.title)")
        hosted.close()
    }

    /// The token size is the whole window, title bar and toolbar included: SwiftUI adds the toolbar's
    /// safe area to a root view's minimum, so a window sized by its content grows past the token.
    @Test func settingsAndReleaseNotesOpenAtTheirTokenSize() throws {
        let model = SettingsModel(
            core: FakeCore(), loginItem: FakeLoginItem(), store: MemoryStore(), recorder: RecorderFixture().recorder)
        let settings = NSSize(width: SettingsMetrics.width, height: SettingsMetrics.height)
        let notes = NSSize(width: SettingsMetrics.notesWidth, height: SettingsMetrics.notesHeight)
        let cases: [(NSSize, AnyView, AnyObject?)] = [
            (settings, AnyView(SettingsView(model: model)), model),
            (notes, AnyView(WhatsNewView(notes: WhatsNew.placeholder)), nil),
        ]
        for (size, view, owner) in cases {
            let hosted = HostedWindowController(
                spec: HostedWindowSpec(title: "T", identifier: "flash.test", size: size, autosaveName: nil),
                activator: FakeActivator(), scheduler: ManualScheduler(), probe: nil, registry: HostedWindows())
            hosted.orderFront = { _ in }
            hosted.isKey = { _ in true }
            hosted.show(view, model: owner)
            let window = try #require(hosted.window)
            window.contentView?.layoutSubtreeIfNeeded()
            window.displayIfNeeded()
            RunLoop.main.run(mode: .default, before: .distantPast)
            window.contentView?.layoutSubtreeIfNeeded()
            #expect(window.frame.size == size, "opened at \(window.frame.size), token \(size)")
            let smaller = NSSize(width: size.width - 100, height: size.height - 100)
            let smallest = window.delegate?.windowWillResize?(window, to: smaller)
            #expect(smallest == size, "resized to \(String(describing: smallest)), token \(size)")
            let larger = NSSize(width: size.width + 100, height: size.height + 100)
            #expect(window.delegate?.windowWillResize?(window, to: larger) == larger)
            hosted.close()
        }
    }

    @Test func aLateKeyAfterAFallbackNamesThatFallback() {
        let activator = FakeActivator()
        let scheduler = ManualScheduler()
        // Activation is asynchronous: the window is not key right after the fallback, and becomes
        // key a moment later through the delegate.
        let late = controller(activator, scheduler, keyAfter: nil)
        late.show(Text("x"), model: nil)
        scheduler.advance(by: .milliseconds(500))
        #expect(activator.calls == ["activate", "ignoring"])
        late.windowDidBecomeKey(Notification(name: NSWindow.didBecomeKeyNotification))
        #expect(late.route == .ignoring, "the route is the step that was tried last")
        late.close()

        let regular = controller(FakeActivator(), scheduler, keyAfter: nil)
        regular.show(Text("x"), model: nil)
        scheduler.advance(by: .milliseconds(500))
        scheduler.advance(by: .milliseconds(500))
        regular.windowDidBecomeKey(Notification(name: NSWindow.didBecomeKeyNotification))
        #expect(regular.route == .regular)
        regular.close()
    }

    @Test func policyReturnsToAccessoryOnClose() {
        let activator = FakeActivator()
        let scheduler = ManualScheduler()
        // Its own registry: no other test's open window can hold this policy.
        let registry = HostedWindows()
        let settings = controller(activator, scheduler, keyAfter: "regular", registry: registry)
        let notes = controller(activator, scheduler, keyAfter: "activate", registry: registry)
        settings.show(Text("s"), model: nil)
        scheduler.advance(by: .milliseconds(500))
        scheduler.advance(by: .milliseconds(500))
        notes.show(Text("n"), model: nil)
        #expect(activator.calls.contains("regular"))
        settings.close()
        #expect(!activator.calls.contains("accessory"), "another hosted window is still open")
        notes.close()
        #expect(activator.calls.last == "accessory")
        #expect(activator.calls.filter { $0 == "accessory" }.count == 1)
    }

    @Test func anotherOwnersWindowNeverHoldsThePolicy() {
        let activator = FakeActivator()
        let scheduler = ManualScheduler()
        let registry = HostedWindows()
        let settings = controller(activator, scheduler, keyAfter: "regular", registry: registry)
        let notes = controller(activator, scheduler, keyAfter: "activate", registry: registry)
        // A window of another registry, open through the whole sequence.
        let otherActivator = FakeActivator()
        let other = controller(otherActivator, scheduler, keyAfter: "regular", registry: HostedWindows())
        other.show(Text("o"), model: nil)
        settings.show(Text("s"), model: nil)
        scheduler.advance(by: .milliseconds(500))
        scheduler.advance(by: .milliseconds(500))
        notes.show(Text("n"), model: nil)
        settings.close()
        notes.close()
        #expect(activator.calls.filter { $0 == "accessory" }.count == 1)
        #expect(activator.calls.last == "accessory")
        #expect(!otherActivator.calls.contains("accessory"))
        other.close()
    }

    @Test func loginItemStatusesMapToTheSwitch() {
        #expect(MainAppLoginItem.state(for: .enabled) == .on)
        #expect(MainAppLoginItem.state(for: .requiresApproval) == .needsApproval)
        #expect(MainAppLoginItem.state(for: .notRegistered) == .off)
        #expect(MainAppLoginItem.state(for: .notFound) == .off)
        let login = FakeLoginItem()
        let model = SettingsModel(core: FakeCore(), loginItem: login, store: MemoryStore(), recorder: nil)
        #expect(model.loginState == .off, "off by default")
        model.setLoginItem(true)
        model.setLoginItem(false)
        #expect(login.calls == [true, false])
        // The gate's builds never reach SMAppService.
        #expect(
            DataPaths.resolve(arguments: ["Flash", "--timing-file", "/t", "--no-login-item"]).switches.usesFakeLoginItem
        )
    }

    @Test func clearHistoryAsksFirstThenClears() {
        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        var changed = 0
        model.onHomeChanged = { changed += 1 }
        // The Clear… button only asks; the dialog's Clear runs it.
        model.isAskingToClear = true
        #expect(core.state.withLock { $0.cleared } == 0)
        model.clearHistory()
        #expect(core.state.withLock { $0.cleared } == 1)
        #expect(!model.isAskingToClear)
        #expect(changed == 1, "the empty window is built again")
    }

    @Test func appearanceSettingSetsNSAppAppearance() throws {
        let app = NSApplication.shared
        defer { app.appearance = nil }
        #expect(appearanceObject("light")?.name == .darkAqua)
        #expect(appearanceObject("dark")?.name == .darkAqua)
        #expect(appearanceObject("system")?.name == .darkAqua)
        let harness = DelegateHarness(scratch: Scratch("appearance"))
        harness.core.state.withLock { $0.settings["ui.appearance"] = "\"dark\"" }
        let delegate = harness.start()
        #expect(app.appearance?.name == .darkAqua, "applied at launch")
        harness.core.state.withLock { $0.settings["ui.appearance"] = "\"system\"" }
        delegate.handle(.settingsChanged(section: "ui"))
        #expect(app.appearance?.name == .darkAqua)
        delegate.openSettings(.general)
        try #require(delegate.settingsModel).setAppearance("light")
        #expect(app.appearance?.name == .darkAqua)
        delegate.shutdown()
    }
}

@MainActor
final class CloseRecorder: NSObject, NSWindowDelegate {
    private(set) var closed = 0
    func windowWillClose(_ notification: Notification) { closed += 1 }
}

@MainActor
@Suite struct AppLifecycleTests {
    @Test func menuHasSettingsItem() throws {
        let model = AppModel()
        #expect(model.menuItems.contains(.settings))
        #expect(model.menuItems.map(\.title).dropFirst(3).first == "Settings…")
        let harness = DelegateHarness(scratch: Scratch("menu-settings"))
        let delegate = harness.start()
        delegate.menuActions.settings()
        #expect(delegate.settingsModel?.page == .general)
        #expect(harness.ordered == ["flash.settings"])
        delegate.shutdown()
    }

    @Test func quitWithSettingsOpenFreesTheCoreBeforeLogShutdown() async throws {
        let scratch = Scratch("quit-settings")
        let order = OrderLog()
        let delegate = orderedDelegate(scratch, order: order)
        #expect(await startAndSettle(delegate))
        delegate.openSettings(.general)
        // A recording runs too, so the quit also has to let go of the recorder.
        delegate.settingsModel?.startRecording(.launcherShortcut)
        delegate.shutdown()
        #expect(order.lines == ["core freed", "log shutdown"], "\(order.lines)")
    }

    @Test func launchArgumentsOnlyWithTimingFile() {
        let switches = [
            "--system-runner", "record", "--last-seen-version", "0.0.1", "--probe-pasteboard", "--no-login-item",
            "--settings-store", "memory", "--release-notes", "/n.md",
        ]
        let defaults = DataPaths(dataFolder: URL(filePath: "/d"), cache: URL(filePath: "/c"))
        let plain = DataPaths.resolve(arguments: ["Flash"] + switches, defaults: defaults)
        #expect(
            !plain.switches.recordsSystemCommands && plain.switches.lastSeenVersion == nil
                && !plain.switches.probesPasteboard)
        #expect(
            !plain.switches.usesFakeLoginItem && !plain.switches.usesMemorySettingsStore
                && plain.switches.releaseNotesFile == nil)
        let timed = DataPaths.resolve(arguments: ["Flash", "--timing-file", "/t"] + switches, defaults: defaults)
        #expect(
            timed.switches.recordsSystemCommands && timed.switches.lastSeenVersion == "0.0.1"
                && timed.switches.probesPasteboard)
        #expect(
            timed.switches.usesFakeLoginItem && timed.switches.usesMemorySettingsStore
                && timed.switches.releaseNotesFile == URL(filePath: "/n.md"))
    }

    /// The probe reads the pasteboard's access behaviour only when asked, and never on the main
    /// thread, so a slow pasteboard server cannot hold up the start.
    @Test func pasteboardProbeReadsOffTheMainThreadAndOnlyWhenAsked() async throws {
        for asked in [false, true] {
            let scratch = Scratch("pasteboard-probe-\(asked)")
            let harness = DelegateHarness(scratch: scratch)
            let timing = scratch.url.appending(path: "timing.log")
            harness.services.arguments += ["--timing-file", timing.path(percentEncoded: false)]
            if asked { harness.services.arguments.append("--probe-pasteboard") }
            let reads = Mutex<[Bool]>([])
            harness.services.pasteboardBehavior = {
                reads.withLock { $0.append(Thread.isMainThread) }
                return 2
            }
            let delegate = harness.start()
            let lines = {
                // The probe writes off main: every line written so far is in the file after this.
                delegate.probe.flush()
                return ((try? String(contentsOf: timing, encoding: .utf8)) ?? "").split(separator: "\n").map(
                    String.init)
            }
            #expect(await eventually { lines().contains { $0.hasPrefix("automation ") } })
            if asked {
                #expect(await eventually { lines().contains("pasteboard behavior=2") })
                #expect(reads.withLock { $0 } == [false], "read once, off the main thread")
            } else {
                #expect(reads.withLock { $0 }.isEmpty)
                #expect(!lines().contains { $0.hasPrefix("pasteboard ") })
            }
            delegate.shutdown()
        }
    }

    @Test func automationProbeRunsOffTheMainThread() async throws {
        let scratch = Scratch("automation-probe-thread")
        let harness = DelegateHarness(scratch: scratch)
        let timing = scratch.url.appending(path: "timing.log")
        harness.services.arguments += ["--timing-file", timing.path(percentEncoded: false)]
        let delegate = harness.start()
        let lines = {
            delegate.probe.flush()
            return ((try? String(contentsOf: timing, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        }
        #expect(await eventually { lines().contains { $0.hasPrefix("automation finder=") } })
        let line = try #require(lines().first { $0.hasPrefix("automation finder=") })
        #expect(line == "automation finder=-1744 restart=-1744 shut_down=-1744 log_out=-1744 dark_mode=-1744")
        #expect(harness.platform.recorded.mainThread["permission"] == false)
        delegate.shutdown()
    }

    @Test func timingModeCountsRegisteredCommandHotkeys() async throws {
        let scratch = Scratch("command-hotkey-line")
        let harness = DelegateHarness(scratch: scratch)
        let timing = scratch.url.appending(path: "timing.log")
        harness.services.arguments += ["--timing-file", timing.path(percentEncoded: false)]
        harness.core.state.withLock {
            $0.hotkeyList = [("ctrl+alt+shift+cmd+F17", "commands:system.screen_saver"), ("F24", "apps:x")]
        }
        let delegate = harness.start()
        let lines = {
            // The probe writes off main: every line written so far is in the file after this.
            delegate.probe.flush()
            return ((try? String(contentsOf: timing, encoding: .utf8)) ?? "").split(separator: "\n").map(String.init)
        }
        #expect(await eventually { lines().contains("command hotkeys registered=1 problems=1") })
        harness.core.state.withLock { $0.hotkeyList = [] }
        delegate.handle(.settingsChanged(section: "commands"))
        #expect(lines().last { $0.hasPrefix("command hotkeys ") } == "command hotkeys registered=0 problems=0")
        // The combos and items never reach the line.
        #expect(!lines().contains { $0.contains("F17") || $0.contains("screen_saver") })
        delegate.shutdown()
    }

    @Test func capAndConfigErrorTextsAreShown() {
        #expect(
            LauncherController.text(for: FlashError(kind: .invalidArgument, message: "pins: at most 20"))
                == "You can pin up to 20 items. Unpin one first.")
        #expect(
            LauncherController.text(for: FlashError(kind: .invalidArgument, message: "home.hidden: at most 500"))
                == "Too many hidden suggestions. Reset them in Settings.")
        #expect(
            LauncherController.text(for: FlashError(kind: .configInvalid, message: "config.toml line 12: bad"))
                == "Your settings file has an error on line 12. Fix it, then try again.")
        #expect(
            LauncherController.text(for: FlashError(kind: .io, message: "x"))
                == "Flash couldn't save your settings file.")
    }
}

@MainActor
@Suite struct HostedWindowRegistryTests {
    @Test func appHostedWindowsShareOnePolicy() throws {
        let harness = DelegateHarness(scratch: Scratch("hosted-one-registry"))
        let delegate = harness.start()
        #expect(!delegate.hostedWindows.anyOpen, "a second launch opens no welcome window")
        delegate.openSettings(.general)
        delegate.openWhatsNew()
        let settings = try #require(delegate.settingsWindow)
        let notes = try #require(delegate.whatsNewWindow)
        // Every creator hands out the delegate's one registry.
        #expect(settings.registry === delegate.hostedWindows)
        #expect(notes.registry === delegate.hostedWindows)
        #expect(delegate.hostedWindows.anyOpen)
        // The policy goes regular once Settings has the key, which takes the controller's timers.
        for _ in 0..<10 where !harness.activator.calls.contains("regular") {
            harness.scheduler.advance(by: .milliseconds(500))
        }
        #expect(harness.activator.calls.contains("regular"))
        settings.close()
        #expect(delegate.hostedWindows.anyOpen, "What's New is still open")
        #expect(!harness.activator.calls.contains("accessory"), "What's New still holds the policy")
        notes.close()
        #expect(!delegate.hostedWindows.anyOpen)
        #expect(harness.activator.calls.filter { $0 == "accessory" } == ["accessory"])
        #expect(harness.activator.calls.last == "accessory")
        // The onboarding and welcome windows come from the same registry.
        // With every grant in place only the clipboard step opens the sheet.
        delegate.openPermissionSheet(trigger: .clipboard)
        let onboarding = try #require(delegate.onboardingPresenter?.standalone)
        #expect(onboarding.registry === delegate.hostedWindows)
        delegate.openWelcome()
        let welcome = try #require(delegate.welcomeWindow)
        #expect(welcome.registry === delegate.hostedWindows)
        onboarding.close()
        welcome.close()
    }

    @Test func everyThemeInThePickerIsSavedAndAppliedLive() {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        let store = FlashThemeStore.shared
        // Stands in for AppDelegate.applyUISettings, which the app wires to `onAppearance`.
        model.onAppearance = { _ in store.apply(theme: model.theme) }
        #expect(FlashThemeMode.resolve(model.theme) == .default)
        for mode in FlashThemeMode.darkThemes + FlashThemeMode.lightThemes {
            model.setTheme(mode.rawValue)
            #expect(core.state.withLock { $0.settings["ui.theme"] } == "\"\(mode.rawValue)\"")
            #expect(store.theme == mode)
            #expect(store.isDarkTheme == !mode.isLightTheme)
            model.reloadAll()
            #expect(model.theme == mode.rawValue)
        }
        #expect(FlashThemeMode.default.displayName == "Flash Dark")
        #expect(FlashThemeMode.flashClassic.displayName == "Flash Classic")
        #expect(FlashThemeMode.light.displayName == "Flash Light")
    }

    /// The unified sidebar lists every page the detail pane shows as an extension, so none is
    /// unreachable now that the old top tab bar is gone.
    @Test func theUnifiedSidebarReachesEveryExtensionPage() {
        let core: Set<SettingsPage> = [.general, .commands, .account, .advanced, .importExport]
        let extensions = Set(SettingsPage.allCases).subtracting(core)
        #expect(Set(SettingsSidebar.extensionPages) == extensions)
        #expect(SettingsSidebar.extensionPages.count == extensions.count, "no page listed twice")
    }

    @Test func hostedWindowProbeLabelUsesIdentifierWithoutPrefix() {
        let spec = HostedWindowSpec(
            title: "Flash Settings", identifier: "flash.settings",
            size: NSSize(width: 600, height: 400), autosaveName: nil)
        #expect(HostedWindowController.probeLabel(for: spec) == "settings")
    }

    @Test func recorderPillClearEligibilityAndClearHotkeyAcrossWindowManagementAndCommands() throws {
        // Launcher shortcut never exposes an inline clear button (Backspace resets to default).
        #expect(
            StitchRecorderPill.clearableHotkeyKey(
                control: .launcherShortcut, combo: "alt+Space", isRecording: false) == nil)
        // Unassigned or actively recording hotkey never exposes an inline clear button.
        #expect(
            StitchRecorderPill.clearableHotkeyKey(
                control: .hotkey("windows:left_half"), combo: nil, isRecording: false) == nil)
        #expect(
            StitchRecorderPill.clearableHotkeyKey(
                control: .hotkey("windows:left_half"), combo: "", isRecording: false) == nil)
        #expect(
            StitchRecorderPill.clearableHotkeyKey(
                control: .hotkey("windows:left_half"), combo: "ctrl+alt+ArrowLeft", isRecording: true) == nil)
        // Assigned hotkey (commands, extensions, Window Management) exposes the clear target key.
        #expect(
            StitchRecorderPill.clearableHotkeyKey(
                control: .hotkey("windows:left_half"), combo: "ctrl+alt+ArrowLeft", isRecording: false)
                == "windows:left_half")

        let dir = Scratch("recorder-clear-hotkeys")
        let core = try Core(dataDirectory: dir.url, features: [.windows, .windowLayouts]) { _ in }
        try core.setHotkey("ctrl+alt+ArrowLeft", for: "windows:left_half")
        try core.setHotkey("alt+cmd+KeyC", for: "commands:system.screen_saver")

        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        var hotkeysChangedCount = 0
        model.onHotkeysChanged = { hotkeysChangedCount += 1 }

        let windowRowBefore = model.windows.commands.first { $0.entry.itemKey == "windows:left_half" }
        #expect(windowRowBefore?.hotkey == "ctrl+alt+ArrowLeft")
        let commandRowBefore = model.commandRows.first { $0.key == "commands:system.screen_saver" }
        #expect(commandRowBefore?.hotkey == "alt+cmd+KeyC")

        // Clearing Window Management hotkey removes it from core, reloads WindowSettingsModel, and notifies.
        model.clearHotkey(for: "windows:left_half")
        let windowRowAfter = model.windows.commands.first { $0.entry.itemKey == "windows:left_half" }
        #expect(windowRowAfter?.hotkey == nil)
        #expect(hotkeysChangedCount == 1)

        // Clearing a general command hotkey removes it from commandRows and notifies.
        model.clearHotkey(for: "commands:system.screen_saver")
        let commandRowAfter = model.commandRows.first { $0.key == "commands:system.screen_saver" }
        #expect(commandRowAfter?.hotkey == nil)
        #expect(hotkeysChangedCount == 2)
    }
}
