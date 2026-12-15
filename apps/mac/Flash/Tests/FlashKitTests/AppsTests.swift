import AppKit
import Darwin
import FlashCore
import Foundation
import Testing

@testable import FlashKit

/// A home folder no fixture lives under, so the Spotlight rules for `~/Desktop` and friends do not
/// match the scratch folders (which sit under the repo).
private let fakeHome = "/flash-test-home"

private func catalog(
    _ roots: [String], core: CoreClient, fs: BundleFileSystem = fixtureFileSystem(),
    log: LogSink = RecordingLogSink()
)
    -> AppCatalog
{
    AppCatalog(roots: AppRoots(paths: roots, home: fakeHome), fileSystem: fs, core: core, log: log)
}

@Suite struct BundleReaderTests {
    @Test func bundleRecordUsesDisplayNameAndAltNames() throws {
        let scratch = Scratch("bundle-names")
        let root = scratch.sub("Applications")
        let withDisplay = writeBundle(
            in: root, name: "Notlar", id: "com.example.notes",
            options: BundleFixture(displayName: "Notes Display", bundleName: "Notes"))
        let plain = writeBundle(in: root, name: "Plain", id: "com.example.plain")
        let fs = DiskBundleFileSystem()
        let first = try fs.read(withDisplay).get().record
        #expect(first.stableID == "com.example.notes")
        #expect(first.name == FileManager.default.displayName(atPath: withDisplay))
        #expect(first.launch == withDisplay)
        #expect(first.iconKey == "com.example.notes")
        let expectedAlts = altNames(["Notes Display", "Notes", "Notlar"], excluding: first.name)
        #expect(first.altNames == expectedAlts)
        #expect(first.modifiedMs > 0)
        let second = try fs.read(plain).get().record
        #expect(second.name == "Plain")
        #expect(second.altNames.isEmpty)
    }

    @Test func bundleIsReadFromItsPlistNotACachedBundle() throws {
        let scratch = Scratch("bundle-cache")
        let root = scratch.sub("Applications")
        let bundle = writeBundle(
            in: root, name: "Changing", id: "com.example.changing", options: BundleFixture(bundleName: "Before"))
        let fs = DiskBundleFileSystem()
        #expect(try fs.read(bundle).get().record.altNames.contains("Before"))
        // Bundle(url:) would keep serving the cached dictionary here (NSBundle.h).
        _ = Bundle(url: URL(filePath: bundle))?.infoDictionary
        writeBundle(in: root, name: "Changing", id: "com.example.changing", options: BundleFixture(bundleName: "After"))
        let again = try fs.read(bundle).get().record
        #expect(again.altNames.contains("After"))
        #expect(!again.altNames.contains("Before"))
    }

    @Test func bundleWithoutIdentifierIsSkipped() {
        let scratch = Scratch("bundle-noid")
        let bundle = writeBundle(in: scratch.sub("Applications"), name: "NoID", id: nil)
        #expect(DiskBundleFileSystem().read(bundle) == .failure(.noIdentifier))
        #expect(DiskBundleFileSystem().read(scratch.path + "/Missing.app") == .failure(.noPlist))
    }

    @Test func altNamesAreTrimmedDedupedAndCapped() {
        var candidates = ["  Safari  ", "safari", "", "   ", "Web", "WEB"]
        candidates += (0..<40).map { "Alt \($0)" }
        let alts = altNames(candidates, excluding: "Safari")
        #expect(alts.count == 32)
        #expect(alts.first == "Web")
        #expect(!alts.contains { $0.lowercased() == "safari" })
        #expect(!alts.contains(""))
        #expect(Set(alts.map { $0.lowercased() }).count == alts.count)
    }

    @Test func overLongStringsAreDroppedOrSkipped() throws {
        let long = String(repeating: "x", count: 4097)
        let plist: [String: Any] = ["CFBundleIdentifier": "com.example.long", "CFBundleName": long]
        let ok = makeBundleRecord(
            plist: plist, bundlePath: "/Applications/Long.app", displayName: "Long", modifiedMs: 1, ownBundleID: "own")
        #expect(try ok.get().record.altNames == [])
        let skipped = makeBundleRecord(
            plist: plist, bundlePath: "/Applications/Long.app", displayName: long, modifiedMs: 1, ownBundleID: "own")
        #expect(skipped == .failure(.badName))
        let empty = makeBundleRecord(
            plist: plist, bundlePath: "/Applications/Long.app", displayName: "  ", modifiedMs: 1, ownBundleID: "own")
        #expect(empty == .failure(.badName))
    }

    /// The id is also the record's stable id and icon key, which the core caps like a name; one
    /// longer id would make it refuse the whole batch.
    @Test func overLongIdentifierIsSkipped() throws {
        let id = "com.example." + String(repeating: "x", count: 4096 - "com.example.".utf8.count)
        let fits = makeBundleRecord(
            plist: ["CFBundleIdentifier": id], bundlePath: "/Applications/Id.app", displayName: "Id", modifiedMs: 1,
            ownBundleID: "own")
        #expect(try fits.get().record.stableID == id)
        let long = makeBundleRecord(
            plist: ["CFBundleIdentifier": id + "y"], bundlePath: "/Applications/Id.app", displayName: "Id",
            modifiedMs: 1, ownBundleID: "own")
        #expect(long == .failure(.badIdentifier))
    }

