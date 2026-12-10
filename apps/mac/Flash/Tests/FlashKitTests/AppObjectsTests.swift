import Carbon
import CoreServices
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class FakeAppObjectPlatform: AppleEventPlatform, @unchecked Sendable {
    let runningBundles = Mutex<Set<String>>(["com.apple.finder", "com.apple.systemevents"])
    let sendHandler = Mutex<(@Sendable (AppleEventRequest) -> AppleEventReply)?>(nil)
    let recordedEvents = Mutex<[AppleEventRequest]>([])

    func send(_ request: AppleEventRequest) -> AppleEventReply {
        recordedEvents.withLock { $0.append(request) }
        if let handler = sendHandler.withLock({ $0 }) {
            return handler(request)
        }
        return AppleEventReply(status: 0)
    }

    func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32 {
        0
    }

    func isRunning(bundleID: String) -> Bool {
        runningBundles.withLock { $0.contains(bundleID) }
    }

    func startHidden(
        bundleID: String, hides: Bool, addsToRecentItems: Bool, done: @escaping @MainActor (Bool) -> Void
    ) {
        Task { @MainActor in done(false) }
    }
}

@MainActor
private func waitUntil(_ condition: @escaping @MainActor () -> Bool) async -> Bool {
    await eventually(10) { condition() }
}

@Suite("AppObjects and FrontApp")
@MainActor
struct AppObjectsTests {
    @Test func selectionRouteABuildsTheURLOfTheSelection() throws {
        let request = FinderSelectionReader.selectionRequest(route: .urlProperty)
        let event = try #require(MacAppleEventPlatform.makeEventDescriptor(for: request))
        #expect(event.eventClass == AEEventClass(kAECoreSuite))
        #expect(event.eventID == AEEventID(kAEGetData))
        let direct = try #require(event.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(direct.descriptorType == DescType(typeObjectSpecifier))
        let outerData = try #require(direct.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(outerData.typeCodeValue == fourCharCode("pURL"))
        let inner = try #require(direct.forKeyword(AEKeyword(keyAEContainer)))
        let innerData = try #require(inner.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(innerData.typeCodeValue == fourCharCode("sele"))
    }

    @Test func selectionRouteBAsksForAnAliasList() throws {
        let request = FinderSelectionReader.selectionRequest(route: .aliasList)
        let event = try #require(MacAppleEventPlatform.makeEventDescriptor(for: request))
        let direct = try #require(event.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        let keyData = try #require(direct.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(keyData.typeCodeValue == fourCharCode("sele"))
        let reqType = try #require(event.paramDescriptor(forKeyword: AEKeyword(keyAERequestedType)))
        #expect(reqType.typeCodeValue == fourCharCode("alst"))
    }

