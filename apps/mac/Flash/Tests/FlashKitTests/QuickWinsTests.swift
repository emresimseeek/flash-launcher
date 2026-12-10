import AppKit
import CoreAudio
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class FakeRunningHandle: RunningAppHandle {
    let processIdentifier: pid_t
    let bundleIdentifier: String?
    let bundleURL: URL?
    let isRegular: Bool
    var isHidden = false
    var isTerminated = false
    var terminateResult = true
    var forceTerminateResult = true
    var hideResult = true
    private(set) var terminateCalls = 0
    private(set) var forceTerminateCalls = 0
    private(set) var hideCalls = 0
    private var observers: [@MainActor () -> Void] = []

    init(
        pid: pid_t, bundleID: String?, bundleURL: URL? = nil, isRegular: Bool = true
    ) {
        self.processIdentifier = pid
        self.bundleIdentifier = bundleID
        self.bundleURL = bundleURL
        self.isRegular = isRegular
    }

    func terminate() -> Bool {
        terminateCalls += 1
        return terminateResult
    }

    func forceTerminate() -> Bool {
        forceTerminateCalls += 1
        return forceTerminateResult
    }

    func hide() -> Bool {
        hideCalls += 1
        if hideResult { isHidden = true }
        return hideResult
    }

    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? {
        observers.append(onTerminated)
        return NSObject()
    }

    func simulateTermination() {
        isTerminated = true
        let list = observers
        observers.removeAll()
        for notify in list { notify() }
    }
}

@MainActor
private final class FakeRunningApps: RunningApps {
    var byBundleID: [String: [FakeRunningHandle]] = [:]
    var all: [FakeRunningHandle] = []
    var currentProcessIdentifier: pid_t = 999
    private(set) var instancesCalls = 0

    func instances(of bundleID: String) -> [any RunningAppHandle] {
        instancesCalls += 1
        return byBundleID[bundleID] ?? []
    }

    func allRunning() -> [any RunningAppHandle] {
        all
    }
}

@MainActor
private final class FakeFileOperations: FileOperations {
    var recycled: [URL] = []
    var duplicated: [URL] = []
    var openedWith: [(urls: [URL], app: URL)] = []
    var appsForFile: [URL] = []
    var defaultApp: URL?
    var terminalURL: URL? = URL(filePath: "/System/Applications/Utilities/Terminal.app")
    var recycleErrorCode: Int?
    var duplicateErrorCode: Int?

    func recycle(_ url: URL, completion: @escaping @MainActor (Int?) -> Void) {
        recycled.append(url)
        completion(recycleErrorCode)
    }

    func duplicate(_ url: URL, completion: @escaping @MainActor (Int?) -> Void) {
        duplicated.append(url)
        completion(duplicateErrorCode)
    }

    func urlsForApplications(toOpen url: URL) -> [URL] { appsForFile }
    func defaultApplicationURL(toOpen url: URL) -> URL? { defaultApp }
    func applicationURL(withBundleIdentifier bundleID: String) -> URL? {
        bundleID == LiveFileActions.terminalBundleID ? terminalURL : nil
    }

    func open(_ urls: [URL], withApplicationAt appURL: URL, completion: @escaping @MainActor (Bool) -> Void) {
        openedWith.append((urls, appURL))
        completion(true)
    }

    func displayName(atPath path: String) -> String {
        URL(filePath: path).deletingPathExtension().lastPathComponent
    }
}

@MainActor
private final class FakeSharePicker: SharePickerPresenter {
    private(set) var shownURLs: [URL] = []
    var pendingFinish: (@MainActor (Bool) -> Void)?

    func show(
        for url: URL, relativeTo rect: NSRect, of view: NSView,
        onFinish: @escaping @MainActor (_ didChooseService: Bool) -> Void
    ) {
        shownURLs.append(url)
        pendingFinish = onFinish
    }
}