    @Test func ownBundleIsNeverListed() async throws {
        let scratch = Scratch("own")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "Flash", id: "app.flashlauncher.FLASH")
        writeBundle(in: root, name: "Other", id: "com.example.other")
        let core = FakeCore()
        await catalog([root], core: core).fullScan()
        #expect(core.syncs.last?.map(\.stableID) == ["com.example.other"])
    }

    @Test func finderCopyInProgressDetectsPlaceholderAndBusyFlag() {
        var brok = Data(repeating: 0, count: 32)
        brok.replaceSubrange(0..<8, with: Array("brokMACS".utf8))
        #expect(isFinderCopyInProgress(finderInfo: brok))
        // Non-zero slice startIndex is handled safely.
        let padded = Data([0xAA, 0xBB]) + brok
        #expect(isFinderCopyInProgress(finderInfo: padded[2...]))

        var busy = Data(repeating: 0, count: 32)
        busy[25] = 0x80  // kExtendedFlagObjectIsBusy (0x0080)
        #expect(isFinderCopyInProgress(finderInfo: busy))

        var invalidBusy = busy
        invalidBusy[24] = 0x80  // kExtendedFlagsAreInvalid (0x8000)
        #expect(!isFinderCopyInProgress(finderInfo: invalidBusy))

        var normal = Data(repeating: 0, count: 32)
        normal[10] = 0xFF
        normal[11] = 0xFF
        #expect(!isFinderCopyInProgress(finderInfo: normal))
        #expect(!isFinderCopyInProgress(finderInfo: Data([0x62, 0x72, 0x6F, 0x6B])))
    }

    @Test func incompleteBundleWithMissingOrEmptyExecutableIsSkippedUntilReady() throws {
        let scratch = Scratch("incomplete-exe")
        let root = scratch.sub("Applications")
        let fs = fixtureFileSystem()

        let bundle = writeBundle(
            in: root, name: "Sample", id: "com.example.sample",
            options: BundleFixture(executable: "Sample"))
        #expect(fs.read(bundle) == .failure(.incompleteBundle))

        let macOS = bundle + "/Contents/MacOS"
        try FileManager.default.createDirectory(atPath: macOS, withIntermediateDirectories: true)
        let exePath = macOS + "/Sample"
        try Data().write(to: URL(filePath: exePath))
        #expect(fs.read(bundle) == .failure(.incompleteBundle))

        try FileManager.default.removeItem(atPath: exePath)
        try FileManager.default.createDirectory(atPath: exePath, withIntermediateDirectories: true)
        #expect(fs.read(bundle) == .failure(.incompleteBundle))

        try FileManager.default.removeItem(atPath: exePath)
        try Data("mach-o".utf8).write(to: URL(filePath: exePath))
        let ready = try fs.read(bundle).get()
        #expect(ready.record.stableID == "com.example.sample")
        #expect(ready.executableName == "Sample")

        // A symlink to a non-empty regular file also counts as ready.
        let target = scratch.path + "/SampleBinary"
        try Data("mach-o".utf8).write(to: URL(filePath: target))
        try FileManager.default.removeItem(atPath: exePath)
        try FileManager.default.createSymbolicLink(atPath: exePath, withDestinationPath: target)
        #expect(try fs.read(bundle).get().record.stableID == "com.example.sample")
    }

    @Test func bundleWithFinderCopyXattrIsSkippedUntilCleared() throws {
        let scratch = Scratch("finder-copy-xattr")
        let root = scratch.sub("Applications")
        let fs = fixtureFileSystem()
        let bundle = writeBundle(
            in: root, name: "Copying", id: "com.example.copying",
            options: BundleFixture(executable: "Copying", executableData: Data("bin".utf8)))

        var finderInfo = [UInt8](repeating: 0, count: 32)
        for (index, byte) in Array("brokMACS".utf8).enumerated() {
            finderInfo[index] = byte
        }
        let setResult = setxattr(bundle, "com.apple.FinderInfo", finderInfo, finderInfo.count, 0, 0)
        #expect(setResult == 0)
        #expect(fs.read(bundle) == .failure(.incompleteBundle))

        let removeResult = removexattr(bundle, "com.apple.FinderInfo", 0)
        #expect(removeResult == 0)
        #expect(try fs.read(bundle).get().record.stableID == "com.example.copying")
    }
}

extension Result where Success == BundleRecord, Failure == BundleSkip {
    static func == (lhs: Self, rhs: Self) -> Bool {
        switch (lhs, rhs) {
        case (.failure(let a), .failure(let b)): return a == b
        default: return false
        }
    }
}

