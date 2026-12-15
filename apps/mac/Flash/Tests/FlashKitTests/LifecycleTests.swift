import AppKit
import Carbon.HIToolbox
import FlashCore
import Synchronization
import Testing

@testable import FlashKit

/// A Spotlight query that finishes at once with fixed hits.
@MainActor
final class FinishedQuery: ApplicationQuery {
    let paths: [String]
    init(_ paths: [String]) { self.paths = paths }
    func start(finished: @escaping @MainActor ([String]) -> Void) -> Bool {
        finished(paths)
        return true
    }
    func stop() {}
}

/// A Spotlight query that is still gathering when the app quits.
@MainActor
final class EndlessQuery: ApplicationQuery {
    func start(finished: @escaping @MainActor ([String]) -> Void) -> Bool { true }
    func stop() {}
}

/// Holds the first directory listing until the test opens the gate, so a quit lands inside the
/// start-up scan.
final class GatedFileSystem: BundleFileSystem {
    private let inner = fixtureFileSystem()
    private let gate = DispatchSemaphore(value: 0)
    private let reached = Mutex(false)
    private let done = Mutex(false)

    var listing: Bool { reached.withLock { $0 } }
    var isFinished: Bool { done.withLock { $0 } }

    func open() { gate.signal() }

    func list(_ directory: String) -> [String] {
        reached.withLock { $0 = true }
        gate.wait()
        gate.signal()
        let result = inner.list(directory)
        done.withLock { $0 = true }
        return result
    }

    func isDirectory(_ path: String) -> Bool { inner.isDirectory(path) }
    func plistModifiedMs(_ bundle: String) -> Int64? { inner.plistModifiedMs(bundle) }
    func bundleModifiedMs(_ bundle: String, executable: String?) -> Int64? {
        inner.bundleModifiedMs(bundle, executable: executable)
    }
    func read(_ bundle: String) -> Result<BundleRecord, BundleSkip> { inner.read(bundle) }
}

/// What happened at quit, in order.
final class OrderLog: Sendable {
    private let stored = Mutex<[String]>([])
    func append(_ line: String) { stored.withLock { $0.append(line) } }
    var lines: [String] { stored.withLock { $0 } }
}

/// A delegate whose core and log report quit order to `order`.
@MainActor
func orderedDelegate(
    _ scratch: Scratch, order: OrderLog, roots: [String] = [],
    useMainScheduler: Bool = false, edit: (inout AppServices) -> Void = { _ in }
) -> AppDelegate {
    var services = DelegateHarness(scratch: scratch, roots: roots).services
    services.makeCore = { (_, _) throws(FlashError) -> CoreClient in
        FakeCore(freed: { order.append("core freed") })
    }
    services.shutdownLog = { order.append("log shutdown") }
    if useMainScheduler { services.scheduler = MainScheduler() }
    edit(&services)
    return AppDelegate(services: services)
}

/// An app delegate wired to fakes and scratch folders.
@MainActor
final class DelegateHarness {
    let scratch: Scratch
    let core = FakeCore()
    let registrar = FakeRegistrar()
    let scheduler = ManualScheduler()
    let notifications = NotificationCenter()
    let log = RecordingLogSink()
    let platform = FakePlatform()
    let access = FakeAccess(granted: true)
    let poster = FakePoster()
    let pasteboard = FakePasteboard()
    let activator = FakeActivator()
    let keyMonitor = FakeKeyMonitor()
    let store = MemoryStore()
    /// The hosted windows put in front; none reaches the screen of the Mac the tests run on.
    private(set) var ordered: [String] = []
    var services: AppServices
    private(set) var terminated = false
    var retainedScratches: [Scratch] = []