    @Test func anEmptySelectionReadsTheInsertionLocation() async {
        let platform = FakeAppObjectPlatform()
        let callIndex = Mutex(0)
        platform.sendHandler.withLock { handler in
            handler = { _ in
                let idx = callIndex.withLock { v -> Int in
                    let cur = v
                    v += 1
                    return cur
                }
                if idx == 0 {
                    return AppleEventReply(status: 0, texts: [])
                }
                return AppleEventReply(status: 0, texts: ["file:///tmp"])
            }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FinderSelectionReader(channel: channel, route: .urlProperty)
        let got: SelectionReadResult = await withCheckedContinuation { cont in
            reader.readSelection(route: "finder", front: nil) { result in
                cont.resume(returning: result)
            }
        }
        withExtendedLifetime(reader) {}
        if case .items(let items, _, _) = got {
            #expect(items.count == 1)
            #expect(items[0].path == "/tmp")
            #expect(items[0].isCurrentFolder == true)
            #expect(items[0].isDirectory == true)
        } else {
            Issue.record("expected insertion location items, got \(got)")
        }
        let sent = platform.recordedEvents.withLock { $0 }
        #expect(sent.count == 2)
    }

    @Test func showInfoOpensInformationWindowsOfFileURLs() throws {
        let request = ShowInfoPerformer.makeRequest(paths: ["/tmp/a.txt", "/tmp/b.txt"])
        let event = try #require(MacAppleEventPlatform.makeEventDescriptor(for: request))
        #expect(event.eventClass == AEEventClass(kCoreEventClass))
        #expect(event.eventID == AEEventID(kAEOpenDocuments))
        let list = try #require(event.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(list.descriptorType == DescType(typeAEList))
        #expect(list.numberOfItems == 2)
        let first = try #require(list.atIndex(1))
        #expect(first.descriptorType == DescType(typeObjectSpecifier))
        #expect(first.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("iwnd"))
        let container = try #require(first.forKeyword(AEKeyword(keyAEContainer)))
        #expect(container.fileURLValue?.path == "/tmp/a.txt")
    }

    @Test func replyDecodingHandlesWrongTypeSingleTextAndZeroEnum() {
        let intDesc = NSAppleEventDescriptor(int32: 42)
        let wrong = MacAppleEventPlatform.decodeReply(directObject: intDesc, expected: .texts)
        #expect(wrong.status == Int32(errAECoercionFail))

        let single = NSAppleEventDescriptor(string: "file:///tmp/one.txt")
        let decoded = MacAppleEventPlatform.decodeReply(directObject: single, expected: .texts)
        #expect(decoded.status == 0)
        #expect(decoded.texts == ["file:///tmp/one.txt"])

        let zeroEnum = NSAppleEventDescriptor(enumCode: 0)
        let enumFail = MacAppleEventPlatform.decodeReply(directObject: zeroEnum, expected: .enumCode)
        #expect(enumFail.status == Int32(errAECoercionFail))

        let nullText = MacAppleEventPlatform.decodeReply(directObject: NSAppleEventDescriptor.null(), expected: .text)
        #expect(nullText.status == 0)
        #expect(nullText.text == nil)

        let missingText = MacAppleEventPlatform.decodeReply(
            directObject: NSAppleEventDescriptor(typeCode: OSType(cMissingValue)), expected: .text)
        #expect(missingText.status == 0)
        #expect(missingText.text == nil)

        let intText = MacAppleEventPlatform.decodeReply(directObject: intDesc, expected: .text)
        #expect(intText.status == Int32(errAECoercionFail))
    }

    @Test func objectReadsRunOnTheirOwnQueue() async {
        let platform = FakeAppObjectPlatform()
        let gate = DispatchSemaphore(value: 0)
        let readEntered = Mutex(false)
        platform.sendHandler.withLock { handler in
            handler = { req in
                if req.queue == .appObjects {
                    readEntered.withLock { $0 = true }
                    gate.wait()
                    return AppleEventReply(status: 0, texts: ["file:///tmp/a.txt"])
                }
                return AppleEventReply(status: 0)
            }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FinderSelectionReader(channel: channel, route: .urlProperty)
        var readDone = false
        reader.readSelection(route: "finder", front: nil) { _ in readDone = true }
        #expect(await waitUntil { readEntered.withLock { $0 } })

        // While the appObjects queue is blocked, a system-queue send still completes immediately.
        var systemDone = false
        let sysReq = AppleEventRequest(
            eventClass: AEEventClass(kCoreEventClass),
            eventID: AEEventID(kAERestart),
            target: .systemProcess,
            waitsForReply: false,
            queue: .system)
        channel.send(sysReq) { _ in systemDone = true }
        #expect(await waitUntil { systemDone })
        #expect(!readDone)

        gate.signal()
        #expect(await waitUntil { readDone })
    }

    @Test func tooManyItemsFeedNothingAndSaySo() async {
        let platform = FakeAppObjectPlatform()
        let many = (0..<1001).map { "file:///tmp/item-\($0).txt" }
        platform.sendHandler.withLock { $0 = { _ in AppleEventReply(status: 0, texts: many) } }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FinderSelectionReader(channel: channel, route: .urlProperty)
        var got: SelectionReadResult?
        reader.readSelection(route: "finder", front: nil) { got = $0 }
        #expect(await waitUntil { got != nil })
        withExtendedLifetime(reader) {}
        #expect(got == .tooMany)
    }

    @Test func itemsWithoutAFileURLAreSkipped() async {
        let platform = FakeAppObjectPlatform()
        platform.sendHandler.withLock {
            $0 = { _ in
                AppleEventReply(status: 0, texts: ["smb://server/share", "file:///tmp/real.txt"])
            }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FinderSelectionReader(channel: channel, route: .urlProperty)
        var got: SelectionReadResult?
        reader.readSelection(route: "finder", front: nil) { got = $0 }
        #expect(await waitUntil { got != nil })
        withExtendedLifetime(reader) {}
        if case .items(let items, let skipped, _) = got {
            #expect(items.count == 1)
            #expect(items[0].path == "/tmp/real.txt")
            #expect(skipped == 1)
        } else {
            Issue.record("expected 1 file item and 1 skipped")
        }
    }

    @Test func anEmptyRouteReadsNothingAndStoppedTargetIsNeverSent() async {
        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FinderSelectionReader(channel: channel, route: .urlProperty)
        var got: SelectionReadResult?
        reader.readSelection(route: "", front: nil) { got = $0 }
        #expect(got == .emptyRoute)
        #expect(platform.recordedEvents.withLock { $0.isEmpty })

        _ = platform.runningBundles.withLock { $0.remove("com.apple.finder") }
        var stoppedGot: SelectionReadResult?
        reader.readSelection(route: "finder", front: nil) { stoppedGot = $0 }
        #expect(stoppedGot == .notRunning)
        #expect(platform.recordedEvents.withLock { $0.isEmpty })
    }

    @Test func showInfoHidesThenBringsFinderForwardAndCapsAtTen() async {
        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        var order: [String] = []
        let performer = ShowInfoPerformer(
            channel: channel,
            recordMode: false,
            hidePanel: { order.append("hide") },
            activateFinder: { order.append("activate") }
        )
        let paths = (0..<12).map { "/tmp/f\($0).txt" }
        var got: ShowInfoOutcome?
        performer.showInfo(paths: paths, capForSummary: true) { got = $0 }
        #expect(await waitUntil { got != nil })
        #expect(got == .succeeded(shownCount: 10, capped: true))
        #expect(order == ["hide", "activate"])
    }

    @Test func trashMovesEveryKeptPathThenReadsAgainAndTerminalOpensOneFolder() async {
        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let showInfo = ShowInfoPerformer(channel: channel, recordMode: true, hidePanel: {})
        var recycledURLs: [URL] = []
        var openedFolder: String?
        let actions = SelectionActions(
            showInfo: showInfo,
            recordMode: false,
            recycle: { urls, done in
                recycledURLs = urls
                done(nil)
            },
            openInTerminal: { folder in
                openedFolder = folder
                return nil
            }
        )
        var shouldReRead = false
        actions.moveToTrash(paths: ["/tmp/a.txt", "/tmp/b.txt"]) { _, reRead in
            shouldReRead = reRead
        }
        #expect(recycledURLs.map(\.path) == ["/tmp/a.txt", "/tmp/b.txt"])
        #expect(shouldReRead)

        actions.openTerminalForSelection(paths: ["/tmp/folder"]) { _ in }
        #expect(openedFolder == "/tmp/folder")
    }

    @Test func fixtureReaderParsesSelectionWithoutSendingAppleEvents() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-fixture-\(UUID().uuidString).tsv")
        try "selection\t/tmp/one.txt\nselection\t/tmp/folder\tdir\n".write(
            to: tmp, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let reader = FixtureAppObjectReader(fixtureURL: tmp)
        var got: SelectionReadResult?
        reader.readSelection(route: "finder", front: nil) { got = $0 }
        if case .items(let items, _, _) = got {
            #expect(items.count == 2)
            #expect(
                items[0]
                    == SelectionReadItem(
                        path: "/tmp/one.txt", isDirectory: false, isPackage: false, isCurrentFolder: false))
            #expect(
                items[1]
                    == SelectionReadItem(
                        path: "/tmp/folder", isDirectory: true, isPackage: false, isCurrentFolder: false))
        } else {
            Issue.record("expected 2 fixture items, got \(String(describing: got))")
        }
    }

    @Test func hiddenHotkeyClearsBeforePerformSoShownPanelKeepsFrontApp() throws {
        let core = FakeCore()
        core.state.withLock {
            $0.firedAnswers = [.success(.openAppObjects(list: "selection", route: "finder"))]
        }
        let action = try AppDelegate.lookupHiddenPanelHotkey(
            core: core, combo: "F7", wasHidden: true, frontID: "com.apple.finder")
        #expect(action == .openAppObjects(list: "selection", route: "finder"))
        // Simulate executor.perform showing the panel after lookupHiddenPanelHotkey returns.
        try core.setFrontApp("com.apple.finder")
        #expect(
            core.calls == [
                "setFrontApp:com.apple.finder",
                "hotkeyFired",
                "setFrontApp:",
                "setFrontApp:com.apple.finder",
            ])
    }

