import AppKit
import Darwin
import FlashCore
import Foundation
import ImageIO
import Synchronization
import Testing
import UniformTypeIdentifiers

@testable import FlashKit

private final class RecordingListing: ScreenshotListing, @unchecked Sendable {
    let entriesByFolder = Mutex<[String: [ScreenshotDirEntry]]>([:])
    let calls = Mutex<[String]>([])

    init(_ entriesByFolder: [String: [ScreenshotDirEntry]] = [:]) {
        self.entriesByFolder.withLock { $0 = entriesByFolder }
    }

    func listImages(in folder: String, diskStat: any DiskStat) -> [ScreenshotDirEntry] {
        calls.withLock { $0.append(folder) }
        return entriesByFolder.withLock { $0[folder] ?? [] }
    }
}

private final class FixedMark: ScreenshotMark, @unchecked Sendable {
    let logLabel = "fixed"
    let markedPaths = Mutex<Set<String>>([])
    let asked = Mutex<[String]>([])

    init(_ marked: Set<String> = []) {
        self.markedPaths.withLock { $0 = marked }
    }

    func hasScreenshotMark(path: String) -> Bool {
        asked.withLock { $0.append(path) }
        return markedPaths.withLock { $0.contains(path) }
    }
}

private func markAsScreenshot(_ url: URL) throws {
    let attrName = "com.apple.metadata:kMDItemIsScreenCapture"
    let plist = try PropertyListSerialization.data(fromPropertyList: true, format: .binary, options: 0)
    let rc = plist.withUnsafeBytes { raw in
        url.path.withCString { cPath in
            setxattr(cPath, attrName, raw.baseAddress, raw.count, 0, XATTR_NOFOLLOW)
        }
    }
    #expect(rc == 0)
}

private func makeSolidPNG(width: Int = 8, height: Int = 8) -> Data {
    let rep = NSBitmapImageRep(
        bitmapDataPlanes: nil,
        pixelsWide: width,
        pixelsHigh: height,
        bitsPerSample: 8,
        samplesPerPixel: 4,
        hasAlpha: true,
        isPlanar: false,
        colorSpaceName: .deviceRGB,
        bytesPerRow: 0,
        bitsPerPixel: 32
    )!
    NSGraphicsContext.saveGraphicsState()
    NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    NSColor.systemBlue.setFill()
    NSRect(x: 0, y: 0, width: width, height: height).fill()
    NSGraphicsContext.restoreGraphicsState()
    return rep.representation(using: .png, properties: [:])!
}

private func makeSolidHEIC(width: Int = 8, height: Int = 8) -> Data? {
    let png = makeSolidPNG(width: width, height: height)
    guard let src = CGImageSourceCreateWithData(png as CFData, nil),
        let cg = CGImageSourceCreateImageAtIndex(src, 0, nil)
    else { return nil }
    let out = NSMutableData()
    guard let dest = CGImageDestinationCreateWithData(out, UTType.heic.identifier as CFString, 1, nil) else {
        return nil
    }
    CGImageDestinationAddImage(dest, cg, nil)
    guard CGImageDestinationFinalize(dest) else { return nil }
    return out as Data
}