@Suite struct CatalogScanTests {
    @Test func scanFindsDepthOneAndTwoButNeverInsideABundle() async throws {
        let scratch = Scratch("depth")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "One", id: "com.example.one")
        writeBundle(in: scratch.sub("Applications/Utilities"), name: "Two", id: "com.example.two")
        let host = writeBundle(in: root, name: "Host", id: "com.example.host")
        writeBundle(in: host + "/Contents/Helpers", name: "Helper", id: "com.example.helper")
        writeBundle(in: scratch.sub("Applications/Deep/Deeper"), name: "Three", id: "com.example.three")
        let core = FakeCore()
        await catalog([root], core: core).fullScan()
        let ids = Set(core.syncs.last?.map(\.stableID) ?? [])
        #expect(ids == ["com.example.one", "com.example.two", "com.example.host"])
    }

    @Test func duplicateBundleIdPrefersRootOrderThenShorterPath() async throws {
        let scratch = Scratch("dupes")
        let first = scratch.sub("Applications")
        let second = scratch.sub("System")
        writeBundle(in: second, name: "Same", id: "com.example.same")
        let preferred = writeBundle(in: scratch.sub("Applications/Vendor"), name: "Same", id: "com.example.same")
        let shorter = writeBundle(in: scratch.sub("System"), name: "S", id: "com.example.short")
        writeBundle(in: scratch.sub("System/Folder"), name: "Longer", id: "com.example.short")
        let core = FakeCore()
        await catalog([first, second], core: core).fullScan()
        let sync = try #require(core.syncs.last)
        #expect(sync.filter { $0.stableID == "com.example.same" }.map(\.launch) == [preferred])
        #expect(sync.filter { $0.stableID == "com.example.short" }.map(\.launch) == [shorter])
        #expect(sync.count == 2)
    }

    @Test func bundleIdsCompareCaseInsensitively() async throws {
        let scratch = Scratch("case")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        let kept = writeBundle(in: first, name: "Upper", id: "Com.Example.Case")
        writeBundle(in: second, name: "Lower", id: "com.example.case")
        let core = FakeCore()
        await catalog([first, second], core: core).fullScan()
        // One state per id; the chosen copy's own spelling is sent.
        #expect(core.syncs.last?.map(\.stableID) == ["Com.Example.Case"])
        #expect(core.syncs.last?.map(\.launch) == [kept])
    }

    @Test func catalogSyncsTheRealCore() async throws {
        let scratch = Scratch("real-core")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "Safari Fixture", id: "com.example.safarifixture")
        writeBundle(in: root, name: "Slack Fixture", id: "com.example.slackfixture")
        let box = SessionBox()
        let core = try await realCore(scratch, box: box)
        await catalog([root], core: core).fullScan()
        let session = await SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        await MainActor.run {
            box.session = session
            session.textChanged("saf")
        }
        #expect(await eventually { session.block?.row(at: 0)?.title == "Safari Fixture" })
    }
}

@Suite struct SpotlightTests {
    private let roots = ["/flash-test-root"]

    @Test func spotlightHitsInTrashBuildFoldersOrInsideBundlesAreDropped() {
        for path in [
            fakeHome + "/.Trash/Old.app", "/Users/x/proj/.build/debug/Tool.app", "/Users/x/proj/build/Tool.app",
            "/Users/x/DerivedData/Tool.app", "/Users/x/proj/target/Tool.app", "/Users/x/node_modules/e/Tool.app",
            "/Opt/Host.app/Contents/Helpers/Inner.app", fakeHome + "/Library/Developer/Xcode/Sim.app",
        ] {
            #expect(!spotlightPathAllowed(path, home: fakeHome), "\(path)")
        }
        #expect(spotlightPathAllowed("/Opt/Tools/Fine.app", home: fakeHome))
        #expect(!spotlightPathAllowed("/Opt/Tools/NotABundle", home: fakeHome))
    }

    @Test func spotlightCoreServicesApplicationsAreAllowedWhileInternalHelpersAreDropped() {
        #expect(spotlightPathAllowed("/System/Library/CoreServices/Applications/Keychain Access.app", home: fakeHome))
        #expect(spotlightPathAllowed("/System/Library/CoreServices/Applications/Screen Sharing.app", home: fakeHome))
        #expect(spotlightPathAllowed("/System/Library/CoreServices/Finder.app", home: fakeHome))
        for path in [
            "/System/Library/CoreServices/Dock.app",
            "/System/Library/CoreServices/SomeAgent.app",
            "/System/Library/CoreServices/Applications/Nested/Hidden.app",
            "/System/Library/CoreServices/Applications/Keychain Access.app/Contents/Helpers/Inner.app",
        ] {
            #expect(!spotlightPathAllowed(path, home: fakeHome), "\(path)")
        }
    }