private final class FakeAudioOutput: AudioOutput, @unchecked Sendable {
    var device: AudioObjectID? = 42
    var mainSettable = true
    var volumes: [AudioObjectPropertyElement: Float32] = [0: 0.5]
    var stereoChannels: (AudioObjectPropertyElement, AudioObjectPropertyElement)? = (1, 2)
    var muteSettable = true
    var muted = false

    func defaultOutputDevice() -> AudioObjectID? { device }
    func isVolumeSettable(device: AudioObjectID, element: AudioObjectPropertyElement) -> Bool {
        element == 0 ? mainSettable : volumes[element] != nil
    }
    func volume(device: AudioObjectID, element: AudioObjectPropertyElement) -> Float32? {
        volumes[element]
    }
    func setVolume(_ value: Float32, device: AudioObjectID, element: AudioObjectPropertyElement) -> OSStatus {
        volumes[element] = value
        return noErr
    }
    func preferredStereoChannels(
        device: AudioObjectID
    ) -> (AudioObjectPropertyElement, AudioObjectPropertyElement)? {
        stereoChannels
    }
    func isMuteSettable(device: AudioObjectID) -> Bool { muteSettable }
    func isMuted(device: AudioObjectID) -> Bool? { muted }
    func setMuted(_ muted: Bool, device: AudioObjectID) -> OSStatus {
        self.muted = muted
        return noErr
    }
}

@MainActor
private final class FakeFinderPreferences: FinderPreferences {
    var shown = false
    var syncSucceeds = true
    var finderURL: URL? = URL(filePath: "/System/Library/CoreServices/Finder.app")

    func showsHiddenFiles() -> Bool { shown }
    func setShowsHiddenFiles(_ show: Bool) -> Bool {
        guard syncSucceeds else { return false }
        shown = show
        return true
    }
    func finderApplicationURL() -> URL? { finderURL }
}

