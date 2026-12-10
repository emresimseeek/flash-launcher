import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite struct BrowsersTests {
    @Test func safariBookmarksParsesFoldersReadingListAndDepthCap() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-safari-bm-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        // Build a nested folder chain 34 levels deep so the leaf at depth 35 is cut.
        var deepNode: [String: Any] = [
            "WebBookmarkType": "WebBookmarkTypeLeaf",
            "WebBookmarkUUID": "deep-leaf",
            "URLString": "https://deep.example.com/",
            "URIDictionary": ["title": "Too Deep"],
        ]
        for level in stride(from: 34, through: 1, by: -1) {
            deepNode = [
                "WebBookmarkType": "WebBookmarkTypeList",
                "Title": "L\(level)",
                "Children": [deepNode],
            ]
        }

        let plist: [String: Any] = [
            "Title": "",
            "Children": [
                [
                    "WebBookmarkType": "WebBookmarkTypeList",
                    "Title": "BookmarksBar",
                    "Children": [
                        [
                            "WebBookmarkType": "WebBookmarkTypeList",
                            "Title": "Dev",
                            "Children": [
                                [
                                    "WebBookmarkType": "WebBookmarkTypeLeaf",
                                    "WebBookmarkUUID": "uuid-1",
                                    "URLString": "https://swift.org/",
                                    "URIDictionary": ["title": "Swift"],
                                ],
                                [
                                    "WebBookmarkType": "WebBookmarkTypeLeaf",
                                    "WebBookmarkUUID": "uuid-2",
                                    "URLString": "https://notitle.example.com/",
                                ],
                                [
                                    "WebBookmarkType": "WebBookmarkTypeLeaf",
                                    "WebBookmarkUUID": "uuid-js",
                                    "URLString": "javascript:alert(1)",
                                    "URIDictionary": ["title": "Bookmarklet"],
                                ],
                            ],
                        ],
                        deepNode,
                    ],
                ],
                [
                    "WebBookmarkType": "WebBookmarkTypeList",
                    "Title": "com.apple.ReadingList",
                    "Children": [
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "rl-1",
                            "URLString": "https://webkit.org/",
                            "URIDictionary": ["title": "Fallback"],
                            "ReadingListNonSync": ["Title": "WebKit Reading"],
                        ]
                    ],
                ],
            ],
        ]

        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .binary, options: 0)
        let url = dir.appendingPathComponent("Bookmarks.plist")
        try data.write(to: url)

        let result = SafariBookmarks.read(at: url)
        #expect(result.outcome == .ok)
        #expect(result.records.count == 4)
        #expect(result.skipped >= 1)

        #expect(
            result.records[0]
                == BookmarkRecord(
                    id: "uuid-1",
                    title: "Swift",
                    url: "https://swift.org/",
                    folder: "Favorites\nDev"
                ))
        #expect(result.records[1].id == "uuid-2")
        #expect(result.records[1].title == "")
        // Supplied javascript: leaf is passed through; core skips non-HTTP(S) schemes.
        #expect(result.records[2].id == "uuid-js")
        #expect(
            result.records[3]
                == BookmarkRecord(
                    id: "rl-1",
                    title: "WebKit Reading",
                    url: "https://webkit.org/",
                    folder: "Reading List"
                ))
    }

    @Test func safariBookmarksMissingFileReturnsMissing() {
        let missing = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-missing-\(UUID().uuidString)/Bookmarks.plist")
        let result = SafariBookmarks.read(at: missing)
        #expect(result.outcome == .missing)
        #expect(result.records.isEmpty)
    }

    @Test func blockedListHoldsSafariWithoutFullDiskAccess() {
        let home = "/Users/tester"
        let denied = BlockedList.classify(
            access: .denied, home: home, roots: [], volumes: FakeVolumes(), mounts: []
        )
        #expect(denied.blocked.contains("/Users/tester/Library/Safari"))

        let unknown = BlockedList.classify(
            access: .unknown, home: home, roots: [], volumes: FakeVolumes(), mounts: []
        )
        #expect(unknown.blocked.contains("/Users/tester/Library/Safari"))

        let granted = BlockedList.classify(
            access: .granted, home: home, roots: [], volumes: FakeVolumes(), mounts: []
        )
        #expect(!granted.blocked.contains("/Users/tester/Library/Safari"))
    }

    @Test @MainActor func browserSymbolsExistInSystemSymbolCatalog() {
        let keys = ["browsers.history", "browsers.bookmarks", "browsers.loading", "browsers.access"]
        for key in keys {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil)
        }
        let storeSymbol = StoreMarketplaceModel.symbolName(for: "storeicon:native.browsers")
        #expect(NSImage(systemSymbolName: storeSymbol, accessibilityDescription: nil) != nil)
    }

    @Test func safariBookmarksFiltersBadItemsWithoutBreakingGoodBatch() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-safari-filter-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let longId = String(repeating: "i", count: SafariBookmarks.maxBookmarkIDBytes + 1)
        let longUrl = "https://example.com/" + String(repeating: "a", count: SafariBookmarks.maxURLBytes)
        let plist: [String: Any] = [
            "Title": "",
            "Children": [
                [
                    "WebBookmarkType": "WebBookmarkTypeList",
                    "Title": "Dev\u{0007}Folder",
                    "Children": [
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": longId,
                            "URLString": "https://long-id.example.com/",
                            "URIDictionary": ["title": "Too Long Id"],
                        ],
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "bad-url-len",
                            "URLString": longUrl,
                            "URIDictionary": ["title": "Too Long Url"],
                        ],
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "bad\nid",
                            "URLString": "https://ctrl-id.example.com/",
                            "URIDictionary": ["title": "Ctrl Id"],
                        ],
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "bad-url-ctrl",
                            "URLString": "https://ctrl\n.example.com/",
                            "URIDictionary": ["title": "Ctrl Url"],
                        ],
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "good-1",
                            "URLString": "https://good.example.com/",
                            "URIDictionary": ["title": "Clean\u{0007}Title"],
                        ],
                    ],
                ]
            ],
        ]
        let url = dir.appendingPathComponent("Bookmarks.plist")
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .binary, options: 0)
        try data.write(to: url)

        let result = SafariBookmarks.read(at: url)
        #expect(result.outcome == .ok)
        #expect(result.skipped == 4)
        #expect(result.records.count == 1)
        #expect(result.records[0].id == "good-1")
        #expect(result.records[0].title == "CleanTitle")
        #expect(result.records[0].folder == "DevFolder")

        let coreDir = dir.appendingPathComponent("core")
        try FileManager.default.createDirectory(at: coreDir, withIntermediateDirectories: true)
        let core = try Core(dataDirectory: coreDir, features: [.browsers]) { _ in }
        try core.bookmarksSupply(source: .safari, records: result.records)
    }

    @Test @MainActor func noSafariReadWhileBlockedAndOffMainSupplyWhenGranted() async throws {
        let homeScratch = Scratch("browsers-safari-gate")
        let safariDir = homeScratch.url.appendingPathComponent("Library/Safari", isDirectory: true)
        try FileManager.default.createDirectory(at: safariDir, withIntermediateDirectories: true)
        let plistURL = SafariBookmarks.plistURL(home: homeScratch.url)
        let plist: [String: Any] = [
            "Title": "",
            "Children": [
                [
                    "WebBookmarkType": "WebBookmarkTypeList",
                    "Title": "SecretSafariFolderMarker",
                    "Children": [
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "saf-marker-1",
                            "URLString": "https://secret-safari-url.example.org/",
                            "URIDictionary": ["title": "SecretSafariTitleMarker"],
                        ]
                    ],
                ]
            ],
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .binary, options: 0)
        try data.write(to: plistURL)

        let homePath = trimmedPath(homeScratch.url.path(percentEncoded: false))

        // Denied FDA: must never read or supply Safari bookmarks.
        let deniedHarness = DelegateHarness(scratch: Scratch("browsers-denied"))
        _ = deniedHarness.withFiles("denied-root", targets: FakeTargets([.eperm]))
        deniedHarness.services.arguments.append(contentsOf: ["--files", "on"])
        deniedHarness.services.fileServices = FileServices(
            source: FakeFileEventSource(), stat: FakeDiskStat(), targets: FakeTargets([.eperm]),
            volumes: FakeVolumes(), home: homePath, realpath: { $0 }, readMounts: mountsAtOnce)
        deniedHarness.core.state.withLock { $0.settings["browsers.enabled"] = "true" }
        let deniedDelegate = deniedHarness.start()
        defer { deniedDelegate.shutdown() }
        deniedDelegate.supplySafariBookmarksIfAllowed(core: deniedHarness.core, home: homeScratch.url)
        try await Task.sleep(for: .milliseconds(80))
        #expect(deniedHarness.core.bookmarksSupplyCalls.isEmpty)

        // Granted FDA: reads and supplies Safari bookmarks off @MainActor without leaking markers.
        let grantedHarness = DelegateHarness(scratch: Scratch("browsers-granted"))
        _ = grantedHarness.withFiles("granted-root", targets: FakeTargets([.open]))
        grantedHarness.services.arguments.append(contentsOf: ["--files", "on"])
        grantedHarness.services.fileServices = FileServices(
            source: FakeFileEventSource(), stat: FakeDiskStat(), targets: FakeTargets([.open]),
            volumes: FakeVolumes(), home: homePath, realpath: { $0 }, readMounts: mountsAtOnce)
        grantedHarness.core.state.withLock { $0.settings["browsers.enabled"] = "true" }
        let grantedDelegate = grantedHarness.start()
        defer { grantedDelegate.shutdown() }
        grantedDelegate.supplySafariBookmarksIfAllowed(core: grantedHarness.core, home: homeScratch.url)

        for _ in 0..<100 where grantedHarness.core.bookmarksSupplyCalls.isEmpty {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(grantedHarness.core.bookmarksSupplyCalls.count == 1)
        #expect(grantedHarness.core.bookmarksSupplyOnMainThread == [false])
        #expect(grantedHarness.core.bookmarksSupplyCalls[0].1.first?.title == "SecretSafariTitleMarker")

        let forbidden = [
            "SecretSafariFolderMarker",
            "SecretSafariTitleMarker",
            "secret-safari-url.example.org",
            "saf-marker-1",
            homePath,
            "Google Chrome",
            "Firefox",
            "Microsoft Edge",
            "Bookmarks.plist",
        ]
        for line in deniedHarness.log.lines + grantedHarness.log.lines {
            for marker in forbidden {
                #expect(!line.contains(marker), "marker \(marker) leaked in log: \(line)")
            }
        }
    }

    @Test @MainActor func openWithAndUrlsAreRecordedNotPerformed() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-rec-openwith-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let timingURL = dir.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingURL)
        let fake = FakePerformer()
        let recorder = RecordingPerformer(inner: fake, probe: probe)
        let executor = ActionExecutor(
            performer: recorder, runner: FakeRunner(), paster: FakePaster(),
            pasteboard: FakePasteboard(), log: RecordingLogSink())

        executor.perform(
            .openWith(app: "/Applications/Google Chrome.app", target: "https://secret-history.example/"),
            row: nil, origin: .panel)
        executor.perform(.openURL("https://secret-bookmark.example/"), row: nil, origin: .panel)

        #expect(fake.opened.isEmpty)
        #expect(fake.urls.isEmpty)
        #expect(fake.revealed.isEmpty)
        probe.flush()
        let lines = try String(contentsOf: timingURL, encoding: .utf8)
            .split(separator: "\n")
            .map(String.init)
        #expect(lines.contains("open_in_app documents 1"))
        #expect(lines.contains("open_url https"))
        for line in lines {
            #expect(!line.contains("secret-history.example"))
            #expect(!line.contains("secret-bookmark.example"))
            #expect(!line.contains("Chrome"))
        }
    }

    @Test @MainActor func knownListNamesSettingsDisableAndScopeEntryTiming() throws {
        #expect(ActionExecutor.knownListNames.contains("browser-history"))
        #expect(ActionExecutor.knownListNames.contains("bookmarks"))

        let harness = DelegateHarness(scratch: Scratch("browsers-settings-leave"))
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.enter(.bookmarks)
        #expect(controller.session.scope == .bookmarks)
        harness.core.state.withLock { $0.commands = [] }
        delegate.handle(.settingsChanged(section: "browsers"))
        #expect(controller.session.scope == .root)

        let timingScratch = Scratch("browsers-scope-entry")
        let timingURL = timingScratch.url.appendingPathComponent("timing.log")
        let probe = TimingProbe(file: timingURL)
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: harness.core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let timedController = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: probe, log: log, scheduler: scheduler))
        timedController.core = harness.core
        timedController.show()
        timedController.enter(.browserHistory)
        session.deliver(
            FakeBlock(
                queryNo: session.latestQueryNo, blockNo: 1,
                rows: [ResultRow(title: "Reading…", iconKey: "browsers.loading", kind: ResultRow.commandKind)]))
        session.resultsStale(visible: true)
        session.deliver(
            FakeBlock(
                queryNo: session.latestQueryNo, blockNo: 2,
                rows: [
                    ResultRow(
                        title: "Example", iconKey: "https://example.com/", kind: ResultRow.webPageKind)
                ]))
        timedController.enter(.bookmarks)
        session.deliver(
            FakeBlock(
                queryNo: session.latestQueryNo, blockNo: 3,
                rows: [
                    ResultRow(
                        title: "Swift", iconKey: "https://swift.org/", kind: ResultRow.bookmarkKind)
                ]))

        probe.flush()
        let lines = try String(contentsOf: timingURL, encoding: .utf8)
            .split(separator: "\n")
            .map(String.init)
        #expect(
            lines.contains {
                $0.hasPrefix("scope_entry browser_history first_rows_ms=") && $0.hasSuffix(" rows=1")
            })
        #expect(
            lines.contains {
                $0.hasPrefix("scope_entry bookmarks first_rows_ms=") && $0.hasSuffix(" rows=1")
            })
    }

    private func writeSafariBookmarkFixture(in homeURL: URL, title: String) throws {
        let safariDir = homeURL.appendingPathComponent("Library/Safari", isDirectory: true)
        try FileManager.default.createDirectory(at: safariDir, withIntermediateDirectories: true)
        let plist: [String: Any] = [
            "Title": "",
            "Children": [
                [
                    "WebBookmarkType": "WebBookmarkTypeList",
                    "Title": "BookmarksBar",
                    "Children": [
                        [
                            "WebBookmarkType": "WebBookmarkTypeLeaf",
                            "WebBookmarkUUID": "saf-int-1",
                            "URLString": "https://safari-fixture.example.org/",
                            "URIDictionary": ["title": title],
                        ]
                    ],
                ]
            ],
        ]
        let data = try PropertyListSerialization.data(fromPropertyList: plist, format: .binary, options: 0)
        try data.write(to: SafariBookmarks.plistURL(home: homeURL))
    }

    @Test @MainActor func integrationHomeAndFdaDeniedBlocksSafariWithFilesOffAndOn() async throws {
        let intHome = Scratch("browsers-int-home-denied")
        try writeSafariBookmarkFixture(in: intHome.url, title: "IntegrationSecretBookmark")
        let intHomePath = trimmedPath(intHome.url.path(percentEncoded: false))
        let expectedSafari = intHomePath + "/Library/Safari"
        let realHomeScratch = Scratch("browsers-real-home-denied")
        let realHomePath = trimmedPath(realHomeScratch.url.path(percentEncoded: false))

        // 1) --files off + --integration-home + --fda-override denied:
        //    files is nil, core receives blocked <integrationHome>/Library/Safari, no probe calls run,
        //    and supplySafariBookmarksIfAllowed does not read or supply.
        let offScratch = Scratch("browsers-int-off")
        let offTargets = FakeTargets([.open])
        let offHarness = DelegateHarness(scratch: offScratch)
        let offTiming = offScratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        offHarness.services.arguments.append(contentsOf: [
            "--timing-file", offTiming,
            "--integration-home", intHomePath,
            "--fda-override", "denied",
            "--files", "off",
        ])
        offHarness.services.fileServices = FileServices(
            source: FakeFileEventSource(), stat: FakeDiskStat(), targets: offTargets,
            volumes: FakeVolumes(), home: realHomePath, realpath: { $0 }, readMounts: mountsAtOnce)
        offHarness.core.state.withLock { $0.settings["browsers.enabled"] = "true" }
        let offDelegate = offHarness.start()
        defer { offDelegate.shutdown() }

        #expect(offDelegate.files == nil)
        #expect(offTargets.checked.withLock { $0 }.isEmpty)
        let offBlocked = offHarness.core.files.withLock { $0.blocked.last } ?? []
        #expect(offBlocked.contains(expectedSafari))
        #expect(offBlocked.contains(realHomePath + "/Library/Safari"))

        offDelegate.controller?.onBookmarksScope?()
        try await Task.sleep(for: .milliseconds(80))
        #expect(offHarness.core.bookmarksSupplyCalls.isEmpty)

        // 2) --files on + --integration-home + --fda-override denied:
        //    files is active, and blocked covers <integrationHome>/Library/Safari as well as realHome.
        let onScratch = Scratch("browsers-int-on")
        let onTargets = FakeTargets([.open])
        let onHarness = DelegateHarness(scratch: onScratch)
        _ = onHarness.withFiles("int-on-root", targets: onTargets)
        let onTiming = onScratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        onHarness.services.arguments.append(contentsOf: [
            "--timing-file", onTiming,
            "--integration-home", intHomePath,
            "--fda-override", "denied",
            "--files", "on",
        ])
        onHarness.services.fileServices = FileServices(
            source: FakeFileEventSource(), stat: FakeDiskStat(), targets: onTargets,
            volumes: FakeVolumes(), home: realHomePath, realpath: { $0 }, readMounts: mountsAtOnce)
        onHarness.core.state.withLock { $0.settings["browsers.enabled"] = "true" }
        let onDelegate = onHarness.start()
        defer { onDelegate.shutdown() }

        #expect(onDelegate.files != nil)
        #expect(onTargets.checked.withLock { $0 }.isEmpty)
        #expect(onDelegate.files?.blocked.contains(expectedSafari) == true)
        let onBlocked = onHarness.core.files.withLock { $0.blocked.last } ?? []
        #expect(onBlocked.contains(expectedSafari))

        onDelegate.controller?.onBookmarksScope?()
        try await Task.sleep(for: .milliseconds(80))
        #expect(onHarness.core.bookmarksSupplyCalls.isEmpty)
    }

    @Test @MainActor func filesOffTracksFdaRefreshAndAllowsSafariSupplyWhenGranted() async throws {
        let intHome = Scratch("browsers-files-off-granted")
        try writeSafariBookmarkFixture(in: intHome.url, title: "FilesOffGrantedBookmark")
        let intHomePath = trimmedPath(intHome.url.path(percentEncoded: false))

        let harnessScratch = Scratch("browsers-files-off-refresh")
        let targets = FakeTargets([.eperm])
        let harness = DelegateHarness(scratch: harnessScratch)
        let timingPath = harnessScratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: [
            "--timing-file", timingPath,
            "--integration-home", intHomePath,
            "--files", "off",
        ])
        harness.services.fileServices = FileServices(
            source: FakeFileEventSource(), stat: FakeDiskStat(), targets: targets,
            volumes: FakeVolumes(), home: intHomePath, realpath: { $0 }, readMounts: mountsAtOnce)
        harness.core.state.withLock { $0.settings["browsers.enabled"] = "true" }

        let delegate = harness.start()
        defer { delegate.shutdown() }

        #expect(delegate.files == nil)
        #expect(harness.core.files.withLock { $0.blocked.last }?.contains(intHomePath + "/Library/Safari") == true)
        delegate.controller?.onBookmarksScope?()
        try await Task.sleep(for: .milliseconds(80))
        #expect(harness.core.bookmarksSupplyCalls.isEmpty)

        // Grant FDA and simulate app activation: standalone access must refresh and unblock core.
        targets.set([.open])
        NotificationCenter.default.post(name: NSApplication.didBecomeActiveNotification, object: nil)
        #expect(await eventually { harness.core.files.withLock { $0.blocked.last } == [] })

        delegate.controller?.onBookmarksScope?()
        #expect(await eventually { harness.core.bookmarksSupplyCalls.count == 1 })
        #expect(harness.core.bookmarksSupplyOnMainThread == [false])
        #expect(harness.core.bookmarksSupplyCalls[0].1.first?.title == "FilesOffGrantedBookmark")
    }

    @Test @MainActor func realCoreBlocksIntegrationSafariHistoryUnderFdaDeniedAndFilesOff() async throws {
        let intHome = Scratch("browsers-core-safari-blocked")
        try writeSafariBookmarkFixture(in: intHome.url, title: "HiddenSafariBookmark")
        let intHomePath = trimmedPath(intHome.url.path(percentEncoded: false))

        let harnessScratch = Scratch("browsers-core-safari-harness")
        let harness = DelegateHarness(scratch: harnessScratch)
        let timingPath = harnessScratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: [
            "--timing-file", timingPath,
            "--integration-home", intHomePath,
            "--fda-override", "denied",
            "--files", "off",
        ])
        harness.services.makeCore = { (directory, handler) throws(FlashError) -> CoreClient in
            try Core(dataDirectory: directory, features: [.browsers], onEvent: handler)
        }

        let delegate = harness.start()
        defer { delegate.shutdown() }

        #expect(delegate.files == nil)
        let core = try #require(delegate.core as? Core)
        try core.setSetting("browsers.enabled", "true")
        let controller = try #require(delegate.controller)
        controller.show()
        controller.enter(.browserHistory)

        let sawAccessRow = await eventually {
            guard let block = controller.session.block else { return false }
            return (0..<block.count).contains { block.row(at: $0)?.iconKey == "browsers.access" }
        }
        #expect(sawAccessRow, "core must report Safari access row when --fda-override denied blocks integrationHome")
        controller.leaveScope()
    }
}