    @Test func spotlightAgentAndHelperBundlesAreDropped() async {
        let fs = MemoryFileSystem([
            "/Opt/Agent.app": bundleRecord("com.example.agent", "Agent", at: "/Opt/Agent.app", isAgent: true),
            "/Opt/Visible.app": bundleRecord("com.example.visible", "Visible", at: "/Opt/Visible.app"),
            "/System/Library/CoreServices/Finder.app": bundleRecord(
                "com.apple.finder", "Finder", at: "/System/Library/CoreServices/Finder.app"),
            "/System/Library/CoreServices/Helper.app": bundleRecord(
                "com.apple.helper", "Helper", at: "/System/Library/CoreServices/Helper.app"),
            "/Library/Vendor/Tool.app": bundleRecord("com.example.tool", "Tool", at: "/Library/Vendor/Tool.app"),
        ])
        let core = FakeCore()
        let apps = catalog(roots, core: core, fs: fs)
        await apps.fullScan()
        await apps.applySpotlight(Array(fs.bundles.keys))
        let added = Set(core.changes.flatMap { $0.added.map(\.stableID) })
        #expect(added == ["com.example.visible", "com.apple.finder"])
        // Background-only agents are dropped like UI-element ones.
        var backgroundOnly = bundleRecord("com.example.daemon", "Daemon", at: "/Opt/Daemon.app")
        backgroundOnly.isBackgroundOnly = true
        #expect(backgroundOnly.isAgent)
    }

    @Test func spotlightHitsInProtectedFoldersAreNeverRead() async {
        let protected = [
            fakeHome + "/Desktop/A.app", fakeHome + "/Documents/B.app", fakeHome + "/Downloads/C.app",
            fakeHome + "/Library/Mobile Documents/com~apple~CloudDocs/D.app", "/Volumes/X/E.app",
        ]
        let fs = MemoryFileSystem(
            Dictionary(uniqueKeysWithValues: protected.map { ($0, bundleRecord("id.\($0.count)", "N", at: $0)) }))
        let core = FakeCore()
        let apps = catalog(roots, core: core, fs: fs)
        await apps.applySpotlight(protected)
        #expect(fs.accesses == 0)
        #expect(core.changes.isEmpty)
    }

    // Spotlight hits are dropped under any `.build` folder, which is where `Scratch` lives, so these
    // tests use an in-memory file system with plain paths.
    @Test func spotlightHitWithKnownBundleIdNeverReplacesRootCopy() async throws {
        let rootCopy = "/Apps-root/Safari.app"
        let elsewhere = "/Opt/Mounted/Safari.app"
        let fs = MemoryFileSystem([
            rootCopy: bundleRecord("com.apple.Safari", "Safari", at: rootCopy),
            elsewhere: bundleRecord("com.apple.Safari", "Safari", at: elsewhere),
        ])
        let core = FakeCore()
        let apps = catalog(["/Apps-root"], core: core, fs: fs)
        await apps.fullScan()
        await apps.applySpotlight([elsewhere])
        #expect(core.changes.isEmpty)
        #expect(core.held["com.apple.safari"]?.launch == rootCopy)
        // Removing the root copy promotes the Spotlight one (one `added`).
        fs.remove(rootCopy)
        await apps.apply([FolderEvent(path: "/Apps-root")])
        #expect(core.changes.last?.added.map(\.launch) == [elsewhere])
        #expect(core.changes.last?.removed == [])
    }

    @Test func spotlightHitsAlreadyKnownSendNothing() async {
        let tool = "/Opt/Tool.app"
        let fs = MemoryFileSystem([tool: bundleRecord("com.example.tool", "Tool", at: tool)])
        let core = FakeCore()
        let apps = catalog(["/Apps-root"], core: core, fs: fs)
        await apps.applySpotlight([tool])
        #expect(core.changes.count == 1)
        await apps.applySpotlight([tool, "/Apps-root/Nothing.app"])
        #expect(core.changes.count == 1)
    }

    @MainActor
    @Test func spotlightTimeoutStopsTheQuery() {
        final class StuckQuery: ApplicationQuery {
            var stops = 0
            func start(finished: @escaping @MainActor ([String]) -> Void) -> Bool { true }
            func stop() { stops += 1 }
        }
        let query = StuckQuery()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let spotlight = SpotlightApps(query: query, scheduler: scheduler, log: log)
        var results: [[String]?] = []
        spotlight.run { results.append($0) }
        scheduler.advance(by: .seconds(29))
        #expect(query.stops == 0)
        scheduler.advance(by: .seconds(1))
        #expect(query.stops == 1)
        #expect(results.count == 1)
        #expect(results.first == .some(nil))
        #expect(log.count { $0.contains("did not finish within 30 s") } == 1)
    }
}

@Suite struct CatalogChangeTests {
    @Test func folderEventOnRootDirectoryFindsNewAndRenamedBundles() async throws {
        let scratch = Scratch("folder-root")
        let root = scratch.sub("Applications")
        let vendor = scratch.sub("Applications/Vendor")
        let old = writeBundle(in: root, name: "Old", id: "com.example.renamed")
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        let renamed = root + "/New.app"
        try FileManager.default.moveItem(atPath: old, toPath: renamed)
        let fresh = writeBundle(in: root, name: "Fresh", id: "com.example.fresh")
        await apps.apply([FolderEvent(path: root + "/")])
        let change = try #require(core.changes.last)
        #expect(Set(change.added.map(\.launch)) == [renamed, fresh])
        #expect(change.removed.isEmpty)
        let nested = writeBundle(in: vendor, name: "Nested", id: "com.example.nested")
        await apps.apply([FolderEvent(path: vendor)])
        #expect(core.changes.last?.added.map(\.launch) == [nested])
    }