    init(scratch: Scratch, roots: [String] = []) {
        self.scratch = scratch
        let core = self.core
        let platform = self.platform
        let access = self.access
        let poster = self.poster
        let pasteboard = self.pasteboard
        let activator = self.activator
        let data = scratch.url.appending(path: "data")
        services = AppServices(
            arguments: ["Flash", "--data-dir", data.path(percentEncoded: false), "--cache-dir", scratch.sub("cache")],
            defaultPaths: DataPaths(
                dataFolder: scratch.url.appending(path: "default-data"),
                cache: scratch.url.appending(path: "default-cache")),
            log: log,
            initializeLog: { _ in true },
            shutdownLog: {},
            abiVersion: { 1 },
            buildVersion: { "test" },
            makeCore: { (_, _) throws(FlashError) -> CoreClient in core },
            registrar: registrar,
            workspaceCenter: notifications,
            scheduler: scheduler,
            performer: FakePerformer(),
            announcer: RecordingAnnouncer(),
            roots: AppRoots(paths: roots, home: "/flash-test-home"),
            fileSystem: fixtureFileSystem(),
            applicationQuery: { FinishedQuery([]) },
            makeWatcher: { paths, onEvents in FolderWatcher(paths: paths, onEvents: onEvents) },
            iconDrawer: CountingDrawer(),
            processes: { [] },
            presenter: { FakePresenter() },
            terminate: {},
            systemPlatform: platform,
            appleEventPlatform: platform,
            postEventAccess: access,
            poster: poster,
            pasteboard: pasteboard,
            activator: activator,
            orderWindow: { _ in },
            makeLoginItem: { _ in FakeLoginItem() },
            makeStore: { [store] _ in store },
            keyMonitor: { [keyMonitor] in keyMonitor },
            symbolicHotKeys: { [] },
            bundleVersion: "0.1.0",
            releaseNotes: "## 0.1.0 (2026-11-26)\n- First")
        services.terminate = { [weak self] in self?.terminated = true }
        // The first-launch welcome window has its own tests; the others start as a second launch.
        store.set("1", forKey: WelcomeModel.storeKey)
        services.orderWindow = { [weak self] window in self?.ordered.append(window.identifier?.rawValue ?? "") }
    }

    func start() -> AppDelegate {
        let delegate = AppDelegate(services: services)
        delegate.start()
        return delegate
    }
}

@MainActor
@Suite struct LifecycleTests {
    @Test func dataPathsDefaultToApplicationSupportAndCaches() {
        let paths = DataPaths.defaults()
        let home = FileManager.default.homeDirectoryForCurrentUser.path(percentEncoded: false)
        #expect(paths.dataFolder.path(percentEncoded: false).hasPrefix(home))
        #expect(paths.dataFolder.path(percentEncoded: false).hasSuffix("Library/Application Support/flash/"))
        #expect(paths.cache.path(percentEncoded: false).hasSuffix("Library/Caches/flash/"))
        #expect(paths.logs.lastPathComponent == "logs")
        #expect(paths.icons.path(percentEncoded: false).hasSuffix("Library/Caches/flash/icons/"))
        #expect(paths.timingFile == nil)
        #expect(paths.hotkeyOption == .exclusive)
        #expect(!paths.hasCustomDataDirectory)
    }

    @Test func argumentsOverrideDataCacheAndTiming() {
        let paths = DataPaths.resolve(arguments: [
            "Flash", "-NSDocumentRevisionsDebugMode", "YES", "--data-dir", "/d", "--cache-dir", "/c", "--timing-file",
            "/t.log", "--hotkey-options", "none", "--unknown",
        ])
        #expect(paths.dataFolder.path(percentEncoded: false) == "/d/")
        #expect(paths.cache.path(percentEncoded: false) == "/c/")
        #expect(paths.timingFile?.path(percentEncoded: false) == "/t.log")
        #expect(paths.hotkeyOption == HotKeyOption.none)
        #expect(paths.hasCustomDataDirectory)
        // `--hotkey-options` counts only with `--timing-file`: a normal launch is always exclusive.
        let plain = DataPaths.resolve(arguments: ["Flash", "--hotkey-options", "none"])
        #expect(plain.hotkeyOption == .exclusive)
    }