@MainActor
@Suite struct QuickWinsTests {
    @Test func shortcutTextDrawsControlFirst() {
        #expect(
            ShortcutText.render(Shortcut(.letter("Q"), hasShift: true, hasControl: true)) == "⌃⇧Q")
        #expect(
            ShortcutText.render(Shortcut(.letter("H"), hasPrimary: true, hasControl: true)) == "⌃⌘H")
        #expect(
            ShortcutText.render(Shortcut(.letter("Q"), hasShift: true, hasAlt: true, hasControl: true)) == "⌃⇧⌥Q")
        #expect(
            ShortcutText.render(Shortcut(.letter("C"), hasPrimary: true, hasAlt: true)) == "⌘⌥C")
        #expect(
            ShortcutText.render(Shortcut(.letter("V"), hasPrimary: true, hasShift: true, hasAlt: true)) == "⌘⇧⌥V")
    }

    @Test func coreRowActionShortcutsMapToRowShortcutExceptCmdEnter() throws {
        let scratch = Scratch("quick-wins-shortcuts")
        let core = try Core(
            dataDirectory: scratch.url,
            features: [.appActions, .fileActions, .clipActions, .mediaCommands, .appCommands, .hiddenFilesCommand]
        ) { _ in }
        let shortcuts = try core.rowActionShortcuts()
        #expect(!shortcuts.isEmpty)
        for entry in shortcuts {
            let s = entry.shortcut
            var flags: NSEvent.ModifierFlags = []
            if s.hasPrimary { flags.insert(.command) }
            if s.hasShift { flags.insert(.shift) }
            if s.hasAlt { flags.insert(.option) }
            if s.hasControl { flags.insert(.control) }
            let chars: String
            switch s.key {
            case .enter: chars = "\r"
            case .backspace: chars = "\u{7F}"
            case .arrowUp: chars = "\u{F700}"
            case .arrowDown: chars = "\u{F701}"
            case .arrowLeft: chars = "\u{F702}"
            case .arrowRight: chars = "\u{F703}"
            case .bracketLeft: chars = "["
            case .bracketRight: chars = "]"
            case .tab: chars = "\t"
            case .space: chars = " "
            case .letter(let l): chars = l.lowercased()
            case .digit(let d): chars = "\(d)"
            case .function(let n):
                chars = String(UnicodeScalar(Int(NSF1FunctionKey) + Int(n) - 1)!)
            }
            let cmd = PanelCommand.forKey(characters: chars, modifiers: flags)
            if s == Shortcut(.enter, hasPrimary: true) {
                #expect(cmd == .alternate)
            } else {
                #expect(cmd == .rowShortcut(s), Comment(rawValue: "combo \(entry.combo)"))
            }
        }
    }

    @Test func runningOnlyEntriesFollowFakeRunningAppsAndStayOffFooterPath() {
        let fixture = ControllerFixture()
        let running = FakeRunningApps()
        fixture.controller.runningApps = running
        fixture.core.state.withLock { state in
            state.itemKeys = ["apps:com.apple.Safari"]
            state.rowActions["apps:com.apple.Safari"] = [
                Scripted.openApp,
                RowAction(
                    kind: .quitApp,
                    shortcut: Shortcut(.letter("Q"), hasShift: true, hasControl: true),
                    title: "Quit Application", whileRunning: true),
            ]
        }
        fixture.controller.show()
        fixture.session.textChanged("saf")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: 0)]))
        // Show, typing, delivery and footer must never query running apps.
        #expect(running.instancesCalls == 0)

        // Not running: Quit is absent in ⌘K.
        fixture.controller.openActions()
        #expect(running.instancesCalls == 1)
        #expect(fixture.controller.content.actionList.shown.map(\.action.kind) == [.activate])
        fixture.controller.closeActions()

        // Running: Quit appears on next ⌘K.
        running.byBundleID["com.apple.Safari"] = [FakeRunningHandle(pid: 10, bundleID: "com.apple.Safari")]
        fixture.controller.openActions()
        #expect(running.instancesCalls == 2)
        #expect(fixture.controller.content.actionList.shown.map(\.action.kind) == [.activate, .quitApp])
    }

    @Test func quitHideForceQuitAndRestartBehaviour() {
        let running = FakeRunningApps()
        let a = FakeRunningHandle(
            pid: 1, bundleID: "com.example.App", bundleURL: URL(filePath: "/Applications/Example.app"))
        let b = FakeRunningHandle(
            pid: 2, bundleID: "com.example.App", bundleURL: URL(filePath: "/Applications/Example.app"))
        running.byBundleID["com.example.App"] = [a, b]
        let performer = FakePerformer()
        let ops = FakeFileOperations()
        let scheduler = ManualScheduler()
        let actions = LiveAppActions(
            runningApps: running, performer: performer, fileOperations: ops, scheduler: scheduler,
            log: RecordingLogSink())

        var status: String? = "unset"
        actions.quit(bundleID: "com.example.App", name: "Example") { status = $0 }
        #expect(status == nil)
        #expect(a.terminateCalls == 1 && b.terminateCalls == 1)

        actions.hide(bundleID: "com.example.App", name: "Example") { status = $0 }
        #expect(status == nil)
        #expect(a.hideCalls == 1 && b.hideCalls == 1)

        actions.forceQuit(bundleID: "com.example.App", name: "Example") { status = $0 }
        #expect(status == nil)
        #expect(a.forceTerminateCalls == 1 && b.forceTerminateCalls == 1)

        // Restart reopens once every instance terminates.
        status = "unset"
        actions.restart(bundleID: "com.example.App", name: "Example") { status = $0 }
        a.simulateTermination()
        #expect(performer.opened.isEmpty)
        b.simulateTermination()
        #expect(performer.opened == ["/Applications/Example.app"])
        #expect(status == nil)

        // Restart gives up at deadline when an instance does not exit.
        let stuck = FakeRunningHandle(
            pid: 3, bundleID: "com.example.Stuck", bundleURL: URL(filePath: "/Applications/Stuck.app"))
        running.byBundleID["com.example.Stuck"] = [stuck]
        var timeoutStatus: String?
        actions.restart(bundleID: "com.example.Stuck", name: "Stuck") { timeoutStatus = $0 }
        scheduler.advance(by: LiveAppActions.restartQuitTimeout)
        #expect(timeoutStatus == "Stuck did not quit, so it was not restarted")
    }

    @Test func packageContentsAndRecordingAppActions() {
        let running = FakeRunningApps()
        let performer = FakePerformer()
        let ops = FakeFileOperations()
        let actions = LiveAppActions(
            runningApps: running, performer: performer, fileOperations: ops,
            scheduler: ManualScheduler(), log: RecordingLogSink())
        var status: String? = "unset"
        actions.showPackageContents(revealPath: "/Applications/Safari.app") { status = $0 }
        #expect(status == nil)
        #expect(performer.urls == [URL(filePath: "/Applications/Safari.app/Contents", directoryHint: .isDirectory)])

        let recorder = RecordingAppActions(runningApps: running, probe: TimingProbe(file: nil))
        var recStatus: String? = "unset"
        recorder.quit(bundleID: "com.apple.Safari", name: "Safari") { recStatus = $0 }
        #expect(recStatus == nil)
    }

    @Test func openWithTrashDuplicateTerminalShareAndExclude() {
        let ops = FakeFileOperations()
        let textEdit = URL(filePath: "/System/Applications/TextEdit.app")
        let notes = URL(filePath: "/System/Applications/Notes.app")
        ops.appsForFile = [textEdit, notes]
        ops.defaultApp = textEdit
        let apps = buildOpenWithApps(for: URL(filePath: "/tmp/note.txt"), operations: ops)
        #expect(apps.map(\.name) == ["TextEdit", "Notes"])
        #expect(apps.map(\.isDefault) == [true, false])

        let list = ActionListView(announcer: nil)
        list.show([PanelActionItem(Scripted.openApp)], title: "note.txt")
        list.showOpenWith(apps)
        #expect(list.isShowingOpenWith)
        #expect(list.header.stringValue == "Open With")
        #expect(list.shownApps.count == 2)
        list.returnToActions()
        #expect(!list.isShowingOpenWith)
        #expect(list.header.stringValue == "note.txt")

        let fileActions = LiveFileActions(operations: ops, log: RecordingLogSink())
        var trashResult: (String?, Bool)?
        fileActions.moveToTrash(path: "/tmp/a.txt") { trashResult = ($0, $1) }
        #expect(trashResult?.0 == "Moved to Trash" && trashResult?.1 == true)
        #expect(ops.recycled == [URL(filePath: "/tmp/a.txt")])

        var dupStatus: String?
        fileActions.duplicate(path: "/tmp/a.txt") { dupStatus = $0 }
        #expect(dupStatus == "Duplicated")
        #expect(ops.duplicated == [URL(filePath: "/tmp/a.txt")])

        var termStatus: String?
        fileActions.openInTerminal(path: "/tmp/folder") { termStatus = $0 }
        #expect(termStatus == nil)
        #expect(ops.openedWith.last?.urls == [URL(filePath: "/tmp/folder")])
        #expect(ops.openedWith.last?.app == ops.terminalURL)

        let fixture = ControllerFixture()
        fixture.controller.core = fixture.core
        let share = FakeSharePicker()
        fixture.controller.sharePicker = share
        fixture.core.state.withLock { state in
            state.itemKeys = ["files:/tmp/a.txt"]
            state.rowActions["files:/tmp/a.txt"] = [
                RowAction(kind: .share, title: "Share…"),
                RowAction(kind: .excludeFromIndex, title: "Exclude from Index"),
            ]
        }
        fixture.controller.show()
        fixture.session.textChanged("a")
        fixture.session.deliver(
            FakeBlock(queryNo: 1, blockNo: 1, rows: [ResultRow(title: "a.txt", iconKey: "/tmp/a.txt", kind: 1)]))
        fixture.controller.performEntry(.excludeFromIndex)
        let saved = fixture.core.state.withLock { $0.settings["files.exclude"] }
        #expect(saved == "[\"/tmp/a.txt\"]")

        let filesModel = FilesSettingsModel(core: fixture.core, home: "/Users/test")
        #expect(filesModel.exclude == ["/tmp/a.txt"])
        filesModel.removeExclude("/tmp/a.txt")
        #expect(filesModel.exclude.isEmpty)

        fixture.controller.performEntry(.share)
        #expect(share.shownURLs == [URL(filePath: "/tmp/a.txt")])
        #expect(fixture.controller.isShown)
        share.pendingFinish?(false)
        #expect(fixture.controller.isShown)
        fixture.controller.performEntry(.share)
        share.pendingFinish?(true)
        #expect(!fixture.controller.isShown)
    }

    @Test func clipboardPinnedHeaderPlainPasteKindFilterAndClearUnpinned() async {
        let layout = HomeLayout(rowCount: 3, pinnedClips: 1)
        #expect(
            layout.lines == [
                .header("Pinned"), .row(0), .header("Clipboard History"), .row(1), .row(2),
            ])
        let unpinnedLayout = HomeLayout(rowCount: 2, pinnedClips: 0)
        #expect(unpinnedLayout.lines == [.header("Clipboard History"), .row(0), .row(1)])

        // Plain paste strips htmlPath and rtfPath.
        let paster = FakePaster()
        let executor = ActionExecutor(
            performer: FakePerformer(), runner: FakeRunner(), paster: paster,
            pasteboard: FakePasteboard(), log: RecordingLogSink())
        executor.loadClip = { _ in
            ClipPayload(kind: .text, text: "hello", htmlPath: "/tmp/h.html", rtfPath: "/tmp/r.rtf")
        }
        executor.perform(.pasteClipPlain("abc"), row: nil, origin: .panel)
        #expect(await eventually { paster.clipPastes.count == 1 })
        #expect(paster.clipPastes[0].text == "hello")
        #expect(paster.clipPastes[0].htmlPath == nil)
        #expect(paster.clipPastes[0].rtfPath == nil)

        // ⌘P only runs in clipboard scope; leaving resets filter.
        let fixture = ControllerFixture()
        fixture.controller.show()
        #expect(!fixture.controller.panel.perform(.kindFilter))
        fixture.controller.enter(.clipboard)
        #expect(fixture.controller.panel.canOpenKindFilter?() == true)
        fixture.session.setClipKinds(.image)
        #expect(fixture.core.state.withLock { $0.clipboardKindFilters.last } == .image)
        fixture.controller.leaveScope()
        #expect(fixture.session.clipKinds == [])

        // Clear History uses .unpinned.
        let clipModel = ClipboardSettingsModel(core: fixture.core)
        clipModel.confirmClear()
        let modes = fixture.core.state.withLock { $0.clearClipModes }
        #expect(modes.count == 1)
        if case .unpinned = modes[0] {} else { Issue.record("expected .unpinned clear mode") }
    }

    @Test func audioVolumeBalanceAndMute() {
        let output = FakeAudioOutput()
        output.muted = true
        let ctrl = AudioVolumeController(output: output)
        let up = ctrl.volumeUp()
        #expect(up.failure == nil)
        #expect(output.volumes[0] == 0.5 + AudioVolumeController.volumeStepScalar)
        #expect(!output.muted)

        output.volumes[0] = 0.02
        let down = ctrl.volumeDown()
        #expect(down.failure == nil)
        #expect(output.volumes[0] == 0)

        // Stereo balance preserved when main element is not settable.
        output.mainSettable = false
        output.volumes = [1: 0.25, 2: 0.75]
        let bal = ctrl.volumeUp()
        #expect(bal.failure == nil)
        #expect(output.volumes[1] == 0.3125)
        #expect(output.volumes[2] == 0.8125)

        let m1 = ctrl.toggleMute()
        #expect(m1.failure == nil && output.muted)
        let m2 = ctrl.toggleMute()
        #expect(m2.failure == nil && !output.muted)

        output.device = nil
        #expect(ctrl.volumeUp().failure == AudioVolumeController.noVolumeText)
        #expect(ctrl.toggleMute().failure == AudioVolumeController.noMuteText)
    }

    @Test func mediaKeysAppCommandsAndHiddenFiles() {
        let access = FakeAccess(granted: true)
        let poster = FakePoster()
        let media = MediaKeys(gate: PostEventGate(access: access), poster: poster, log: RecordingLogSink())
        #expect(media.post(commandName: "play_pause") == nil)
        #expect(poster.postedMedia.count == 2)
        #expect(poster.postedMedia[0].keyType == PostedMediaKey.playKeyType && poster.postedMedia[0].keyDown)
        #expect(poster.postedMedia[1].keyType == PostedMediaKey.playKeyType && !poster.postedMedia[1].keyDown)
        #expect(poster.postedMedia[0].userData == OwnEventTag.userData)
        #expect(poster.postedMedia[0].tap == MediaKeys.postTap)

        let denied = FakeAccess(granted: false)
        let deniedMedia = MediaKeys(gate: PostEventGate(access: denied), poster: FakePoster(), log: RecordingLogSink())
        #expect(deniedMedia.post(commandName: "next_track") == PostEventGate.missingText)

        let running = FakeRunningApps()
        let flash = FakeRunningHandle(pid: 999, bundleID: "app.flashlauncher.Flash")
        let finder = FakeRunningHandle(pid: 100, bundleID: "com.apple.finder")
        let safari = FakeRunningHandle(pid: 200, bundleID: "com.apple.Safari")
        let bg = FakeRunningHandle(pid: 300, bundleID: "com.example.Agent", isRegular: false)
        running.all = [flash, finder, safari, bg]
        var hidOthers = 0
        var unhidAll = 0
        let commander = SystemAppCommander(
            runningApps: running, hideOthers: { hidOthers += 1 }, unhideAll: { unhidAll += 1 })
        #expect(commander.quitAllApps() == 1)
        #expect(safari.terminateCalls == 1)
        #expect(finder.terminateCalls == 0 && flash.terminateCalls == 0 && bg.terminateCalls == 0)
        commander.showDesktop()
        commander.unhideAllApps()
        #expect(hidOthers == 1 && unhidAll == 1)

        // Toggle Hidden Files updates preference and relaunches Finder.
        let prefs = FakeFinderPreferences()
        let finderInstance = FakeRunningHandle(
            pid: 100, bundleID: "com.apple.finder", bundleURL: URL(filePath: "/System/Library/CoreServices/Finder.app"))
        running.byBundleID["com.apple.finder"] = [finderInstance]
        let performer = FakePerformer()
        let scheduler = ManualScheduler()
        let hidden = HiddenFilesController(
            preferences: prefs, runningApps: running, performer: performer, scheduler: scheduler,
            log: RecordingLogSink())
        var hiddenStatus: String? = "unset"
        hidden.toggle { hiddenStatus = $0 }
        #expect(prefs.shown)
        #expect(finderInstance.terminateCalls == 1)
        finderInstance.simulateTermination()
        #expect(performer.opened == ["/System/Library/CoreServices/Finder.app"])
        #expect(hiddenStatus == nil)

        // Busy Finder hits deadline.
        let busyFinder = FakeRunningHandle(
            pid: 101, bundleID: "com.apple.finder", bundleURL: URL(filePath: "/System/Library/CoreServices/Finder.app"))
        running.byBundleID["com.apple.finder"] = [busyFinder]
        var busyStatus: String?
        hidden.toggle { busyStatus = $0 }
        scheduler.advance(by: HiddenFilesController.finderRelaunchTimeout)
        #expect(busyStatus == HiddenFilesController.busyFinderText)
    }
}