    @Test func folderEventInsideABundleUpdatesThatBundle() async throws {
        let scratch = Scratch("folder-bundle")
        let root = scratch.sub("Applications")
        let bundle = writeBundle(
            in: root, name: "App", id: "com.example.app", options: BundleFixture(bundleName: "Before"))
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        writeBundle(in: root, name: "App", id: "com.example.app", options: BundleFixture(bundleName: "After"))
        touchPlist(bundle)
        await apps.apply([FolderEvent(path: bundle + "/Contents")])
        let change = try #require(core.changes.last)
        #expect(change.added.map(\.stableID) == ["com.example.app"])
        #expect(change.added.first?.altNames.contains("After") == true)
    }

    @Test func renamedBundleSendsOneUpdateNotRemoveAndAdd() async throws {
        let scratch = Scratch("rename")
        let root = scratch.sub("Applications")
        let old = writeBundle(in: root, name: "Before", id: "com.example.rename")
        let fake = FakeCore()
        let apps = catalog([root], core: fake)
        await apps.fullScan()
        try FileManager.default.moveItem(atPath: old, toPath: root + "/After.app")
        await apps.apply([FolderEvent(path: root)])
        let change = try #require(fake.changes.last)
        #expect(change.added.map(\.stableID) == ["com.example.rename"])
        #expect(change.removed.isEmpty)
        // The real core accepts it (an id in both lists would be INVALID_ARGUMENT).
        let box = SessionBox()
        let real = try await realCore(scratch, box: box)
        try real.appsSync([
            AppRecord(stableID: "com.example.rename", name: "Before", launch: old, iconKey: "com.example.rename")
        ])
        try real.appsChanged(added: change.added, removed: change.removed)
    }

    @Test func removingPreferredDuplicatePromotesTheOther() async throws {
        let scratch = Scratch("promote")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        let preferred = writeBundle(in: first, name: "Dup", id: "com.example.dup")
        let backup = writeBundle(in: second, name: "Dup", id: "com.example.dup")
        let core = FakeCore()
        let apps = catalog([first, second], core: core)
        await apps.fullScan()
        try FileManager.default.removeItem(atPath: preferred)
        await apps.apply([FolderEvent(path: first)])
        let change = try #require(core.changes.last)
        #expect(change.added.map(\.launch) == [backup])
        #expect(change.removed.isEmpty)
    }

    @Test func removingNonChosenDuplicateSendsNothing() async throws {
        let scratch = Scratch("non-chosen")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        writeBundle(in: first, name: "Dup", id: "com.example.dup")
        let backup = writeBundle(in: second, name: "Dup", id: "com.example.dup")
        let core = FakeCore()
        let apps = catalog([first, second], core: core)
        await apps.fullScan()
        try FileManager.default.removeItem(atPath: backup)
        await apps.apply([FolderEvent(path: second)])
        #expect(core.changes.isEmpty)
    }

    @Test func removingTheLastCopySendsOneRemove() async throws {
        let scratch = Scratch("last-copy")
        let root = scratch.sub("Applications")
        let bundle = writeBundle(in: root, name: "Gone", id: "com.example.Gone")
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        try FileManager.default.removeItem(atPath: bundle)
        await apps.apply([FolderEvent(path: root)])
        let change = try #require(core.changes.last)
        #expect(change.added.isEmpty)
        #expect(change.removed == ["com.example.Gone"])
    }

    @Test func mustScanSubDirsRescansThatRoot() async throws {
        let scratch = Scratch("must-scan")
        let root = scratch.sub("Applications")
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        let nested = writeBundle(in: scratch.sub("Applications/Vendor"), name: "Nested", id: "com.example.nested")
        // An event deep in the tree with MustScanSubDirs rescans the whole root.
        await apps.apply([FolderEvent(path: root + "/Vendor/Sub", mustScanSubDirs: true)])
        #expect(core.changes.last?.added.map(\.launch) == [nested])
    }

    @Test func rootChangedRescansThatRoot() async throws {
        let scratch = Scratch("root-changed")
        let root = scratch.sub("Applications")
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        let fresh = writeBundle(in: root, name: "Fresh", id: "com.example.fresh")
        await apps.apply([FolderEvent(path: root, didRootChange: true)])
        #expect(core.changes.last?.added.map(\.launch) == [fresh])
        // A parent of the root that moved rescans it too.
        let second = writeBundle(in: root, name: "Second", id: "com.example.second")
        await apps.apply([FolderEvent(path: scratch.path, didRootChange: true)])
        #expect(core.changes.last?.added.map(\.launch) == [second])
    }