@MainActor
@Suite struct ScreenshotsTests {
    @Test func blockedProtectedFolderNeverStatsOrListsAndFollowsFreshAccess() {
        let home = "/Users/tester"
        let desktop = home + "/Desktop"
        let docsShots = home + "/Documents/Captures"
        let forbiddenStat = FakeDiskStat(
            [desktop: folder, docsShots: folder],
            forbidden: [desktop, docsShots]
        )
        let listing = RecordingListing([
            desktop: [ScreenshotDirEntry(path: desktop + "/s.png", createdMs: 100, sizeBytes: 16, isDataless: false)],
            docsShots: [
                ScreenshotDirEntry(path: docsShots + "/c.png", createdMs: 200, sizeBytes: 16, isDataless: false)
            ],
        ])
        let access = Mutex<AccessState>(.denied)
        let log = RecordingLogSink()

        let ctxDefault = ScreenshotFoldersContext(
            home: home,
            volumes: FakeVolumes(),
            mounts: [],
            diskStat: forbiddenStat,
            isTimingRecordMode: false,
            configuredFolders: [],
            accessState: { access.withLock { $0 } },
            systemLocation: { nil }
        )
        let blockedDefault = ScreenshotReader.read(
            context: ctxDefault, listing: listing, mark: AllImagesScreenshotMark(), log: log)
        #expect(blockedDefault.allBlocked)
        #expect(blockedDefault.records.isEmpty)
        #expect(listing.calls.withLock { $0 }.isEmpty)
        #expect(forbiddenStat.asked.withLock { $0 }.isEmpty)

        // Custom protected system location must also be blocked before touching disk.
        let ctxDocs = ScreenshotFoldersContext(
            home: home,
            volumes: FakeVolumes(),
            mounts: [],
            diskStat: forbiddenStat,
            isTimingRecordMode: false,
            configuredFolders: [],
            accessState: { access.withLock { $0 } },
            systemLocation: { "~/Documents/Captures" }
        )
        let blockedDocs = ScreenshotReader.read(
            context: ctxDocs, listing: listing, mark: AllImagesScreenshotMark(), log: log)
        #expect(blockedDocs.allBlocked)
        #expect(listing.calls.withLock { $0 }.isEmpty)
        #expect(forbiddenStat.asked.withLock { $0 }.isEmpty)

        // Flip access to granted: the very next read picks up the fresh state with no cache.
        access.withLock { $0 = .granted }
        let liveStat = FakeDiskStat([desktop: folder, docsShots: folder])
        let unblocked = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: home,
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: liveStat,
                isTimingRecordMode: false,
                configuredFolders: [],
                accessState: { access.withLock { $0 } },
                systemLocation: { "~/Documents/Captures" }
            ),
            listing: listing,
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(!unblocked.allBlocked)
        #expect(unblocked.records.map(\.path) == [docsShots + "/c.png"])
    }

    @Test func systemLocationReadFreshEachTimeAndFallsBackToDesktop() {
        let home = "/Users/tester"
        let folderA = "/tmp/flash-shots-a"
        let folderB = "/tmp/flash-shots-b"
        let desktop = home + "/Desktop"
        let stat = FakeDiskStat([folderA: folder, folderB: folder, desktop: folder])
        let listing = RecordingListing([
            folderA: [ScreenshotDirEntry(path: folderA + "/a.png", createdMs: 10, sizeBytes: 16, isDataless: false)],
            folderB: [ScreenshotDirEntry(path: folderB + "/b.png", createdMs: 20, sizeBytes: 16, isDataless: false)],
            desktop: [ScreenshotDirEntry(path: desktop + "/d.png", createdMs: 30, sizeBytes: 16, isDataless: false)],
        ])
        let currentLoc = Mutex<String?>(folderA)
        let log = RecordingLogSink()

        let makeCtx: () -> ScreenshotFoldersContext = {
            ScreenshotFoldersContext(
                home: home,
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: stat,
                isTimingRecordMode: false,
                configuredFolders: [],
                accessState: { .granted },
                systemLocation: { currentLoc.withLock { $0 } }
            )
        }

        let resA = ScreenshotReader.read(
            context: makeCtx(), listing: listing, mark: AllImagesScreenshotMark(), log: log)
        #expect(resA.records.map(\.path) == [folderA + "/a.png"])

        currentLoc.withLock { $0 = folderB }
        let resB = ScreenshotReader.read(
            context: makeCtx(), listing: listing, mark: AllImagesScreenshotMark(), log: log)
        #expect(resB.records.map(\.path) == [folderB + "/b.png"])

        currentLoc.withLock { $0 = "/tmp/does-not-exist" }
        let resFallback = ScreenshotReader.read(
            context: makeCtx(), listing: listing, mark: AllImagesScreenshotMark(), log: log)
        #expect(resFallback.records.map(\.path) == [desktop + "/d.png"])

        // A relative system location must fall back to ~/Desktop without classifying or statting it.
        let statWithGuard = FakeDiskStat([desktop: folder], forbidden: ["relative/shots"])
        currentLoc.withLock { $0 = "relative/shots" }
        let resRelative = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: home,
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: statWithGuard,
                isTimingRecordMode: false,
                configuredFolders: [],
                accessState: { .granted },
                systemLocation: { "relative/shots" }
            ),
            listing: listing,
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(resRelative.records.map(\.path) == [desktop + "/d.png"])
        #expect(!statWithGuard.asked.withLock { $0 }.contains("relative/shots"))
    }

    @Test func xattrMarkDoesNotFallBackToAllWhenZeroMarkedAndExplicitAllCapsAt5000() throws {
        let scratch = Scratch("screenshots-xattr-and-cap")
        let folderPath = scratch.url.path(percentEncoded: false)
        let markedURL = scratch.url.appendingPathComponent("marked.png")
        let plainURL = scratch.url.appendingPathComponent("plain.png")
        let txtURL = scratch.url.appendingPathComponent("notes.txt")
        let png = makeSolidPNG()
        try png.write(to: markedURL)
        try png.write(to: plainURL)
        try Data("ignore".utf8).write(to: txtURL)
        try markAsScreenshot(markedURL)

        let log = RecordingLogSink()
        let ctx = ScreenshotFoldersContext(
            home: scratch.url.path(percentEncoded: false),
            volumes: FakeVolumes(),
            mounts: [],
            diskStat: SystemDiskStat(),
            isTimingRecordMode: false,
            configuredFolders: [folderPath],
            accessState: { .granted },
            systemLocation: { nil }
        )
        let withXattr = ScreenshotReader.read(context: ctx, log: log)
        #expect(withXattr.records.map(\.path) == [markedURL.path])
        #expect(log.lines.last?.contains("mark=xattr") == true)

        // With zero marked files, the default XattrScreenshotMark must NOT fall back to mark=all.
        let unmarkedOnly = Scratch("screenshots-unmarked-only")
        let unmarkedFolder = unmarkedOnly.url.path(percentEncoded: false)
        try png.write(to: unmarkedOnly.url.appendingPathComponent("personal.png"))
        let unmarkedCtx = ScreenshotFoldersContext(
            home: unmarkedFolder,
            volumes: FakeVolumes(),
            mounts: [],
            diskStat: SystemDiskStat(),
            isTimingRecordMode: false,
            configuredFolders: [unmarkedFolder],
            accessState: { .granted },
            systemLocation: { nil }
        )
        let zeroMarked = ScreenshotReader.read(context: unmarkedCtx, log: log)
        #expect(zeroMarked.records.isEmpty)
        #expect(log.lines.last?.contains("mark=xattr") == true)

        // Explicit AllImagesScreenshotMark keeps all regular public.image entries, capped at newest 5000.
        let fakeFolder = "/tmp/flash-cap-test"
        var entries: [ScreenshotDirEntry] = []
        for i in 0..<5_025 {
            entries.append(
                ScreenshotDirEntry(
                    path: "\(fakeFolder)/shot-\(i).png",
                    createdMs: Int64(i * 10),
                    sizeBytes: 64,
                    isDataless: false
                ))
        }
        let res = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: "/Users/tester",
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: FakeDiskStat([fakeFolder: folder]),
                isTimingRecordMode: false,
                configuredFolders: [fakeFolder],
                accessState: { .granted },
                systemLocation: { nil }
            ),
            listing: RecordingListing([fakeFolder: entries]),
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(res.records.count == 5_000)
        #expect(res.records.first?.createdMs == 50_240)
        #expect(res.records.last?.createdMs == 250)
        #expect(log.lines.last?.contains("mark=all") == true)
        #expect(log.lines.allSatisfy { !$0.contains(folderPath) && !$0.contains("shot-") })
    }

    @Test func datalessFilesAreListedWithGenericIconAndNeverDecoded() async {
        let dir = "/tmp/flash-dataless-shots"
        let cloudPath = dir + "/icloud.png"
        let localPath = dir + "/local.png"
        let log = RecordingLogSink()
        let entries = [
            ScreenshotDirEntry(path: cloudPath, createdMs: 200, sizeBytes: 128, isDataless: true),
            ScreenshotDirEntry(path: localPath, createdMs: 100, sizeBytes: 128, isDataless: false),
        ]
        let read = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: "/Users/tester",
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: FakeDiskStat([dir: folder]),
                isTimingRecordMode: false,
                configuredFolders: [dir],
                accessState: { .granted },
                systemLocation: { nil }
            ),
            listing: RecordingListing([dir: entries]),
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(read.records.count == 2)
        #expect(read.datalessPaths == [cloudPath])

        let decodedURLs = Mutex<[String]>([])
        let scratch = Scratch("screenshot-thumbs")
        let thumbData = makeSolidPNG(width: 16, height: 16)
        let cgThumb = CGImageSourceCreateWithData(thumbData as CFData, nil).flatMap {
            CGImageSourceCreateImageAtIndex($0, 0, nil)
        }
        let thumbnails = ClipThumbnails(dataFolder: scratch.url) { url, _ in
            #expect(!Thread.isMainThread)
            decodedURLs.withLock { $0.append(url.path) }
            return cgThumb
        }
        var ready: [String] = []
        thumbnails.onReady = { ready.append($0) }
        thumbnails.setScreenshotFeed(
            allowedPaths: Set(read.records.map(\.path)).subtracting(read.datalessPaths))

        let cache = IconCache(folder: scratch.url)
        cache.thumbnails = thumbnails
        let cloudRow = ResultRow(
            title: "icloud", subtitle: "just now", iconKey: cloudPath, accessory: "",
            kind: ResultRow.screenshotKind)
        let localRow = ResultRow(
            title: "local", subtitle: "just now", iconKey: localPath, accessory: "",
            kind: ResultRow.screenshotKind)
        let outsiderRow = ResultRow(
            title: "other", subtitle: "just now", iconKey: "/tmp/not-in-feed.png", accessory: "",
            kind: ResultRow.screenshotKind)

        _ = cache.icon(for: cloudRow, appearance: NSAppearance(named: .aqua)!)
        _ = cache.icon(for: outsiderRow, appearance: NSAppearance(named: .aqua)!)
        _ = cache.icon(for: localRow, appearance: NSAppearance(named: .aqua)!)

        #expect(await eventually { ready == [localPath] })
        #expect(decodedURLs.withLock { $0 } == [localPath])
        #expect(thumbnails.screenshotImage(forPath: cloudPath, pixels: 32) == nil)
        #expect(thumbnails.screenshotImage(forPath: "/tmp/not-in-feed.png", pixels: 32) == nil)
        #expect(thumbnails.screenshotImage(forPath: localPath, pixels: 32) != nil)

        // Emptying feed clears cached screenshots and refuses subsequent thumbnail requests.
        thumbnails.setScreenshotFeed(allowedPaths: [])
        #expect(thumbnails.screenshotImage(forPath: localPath, pixels: 32) == nil)
    }

    @Test func pasteImageWritesTransientHostOnlyItemAndRestoresClipboard() {
        let f = PasteFixture()
        let png = makeSolidPNG()
        let outcome = f.paster.pasteImage(png, typeIdentifier: UTType.png.identifier)
        #expect(outcome == .started)
        #expect(f.pasteboard.reads == 1)
        #expect(f.pasteboard.imageWrites.count == 1)
        #expect(f.pasteboard.imageWrites[0].typeIdentifier == UTType.png.identifier)
        #expect(f.pasteboard.imageWrites[0].markers == [ClipMarkers.transient, ClipMarkers.own])
        #expect(f.pasteboard.imageWrites[0].data == png)
        #expect(f.poster.posted.count == 2)
        f.scheduler.advance(by: EventPaster.restoreDelay)
        #expect(f.pasteboard.restored.count == 1)
        #expect(
            f.pasteboard.restored[0].first?.entries.first?.data == Data("orig".utf8)
                || f.pasteboard.restored[0].first?.entries.first?.data == Data("old".utf8))
    }

    @Test func heicConvertsToValidPNGAndActionExecutorRoutesCaptureActions() async throws {
        let scratch = Scratch("screenshot-executor")
        let pngURL = scratch.url.appendingPathComponent("shot.png")
        let png = makeSolidPNG()
        try png.write(to: pngURL)

        let heicURL = scratch.url.appendingPathComponent("shot.heic")
        if let heic = makeSolidHEIC() {
            try heic.write(to: heicURL)
            let converted = try #require(ClipCapture.png(fromImageData: heic))
            #expect(converted.starts(with: [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]))
        }

        let exec = ExecutorFixture()
        var latestCalls: [(String, ActionOrigin)] = []
        exec.executor.onLatestScreenshot = { latestCalls.append(($0, $1)) }

        let pasteTarget = makeSolidHEIC() != nil ? ("heic", heicURL.path) : ("png", pngURL.path)
        exec.executor.perform(.pasteImage(kind: pasteTarget.0, path: pasteTarget.1), row: nil, origin: .panel)
        #expect(await eventually { exec.paster.imagePastes.count == 1 })
        #expect(exec.paster.imagePastes[0].typeIdentifier == UTType.png.identifier)
        #expect(exec.paster.imagePastes[0].data.starts(with: [0x89, 0x50, 0x4E, 0x47]))

        exec.executor.perform(.copyImage(kind: "png", path: pngURL.path), row: nil, origin: .panel)
        #expect(await eventually { exec.pasteboard.imageCopies.count == 1 })
        #expect(exec.pasteboard.imageCopies[0].typeIdentifier == UTType.png.identifier)

        exec.executor.perform(.latestScreenshot("copy"), row: nil, origin: .hotkey)
        #expect(latestCalls.count == 1)
        #expect(latestCalls[0] == ("copy", .hotkey))

        // Dataless screenshot must not be read or pasted/copied.
        let cloudPath = scratch.url.appendingPathComponent("cloud.png").path
        exec.executor.diskStat = FakeDiskStat([cloudPath: DiskEntry(isDataless: true)])
        exec.executor.perform(.pasteImage(kind: "png", path: cloudPath), row: nil, origin: .panel)
        #expect(await eventually { exec.statuses.last?.0 == FileActionText.notDownloaded })
    }

    @Test func loadImageDataChecksBlockedAndDatalessOffMainAndEnforcesBlockedInTimingMode() async throws {
        let scratch = Scratch("screenshots-off-main-check")
        let pngURL = scratch.url.appendingPathComponent("shot.png")
        try makeSolidPNG().write(to: pngURL)

        let exec = ExecutorFixture()
        let blockedOnMain = Mutex<[Bool]>([])
        final class ThreadRecordingStat: DiskStat, @unchecked Sendable {
            let onMain = Mutex<[Bool]>([])
            func lstat(_ path: String) -> DiskEntry? {
                let main = Thread.isMainThread
                onMain.withLock { $0.append(main) }
                return DiskEntry()
            }
        }
        let stat = ThreadRecordingStat()
        exec.executor.isPathBlocked = { _ in
            let main = Thread.isMainThread
            blockedOnMain.withLock { $0.append(main) }
            return false
        }
        exec.executor.diskStat = stat
        exec.executor.perform(.copyImage(kind: "png", path: pngURL.path), row: nil, origin: .panel)
        #expect(await eventually { exec.pasteboard.imageCopies.count == 1 })
        #expect(blockedOnMain.withLock { $0 } == [false])
        #expect(stat.onMain.withLock { $0 } == [false])

        // Timing-record mode with --fda-override denied must still refuse protected Desktop paths.
        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog, "--fda-override", "denied"])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: FakeDiskStat(),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: "/Users/tester",
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        let delegate = harness.start()
        defer { delegate.shutdown() }

        delegate.executor?.perform(
            .pasteImage(kind: "png", path: "/Users/tester/Desktop/secret.png"), row: nil, origin: .panel)
        #expect(await eventually { delegate.model.actionError == ScreenshotReader.blockedMessage })
        #expect(harness.pasteboard.imageWrites.isEmpty)
    }

    @Test func scopeLifecycleLatestCommandAndTimingModeThroughAppDelegate() async throws {
        let scratch = Scratch("screenshots-delegate")
        let shotsDir = scratch.url.appendingPathComponent("shots")
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)
        let pngURL = shotsDir.appendingPathComponent("snap.png")
        let png = makeSolidPNG()
        try png.write(to: pngURL)
        try markAsScreenshot(pngURL)
        let shotsPath = shotsDir.path(percentEncoded: false)

        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        let targets = FakeTargets([.open])
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: SystemDiskStat(),
            targets: targets,
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.core.state.withLock {
            $0.settings["screenshots.folders"] = "[\"\(shotsPath)\"]"
            $0.screenshotLatestAnswer = .success(.pasteImage(kind: "png", path: pngURL.path))
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.screenshots)
        #expect(controller.listHeader == "Screenshots")
        #expect(controller.content.field.placeholderAttributedString?.string == "Search screenshots")
        #expect(await eventually { harness.core.state.withLock { !$0.screenshotFeeds.isEmpty } })
        #expect(harness.core.state.withLock { $0.screenshotFeeds.last?.map(\.path) } == [pngURL.path])

        // Hide empties screenshots feed immediately.
        controller.hide(.escape)
        #expect(await eventually { harness.core.state.withLock { $0.screenshotFeeds.last == [] } })

        // Re-enter and leaveScope also clears feed.
        controller.show()
        controller.enter(.screenshots)
        #expect(
            await eventually { harness.core.state.withLock { $0.screenshotFeeds.last?.map(\.path) } == [pngURL.path] })
        controller.leaveScope()
        #expect(await eventually { harness.core.state.withLock { $0.screenshotFeeds.last == [] } })

        // LATEST_SCREENSHOT reads off-main without setting scope feed and shows NotFound status cleanly.
        let feedsBeforeLatest = harness.core.state.withLock { $0.screenshotFeeds.count }
        delegate.executor?.perform(.latestScreenshot("paste"), row: nil, origin: .panel)
        #expect(await eventually { harness.core.state.withLock { $0.screenshotLatestCalls.count == 1 } })
        #expect(harness.core.state.withLock { $0.screenshotFeeds.count } == feedsBeforeLatest)
        #expect(await eventually { delegate.paster != nil && delegate.model.actionError == nil })

        harness.core.state.withLock {
            $0.screenshotLatestAnswer = .failure(FlashError(kind: .notFound, message: "none"))
        }
        delegate.executor?.perform(.latestScreenshot("copy"), row: nil, origin: .panel)
        #expect(await eventually { delegate.model.actionError == ScreenshotReader.emptyMessage })

        // Command symbol and row kind label match contract.
        #expect(CommandSymbols.symbol(forIconKey: "screenshots.search") == "photo.on.rectangle")
        #expect(CommandSymbols.symbol(forIconKey: "screenshots.paste_latest") == "doc.on.clipboard")
        #expect(CommandSymbols.symbol(forIconKey: "screenshots.copy_latest") == "doc.on.doc")
        let shotRow = ResultRow(
            title: "snap", subtitle: "now", iconKey: pngURL.path, accessory: "",
            kind: ResultRow.screenshotKind)
        #expect(kindLabel(for: shotRow.kind) == "Screenshot")
    }

    @Test func timingRecordModeReadsOnlyTmpFoldersAndLogsSkippedWhenEmpty() {
        let log = RecordingLogSink()
        let fakeTmp = "/var/folders/xx/T"
        let allowed = fakeTmp + "/flash-shots"
        let outside = "/Users/tester/Desktop"
        let listing = RecordingListing([
            allowed: [ScreenshotDirEntry(path: allowed + "/a.png", createdMs: 100, sizeBytes: 16, isDataless: false)],
            outside: [ScreenshotDirEntry(path: outside + "/b.png", createdMs: 200, sizeBytes: 16, isDataless: false)],
        ])

        let skipped = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: "/Users/tester",
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: FakeDiskStat(forbidden: [outside]),
                isTimingRecordMode: true,
                timingTmpDir: fakeTmp,
                configuredFolders: [],
                accessState: { .granted },
                systemLocation: { outside }
            ),
            listing: listing,
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(skipped.skippedTiming)
        #expect(skipped.records.isEmpty)
        #expect(log.lines.last == "screenshots read skipped=timing")
        #expect(listing.calls.withLock { $0 }.isEmpty)

        let onlyTmp = ScreenshotReader.read(
            context: ScreenshotFoldersContext(
                home: "/Users/tester",
                volumes: FakeVolumes(),
                mounts: [],
                diskStat: FakeDiskStat([allowed: folder], forbidden: [outside]),
                isTimingRecordMode: true,
                timingTmpDir: fakeTmp,
                configuredFolders: [outside, allowed],
                accessState: { .denied },
                systemLocation: { nil }
            ),
            listing: listing,
            mark: AllImagesScreenshotMark(),
            log: log
        )
        #expect(!onlyTmp.skippedTiming)
        #expect(onlyTmp.records.map(\.path) == [allowed + "/a.png"])
    }

    @Test func datalessScreenshotNeverCallsCoreActivateOrLatest() async throws {
        // 1. Row activation in SearchSession + LauncherController never reaches core.activate.
        let cloudPath = "/tmp/flash-dataless-activate/cloud.png"
        let core = FakeCore()
        let recorder = SessionRecorder()
        let session = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: RecordingLogSink(), scheduler: ManualScheduler(),
                notificationCenter: NotificationCenter(), previewPanel: FakePreviewPanel()))
        controller.diskStat = FakeDiskStat([cloudPath: DiskEntry(isDataless: true)])
        var callbackMessages: [String] = []
        session.onActivationError = { callbackMessages.append($0) }
        controller.show()
        controller.enter(.screenshots)
        let q = session.latestQueryNo
        let cloudRow = ResultRow(
            title: "cloud", subtitle: "just now", iconKey: cloudPath, accessory: "",
            kind: ResultRow.screenshotKind)
        session.deliver(FakeBlock(queryNo: q, blockNo: 1, rows: [cloudRow]))
        session.activate(pick: .primary)
        session.activate(pick: .alternate)
        #expect(core.state.withLock { $0.activations.isEmpty })
        #expect(callbackMessages == [FileActionText.notDownloaded, FileActionText.notDownloaded])
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == FileActionText.notDownloaded)

        // Direct SearchSessionDelegate path also receives the error without calling core.activate.
        let standalone = SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        standalone.delegate = recorder
        standalone.diskStat = FakeDiskStat([cloudPath: DiskEntry(isDataless: true)])
        standalone.enter(.screenshots)
        standalone.deliver(FakeBlock(queryNo: standalone.latestQueryNo, blockNo: 2, rows: [cloudRow]))
        standalone.activate(pick: .primary)
        #expect(core.state.withLock { $0.activations.isEmpty })
        #expect(recorder.activationErrors == [FileActionText.notDownloaded])

        // 2. CaptureCoordinator.runLatest with only dataless screenshots never calls core.screenshotsLatest.
        let scratch = Scratch("screenshots-latest-dataless")
        let shotsPath = scratch.url.appendingPathComponent("shots").path(percentEncoded: false)
        let localPath = shotsPath + "/local.png"
        let cloudEntryPath = shotsPath + "/icloud.png"
        let entries = Mutex<[ScreenshotDirEntry]>([
            ScreenshotDirEntry(path: cloudEntryPath, createdMs: 200, sizeBytes: 128, isDataless: true)
        ])
        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: FakeDiskStat([shotsPath: folder, cloudEntryPath: DiskEntry(isDataless: true)]),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.services.screenshotListing = RecordingListingCallback { folder in
            folder == shotsPath ? entries.withLock { $0 } : []
        }
        harness.services.screenshotMark = AllImagesScreenshotMark()
        harness.core.state.withLock {
            $0.settings["screenshots.folders"] = "[\"\(shotsPath)\"]"
            $0.screenshotLatestAnswer = .success(.copyImage(kind: "png", path: localPath))
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        delegate.executor?.perform(.latestScreenshot("paste"), row: nil, origin: .panel)
        #expect(await eventually { delegate.model.actionError == FileActionText.notDownloaded })
        #expect(harness.core.state.withLock { $0.screenshotLatestCalls.isEmpty })

        // 3. When a newer dataless and an older local exist, dataless is filtered out before core.screenshotsLatest.
        entries.withLock {
            $0 = [
                ScreenshotDirEntry(path: cloudEntryPath, createdMs: 200, sizeBytes: 128, isDataless: true),
                ScreenshotDirEntry(path: localPath, createdMs: 100, sizeBytes: 128, isDataless: false),
            ]
        }
        try FileManager.default.createDirectory(atPath: shotsPath, withIntermediateDirectories: true)
        try makeSolidPNG().write(to: URL(filePath: localPath))
        delegate.executor?.perform(.latestScreenshot("copy"), row: nil, origin: .panel)
        #expect(await eventually { harness.core.state.withLock { $0.screenshotLatestCalls.count == 1 } })
        #expect(harness.core.state.withLock { $0.screenshotLatestCalls[0].records.map(\.path) } == [localPath])
        #expect(await eventually { harness.pasteboard.imageCopies.count == 1 })
    }

    @Test func invalidArgumentActivationShowsCoreMessageInPanel() async throws {
        let scratch = Scratch("screenshots-invalid-arg")
        let shotsDir = scratch.url.appendingPathComponent("shots")
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)
        let badURL = shotsDir.appendingPathComponent("corrupt.png")
        try Data("not-an-image".utf8).write(to: badURL)
        try markAsScreenshot(badURL)
        let shotsPath = shotsDir.path(percentEncoded: false)

        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: SystemDiskStat(),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(dataDirectory: directory, features: [.screenshots], onEvent: handler)
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let core = try #require(delegate.core as? Core)
        try core.setSetting("screenshots.folders", "[\"\(shotsPath)\"]")
        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.screenshots)
        #expect(
            await eventually {
                controller.session.rowCount == 1
                    && controller.session.block?.queryNo == controller.session.latestQueryNo
            })

        controller.session.activate(pick: .primary)
        #expect(controller.content.content == .message)
        #expect(controller.content.message.stringValue == "invalid argument: screenshot")
    }

    @Test func hiddenEntryScansOnce() async throws {
        let scratch = Scratch("screenshots-hidden-entry")
        let shotsDir = scratch.url.appendingPathComponent("shots")
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)
        let pngURL = shotsDir.appendingPathComponent("snap.png")
        try makeSolidPNG().write(to: pngURL)
        let shotsPath = shotsDir.path(percentEncoded: false)
        let entry = ScreenshotDirEntry(path: pngURL.path, createdMs: 100, sizeBytes: 16, isDataless: false)

        let listCalls = Mutex(0)
        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: SystemDiskStat(),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.services.screenshotListing = RecordingListingCallback { folder in
            guard folder == shotsPath else { return [] }
            listCalls.withLock { $0 += 1 }
            return [entry]
        }
        harness.services.screenshotMark = AllImagesScreenshotMark()
        harness.core.state.withLock { $0.settings["screenshots.folders"] = "[\"\(shotsPath)\"]" }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        #expect(!controller.isShown)
        controller.enter(.screenshots)
        #expect(await eventually { harness.core.state.withLock { !$0.screenshotFeeds.isEmpty } })
        // Barrier on CaptureCoordinator's serial queue so any duplicate scan from show() would have run.
        delegate.executor?.perform(.latestScreenshot("paste"), row: nil, origin: .panel)
        #expect(await eventually { harness.core.state.withLock { !$0.screenshotLatestCalls.isEmpty } })
        // 1 call from enter(.screenshots) + 1 call from the runLatest barrier = 2 (not 3).
        #expect(listCalls.withLock { $0 } == 2)
    }

    @Test func cancelledScanDoesNotClearActiveFeed() async throws {
        let scratch = Scratch("screenshots-cancelled-race")
        let shotsDir = scratch.url.appendingPathComponent("shots")
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)
        let pngURL = shotsDir.appendingPathComponent("snap.png")
        try makeSolidPNG().write(to: pngURL)
        let shotsPath = shotsDir.path(percentEncoded: false)
        let entry = ScreenshotDirEntry(path: pngURL.path, createdMs: 100, sizeBytes: 16, isDataless: false)

        let listCalls = Mutex(0)
        let firstSetSem = DispatchSemaphore(value: 0)
        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: SystemDiskStat(),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.services.screenshotListing = RecordingListingCallback { folder in
            guard folder == shotsPath else { return [] }
            listCalls.withLock { $0 += 1 }
            return [entry]
        }
        harness.services.screenshotMark = AllImagesScreenshotMark()
        harness.core.state.withLock {
            $0.settings["screenshots.folders"] = "[\"\(shotsPath)\"]"
            $0.onSetScreenshots = { _ in
                if listCalls.withLock({ $0 }) == 1 {
                    firstSetSem.signal()
                }
            }
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        #expect(startCancelledScanRace(controller: controller, firstSetSem: firstSetSem))
        #expect(await eventually { harness.core.state.withLock { $0.screenshotFeeds.count >= 2 } })
        // Barrier on CaptureCoordinator's serial queue so any stale clear would already have run.
        delegate.executor?.perform(.latestScreenshot("paste"), row: nil, origin: .panel)
        #expect(await eventually { harness.core.state.withLock { !$0.screenshotLatestCalls.isEmpty } })

        let feeds = harness.core.state.withLock { $0.screenshotFeeds }
        #expect(feeds.count == 2)
        #expect(!feeds.contains([]))
        #expect(feeds.last?.map(\.path) == [pngURL.path])
    }

    @Test func trashingLastScreenshotClearsCoreAndShowsEmptyMessage() async throws {
        let scratch = Scratch("screenshots-trash-last")
        let shotsDir = scratch.url.appendingPathComponent("shots")
        try FileManager.default.createDirectory(at: shotsDir, withIntermediateDirectories: true)
        let pngURL = shotsDir.appendingPathComponent("last.png")
        try makeSolidPNG().write(to: pngURL)
        try markAsScreenshot(pngURL)
        let shotsPath = shotsDir.path(percentEncoded: false)

        let harness = DelegateHarness(scratch: scratch)
        let timingLog = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: ["--timing-file", timingLog])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(),
            stat: SystemDiskStat(),
            targets: FakeTargets([.open]),
            volumes: FakeVolumes(),
            home: scratch.url.path(percentEncoded: false),
            realpath: { $0 },
            readMounts: { _, done in done([]) }
        )
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(dataDirectory: directory, features: [.screenshots], onEvent: handler)
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let core = try #require(delegate.core as? Core)
        try core.setSetting("screenshots.folders", "[\"\(shotsPath)\"]")
        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.screenshots)
        #expect(await eventually { controller.session.rowCount == 1 })
        let queryWithFile = try #require(controller.session.block?.queryNo)

        // Delete the only screenshot and trigger the post-trash rescan.
        try FileManager.default.removeItem(at: pngURL)
        controller.onScreenshotsScope?()
        #expect(
            await eventually {
                guard let block = controller.session.block else { return false }
                return block.queryNo > queryWithFile
                    && controller.session.rowCount == 0
                    && controller.content.content == .message
                    && controller.content.message.stringValue == ScreenshotReader.emptyMessage
            })
    }
}

@MainActor
private func startCancelledScanRace(controller: LauncherController, firstSetSem: DispatchSemaphore) -> Bool {
    controller.enter(.screenshots)
    let ok = firstSetSem.wait(timeout: .now() + .seconds(5)) == .success
    controller.onScreenshotsScope?()
    return ok
}

private final class RecordingListingCallback: ScreenshotListing, @unchecked Sendable {
    let handler: @Sendable (String) -> [ScreenshotDirEntry]
    init(_ handler: @escaping @Sendable (String) -> [ScreenshotDirEntry]) { self.handler = handler }
    func listImages(in folder: String, diskStat: any DiskStat) -> [ScreenshotDirEntry] { handler(folder) }
}