    @Test func safariTabReadsTheCurrentTab() async throws {
        let urlReq = try #require(FrontTabReader.urlRequest(route: "safari", bundleID: "com.apple.Safari"))
        let urlDesc = try #require(MacAppleEventPlatform.makeEventDescriptor(for: urlReq))
        #expect(urlDesc.eventClass == AEEventClass(kAECoreSuite))
        #expect(urlDesc.eventID == AEEventID(kAEGetData))
        let urlObj = try #require(urlDesc.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(urlObj.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("pURL"))
        let tabObj = try #require(urlObj.forKeyword(AEKeyword(keyAEContainer)))
        #expect(tabObj.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("cTab"))
        let winObj = try #require(tabObj.forKeyword(AEKeyword(keyAEContainer)))
        #expect(winObj.forKeyword(AEKeyword(keyAEDesiredClass))?.typeCodeValue == fourCharCode("cwin"))
        #expect(winObj.forKeyword(AEKeyword(keyAEKeyForm))?.enumCodeValue == OSType(formAbsolutePosition))
        #expect(winObj.forKeyword(AEKeyword(keyAEKeyData))?.int32Value == 1)

        let titleReq = try #require(FrontTabReader.titleRequest(route: "safari", bundleID: "com.apple.Safari"))
        let titleDesc = try #require(MacAppleEventPlatform.makeEventDescriptor(for: titleReq))
        let titleObj = try #require(titleDesc.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(titleObj.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("pnam"))

        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert("com.apple.Safari") }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, text: "https://developer.apple.com"),
            AppleEventReply(status: 0, text: "Apple Developer"),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FrontTabReader(channel: channel)
        var got: FrontTabReadResult?
        reader.readFrontTab(
            route: "safari",
            front: FrontApp(pid: 42, name: "Safari", bundleID: "com.apple.Safari")
        ) { got = $0 }
        #expect(await waitUntil { got != nil })
        withExtendedLifetime(reader) {}
        if case .tab(let item, _) = got {
            #expect(
                item
                    == FrontTabReadItem(
                        title: "Apple Developer",
                        url: "https://developer.apple.com",
                        bundleID: "com.apple.Safari",
                        canReadingList: true))
        } else {
            Issue.record("expected safari tab, got \(String(describing: got))")
        }
    }

    @Test func chromiumTabReadsTheActiveTab() async throws {
        let urlReq = try #require(FrontTabReader.urlRequest(route: "chromium", bundleID: "com.google.Chrome"))
        let urlDesc = try #require(MacAppleEventPlatform.makeEventDescriptor(for: urlReq))
        let urlObj = try #require(urlDesc.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(urlObj.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("URL "))
        let tabObj = try #require(urlObj.forKeyword(AEKeyword(keyAEContainer)))
        #expect(tabObj.forKeyword(AEKeyword(keyAEKeyData))?.typeCodeValue == fourCharCode("acTa"))
        let winObj = try #require(tabObj.forKeyword(AEKeyword(keyAEContainer)))
        #expect(winObj.forKeyword(AEKeyword(keyAEDesiredClass))?.typeCodeValue == fourCharCode("cwin"))
        #expect(winObj.forKeyword(AEKeyword(keyAEKeyData))?.int32Value == 1)

        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert("com.google.Chrome") }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, text: "https://example.org/docs"),
            AppleEventReply(status: 0, text: "Example Docs"),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FrontTabReader(channel: channel)
        var got: FrontTabReadResult?
        reader.readFrontTab(
            route: "chromium",
            front: FrontApp(pid: 99, name: "Google Chrome", bundleID: "com.google.Chrome")
        ) { got = $0 }
        #expect(await waitUntil { got != nil })
        withExtendedLifetime(reader) {}
        if case .tab(let item, _) = got {
            #expect(
                item
                    == FrontTabReadItem(
                        title: "Example Docs",
                        url: "https://example.org/docs",
                        bundleID: "com.google.Chrome",
                        canReadingList: false))
        } else {
            Issue.record("expected chromium tab, got \(String(describing: got))")
        }
    }

    @Test func aMissingWindowSaysSo() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert("com.google.Chrome") }
        platform.sendHandler.withLock {
            $0 = { _ in AppleEventReply(status: Int32(errAENoSuchObject)) }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let reader = FrontTabReader(channel: channel)
        var got: FrontTabReadResult?
        reader.readFrontTab(
            route: "chromium",
            front: FrontApp(pid: 99, name: "Google Chrome", bundleID: "com.google.Chrome")
        ) { got = $0 }
        #expect(await waitUntil { got != nil })
        withExtendedLifetime(reader) {}
        #expect(got == .noWindow(browserName: "Google Chrome"))
    }

    @Test func readingListSendsTheURLAndTitle() async throws {
        let req = ReadingListPerformer.request(
            url: "https://swift.org", title: "Swift.org", bundleID: "com.apple.Safari")
        let desc = try #require(MacAppleEventPlatform.makeEventDescriptor(for: req))
        #expect(desc.eventClass == AEEventClass(fourCharCode("sfri")))
        #expect(desc.eventID == AEEventID(fourCharCode("arli")))
        #expect(desc.paramDescriptor(forKeyword: AEKeyword(keyDirectObject))?.stringValue == "https://swift.org")
        #expect(desc.paramDescriptor(forKeyword: AEKeyword(fourCharCode("rlit")))?.stringValue == "Swift.org")

        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let recorded = Mutex<[String]>([])
        let recordingPerformer = ReadingListPerformer(
            channel: channel,
            recordMode: true,
            timingLine: { line in recorded.withLock { $0.append(line) } }
        )
        var outcome: ReadingListOutcome?
        recordingPerformer.add(url: "https://swift.org", title: "Swift.org") { outcome = $0 }
        #expect(outcome == .succeeded)
        #expect(recorded.withLock { $0 } == ["app_object reading_list items=1"])
        #expect(platform.recordedEvents.withLock { $0.isEmpty })
    }

    @Test func saveAsQuicklinkFillsTheEditor() {
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: FakeCore(), performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler,
                notificationCenter: NotificationCenter()))
        controller.appObjects.keptFrontTab = {
            FrontTabReadItem(
                title: "Swift Documentation",
                url: "https://docs.swift.org/guide",
                bundleID: "com.apple.Safari",
                canReadingList: true)
        }
        let row = ResultRow(
            title: "Swift Documentation",
            subtitle: "https://docs.swift.org/guide",
            iconKey: "com.apple.Safari",
            accessory: "",
            kind: ResultRow.tabKind,
            matches: []
        )
        let titled = controller.quicklinkDraftForTab(row: row)
        #expect(titled.name == "Swift Documentation")
        #expect(titled.link == "https://docs.swift.org/guide")

        controller.appObjects.keptFrontTab = {
            FrontTabReadItem(
                title: "",
                url: "https://docs.swift.org/guide",
                bundleID: "com.apple.Safari",
                canReadingList: true)
        }
        let untitled = controller.quicklinkDraftForTab(row: row)
        #expect(untitled.name == "docs.swift.org")
        #expect(untitled.link == "https://docs.swift.org/guide")
    }

    @Test func fixtureReaderParsesTabWithoutSendingAppleEvents() throws {
        let tmp = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-tab-fixture-\(UUID().uuidString).tsv")
        try "tab\tExample Page\thttps://example.com/a\treading-list\n".write(
            to: tmp, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: tmp) }

        let reader = FixtureAppObjectReader(fixtureURL: tmp)
        var got: FrontTabReadResult?
        reader.readFrontTab(route: "safari", front: nil) { got = $0 }
        if case .tab(let item, _) = got {
            #expect(
                item
                    == FrontTabReadItem(
                        title: "Example Page",
                        url: "https://example.com/a",
                        bundleID: "com.apple.Safari",
                        canReadingList: true))
        } else {
            Issue.record("expected fixture tab, got \(String(describing: got))")
        }
    }

    @Test func theBrowsersRowHasNoState() {
        let platform = FakeAppObjectPlatform()
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let model = AppActionsSettingsModel(
            listedCommands: {
                [
                    CommandEntry(
                        itemKey: "commands:browser.current_tab", title: "Current Tab", iconKey: "browser.current_tab",
                        accessory: "")
                ]
            },
            reader: reader,
            channel: channel,
            prompts: nil
        )
        model.onAppear()
        let row = model.rows.first { $0.id == AutomationTarget.browsersID }
        #expect(row != nil)
        #expect(row?.phase == AppActionsRow.Phase.stateless)
        #expect(row?.stateText == "")
        #expect(row?.showsAllowButton == false)
        #expect(row?.noteText(panes: .current) == "macOS asks once per browser")
        #expect(row?.featuresText == "Current Tab")
    }

    @Test func sessionPerformOpenAppObjectsTabEntersFrontTabScope() {
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: FakeCore(), performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler,
                notificationCenter: NotificationCenter()))
        var enteredRoute: String?
        var leftCount = 0
        controller.appObjects.onFrontTabScope = { route, _ in enteredRoute = route }
        controller.appObjects.onLeaveFrontTabScope = { leftCount += 1 }

        controller.session(session, perform: .openAppObjects(list: "tab", route: "safari"), row: nil)
        #expect(session.scope == .frontTab)
        #expect(enteredRoute == "safari")

        controller.hide(.escape)
        #expect(leftCount >= 1)
    }

    @Test func musicStoppedGivesNoRow() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(AppleMusicPlayer.bundleIdentifier) }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSS")))
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let player = AppleMusicPlayer(channel: channel)
        var got: PlayerReadOutcome?
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(got == PlayerReadOutcome.none)
        #expect(platform.recordedEvents.withLock { $0.count } == 1)
    }

    @Test func musicFastForwardCountsAsPlaying() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(AppleMusicPlayer.bundleIdentifier) }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSF"))),
            AppleEventReply(status: 0, text: "Midnight City"),
            AppleEventReply(status: 0, text: "M83"),
            AppleEventReply(status: 0, text: "Hurry Up"),
            AppleEventReply(status: 0, boolean: true),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let player = AppleMusicPlayer(channel: channel)
        var got: PlayerReadOutcome?
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(
            got
                == .track(
                    NowPlayingTrackItem(
                        token: "music",
                        title: "Midnight City",
                        artist: "M83",
                        album: "Hurry Up",
                        appName: "Music",
                        bundleID: "com.apple.Music",
                        isPlaying: true,
                        canFavorite: true,
                        isFavorited: true)))
    }

    @Test func musicMissingOptionalMetadataDefaultsToEmptyAndNoTrackReturnsNone() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(AppleMusicPlayer.bundleIdentifier) }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSP"))),
            AppleEventReply(status: 0, text: "Live Stream"),
            AppleEventReply(status: Int32(errAECoercionFail)),
            AppleEventReply(status: Int32(errAECoercionFail)),
            AppleEventReply(status: Int32(errAECoercionFail)),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let player = AppleMusicPlayer(channel: channel)
        var got: PlayerReadOutcome?
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(
            got
                == .track(
                    NowPlayingTrackItem(
                        token: "music",
                        title: "Live Stream",
                        artist: "",
                        album: "",
                        appName: "Music",
                        bundleID: "com.apple.Music",
                        isPlaying: true,
                        canFavorite: true,
                        isFavorited: false)))

        // -1728 (no current track) still yields .none.
        let noTrackReplies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSP"))),
            AppleEventReply(status: 0, text: "Song"),
            AppleEventReply(status: Int32(errAENoSuchObject)),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in noTrackReplies.withLock { $0.removeFirst() } }
        }
        got = nil
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(got == PlayerReadOutcome.none)
    }

    @Test func anEmptySpotifyReadGivesNoRow() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(SpotifyPlayer.bundleIdentifier) }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSP"))),
            AppleEventReply(status: 0, text: ""),
            AppleEventReply(status: Int32(errAECoercionFail)),
            AppleEventReply(status: Int32(errAECoercionFail)),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let player = SpotifyPlayer(channel: channel)
        var got: PlayerReadOutcome?
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(got == PlayerReadOutcome.none)
    }

    @Test func spotifyMissingOptionalMetadataAndSpurSucceedWithoutFailingRead() async {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(SpotifyPlayer.bundleIdentifier) }
        let replies = Mutex<[AppleEventReply]>([
            AppleEventReply(status: 0, enumCode: OSType(fourCharCode("kPSp"))),
            AppleEventReply(status: 0, text: "Untitled Track"),
            AppleEventReply(status: Int32(errAECoercionFail)),
            AppleEventReply(status: Int32(errAECoercionFail)),
            AppleEventReply(status: Int32(errAECoercionFail)),
        ])
        platform.sendHandler.withLock {
            $0 = { _ in replies.withLock { $0.removeFirst() } }
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let player = SpotifyPlayer(channel: channel)
        var got: PlayerReadOutcome?
        player.readCurrentTrack { got = $0 }
        #expect(await eventually { got != nil })
        withExtendedLifetime(player) {}
        #expect(
            got
                == .track(
                    NowPlayingTrackItem(
                        token: "spotify",
                        title: "Untitled Track",
                        artist: "",
                        album: "",
                        appName: "Spotify",
                        bundleID: "com.spotify.client",
                        isPlaying: false,
                        canFavorite: false,
                        isFavorited: false,
                        trackURL: nil)))
    }

    @Test func favoriteSetsThePromisedValue() {
        let favReq = PlayerActionPerformer.favoriteRequest(favorited: true)
        let unfavReq = PlayerActionPerformer.favoriteRequest(favorited: false)
        #expect(favReq.eventClass == AEEventClass(kAECoreSuite))
        #expect(favReq.eventID == AEEventID(kAESetData))
        #expect(favReq.target == .bundle("com.apple.Music"))
        #expect(favReq.parameters[FourCharCode(keyAEData)] == .boolean(true))
        #expect(unfavReq.parameters[FourCharCode(keyAEData)] == .boolean(false))
        #expect(MacAppleEventPlatform.makeEventDescriptor(for: favReq) != nil)
        #expect(MacAppleEventPlatform.makeEventDescriptor(for: unfavReq) != nil)
    }

    @Test func previousUsesPreviousTrackNotBackTrack() {
        let musicPrev = PlayerActionPerformer.previousTrackRequest(token: "music")
        #expect(musicPrev?.eventClass == AEEventClass(fourCharCode("hook")))
        #expect(musicPrev?.eventID == AEEventID(fourCharCode("Prev")))
        #expect(musicPrev?.eventID != AEEventID(fourCharCode("Back")))

        let spotifyPrev = PlayerActionPerformer.previousTrackRequest(token: "spotify")
        #expect(spotifyPrev?.eventClass == AEEventClass(fourCharCode("spfy")))
        #expect(spotifyPrev?.eventID == AEEventID(fourCharCode("Prev")))
    }

    @Test func everyVerbHidesThePanelFirst() {
        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        var hideCount = 0
        let recorded = Mutex<[String]>([])
        let performer = PlayerActionPerformer(
            channel: channel,
            recordMode: true,
            hidePanel: { hideCount += 1 },
            timingLine: { line in recorded.withLock { $0.append(line) } }
        )

        var doneCount = 0
        performer.togglePlayback(token: "music") { _ in doneCount += 1 }
        performer.nextTrack(token: "music") { _ in doneCount += 1 }
        performer.previousTrack(token: "spotify") { _ in doneCount += 1 }
        performer.setFavorite(token: "music", favorited: true) { _ in doneCount += 1 }
        performer.showTrackInApp(token: "spotify", trackURL: "spotify:track:123") { _ in doneCount += 1 }

        #expect(hideCount == 5)
        #expect(doneCount == 5)
        #expect(
            recorded.withLock { $0 } == [
                "app_object toggle_playback items=1",
                "app_object next_track items=1",
                "app_object previous_track items=1",
                "app_object favorite_track items=1",
                "app_object show_track items=1",
            ])
        #expect(platform.recordedEvents.withLock { $0.isEmpty })
    }

    @Test func showInSpotifyActivatesAndOpensTrackURL() {
        let platform = FakeAppObjectPlatform()
        _ = platform.runningBundles.withLock { $0.insert(SpotifyPlayer.bundleIdentifier) }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        var openedApp: String?
        var openedURL: URL?
        let performer = PlayerActionPerformer(
            channel: channel,
            recordMode: false,
            hidePanel: {},
            openApplication: { openedApp = $0 },
            openURL: { openedURL = $0 }
        )
        var outcome: PlayerActionOutcome?
        performer.showTrackInApp(token: "spotify", trackURL: "spotify:track:abc") { outcome = $0 }
        #expect(outcome == .succeeded)
        #expect(openedApp == "com.spotify.client")
        #expect(openedURL == URL(string: "spotify:track:abc"))
    }

    @Test func showInSpotifyWhenStoppedFailsWithoutLaunching() {
        let platform = FakeAppObjectPlatform()
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        var openedApp: String?
        var openedURL: URL?
        let performer = PlayerActionPerformer(
            channel: channel,
            recordMode: false,
            hidePanel: {},
            openApplication: { openedApp = $0 },
            openURL: { openedURL = $0 }
        )
        var outcome: PlayerActionOutcome?
        performer.showTrackInApp(token: "spotify", trackURL: "spotify:track:abc") { outcome = $0 }
        #expect(outcome == .failed("Spotify is not running"))
        #expect(openedApp == nil)
        #expect(openedURL == nil)
    }

    @Test func nowPlayingEntryForwardsTitleAndExtractsTokenBeforeHide() async {
        let platform = FakeAppObjectPlatform()
        platform.runningBundles.withLock {
            $0.insert(AppleMusicPlayer.bundleIdentifier)
            $0.insert(SpotifyPlayer.bundleIdentifier)
        }
        let channel = AppleEventChannel(platform: platform, scheduler: ManualScheduler())
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let core = FakeCore()
        let session = SearchSession(core: core, performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler,
                notificationCenter: NotificationCenter()))

        var openedURL: URL?
        var kept: [NowPlayingTrackItem] = []
        controller.appObjects.keptTracks = { kept }
        controller.appObjects.onLeaveNowPlayingScope = { kept = [] }
        controller.appObjects.playerActions = PlayerActionPerformer(
            channel: channel,
            recordMode: false,
            hidePanel: { controller.hide(.action) },
            openApplication: { _ in },
            openURL: { openedURL = $0 }
        )

        let tracks = [
            NowPlayingTrackItem(
                token: "music", title: "Midnight City", artist: "M83", album: "Hurry Up",
                appName: "Music", bundleID: "com.apple.Music", isPlaying: true, canFavorite: true),
            NowPlayingTrackItem(
                token: "spotify", title: "Track", artist: "Artist", album: "Album",
                appName: "Spotify", bundleID: "com.spotify.client", isPlaying: false,
                trackURL: "spotify:track:kept123"),
        ]
        let rows = [
            ResultRow(title: "Midnight City", iconKey: "com.apple.Music", kind: ResultRow.trackKind),
            ResultRow(title: "Track", iconKey: "com.spotify.client", kind: ResultRow.trackKind),
        ]
        core.state.withLock { $0.itemKeys = ["now_playing:music", "now_playing:spotify"] }

        func enterWithTracks() {
            kept = tracks
            controller.enterNowPlayingScope()
            let q = core.state.withLock { $0.nextQueryNo }
            session.deliver(FakeBlock(queryNo: q, blockNo: q, rows: rows))
        }

        enterWithTracks()
        controller.runAction(
            RowAction(kind: .favoriteTrack, pick: .primary, title: "Favorite", footer: ""))
        #expect(await eventually { platform.recordedEvents.withLock { $0.count == 1 } })
        let favEvent = platform.recordedEvents.withLock { $0[0] }
        #expect(favEvent.eventID == AEEventID(kAESetData))
        #expect(favEvent.parameters[FourCharCode(keyAEData)] == .boolean(true))

        enterWithTracks()
        controller.runAction(
            RowAction(kind: .favoriteTrack, pick: .primary, title: "Remove from Favorites", footer: ""))
        #expect(await eventually { platform.recordedEvents.withLock { $0.count == 2 } })
        #expect(platform.recordedEvents.withLock { $0[1].parameters[FourCharCode(keyAEData)] } == .boolean(false))

        enterWithTracks()
        session.moveSelection(by: 1)
        controller.runAction(
            RowAction(kind: .showTrackInApp, pick: .primary, title: "Show in Spotify", footer: ""))
        #expect(openedURL == URL(string: "spotify:track:kept123"))
        #expect(kept.isEmpty)
    }

    @Test func fixtureReaderParsesTracksAndSortsPlayingFirst() async throws {
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent(
            "now-playing-fixture-\(UUID().uuidString).tsv")
        defer { try? FileManager.default.removeItem(at: tmp) }
        let body = [
            "track\tspotify\tBohemian Rhapsody\tQueen\tA Night at the Opera\tSpotify\tcom.spotify.client\t",
            "track\tmusic\tMidnight City\tM83\tHurry Up\tMusic\tcom.apple.Music\tplaying,can-favorite,favorited",
        ].joined(separator: "\n")
        try body.write(to: tmp, atomically: true, encoding: .utf8)

        let reader = FixtureAppObjectReader(fixtureURL: tmp)
        var got: NowPlayingReadResult?
        reader.readPlayers { got = $0 }
        #expect(await eventually { got != nil })
        if case .tracks(let items, _) = got {
            #expect(items.count == 2)
            #expect(items[0].token == "music")
            #expect(items[0].isPlaying == true)
            #expect(items[0].canFavorite == true)
            #expect(items[0].isFavorited == true)
            #expect(items[1].token == "spotify")
            #expect(items[1].isPlaying == false)
            #expect(items[1].canFavorite == false)
        } else {
            Issue.record("expected fixture tracks, got \(String(describing: got))")
        }
    }

    @Test func musicAndSpotifyRowsFollowTheirCommand() {
        let platform = FakeAppObjectPlatform()
        let scheduler = ManualScheduler()
        let reader = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let model = AppActionsSettingsModel(
            listedCommands: {
                [
                    CommandEntry(
                        itemKey: "commands:media.now_playing", title: "Now Playing", iconKey: "media.now_playing",
                        accessory: "")
                ]
            },
            reader: reader,
            channel: channel,
            prompts: nil
        )
        model.onAppear()
        let musicRow = model.rows.first { $0.id == AutomationTarget.musicID }
        let spotifyRow = model.rows.first { $0.id == AutomationTarget.spotifyID }
        #expect(musicRow?.featuresText == "Now Playing")
        #expect(spotifyRow?.featuresText == "Now Playing")
    }

    @Test func enterNowPlayingScopeAndHideClears() {
        let log = RecordingLogSink()
        let scheduler = ManualScheduler()
        let session = SearchSession(core: FakeCore(), performer: FakePerformer(), scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler,
                notificationCenter: NotificationCenter()))
        var entered = 0
        var left = 0
        controller.appObjects.onNowPlayingScope = { entered += 1 }
        controller.appObjects.onLeaveNowPlayingScope = { left += 1 }

        controller.enterNowPlayingScope()
        #expect(session.scope == .nowPlaying)
        #expect(entered == 1)

        controller.hide(.escape)
        #expect(left >= 1)
    }

    @Test func mediaEnrichmentLyricsMenuBarAndSeekRequests() {
        let lrc = "[00:05.50] First line\n[01:10.00] Second line\n[01:25.20] Third line"
        let parsed = MediaEnrichmentService.parseSyncedLyrics(lrc)
        #expect(parsed.count == 3)
        #expect(MediaEnrichmentService.activeLineIndex(in: parsed, at: 72.0) == 1)
        #expect(MediaEnrichmentService.activeLineIndex(in: parsed, at: 86.0) == 2)

        let title = NowPlayingMenuBarController.formatMenuBarTitle(title: "Artık Sen Yoksun", artist: "Poizi")
        #expect(title == "Artık Sen Yoksun · Poizi")
        let clipped = NowPlayingMenuBarController.formatMenuBarTitle(
            title: "A Very Long Track Title That Must Be Truncated Cleanly", artist: "Artist")
        #expect(clipped.count == 34 && clipped.hasSuffix("\u{2026}"))

        let seekReq = PlayerActionPerformer.seekRequest(token: "spotify", positionSeconds: 42.5)
        #expect(seekReq?.eventID == AEEventID(kAESetData))
        #expect(seekReq?.parameters[FourCharCode(keyAEData)] == .double(42.5))
    }
}