    @Test func unmountDropsVanishedSpotlightCopies() async throws {
        let mounted = "/Opt/Mount/Tool.app"
        let fs = MemoryFileSystem([mounted: bundleRecord("com.example.tool", "Tool", at: mounted)])
        let core = FakeCore()
        let apps = catalog(["/Apps-root"], core: core, fs: fs)
        await apps.fullScan()
        await apps.applySpotlight([mounted])
        #expect(core.held["com.example.tool"] != nil)
        await apps.volumeUnmounted()
        #expect(core.changes.count == 1)
        fs.remove(mounted)
        await apps.volumeUnmounted()
        #expect(core.changes.last?.removed == ["com.example.tool"])
    }

    @Test func openFailureOnAVanishedCopyRemovesOrPromotesIt() async throws {
        let scratch = Scratch("open-failure")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        let preferred = writeBundle(in: first, name: "Dup", id: "com.example.dup")
        let backup = writeBundle(in: second, name: "Dup", id: "com.example.dup")
        let lonely = writeBundle(in: first, name: "Lonely", id: "com.example.lonely")
        let core = FakeCore()
        let apps = catalog([first, second], core: core)
        await apps.fullScan()
        // Still there: nothing changes.
        #expect(await apps.openFailed(at: preferred) == false)
        #expect(core.changes.isEmpty)
        try FileManager.default.removeItem(atPath: preferred)
        #expect(await apps.openFailed(at: preferred))
        #expect(core.changes.last?.added.map(\.launch) == [backup])
        try FileManager.default.removeItem(atPath: lonely)
        #expect(await apps.openFailed(at: lonely))
        #expect(core.changes.last?.removed == ["com.example.lonely"])
    }

    @Test func syncErrorRecoversWithoutRestart() async throws {
        let scratch = Scratch("sync-error")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "One", id: "com.example.one")
        let core = FakeCore()
        core.state.withLock { $0.failNextApps = 1 }
        let log = RecordingLogSink()
        let apps = catalog([root], core: core, log: log)
        await apps.fullScan()
        #expect(await apps.isDirty)
        #expect(log.count { $0.contains("apps sync failed") } == 1)
        writeBundle(in: root, name: "Two", id: "com.example.two")
        await apps.apply([FolderEvent(path: root)])
        // The next change is one full sync, after which the core holds exactly the chosen records.
        #expect(core.changes.isEmpty)
        #expect(Set(core.syncs.last?.map(\.stableID) ?? []) == ["com.example.one", "com.example.two"])
        #expect(Set(core.held.keys) == ["com.example.one", "com.example.two"])
        #expect(await apps.isDirty == false)
    }

    @Test func rescanOfUnchangedTreeSendsNothing() async throws {
        let scratch = Scratch("rescan-same")
        let root = scratch.sub("Applications")
        for index in 0..<5 {
            writeBundle(in: root, name: "App\(index)", id: "com.example.app\(index)")
        }
        let fs = CountingFileSystem()
        let core = FakeCore()
        let apps = catalog([root], core: core, fs: fs)
        await apps.fullScan()
        fs.reset()
        let stats = await apps.rescan()
        #expect(core.changes.isEmpty)
        #expect(fs.reads.isEmpty)
        #expect(stats.reads == 0)
        #expect(stats.bundles == 5)
    }

    @Test func rescanOfThreeHundredBundlesIsCheap() async throws {
        let scratch = Scratch("rescan-300")
        let root = scratch.sub("Applications")
        for index in 0..<300 {
            let folder = index % 3 == 0 ? scratch.sub("Applications/Group\(index % 10)") : root
            writeBundle(in: folder, name: "App\(index)", id: "com.example.app\(index)")
        }
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        var samples: [UInt64] = []
        for _ in 0..<5 {
            let stats = await apps.rescan()
            samples.append(stats.cpuNanoseconds)
            // A rescan that skipped part of the tree would also be cheap.
            #expect(stats.bundles == 300)
            #expect(stats.reads == 0, "an unchanged bundle is not read again")
        }
        let median = samples.sorted()[2]
        #expect(core.changes.isEmpty)
        #expect(median <= 30_000_000, "median rescan CPU \(median / 1000) us")
    }

    @Test func midCopyBundleWaitsForExecutableAndRefreshesIconWhenCopyFinishes() async throws {
        let scratch = Scratch("midcopy-refresh")
        let root = scratch.sub("Applications")
        let iconFolder = scratch.url.appending(path: "icons")
        let drawer = CountingDrawer()
        let cache = await IconCache(folder: iconFolder, drawer: drawer)
        let core = FakeCore()
        let fs = CountingFileSystem()
        let apps = catalog([root], core: core, fs: fs)

        let archiveDate = Date(timeIntervalSince1970: 1_577_836_800)  // 2020-01-01
        let bundle = writeBundle(
            in: root, name: "MidCopy", id: "com.example.midcopy",
            options: BundleFixture(executable: "MidCopy"))
        try FileManager.default.setAttributes(
            [.modificationDate: archiveDate], ofItemAtPath: bundle + "/Contents/Info.plist")

        await apps.fullScan()
        #expect(core.syncs.last?.isEmpty == true)
        await cache.update(all: await apps.iconEntries, changed: await apps.iconEntries)
        #expect(drawer.count == 0)

        // Executable lands with preserved archive mtime: bundle becomes ready and icons are drawn.
        let macOS = bundle + "/Contents/MacOS"
        let exePath = macOS + "/MidCopy"
        try FileManager.default.createDirectory(atPath: macOS, withIntermediateDirectories: true)
        try Data("v1".utf8).write(to: URL(filePath: exePath))
        try FileManager.default.setAttributes([.modificationDate: archiveDate], ofItemAtPath: exePath)

        await apps.apply([FolderEvent(path: macOS)])
        let firstRecord = try #require(core.changes.last?.added.first)
        #expect(firstRecord.stableID == "com.example.midcopy")
        let firstEntries = await apps.iconEntries
        await cache.update(all: firstEntries, changed: firstEntries)
        #expect(drawer.count == 2)
        let firstFiles = await cache.fileNames(forID: "com.example.midcopy")
        #expect(
            firstFiles == [
                "com.example.midcopy@\(firstRecord.modifiedMs)@aqua@v3.png",
                "com.example.midcopy@\(firstRecord.modifiedMs)@darkAqua@v3.png",
            ])

        // An unchanged rescan reads nothing even when CFBundleExecutable is declared.
        fs.reset()
        let quietStats = await apps.rescan()
        #expect(quietStats.reads == 0)

        // Advancing executable ctime while keeping Info.plist mtime fixed in the past advances
        // modifiedMs, so AppCatalog emits an update and IconCache refreshes cleanly.
        try await Task.sleep(for: .milliseconds(15))
        try Data("v2-updated".utf8).write(to: URL(filePath: exePath))
        try FileManager.default.setAttributes([.modificationDate: archiveDate], ofItemAtPath: exePath)

        await apps.apply([FolderEvent(path: macOS)])
        let updatedRecord = try #require(core.changes.last?.added.first)
        #expect(updatedRecord.modifiedMs > firstRecord.modifiedMs)
        let updatedEntries = await apps.iconEntries
        await cache.update(all: updatedEntries, changed: updatedEntries)
        #expect(drawer.count == 4)
        let updatedFiles = await cache.fileNames(forID: "com.example.midcopy")
        #expect(
            updatedFiles == [
                "com.example.midcopy@\(updatedRecord.modifiedMs)@aqua@v3.png",
                "com.example.midcopy@\(updatedRecord.modifiedMs)@darkAqua@v3.png",
            ])
        #expect(updatedFiles.isDisjoint(with: firstFiles))
    }
}

