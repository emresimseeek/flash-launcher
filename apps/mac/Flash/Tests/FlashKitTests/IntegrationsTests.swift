import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@MainActor
private final class SpyPerformer: ActionPerformer {
    var openedInApp: [(urls: [URL], appURL: URL, mode: OpenInAppMode)] = []

    func openApplication(at path: String, completion: @escaping @MainActor @Sendable ((any Error)?) -> Void) {
        completion(nil)
    }

    func open(_ url: URL) -> Bool { true }
    func reveal(_ urls: [URL]) {}

    func open(
        _ urls: [URL], inApplicationAt appURL: URL, mode: OpenInAppMode,
        completion: @escaping @MainActor @Sendable ((any Error)?) -> Void
    ) {
        openedInApp.append((urls, appURL, mode))
        completion(nil)
    }
}

@MainActor
private func makeSession(_ core: FakeCore) -> SearchSession {
    SearchSession(core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
}

@MainActor
struct IntegrationsTests {
    @Test func anEmptyProjectsQueryShowsTheCoreBlock() {
        let core = FakeCore()
        let session = makeSession(core)
        session.enter(.projects)
        let qno = session.latestQueryNo
        let block = FakeBlock(
            queryNo: qno, blockNo: 1,
            rows: [
                ResultRow(
                    title: "flash", subtitle: "Cursor · ~/code", iconKey: "/tmp/flash", kind: ResultRow.projectKind)
            ]
        )
        session.deliver(block)
        #expect(session.rowCount == 1)
        #expect(session.selectedRow?.title == "flash")
    }

    @Test func aStaleEmptyProjectsQueryRunsAgain() {
        let core = FakeCore()
        let session = makeSession(core)
        session.enter(.projects)
        let firstQ = session.latestQueryNo
        session.deliver(
            FakeBlock(
                queryNo: firstQ, blockNo: 1,
                rows: [
                    ResultRow(
                        title: "Reading recent projects\u{2026}", iconKey: "projects.loading",
                        kind: ResultRow.commandKind)
                ]
            )
        )
        #expect(session.rowCount == 1)

        session.resultsStale(visible: true)
        let secondQ = session.latestQueryNo
        #expect(secondQ > firstQ)
        session.deliver(
            FakeBlock(
                queryNo: secondQ, blockNo: 2,
                rows: [ResultRow(title: "alpha", iconKey: "/tmp/alpha", kind: ResultRow.projectKind)]
            )
        )
        #expect(session.selectedRow?.title == "alpha")
    }

    @Test func aStaleRerunKeepsTheSelectedProjectWhenItsRowMoves() {
        let core = FakeCore()
        core.state.withLock {
            $0.keysByBlock[1] = ["projects:a:/p0", "projects:a:/p1", "projects:a:/p2"]
            $0.keysByBlock[2] = [
                "projects:a:/p0", "projects:a:/p1", "projects:a:/p3", "projects:a:/p4", "projects:a:/p2",
            ]
        }
        let session = makeSession(core)
        session.enter(.projects)
        let q1 = session.latestQueryNo
        session.deliver(FakeBlock(queryNo: q1, blockNo: 1, titles: ["p0", "p1", "p2"]))
        session.moveSelection(by: 2)
        #expect(session.selection == 2)

        session.resultsStale(visible: true)
        let q2 = session.latestQueryNo
        session.deliver(FakeBlock(queryNo: q2, blockNo: 2, titles: ["p0", "p1", "p3", "p4", "p2"]))
        #expect(session.selection == 4)
    }

    @Test func aCompactHideReleasesTheScope() {
        let core = FakeCore()
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler
            )
        )
        controller.core = core
        controller.session.isExpanded = false
        controller.show()
        controller.enter(.projects)
        #expect(controller.session.scope == .projects)
        controller.hide(.escape)
        #expect(core.scopeLeftCalls.contains(.projects))
    }

    @Test func openInAppReachesPerformerAndRecorderWithoutStat() {
        let spy = SpyPerformer()
        let executor = ActionExecutor(
            performer: spy,
            runner: FakeRunner(),
            paster: FakePaster(),
            pasteboard: FakePasteboard(),
            log: RecordingLogSink()
        )
        executor.perform(
            .openInApp(mode: .documents, app: "/Applications/Visual Studio Code.app", paths: ["/nonexistent/proj"]),
            row: nil,
            origin: .panel
        )
        #expect(spy.openedInApp.count == 1)
        #expect(spy.openedInApp[0].mode == .documents)
        #expect(
            spy.openedInApp[0].appURL.path(percentEncoded: false)
                .trimmingCharacters(in: CharacterSet(charactersIn: "/"))
                == "Applications/Visual Studio Code.app")
        #expect(spy.openedInApp[0].urls.map { $0.path(percentEncoded: false) } == ["/nonexistent/proj"])

        let tempFile = FileManager.default.temporaryDirectory.appending(
            path: "flash-int1-probe-\(UUID().uuidString).log")
        defer { try? FileManager.default.removeItem(at: tempFile) }
        let probe = TimingProbe(file: tempFile)
        let recorder = RecordingPerformer(inner: spy, probe: probe)
        recorder.open(
            [URL(filePath: "/tmp/a")], inApplicationAt: URL(filePath: "/Applications/VSCode.app"), mode: .documents
        ) { _ in }
        probe.flush()
        let text = (try? String(contentsOf: tempFile, encoding: .utf8)) ?? ""
        #expect(text.contains("open_in_app documents 1"))
    }

    @Test func xcodeRecentsDecodesKeyedArchiveAndRejectsCorruptData() throws {
        let tempRoot = FileManager.default.temporaryDirectory.appending(
            path: "flash-xcode-sfl-\(UUID().uuidString)", directoryHint: .isDirectory
        )
        let folderA = tempRoot.appending(path: "Alpha.xcodeproj", directoryHint: .isDirectory)
        let folderB = tempRoot.appending(path: "Beta.xcodeproj", directoryHint: .isDirectory)
        let sflDir = tempRoot.appending(path: "sfl", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: folderA, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: folderB, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: sflDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempRoot) }

        let bmA = try folderA.bookmarkData(options: [], includingResourceValuesForKeys: [.pathKey], relativeTo: nil)
        let bmB = try folderB.bookmarkData(options: [], includingResourceValuesForKeys: [.pathKey], relativeTo: nil)
        let rootObj: NSDictionary = [
            "items": [
                ["Bookmark": bmA] as NSDictionary,
                ["Bookmark": bmB] as NSDictionary,
            ] as NSArray
        ]
        let archived = try NSKeyedArchiver.archivedData(withRootObject: rootObj, requiringSecureCoding: false)
        try archived.write(to: sflDir.appending(path: "com.apple.dt.xcode.sfl4"))

        let paths = XcodeRecents.recentPaths(in: sflDir)
        #expect(paths.count == 2)
        #expect(paths[0].hasSuffix("/Alpha.xcodeproj"))
        #expect(paths[1].hasSuffix("/Beta.xcodeproj"))

        #expect(XcodeRecents.decodePaths(from: Data("not an archive".utf8)).isEmpty)
        #expect(XcodeRecents.isValidSupplyPath("/tmp/Alpha.xcodeproj"))
        #expect(!XcodeRecents.isValidSupplyPath("relative/Alpha.xcodeproj"))
        #expect(!XcodeRecents.isValidSupplyPath("/tmp/Alpha.xcodeproj/"))
        #expect(!XcodeRecents.isValidSupplyPath("/"))
        #expect(!XcodeRecents.isValidSupplyPath("/tmp/\0bad"))
        #expect(!XcodeRecents.isValidSupplyPath("/" + String(repeating: "a", count: 4096)))
    }

    @Test func appsChangedTriggersPresenceRefreshAndReloadsSettingsCommands() async throws {
        let scratch = Scratch("int-apps-changed")
        let core = try Core(dataDirectory: scratch.url, features: [.integrations]) { _ in }
        try core.setSetting("projects.enabled", "true")

        let appsDir = scratch.url.appending(path: "Apps", directoryHint: .isDirectory)
        try FileManager.default.createDirectory(at: appsDir, withIntermediateDirectories: true)

        var services = AppServices.live()
        services.roots = AppRoots(
            paths: [appsDir.path(percentEncoded: false)], home: scratch.url.path(percentEncoded: false))
        services.applicationQuery = { FinishedQuery([]) }
        services.workspaceCenter = NotificationCenter()
        services.log = RecordingLogSink()
        let discovery = AppDiscovery()
        let settings = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        #expect(!settings.commandRows.contains { $0.key == "commands:projects.search" })

        var updateCount = 0
        var isSettled = false
        let icons = IconCache(folder: scratch.url.appending(path: "icons", directoryHint: .isDirectory))
        discovery.start(
            core: core,
            icons: icons,
            services: services,
            probe: TimingProbe(file: nil),
            onReady: {},
            onSettled: { isSettled = true },
            onKnownHoldersUpdated: {
                updateCount += 1
                settings.reloadCommandList()
            }
        )
        #expect(await eventually { isSettled })
        let updatesAfterInitial = updateCount
        #expect(!settings.commandRows.contains { $0.key == "commands:projects.search" })

        // Install VS Code into the watched folder and trigger reloadApps (sends appsChanged).
        writeBundle(in: appsDir.path(percentEncoded: false), name: "Visual Studio Code", id: "com.microsoft.VSCode")
        discovery.reloadApps(model: AppModel(), log: RecordingLogSink(), onStatusChanged: {})

        #expect(await eventually { updateCount > updatesAfterInitial })
        #expect(discovery.installedApps.contains { $0.id == "com.microsoft.VSCode" })
        #expect(settings.commandRows.contains { $0.key == "commands:projects.search" })
        discovery.stop(workspaceCenter: services.workspaceCenter)
    }

    @Test func labelsSymbolsAndSettingsKeysExist() {
        #expect(kindLabel(for: ResultRow.projectKind) == "Project")
        #expect(kindLabel(for: ResultRow.noteKind) == "Note")
        for key in [
            "projects.search", "obsidian.search", "projects.loading", "obsidian.loading",
            "obsidian.daily", "obsidian.create", "obsidian.access",
        ] {
            #expect(
                CommandSymbols.byIconKey[key] != nil || CommandSymbols.byRowIconKey[key] != nil,
                "missing symbol for \(key)")
        }

        let core = FakeCore()
        let model = SettingsModel(core: core, loginItem: FakeLoginItem(), store: MemoryStore(), recorder: nil)
        model.setProjectsEnabled(true)
        model.setObsidianEnabled(true)
        let writes = core.state.withLock { $0.setSettings }
        #expect(writes.contains { $0.0 == "projects.enabled" && $0.1 == "true" })
        #expect(writes.contains { $0.0 == "obsidian.enabled" && $0.1 == "true" })
    }
}