    @Test func coreStartFailureShowsTheMessageAndKeepsRunning() async throws {
        let scratch = Scratch("core-fails")
        let notAFolder = scratch.url.appending(path: "data")
        try Data("not a folder".utf8).write(to: notAFolder)
        let harness = DelegateHarness(scratch: scratch, roots: [scratch.sub("Applications")])
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(dataDirectory: directory, decimalSeparator: .dot, onEvent: handler)
        }
        let delegate = harness.start()
        let error = try #require(delegate.model.startError)
        // A file where the data folder belongs is the core's Io error, named with the folder.
        #expect(
            error
                == StatusText.coreFailed(
                    FlashError(kind: .io, message: ""), dataFolder: notAFolder.path(percentEncoded: false) + "/"))
        #expect(error.contains("is not writable"))
        #expect(delegate.core == nil)
        // The default hotkey is still registered, so the panel can say why.
        #expect(harness.registrar.registrations.first?.keyCode == 0x31)
        #expect(delegate.discovery?.catalog == nil)
        #expect(delegate.discovery?.spotlight == nil)
        #expect(delegate.discovery?.watcher == nil)
        let controller = try #require(delegate.controller)
        controller.show()
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == error)
        #expect(delegate.model.menuItems.contains(.status(error)))
        #expect(!harness.terminated)
        delegate.shutdown()
    }

    @Test func errorKindsHaveTheirMessages() {
        let folder = "/Users/x/Library/Application Support/flash"
        #expect(
            StatusText.coreFailed(FlashError(kind: .databaseTooNew, message: "m"), dataFolder: folder)
                == "Flash could not start: flash.db was written by a newer Flash; it was left untouched")
        #expect(
            StatusText.coreFailed(FlashError(kind: .io, message: "m"), dataFolder: folder)
                == "Flash could not start: the data folder \(folder) is not writable")
        #expect(
            StatusText.coreFailed(
                FlashError(kind: .databaseCorrupt, message: "the database is damaged"), dataFolder: folder)
                == "Flash could not start: the database is damaged")
        #expect(StatusText.versionMismatch == "Flash and its core do not match; reinstall Flash")
        let space = try? Combo(parsing: "alt+Space")
        #expect(HotKeyState.taken(space!).message == "Option+Space is used by another app. Choose another shortcut.")
        #expect(HotKeyState.failed(space!, -50).message == "Option+Space could not be registered (error -50)")
        #expect(HotKeyState.unsupported("alt+F21").message == "alt+F21 is not supported on Mac")
        #expect(StatusText.appCouldNotOpen == "That app could not be opened")
        #expect(StatusText.appGone == "That app is no longer there")
        #expect(
            StatusText.backgroundError(FlashError(kind: .configInvalid, message: "config.toml line 3"))
                == "Flash had a problem: config.toml line 3")
        #expect(StatusText.noResults == "No results")
        for text in [StatusText.versionMismatch, StatusText.backgroundError(FlashError(kind: .io, message: "x"))] {
            #expect(text.contains("Flash"))
            #expect(!text.contains("flash ") || text.contains("flash.db"))
        }
    }

    @Test func menuContentsForEachState() throws {
        let model = AppModel()
        let titles = { model.menuItems.map(\.title) }
        #expect(
            titles() == [
                "Open Flash (Option+Space)", "Expand Snippets", "Welcome to Flash…", "Settings…", "Open Log Folder",
                "Quit Flash",
            ])
        model.startError = "Flash could not start: x"
        #expect(
            titles() == [
                "Open Flash (Option+Space)", "Expand Snippets", "Welcome to Flash…", "Settings…",
                "Flash could not start: x", "Open Log Folder", "Quit Flash",
            ])
        model.startError = nil
        let combo = try Combo(parsing: "alt+Space")
        model.hotkeyState = .taken(combo)
        #expect(model.statusLine == "Option+Space is used by another app. Choose another shortcut.")
        model.hotkeyState = .failed(combo, -9879)
        #expect(model.statusLine == "Option+Space could not be registered (error -9879)")
        model.hotkeyState = .registered(combo)
        model.backgroundError = "Flash had a problem: y"
        #expect(
            titles() == [
                "Open Flash (Option+Space)", "Expand Snippets", "Welcome to Flash…", "Settings…",
                "Flash had a problem: y", "Open Log Folder", "Quit Flash",
            ])
    }

    /// The known-apps note sits below the status line in the menu and never takes its place.
    @Test func menuShowsTheKnownHolderNoteBelowTheStatus() throws {
        let model = AppModel()
        let note = "Alfred 5 also uses Option+Space. Choose another shortcut in one of them."
        model.hotkeyNote = note
        #expect(model.statusLine == nil)
        #expect(
            model.menuItems == [
                .open(title: "Open Flash (Option+Space)"), .expandSnippets(on: true), .welcome, .settings, .note(note),
                .openLogFolder, .quit,
            ])
        model.backgroundError = "Flash had a problem: y"
        #expect(model.statusLine == "Flash had a problem: y")
        #expect(
            model.menuItems.map(\.title) == [
                "Open Flash (Option+Space)", "Expand Snippets", "Welcome to Flash…", "Settings…",
                "Flash had a problem: y", note, "Open Log Folder", "Quit Flash",
            ])
    }

    /// Alfred in a root raises the note for the registered default combo: in the menu, once in the
    /// panel, never in the log, and it follows the registered combo.
    @Test func knownHolderInARootShowsTheMenuNote() async throws {
        let scratch = Scratch("known-holder-root")
        let alfred = "/flash-test-apps/Alfred 5.app"
        let harness = DelegateHarness(scratch: scratch, roots: ["/flash-test-apps"])
        harness.services.fileSystem = MemoryFileSystem([
            alfred: bundleRecord("com.runningwithcrayons.Alfred", "Alfred 5", at: alfred, isAgent: true)
        ])
        let delegate = AppDelegate(services: harness.services)
        #expect(await startAndSettle(delegate))
        let note = "Alfred 5 also uses Option+Space. Choose another shortcut in one of them."
        #expect(delegate.model.hotkeyNote == note)
        #expect(delegate.model.menuItems.map(\.title).contains(note))
        #expect(delegate.model.statusLine == nil)
        // Shown once in the panel, at the next show.
        #expect(delegate.controller?.statusLine == note)
        #expect(harness.log.count { $0.contains("Alfred") || $0.contains("Option") || $0.contains("crayons") } == 0)
        func change(_ fragment: String, scripted: [OSStatus] = []) {
            harness.registrar.scripted = scripted
            harness.core.state.withLock { $0.settings["commands.launcher_hotkey"] = fragment }
            delegate.handle(.settingsChanged(section: "commands"))
        }
        change("\"ctrl+alt+Space\"")
        #expect(delegate.model.hotkeyNote == nil)
        change("\"alt+Space\"")
        #expect(delegate.model.hotkeyNote == note)
        // A taken change keeps Option+Space registered, but its own message is what the user acts on.
        change("\"ctrl+KeyK\"", scripted: [OSStatus(eventHotKeyExistsErr)])
        #expect(delegate.model.hotkeyNote == nil)
        delegate.shutdown()
    }

    /// Once the panel has shown the note, it is never raised again for that app and combo, also
    /// after a relaunch.
    @Test func knownAppConflictNoteShowsOnce() async throws {
        let scratch = Scratch("known-holder-once")
        let alfred = "/flash-test-apps/Alfred 5.app"
        let harness = DelegateHarness(scratch: scratch, roots: ["/flash-test-apps"])
        harness.services.fileSystem = MemoryFileSystem([
            alfred: bundleRecord("com.runningwithcrayons.Alfred", "Alfred 5", at: alfred, isAgent: true)
        ])
        func launch() async -> AppDelegate {
            let delegate = AppDelegate(services: harness.services)
            _ = await startAndSettle(delegate)
            return delegate
        }
        let first = await launch()
        let note = "Alfred 5 also uses Option+Space. Choose another shortcut in one of them."
        #expect(first.model.hotkeyNote == note)
        #expect(harness.store.string(forKey: "knownHotkeyNote.alfred.Space.\(UInt32(optionKey))") == nil)
        let controller = try #require(first.controller)
        controller.show()
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == note)
        controller.hide(.escape)
        #expect(harness.store.string(forKey: "knownHotkeyNote.alfred.Space.\(UInt32(optionKey))") != nil)
        // Shown once means once in this process too: the second show is the empty window again and
        // the menu drops the note.
        #expect(first.model.hotkeyNote == nil)
        #expect(!first.model.menuItems.contains(.note(note)))
        controller.show()
        #expect(controller.statusLine == nil)
        #expect(controller.content.content != .message)
        controller.hide(.escape)
        first.shutdown()
        let second = await launch()
        #expect(second.model.hotkeyNote == nil)
        #expect(second.controller?.statusLine == nil)
        second.shutdown()
    }

    /// A more serious line that covers the note at a show means the note was not seen: it waits for
    /// a show that really displays it.
    @Test func knownAppNoteMaskedByAnotherLineWaitsForItsOwnShow() async throws {
        let scratch = Scratch("known-holder-masked")
        let alfred = "/flash-test-apps/Alfred 5.app"
        let harness = DelegateHarness(scratch: scratch, roots: ["/flash-test-apps"])
        harness.services.fileSystem = MemoryFileSystem([
            alfred: bundleRecord("com.runningwithcrayons.Alfred", "Alfred 5", at: alfred, isAgent: true)
        ])
        let delegate = AppDelegate(services: harness.services)
        #expect(await startAndSettle(delegate))
        let key = "knownHotkeyNote.alfred.Space.\(UInt32(optionKey))"
        let note = "Alfred 5 also uses Option+Space. Choose another shortcut in one of them."
        let controller = try #require(delegate.controller)
        let executor = try #require(delegate.executor)
        executor.onStatus?("That link could not be opened", .link, .hotkey)
        controller.show()
        #expect(controller.content.message.stringValue == "That link could not be opened")
        controller.hide(.escape)
        #expect(harness.store.string(forKey: key) == nil, "the note was covered")
        #expect(delegate.model.hotkeyNote == note)
        executor.onStatus?(nil, .link, .hotkey)
        controller.show()
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == note)
        controller.hide(.escape)
        #expect(harness.store.string(forKey: key) != nil)
        delegate.shutdown()
    }

    /// "Found N apps" ("Found 1 app") is a note for the next look at the panel, not a lasting state: after the panel
    /// hid once, the empty window is back.
    @Test func reloadAppsLineClearsWhenThePanelHides() async throws {
        let scratch = Scratch("reload-line")
        let notes = "/flash-test-apps/Notes.app"
        let harness = DelegateHarness(scratch: scratch, roots: ["/flash-test-apps"])
        harness.services.fileSystem = MemoryFileSystem([notes: bundleRecord("com.apple.Notes", "Notes", at: notes)])
        let delegate = AppDelegate(services: harness.services)
        #expect(await startAndSettle(delegate))
        let controller = try #require(delegate.controller)
        let executor = try #require(delegate.executor)
        executor.perform(.flashCommand("reload_apps"), row: nil, origin: .hotkey)
        #expect(await eventually { delegate.model.statusLine == "Found 1 app" })
        controller.show()
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == "Found 1 app")
        controller.hide(.escape)
        #expect(delegate.model.statusLine == nil)
        #expect(controller.statusLine == nil)
        controller.show()
        #expect(controller.content.content != .message)
        #expect(controller.session.showsHome)
        controller.hide(.escape)
        delegate.shutdown()
    }

    /// A known holder found only by Spotlight raises the note too.
    @Test func knownHolderFromSpotlightShowsTheMenuNote() async throws {
        let scratch = Scratch("known-holder-spotlight")
        let gemini = "/flash-test-other/Gemini.app"
        let harness = DelegateHarness(scratch: scratch, roots: ["/flash-test-apps"])
        harness.services.fileSystem = MemoryFileSystem([
            gemini: bundleRecord("com.google.GeminiMacOS", "Gemini", at: gemini)
        ])
        harness.services.applicationQuery = { FinishedQuery([gemini]) }
        let delegate = AppDelegate(services: harness.services)
        #expect(await startAndSettle(delegate))
        #expect(await eventually { delegate.model.hotkeyNote != nil })
        #expect(delegate.model.hotkeyNote == "Gemini also uses Option+Space. Choose another shortcut in one of them.")
        delegate.shutdown()
    }

    @Test func menuBarRemovalKeepsRunningAndReopenShowsThePanel() async throws {
        let scratch = Scratch("menu-bar")
        let harness = DelegateHarness(scratch: scratch)
        let delegate = harness.start()
        delegate.model.isMenuBarInserted = false
        #expect(!harness.terminated)
        #expect(harness.log.count { $0.contains("menu bar item was removed") } == 1)
        #expect(delegate.applicationShouldHandleReopen(NSApplication.shared, hasVisibleWindows: false) == false)
        #expect(delegate.model.isMenuBarInserted)
        #expect(delegate.controller?.isShown == true)
        delegate.shutdown()
    }

    @Test func quitFreesTheCoreBeforeLogShutdown() async throws {
        let scratch = Scratch("quit-order")
        let order = OrderLog()
        let delegate = orderedDelegate(scratch, order: order)
        // Let the start-up work finish, so no task still holds the catalog.
        #expect(await startAndSettle(delegate))
        delegate.shutdown()
        #expect(order.lines == ["core freed", "log shutdown"], "\(order.lines)")
    }

    @Test func quitWhileSpotlightGathersFreesTheCoreBeforeLogShutdown() async throws {
        let scratch = Scratch("quit-spotlight")
        let order = OrderLog()
        let delegate = orderedDelegate(scratch, order: order, useMainScheduler: true) {
            $0.applicationQuery = { EndlessQuery() }
        }
        delegate.start()
        #expect(await eventually { delegate.discovery?.spotlight?.isRunning == true })
        delegate.shutdown()
        // Read at once: the app exits right after applicationWillTerminate returns.
        #expect(order.lines == ["core freed", "log shutdown"], "\(order.lines)")
    }

    @Test func quitDuringTheStartUpScanFreesTheCoreBeforeLogShutdown() async throws {
        let scratch = Scratch("quit-scan")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "One", id: "com.example.one")
        let order = OrderLog()
        let gated = GatedFileSystem()
        // Never leave the scan thread parked, even when an expectation above the explicit open fails.
        defer { gated.open() }
        let delegate = orderedDelegate(scratch, order: order, roots: [root], useMainScheduler: true) {
            $0.fileSystem = gated
        }
        delegate.start()
        #expect(await eventually { gated.listing })
        delegate.shutdown()
        #expect(order.lines == ["core freed", "log shutdown"], "\(order.lines)")
        gated.open()
        // The scan ends on a closed catalog and sends nothing to a freed core.
        #expect(await eventually { gated.isFinished })
        #expect(order.lines == ["core freed", "log shutdown"], "\(order.lines)")
    }

    @Test func menuNamesTheHotkeyThatIsRegistered() async throws {
        let scratch = Scratch("menu-hotkey")
        let harness = DelegateHarness(scratch: scratch)
        let delegate = harness.start()
        let title = { delegate.model.menuItems.first?.title }
        #expect(title() == "Open Flash (Option+Space)")
        func change(_ fragment: String, scripted: [OSStatus] = []) {
            harness.registrar.scripted = scripted
            harness.core.state.withLock { $0.settings["commands.launcher_hotkey"] = fragment }
            delegate.handle(.settingsChanged(section: "commands"))
        }
        // A taken combo keeps Option+Space registered; the menu names that one.
        change("\"ctrl+KeyK\"", scripted: [OSStatus(eventHotKeyExistsErr)])
        #expect(delegate.hotkeys?.registered?.text == "alt+Space")
        #expect(title() == "Open Flash (Option+Space)")
        #expect(delegate.model.statusLine == "Control+K is used by another app. Choose another shortcut.")
        change("\"alt+F22\"")
        #expect(title() == "Open Flash (Option+Space)")
        #expect(delegate.model.statusLine == "alt+F22 is not supported on Mac")
        change("\"ctrl+KeyK\"")
        #expect(title() == "Open Flash (Control+K)")
        #expect(delegate.model.statusLine == nil)
        delegate.shutdown()
        // Nothing registered: no combo is named.
        let other = DelegateHarness(scratch: Scratch("menu-hotkey-none"))
        other.registrar.scripted = [OSStatus(eventHotKeyExistsErr)]
        let none = other.start()
        #expect(none.model.menuItems.first?.title == "Open Flash")
        none.shutdown()
    }

    @Test func secondInstanceIsFoundByExecutablePathOrName() {
        let me = getuid()
        let bundle = ProcessEntry(
            pid: 10, path: "/Applications/Flash.app/Contents/MacOS/Flash", name: "Flash", uid: me)
        let bare = ProcessEntry(
            pid: 11, path: "/Users/x/flash/apps/mac/Flash/.build/debug/Flash", name: "Flash", uid: me)
        let other = ProcessEntry(
            pid: 12, path: "/Applications/Flashcards.app/Contents/MacOS/Flashcards", name: "Flashcards", uid: me)
        #expect(otherFlashRunning(in: [bundle, other], ownPID: 99))
        #expect(otherFlashRunning(in: [bare], ownPID: 99))
        #expect(!otherFlashRunning(in: [other], ownPID: 99))
        #expect(!otherFlashRunning(in: [bundle], ownPID: 10))
        // Another user's Flash, under fast user switching, has its own data folder and session.
        var someoneElse = bundle
        someoneElse.uid = me &+ 1
        #expect(!otherFlashRunning(in: [someoneElse], ownPID: 99))
        var unknown = bundle
        unknown.uid = nil
        #expect(!otherFlashRunning(in: [unknown], ownPID: 99))
        // The live list reads this test process with its owner.
        #expect(liveProcesses().contains { $0.pid == getpid() && $0.uid == me })
        // The live list reads this test process itself.
        #expect(liveProcesses().contains { $0.pid == getpid() })
    }

    @Test func secondLaunchWithDefaultDataFolderQuits() {
        let scratch = Scratch("second")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = ["Flash"]
        harness.services.processes = {
            [ProcessEntry(pid: 1, path: "/Applications/Flash.app/Contents/MacOS/Flash", name: "Flash", uid: getuid())]
        }
        let delegate = harness.start()
        #expect(harness.terminated)
        #expect(delegate.core == nil)
        #expect(harness.log.count { $0.contains("another Flash is running") } == 1)
    }
}