@MainActor
@Suite struct WakeRescanTests {
    @Test func wakeOrSessionActiveRunsOneDelayedRescan() async {
        let scheduler = ManualScheduler()
        let notifications = NotificationCenter()
        var rescans = 0
        let wake = WakeRescan(scheduler: scheduler, notificationCenter: notifications) { rescans += 1 }
        notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
        notifications.post(name: NSWorkspace.sessionDidBecomeActiveNotification, object: nil)
        #expect(await eventually { scheduler.pending == 1 })
        scheduler.advance(by: .seconds(4))
        #expect(rescans == 0)
        scheduler.advance(by: .seconds(1))
        #expect(rescans == 1)
        wake.trigger()
        scheduler.advance(by: .seconds(5))
        #expect(rescans == 2)
        wake.stop()
    }

    @Test func watcherStartFailureFallsBackToWakeRescan() async throws {
        let scratch = Scratch("watcher-fail")
        let root = scratch.sub("Applications")
        writeBundle(in: root, name: "One", id: "com.example.one")
        let failing = FolderWatcher(paths: [root], startStream: { _ in false }, onEvents: { _ in })
        #expect(failing.start() == false)
        let harness = DelegateHarness(scratch: scratch, roots: [root])
        harness.services.makeWatcher = { paths, onEvents in
            FolderWatcher(paths: paths, startStream: { _ in false }, onEvents: onEvents)
        }
        let delegate = harness.start()
        #expect(await eventually { delegate.discovery?.wake != nil })
        #expect(delegate.discovery?.areAppFolderWatchersOn == false)
        #expect(harness.log.count { $0.contains("FSEvents did not start") } == 1)
        writeBundle(in: root, name: "Two", id: "com.example.two")
        harness.notifications.post(name: NSWorkspace.didWakeNotification, object: nil)
        #expect(await eventually { harness.scheduler.pending >= 1 })
        harness.scheduler.advance(by: .seconds(5))
        #expect(await eventually { harness.core.held["com.example.two"] != nil })
        delegate.shutdown()
    }
}

@Suite struct CatalogRootPathTests {
    @Test func standardRootsHaveNoDoubleSlash() {
        // The home URL's path ends in "/" (FileManager.homeDirectoryForCurrentUser).
        let roots = AppRoots.standard(home: "/Users/x/")
        #expect(
            roots.paths == [
                "/Applications",
                "/System/Applications",
                "/System/Library/CoreServices/Applications",
                "/Users/x/Applications",
            ])
        #expect(roots.home == "/Users/x")
        #expect(!AppRoots.standard().paths.contains { $0.contains("//") })
    }

    @Test func singleSlashEventOnARootBuiltWithADoubleSlashRelistsIt() async throws {
        let scratch = Scratch("home-root")
        let home = scratch.sub("home")
        let apps = scratch.sub("home/Applications")
        let core = FakeCore()
        let catalog = AppCatalog(
            roots: AppRoots(paths: [home + "//Applications"], home: home + "/"), fileSystem: fixtureFileSystem(),
            core: core, log: RecordingLogSink())
        await catalog.fullScan()
        let fresh = writeBundle(in: apps, name: "Fresh", id: "com.example.homefresh")
        // FSEvents reports the root with one slash and a trailing one.
        await catalog.apply([FolderEvent(path: apps + "/")])
        #expect(core.changes.last?.added.map(\.launch) == [fresh])
    }

    @Test func eventInsideADepthThreeBundleIsIgnored() async throws {
        let scratch = Scratch("depth3")
        let root = scratch.sub("Applications")
        let deep = writeBundle(in: scratch.sub("Applications/Vendor/Sub"), name: "Deep", id: "com.example.deep")
        let core = FakeCore()
        let apps = catalog([root], core: core)
        await apps.fullScan()
        await apps.apply([FolderEvent(path: deep + "/Contents")])
        #expect(core.changes.isEmpty)
        #expect(await apps.chosenRecords.isEmpty)
        // Depth 2 still counts.
        let nested = writeBundle(in: scratch.sub("Applications/Vendor"), name: "Nested", id: "com.example.nested")
        await apps.apply([FolderEvent(path: nested + "/Contents")])
        #expect(core.changes.last?.added.map(\.launch) == [nested])
    }

    @Test func promotionAcrossIdSpellingsRemovesTheOldSpelling() async throws {
        let scratch = Scratch("spelling")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        let upper = writeBundle(in: first, name: "Zyxprobe", id: "Com.Example.Zyxprobe")
        let lower = writeBundle(in: second, name: "Zyxprobe", id: "com.example.zyxprobe")
        let fake = FakeCore()
        let apps = catalog([first, second], core: fake)
        await apps.fullScan()
        try FileManager.default.removeItem(atPath: upper)
        await apps.apply([FolderEvent(path: first)])
        let change = try #require(fake.changes.last)
        #expect(change.added.map(\.launch) == [lower])
        #expect(change.removed == ["Com.Example.Zyxprobe"])
        // The core matches ids exactly, as the real one does.
        #expect(fake.exactIDs == ["com.example.zyxprobe"])
    }

    @Test func promotionAcrossIdSpellingsLeavesOneRowInTheRealCore() async throws {
        let scratch = Scratch("spelling-real")
        let first = scratch.sub("A")
        let second = scratch.sub("B")
        let upper = writeBundle(in: first, name: "Zyxprobe", id: "Com.Example.Zyxprobe")
        writeBundle(in: second, name: "Zyxprobe", id: "com.example.zyxprobe")
        let box = SessionBox()
        let core = try await realCore(scratch, box: box)
        let apps = catalog([first, second], core: core)
        await apps.fullScan()
        try FileManager.default.removeItem(atPath: upper)
        await apps.apply([FolderEvent(path: first)])
        let session = await SearchSession(
            core: core, performer: FakePerformer(), scheduler: ManualScheduler(), log: RecordingLogSink())
        await MainActor.run {
            box.session = session
            session.textChanged("zyxprobe")
        }
        #expect(await eventually { session.block?.queryNo == session.latestQueryNo && session.block != nil })
        #expect(await MainActor.run { session.block?.count } == 1)
    }
}

@Suite struct CatalogKnownHolderTests {
    /// Alfred runs as an agent (no Dock icon); a root copy of it still counts (agents are dropped
    /// only from Spotlight hits).
    @Test func catalogNamesInstalledIDsWithoutCase() async throws {
        let scratch = Scratch("known-holder")
        let root = scratch.sub("Applications")
        writeBundle(
            in: root, name: "Alfred 5", id: "com.runningwithcrayons.Alfred", options: BundleFixture(isUIElement: true))
        writeBundle(in: root, name: "Other", id: "com.example.other")
        let catalog = AppCatalog(
            roots: AppRoots(paths: [root], home: "/flash-test-home"), fileSystem: fixtureFileSystem(),
            core: FakeCore(), log: RecordingLogSink())
        await catalog.fullScan()
        let names = await catalog.names(ofIDs: ["com.runningwithcrayons.alfred", "com.google.geminimacos"])
        #expect(names == ["com.runningwithcrayons.alfred": "Alfred 5"])
    }
}
