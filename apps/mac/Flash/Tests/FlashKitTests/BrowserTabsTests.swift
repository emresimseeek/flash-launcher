import AppKit
import CFlash
import Carbon
import CoreServices
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

private final class CapturingTabLog: LogSink, @unchecked Sendable {
    let entries = Mutex<[String]>([])
    func write(_ level: LogLevel, _ message: String) {
        let _ = level
        entries.withLock { $0.append(message) }
    }
}

private final class FakeTabAppleEventPlatform: AppleEventPlatform, @unchecked Sendable {
    let runningBundles = Mutex<Set<String>>([])
    let consentStatuses = Mutex<[String: Int32]>([:])
    let askStatuses = Mutex<[String: Int32]>([:])
    let sendHandler = Mutex<(@Sendable (AppleEventRequest) -> AppleEventReply)?>(nil)
    let permissionHandler = Mutex<(@Sendable (AppleEventRequest, Bool) -> Int32)?>(nil)
    let recordedEvents = Mutex<[AppleEventRequest]>([])
    let consentCalls = Mutex<[(bundleID: String, ask: Bool)]>([])

    func send(_ request: AppleEventRequest) -> AppleEventReply {
        recordedEvents.withLock { $0.append(request) }
        if let handler = sendHandler.withLock({ $0 }) {
            return handler(request)
        }
        return AppleEventReply(status: 0)
    }

    func automationPermission(_ request: AppleEventRequest, askUserIfNeeded: Bool) -> Int32 {
        let id = request.target.bundleID ?? ""
        consentCalls.withLock { $0.append((id, askUserIfNeeded)) }
        if let handler = permissionHandler.withLock({ $0 }) {
            return handler(request, askUserIfNeeded)
        }
        if askUserIfNeeded {
            return askStatuses.withLock { $0[id] } ?? 0
        }
        return consentStatuses.withLock { $0[id] } ?? Int32(errAEEventWouldRequireUserConsent)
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
private final class FakeTabRunningApp: RunningAppHandle {
    let processIdentifier: pid_t
    let bundleIdentifier: String?
    let bundleURL: URL?
    var isRegular = true
    var isHidden: Bool
    var isTerminated = false
    var unhideCount = 0
    var activateCount = 0

    init(pid: pid_t, bundleID: String, bundleURL: URL? = nil, isHidden: Bool = false) {
        self.processIdentifier = pid
        self.bundleIdentifier = bundleID
        self.bundleURL = bundleURL
        self.isHidden = isHidden
    }

    func terminate() -> Bool { true }
    func forceTerminate() -> Bool { true }
    func hide() -> Bool {
        isHidden = true
        return true
    }
    func unhide() -> Bool {
        unhideCount += 1
        isHidden = false
        return true
    }
    func activate() -> Bool {
        activateCount += 1
        return true
    }
    func observeTerminated(_ onTerminated: @escaping @MainActor () -> Void) -> AnyObject? { nil }
}

@MainActor
private final class FakeTabRunningApps: RunningApps {
    var apps: [FakeTabRunningApp]
    var currentProcessIdentifier: pid_t = 999

    init(_ apps: [FakeTabRunningApp]) {
        self.apps = apps
    }

    func instances(of bundleID: String) -> [any RunningAppHandle] {
        apps.filter { $0.bundleIdentifier == bundleID }
    }

    func instance(for pid: pid_t) -> (any RunningAppHandle)? {
        apps.first { $0.processIdentifier == pid }
    }

    func allRunning() -> [any RunningAppHandle] { apps }
}

@MainActor
@Suite(.serialized) struct BrowserTabsTests {
    private nonisolated static func propertyCode(of req: AppleEventRequest) -> FourCharCode? {
        guard case .specifier(let path) = req.directObject,
            case .property(let prop)? = path.steps.last
        else { return nil }
        return prop
    }

    private nonisolated static func fourCharString(_ code: FourCharCode) -> String {
        let bytes = [
            UInt8((code >> 24) & 0xFF),
            UInt8((code >> 16) & 0xFF),
            UInt8((code >> 8) & 0xFF),
            UInt8(code & 0xFF),
        ]
        return String(decoding: bytes, as: UTF8.self)
    }

    @Test func automationTargetsAndAppActionsFilterUninstalledBrowsers() {
        let cmd = CommandEntry(
            itemKey: "commands:browsers.tabs", title: "Search Tabs", iconKey: "browsers.tabs", accessory: "")
        let platform = FakeTabAppleEventPlatform()
        let scheduler = ManualScheduler()
        let consent = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)

        let onlySafari = AppActionsSettingsModel(
            listedCommands: { [cmd] },
            reader: consent,
            channel: channel,
            prompts: nil,
            isAppInstalled: { $0 == "com.apple.Safari" })
        #expect(onlySafari.rows.map(\.id) == [AutomationTarget.safariID])
        #expect(onlySafari.rows.first?.featuresText == "Search Tabs")

        let noneInstalled = AppActionsSettingsModel(
            listedCommands: { [cmd] },
            reader: consent,
            channel: channel,
            prompts: nil,
            isAppInstalled: { _ in false })
        #expect(noneInstalled.rows.isEmpty)
    }

    @Test func appActionsRebuildsLiveCommandsAndInstalledBrowsersOnAppear() async {
        let cmd = CommandEntry(
            itemKey: "commands:browsers.tabs", title: "Search Tabs", iconKey: "browsers.tabs", accessory: "")
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        platform.consentStatuses.withLock { $0["com.google.Chrome"] = 0 }
        let scheduler = ManualScheduler()
        let consent = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)

        let currentCommands = Mutex<[CommandEntry]>([])
        let installed = Mutex<Set<String>>([])
        let model = AppActionsSettingsModel(
            listedCommands: { currentCommands.withLock { $0 } },
            reader: consent,
            channel: channel,
            prompts: nil,
            isAppInstalled: { id in installed.withLock { $0.contains(id) } })
        #expect(model.rows.isEmpty)

        // Enabling Search Tabs and installing Chrome before onAppear populates the row.
        currentCommands.withLock { $0 = [cmd] }
        installed.withLock { $0 = ["com.google.Chrome"] }
        model.onAppear()
        #expect(model.rows.map(\.id) == [AutomationTarget.chromeID])
        #expect(await eventually { model.rows.first?.phase == .resolved(.allowed) })

        // Disabling Search Tabs removes the row when the page appears again.
        model.onDisappear()
        currentCommands.withLock { $0 = [] }
        model.onAppear()
        #expect(model.rows.isEmpty)
    }

    @Test func macPlatformBuildsAllAndUniqueIdSpecifiersAndDecodesNestedLists() throws {
        let safariReq = AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle("com.apple.Safari"),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [
                    .element(fourCharCode("cwin"), id: .integer(42)),
                    .element(fourCharCode("bTab"), .all),
                    .property(fourCharCode("pURL")),
                ])),
            expectedReply: .list,
            queue: .appObjects,
            timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        #expect(safariReq.timeoutSeconds == 1.0)
        let event = try #require(MacAppleEventPlatform.makeEventDescriptor(for: safariReq))
        let propSpec = try #require(event.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        #expect(propSpec.descriptorType == DescType(typeObjectSpecifier))
        let tabSpec = try #require(propSpec.forKeyword(AEKeyword(keyAEContainer)))
        let tabForm = try #require(tabSpec.forKeyword(AEKeyword(keyAEKeyForm)))
        #expect(tabForm.enumCodeValue == OSType(formAbsolutePosition))
        let tabKey = try #require(tabSpec.forKeyword(AEKeyword(keyAEKeyData)))
        #expect(tabKey.descriptorType == DescType(typeAbsoluteOrdinal))
        #expect(tabKey.enumCodeValue == OSType(kAEAll))
        let winSpec = try #require(tabSpec.forKeyword(AEKeyword(keyAEContainer)))
        #expect(winSpec.forKeyword(AEKeyword(keyAEKeyForm))?.enumCodeValue == OSType(formUniqueID))
        #expect(winSpec.forKeyword(AEKeyword(keyAEKeyData))?.int32Value == 42)

        let chromeReq = AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAESetData),
            target: .bundle("com.google.Chrome"),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [
                    .element(fourCharCode("cwin"), id: .text("win-9")),
                    .property(fourCharCode("acTI")),
                ])),
            parameters: [AEKeyword(keyAEData): .integer(3)],
            expectedReply: .none,
            queue: .appObjects)
        let chromeEvent = try #require(MacAppleEventPlatform.makeEventDescriptor(for: chromeReq))
        #expect(chromeEvent.paramDescriptor(forKeyword: AEKeyword(keyAEData))?.int32Value == 3)
        let chromeDirect = try #require(chromeEvent.paramDescriptor(forKeyword: AEKeyword(keyDirectObject)))
        let chromeWin = try #require(chromeDirect.forKeyword(AEKeyword(keyAEContainer)))
        #expect(chromeWin.forKeyword(AEKeyword(keyAEKeyForm))?.enumCodeValue == OSType(formUniqueID))
        #expect(chromeWin.forKeyword(AEKeyword(keyAEKeyData))?.stringValue == "win-9")

        // Nested AEList with missing, integers, and texts.
        let inner1 = NSAppleEventDescriptor.list()
        inner1.insert(NSAppleEventDescriptor(string: "https://apple.com/"), at: 1)
        inner1.insert(NSAppleEventDescriptor(typeCode: OSType(cMissingValue)), at: 2)
        inner1.insert(NSAppleEventDescriptor(int32: 7), at: 3)
        let outer = NSAppleEventDescriptor.list()
        outer.insert(inner1, at: 1)
        let reply = MacAppleEventPlatform.decodeReply(directObject: outer, expected: .list)
        #expect(reply.status == 0)
        #expect(
            reply.list == [.list([.text("https://apple.com/"), .missing, .integer(7)])])
    }

    @Test func readerPrechecksConsentNeverPromptsAndHandlesSafariFallbackAndChromeIncognito() async throws {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.apple.Safari", "com.google.Chrome"] }
        platform.consentStatuses.withLock {
            $0["com.apple.Safari"] = 0
            $0["com.google.Chrome"] = Int32(errAEEventWouldRequireUserConsent)
        }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if req.target.bundleID == "com.apple.Safari" {
                    // Fail bulk pURL with -1728 so per-window fallback is exercised; win 100 has
                    // missing URL on tab 1 (Start Page) + real URL on tab 2 so tab ref stays "2".
                    if case .specifier(let path) = req.directObject,
                        case .element(_, .all) = path.steps.first,
                        prop == "ID  "
                    {
                        return AppleEventReply(status: 0, list: [.integer(100), .integer(200)])
                    }
                    if case .specifier(let path) = req.directObject,
                        case .element(_, .all) = path.steps.first,
                        prop == "pURL"
                    {
                        return AppleEventReply(status: Int32(errAENoSuchObject))
                    }
                    if case .specifier(let path) = req.directObject,
                        case .element(_, .id(.integer(let winID))) = path.steps.first
                    {
                        if winID == 200 {
                            return AppleEventReply(status: Int32(errAENoSuchObject))
                        }
                        if prop == "pURL" {
                            return AppleEventReply(
                                status: 0, list: [.missing, .text("https://webkit.org/")])
                        }
                        if prop == "pnam" {
                            return AppleEventReply(
                                status: 0, list: [.text("Start Page"), .text("Web\nKit\tTitle")])
                        }
                        if prop == "pidx" {
                            return AppleEventReply(status: 0, list: [.integer(2)])
                        }
                    }
                }
                return AppleEventReply(status: 0)
            }
        }

        let log = CapturingTabLog()
        let scheduler = ManualScheduler()
        let consent = ConsentReader(platform: platform, scheduler: scheduler, log: log)
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let reader = BrowserTabsReader(
            channel: channel, consentReader: consent, scheduler: scheduler, frontBundleID: { nil }, log: log)

        var updates: [BrowserTabsFeedUpdate] = []
        _ = reader.readTabs { updates.append($0) }
        #expect(await eventually { updates.last?.isFinal == true })

        let final = try #require(updates.last)
        // Chrome was never sent any tab-read Apple events because consent was .notAsked.
        #expect(platform.consentCalls.withLock { $0 }.allSatisfy { !$0.ask })
        #expect(platform.recordedEvents.withLock { $0 }.allSatisfy { $0.target.bundleID == "com.apple.Safari" })
        #expect(
            final.states == [
                BrowserStateRecord(app: "com.apple.Safari", state: .listed, flags: []),
                BrowserStateRecord(app: "com.google.Chrome", state: .notAsked, flags: [.canReload]),
            ])
        #expect(final.tabs.count == 1)
        #expect(final.tabs[0].window == "100")
        #expect(final.tabs[0].tab == "2")
        #expect(final.tabs[0].title == "Web Kit Title")
        #expect(final.tabs[0].flags == [.frontWindow, .active])

        // Verify privacy: no browser names, bundle IDs, URLs, or titles in logs.
        let joined = log.entries.withLock { $0.joined(separator: "\n") }
        #expect(!joined.contains("Safari") && !joined.contains("Chrome"))
        #expect(!joined.contains("webkit.org") && !joined.contains("Web Kit Title"))
    }

    @Test func chromeReaderDropsIncognitoAndHandlesProgressiveFeedAndDeadline() async throws {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.apple.Safari", "com.google.Chrome"] }
        platform.consentStatuses.withLock {
            $0["com.apple.Safari"] = 0
            $0["com.google.Chrome"] = 0
        }
        let chromeDone = DispatchSemaphore(value: 0)
        let safariGate = DispatchSemaphore(value: 0)
        platform.permissionHandler.withLock { handler in
            handler = { req, _ in
                if req.target.bundleID == "com.apple.Safari" {
                    // Let Chrome finish reading on the serial .appObjects queue before Safari's
                    // read enters and stalls behind safariGate.
                    _ = chromeDone.wait(timeout: .now() + .seconds(2))
                }
                return 0
            }
        }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if req.target.bundleID == "com.apple.Safari" {
                    _ = safariGate.wait(timeout: .now() + .seconds(2))
                    return AppleEventReply(status: 0, list: [])
                }
                if case .specifier(let path) = req.directObject,
                    case .element(_, .all) = path.steps.first
                {
                    switch prop {
                    case "ID  ": return AppleEventReply(status: 0, list: [.text("w-inc"), .text("w-norm")])
                    case "mode": return AppleEventReply(status: 0, list: [.text("incognito"), .text("normal")])
                    case "acTI": return AppleEventReply(status: 0, list: [.integer(1), .integer(1)])
                    default: break
                    }
                }
                if case .specifier(let path) = req.directObject,
                    case .element(_, .id(.text(let winID))) = path.steps.first
                {
                    #expect(winID == "w-norm", "incognito window must never be queried for tabs")
                    switch prop {
                    case "ID  ": return AppleEventReply(status: 0, list: [.text("tab-99")])
                    case "URL ": return AppleEventReply(status: 0, list: [.text("https://chromium.org/")])
                    case "pnam":
                        chromeDone.signal()
                        return AppleEventReply(status: 0, list: [.text("Chromium Home")])
                    default: break
                    }
                }
                return AppleEventReply(status: 0)
            }
        }

        let log = CapturingTabLog()
        let scheduler = ManualScheduler()
        let consent = ConsentReader(platform: platform, scheduler: scheduler, log: log)
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        let reader = BrowserTabsReader(
            channel: channel, consentReader: consent, scheduler: scheduler, frontBundleID: { nil }, log: log)

        var updates: [BrowserTabsFeedUpdate] = []
        _ = reader.readTabs { updates.append($0) }
        defer {
            chromeDone.signal()
            safariGate.signal()
        }

        // Wait until Chrome finished and Safari's stalled AE is running on appObjectsQueue.
        #expect(
            await eventually {
                platform.recordedEvents.withLock { evs in
                    evs.contains { $0.target.bundleID == "com.google.Chrome" }
                        && evs.contains { $0.target.bundleID == "com.apple.Safari" }
                }
            })
        try await Task.sleep(for: .milliseconds(30))
        scheduler.advance(by: BrowserTabsReader.firstFeedAfter)
        #expect(updates.count == 1)
        #expect(updates[0].isFinal == false)
        #expect(updates[0].tabs.map(\.url) == ["https://chromium.org/"])
        #expect(
            updates[0].states == [
                BrowserStateRecord(app: "com.apple.Safari", state: .reading, flags: []),
                BrowserStateRecord(app: "com.google.Chrome", state: .listed, flags: [.canReload]),
            ])

        // Advancing to the 3s read deadline flips still-reading Safari to .failed and finalizes.
        scheduler.advance(by: BrowserTabsReader.readDeadline)
        #expect(updates.last?.isFinal == true)
        #expect(
            updates.last?.states == [
                BrowserStateRecord(app: "com.apple.Safari", state: .failed, flags: []),
                BrowserStateRecord(app: "com.google.Chrome", state: .listed, flags: [.canReload]),
            ])
    }

    @Test func tabCommandsRechecksBeforeActingAndRecordsSystemRunner() async {
        #expect(
            ParsedTabCommand.parse("switch\ncom.apple.Safari\n10\n2\nhttps://apple.com/")
                == .act(
                    mode: .switch, app: "com.apple.Safari", window: "10", tab: "2", url: "https://apple.com/"))
        #expect(ParsedTabCommand.parse("allow\ncom.google.Chrome") == .allow(app: "com.google.Chrome"))
        #expect(ParsedTabCommand.parse("bad") == nil)

        // 1. Live URL mismatch returns "That tab is no longer open" + refreshes without mutating.
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if req.eventID == AEEventID(kAEGetData), prop == "ID  " {
                    return AppleEventReply(status: 0, list: [.text("tab-1"), .text("tab-2")])
                }
                if req.eventID == AEEventID(kAEGetData), prop == "URL " {
                    return AppleEventReply(status: 0, text: "https://changed.example.com/")
                }
                return AppleEventReply(status: 0)
            }
        }
        let scheduler = ManualScheduler()
        let consent = ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink())
        let channel = AppleEventChannel(platform: platform, scheduler: scheduler)
        var statuses: [String?] = []
        var refreshes = 0
        var hiddenPids: [pid_t] = []
        var openedURLs: [URL] = []
        let chromeApp = FakeTabRunningApp(
            pid: 4242,
            bundleID: "com.google.Chrome",
            bundleURL: URL(filePath: "/Applications/Google Chrome.app"))
        let safariApp = FakeTabRunningApp(
            pid: 4343,
            bundleID: "com.apple.Safari",
            bundleURL: URL(filePath: "/Applications/Safari.app"))
        let runningApps = FakeTabRunningApps([chromeApp, safariApp])

        let staleCommands = TabCommands(
            channel: channel,
            consentReader: consent,
            runningApps: runningApps,
            openApplication: { openedURLs.append($0) },
            hidePanel: {},
            hideHandingOver: { hiddenPids.append($0) },
            onRefreshTabs: { refreshes += 1 },
            onStatus: { text, _, _ in statuses.append(text) },
            onAutomationDenied: { _, _ in },
            log: RecordingLogSink())

        var done1 = false
        staleCommands.perform(
            arg: "close\ncom.google.Chrome\nw1\ntab-2\nhttps://original.example.com/", origin: .panel
        ) { done1 = true }
        #expect(await eventually { done1 })
        #expect(statuses.last == TabCommands.goneMessage)
        #expect(refreshes == 1)
        #expect(!platform.recordedEvents.withLock { $0 }.contains { $0.eventID == AEEventID(kAEClose) })

        // 2. Live URL match on switch sets acTI = 2, pidx = 1, and hands over + activates browser.
        platform.recordedEvents.withLock { $0.removeAll() }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if req.eventID == AEEventID(kAEGetData), prop == "ID  " {
                    return AppleEventReply(status: 0, list: [.text("tab-1"), .text("tab-2")])
                }
                if req.eventID == AEEventID(kAEGetData), prop == "URL " {
                    return AppleEventReply(status: 0, text: "https://original.example.com/")
                }
                return AppleEventReply(status: 0)
            }
        }
        var done2 = false
        staleCommands.perform(
            arg: "switch\ncom.google.Chrome\nw1\ntab-2\nhttps://original.example.com/", origin: .panel
        ) { done2 = true }
        #expect(await eventually { done2 })
        let sent = platform.recordedEvents.withLock { $0 }
        #expect(
            sent.contains {
                $0.eventID == AEEventID(kAESetData)
                    && Self.propertyCode(of: $0).map(Self.fourCharString) == "acTI"
                    && $0.queue == .system
            })
        #expect(
            sent.contains {
                $0.eventID == AEEventID(kAESetData)
                    && Self.propertyCode(of: $0).map(Self.fourCharString) == "pidx"
                    && $0.queue == .system
            })
        #expect(hiddenPids == [4242])
        #expect(openedURLs == [URL(filePath: "/Applications/Google Chrome.app")])
        #expect(chromeApp.activateCount == 0)

        // 2b. Safari shifted tab index scans window tabs and closes resolved index 2 on .system queue.
        platform.recordedEvents.withLock { $0.removeAll() }
        platform.runningBundles.withLock { $0 = ["com.apple.Safari"] }
        platform.sendHandler.withLock { handler in
            handler = { req in
                if req.eventID == AEEventID(kAEGetData),
                    case .specifier(let path) = req.directObject,
                    path.steps.count >= 2
                {
                    if case .element(_, .all) = path.steps[1] {
                        return AppleEventReply(
                            status: 0, list: [.text("https://other.example/"), .text("https://target.example/")])
                    }
                    return AppleEventReply(status: 0, text: "https://other.example/")
                }
                return AppleEventReply(status: 0)
            }
        }
        var doneSafari = false
        staleCommands.perform(
            arg: "close\ncom.apple.Safari\n10\n1\nhttps://target.example/", origin: .panel
        ) { doneSafari = true }
        #expect(await eventually { doneSafari })
        let safariClose = platform.recordedEvents.withLock { $0 }.first { $0.eventID == AEEventID(kAEClose) }
        #expect(safariClose?.queue == .system)
        if case .specifier(let path) = safariClose?.directObject,
            case .element(_, .index(let resolvedIdx)) = path.steps.last
        {
            #expect(resolvedIdx == 2)
        } else {
            Issue.record("expected resolved Safari tab index 2 on close")
        }
    }

    @Test func tabCommandsRecordModeEmitsExactTimingLines() {
        let platform = FakeTabAppleEventPlatform()
        let scheduler = ManualScheduler()
        let recorded = Mutex<[String]>([])
        var hides = 0
        let recCommands = TabCommands(
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            consentReader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            recordMode: true,
            hidePanel: { hides += 1 },
            hideHandingOver: { _ in },
            onRefreshTabs: {},
            onStatus: { _, _, _ in },
            onAutomationDenied: { _, _ in },
            timingLine: { line in recorded.withLock { $0.append(line) } },
            log: RecordingLogSink())
        recCommands.perform(arg: "switch\ncom.apple.Safari\n1\n1\nhttps://apple.com/", origin: .panel)
        recCommands.perform(arg: "reload\ncom.google.Chrome\nw1\nt1\nhttps://chromium.org/", origin: .panel)
        recCommands.perform(arg: "close\ncom.apple.Safari\n1\n1\nhttps://apple.com/", origin: .panel)
        recCommands.perform(arg: "allow\ncom.apple.Safari", origin: .panel)
        #expect(
            recorded.withLock { $0 } == [
                "app_object switch_tab items=1",
                "app_object reload_tab items=1",
                "app_object close_tab items=1",
                "app_object allow_tabs items=1",
            ])
        #expect(hides == 2)
        #expect(platform.recordedEvents.withLock { $0 }.isEmpty)
    }

    @Test func fixtureReaderAndRealCoreQuicklinkDraftWorkEndToEnd() async throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-tabs-fixture-\(UUID().uuidString).tsv")
        let content = """
            tabs_state\tcom.google.Chrome\tlisted\tcan-reload
            tabs_state\tcom.apple.Safari\tdenied
            tabs\tcom.google.Chrome\tw1\ttab-1\tGitHub Dashboard\thttps://github.com/pulls\tfront,active
            """
        try content.write(to: dir, atomically: true, encoding: .utf8)
        defer { try? FileManager.default.removeItem(at: dir) }

        let scratch = Scratch("tabs-fixture-harness")
        let harness = DelegateHarness(scratch: scratch)
        let timingPath = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: [
            "--timing-file", timingPath,
            "--app-objects-fixture", dir.path(percentEncoded: false),
        ])
        harness.services.makeCore = { (dataDir, handler) throws(FlashCore.FlashError) -> CoreClient in
            try Core(dataDirectory: dataDir, features: [.browsers, .browserTabs], onEvent: handler)
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        #expect(controller.enterScope(named: "browser-tabs"))

        let loaded = await eventually {
            guard let block = controller.session.block else { return false }
            return block.count == 2 && block.queryNo == controller.session.latestQueryNo
        }
        #expect(loaded)

        let block = try #require(controller.session.block)
        let row0 = try #require(block.row(at: 0))
        #expect(row0.title == "GitHub Dashboard")
        #expect(controller.session.scope == .browserTabs)
        #expect(
            (try? controller.core?.rowItemKey(queryNo: block.queryNo, blockNo: block.blockNo, row: 0))
                == "browsertabs:com.google.Chrome/w1/tab-1")
        #expect(controller.session.selectedItemKey() == "browsertabs:com.google.Chrome/w1/tab-1")
        #expect(controller.appObjects.keptBrowserTabs?().map(\.stableID) == ["com.google.Chrome/w1/tab-1"])
        let draft = controller.quicklinkDraftForTab(row: row0)
        #expect(draft.name == "GitHub Dashboard")
        #expect(draft.link == "https://github.com/pulls")

        controller.leaveScope()
        #expect(controller.appObjects.keptBrowserTabs?().isEmpty == true)

        delegate.runFlashCommand("app_actions")
        #expect(delegate.settingsModel?.page == .appActions)
    }

    private func makeReader(
        platform: FakeTabAppleEventPlatform,
        log: LogSink = RecordingLogSink()
    ) -> BrowserTabsReader {
        let scheduler = ManualScheduler()
        return BrowserTabsReader(
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            consentReader: ConsentReader(platform: platform, scheduler: scheduler, log: log),
            scheduler: scheduler,
            frontBundleID: { nil },
            log: log)
    }

    @Test func chromeModeMismatchFailsCleanlyWithoutQueryingTabs() async {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        platform.consentStatuses.withLock { $0["com.google.Chrome"] = 0 }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if prop == "ID  " {
                    return AppleEventReply(status: 0, list: [.text("w1"), .text("w2")])
                }
                if prop == "mode" {
                    return AppleEventReply(status: 0, list: [.text("normal")])
                }
                Issue.record("unexpected request after mode count mismatch: \(prop ?? "nil")")
                return AppleEventReply(status: 0)
            }
        }
        let reader = makeReader(platform: platform)
        var updates: [BrowserTabsFeedUpdate] = []
        _ = reader.readTabs { updates.append($0) }
        #expect(await eventually { updates.last?.isFinal == true })
        #expect(updates.last?.tabs.isEmpty == true)
        #expect(
            updates.last?.states == [
                BrowserStateRecord(app: "com.google.Chrome", state: .failed, flags: [.canReload])
            ])
    }

    @Test func chromeUnknownOrMissingModeNeverDefaultsToNormal() async {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        platform.consentStatuses.withLock { $0["com.google.Chrome"] = 0 }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if case .specifier(let path) = req.directObject,
                    case .element(_, .all) = path.steps.first
                {
                    switch prop {
                    case "ID  ":
                        return AppleEventReply(status: 0, list: [.text("w-unk"), .text("w-miss"), .text("w-ok")])
                    case "mode": return AppleEventReply(status: 0, list: [.text("guest"), .missing, .text("normal")])
                    case "acTI": return AppleEventReply(status: 0, list: [.integer(1), .integer(1), .integer(1)])
                    default: break
                    }
                }
                if case .specifier(let path) = req.directObject,
                    case .element(_, .id(.text(let winID))) = path.steps.first
                {
                    #expect(winID == "w-ok", "only explicit normal mode windows may be queried")
                    switch prop {
                    case "ID  ": return AppleEventReply(status: 0, list: [.text("t1")])
                    case "URL ": return AppleEventReply(status: 0, list: [.text("https://normal.example/")])
                    case "pnam": return AppleEventReply(status: 0, list: [.text("Normal")])
                    default: break
                    }
                }
                return AppleEventReply(status: 0)
            }
        }
        let reader = makeReader(platform: platform)
        var updates: [BrowserTabsFeedUpdate] = []
        _ = reader.readTabs { updates.append($0) }
        #expect(await eventually { updates.last?.isFinal == true })
        #expect(updates.last?.tabs.map(\.url) == ["https://normal.example/"])
        #expect(
            updates.last?.states == [
                BrowserStateRecord(app: "com.google.Chrome", state: .listed, flags: [.canReload])
            ])
    }

    @Test func safariBulkActiveReqNonNoSuchObjectFailurePropagates() async {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.apple.Safari"] }
        platform.consentStatuses.withLock { $0["com.apple.Safari"] = 0 }
        platform.sendHandler.withLock { handler in
            handler = { req in
                switch Self.propertyCode(of: req).map(Self.fourCharString) {
                case "ID  ": return AppleEventReply(status: 0, list: [.integer(10)])
                case "pURL": return AppleEventReply(status: 0, list: [.list([.text("https://apple.com/")])])
                case "pnam": return AppleEventReply(status: 0, list: [.list([.text("Apple")])])
                case "pidx": return AppleEventReply(status: Int32(errAETimeout))
                default: return AppleEventReply(status: 0)
                }
            }
        }
        let reader = makeReader(platform: platform)
        var updates: [BrowserTabsFeedUpdate] = []
        _ = reader.readTabs { updates.append($0) }
        #expect(await eventually { updates.last?.isFinal == true })
        #expect(updates.last?.tabs.isEmpty == true)
        #expect(updates.last?.states == [BrowserStateRecord(app: "com.apple.Safari", state: .failed, flags: [])])
    }

    @Test func perWindowLoopsHaltOnCancellation() async {
        for bundleID in ["com.apple.Safari", "com.google.Chrome"] {
            let platform = FakeTabAppleEventPlatform()
            platform.runningBundles.withLock { $0 = [bundleID] }
            platform.consentStatuses.withLock { $0[bundleID] = 0 }
            let win1Started = Mutex(false)
            let resumeWin1 = DispatchSemaphore(value: 0)
            platform.sendHandler.withLock { handler in
                handler = { req in
                    let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                    if case .specifier(let path) = req.directObject,
                        case .element(_, .all) = path.steps.first
                    {
                        return Self.multiWindowReply(bundleID: bundleID, prop: prop)
                    }
                    if case .specifier(let path) = req.directObject,
                        case .element(_, .id(let id)) = path.steps.first
                    {
                        if id == .integer(1) || id == .text("w1") {
                            if prop == "pURL" || prop == "ID  " {
                                win1Started.withLock { $0 = true }
                                _ = resumeWin1.wait(timeout: .now() + .seconds(2))
                            }
                            return AppleEventReply(status: 0, list: [.text("https://a.test/")])
                        }
                        Issue.record("window 2 must not be queried after cancellation")
                    }
                    return AppleEventReply(status: 0)
                }
            }
            let reader = makeReader(platform: platform)
            let cancel = reader.readTabs { _ in }
            defer { resumeWin1.signal() }
            #expect(await eventually { win1Started.withLock { $0 } })
            cancel()
            resumeWin1.signal()
            try? await Task.sleep(for: .milliseconds(30))
            let queriedWin2 = platform.recordedEvents.withLock { evs in
                evs.contains {
                    guard case .specifier(let p) = $0.directObject,
                        case .element(_, .id(let id)) = p.steps.first
                    else { return false }
                    return id == .integer(2) || id == .text("w2")
                }
            }
            #expect(!queriedWin2)
        }
    }

    private nonisolated static func multiWindowReply(bundleID: String, prop: String?) -> AppleEventReply {
        if bundleID == "com.apple.Safari" {
            if prop == "ID  " {
                return AppleEventReply(status: 0, list: [.integer(1), .integer(2)])
            }
            return AppleEventReply(status: Int32(errAENoSuchObject))
        }
        switch prop {
        case "ID  ": return AppleEventReply(status: 0, list: [.text("w-inc"), .text("w1"), .text("w2")])
        case "mode": return AppleEventReply(status: 0, list: [.text("incognito"), .text("normal"), .text("normal")])
        case "acTI": return AppleEventReply(status: 0, list: [.integer(1), .integer(1), .integer(1)])
        default: return AppleEventReply(status: 0)
        }
    }

    @Test func tabCommandsSwitchUnhidesAndDistinguishesSingleVsMultiInstance() async {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.apple.Safari"] }
        platform.sendHandler.withLock { handler in
            handler = { req in
                if req.eventID == AEEventID(kAEGetData) {
                    return AppleEventReply(status: 0, text: "https://apple.com/")
                }
                return AppleEventReply(status: 0)
            }
        }
        let safariApp = FakeTabRunningApp(
            pid: 5151,
            bundleID: "com.apple.Safari",
            bundleURL: URL(filePath: "/Applications/Safari.app"),
            isHidden: true)
        let runningApps = FakeTabRunningApps([safariApp])
        var openedURLs: [URL] = []
        var hiddenPids: [pid_t] = []
        var statuses: [String?] = []
        let scheduler = ManualScheduler()
        let commands = TabCommands(
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            consentReader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            runningApps: runningApps,
            openApplication: { openedURLs.append($0) },
            hidePanel: {},
            hideHandingOver: { hiddenPids.append($0) },
            onRefreshTabs: {},
            onStatus: { text, _, _ in statuses.append(text) },
            onAutomationDenied: { _, _ in },
            log: RecordingLogSink())

        var done1 = false
        commands.perform(arg: "switch\ncom.apple.Safari\n1\n1\nhttps://apple.com/", origin: .panel) { done1 = true }
        #expect(await eventually { done1 })
        #expect(safariApp.unhideCount == 1)
        #expect(!safariApp.isHidden)
        #expect(openedURLs == [URL(filePath: "/Applications/Safari.app")])
        #expect(safariApp.activateCount == 0)
        #expect(hiddenPids == [5151])
        #expect(statuses == [nil])

        // Multi-instance browser calls activate() on the first instance rather than openApplication().
        let chrome1 = FakeTabRunningApp(
            pid: 6161, bundleID: "com.google.Chrome",
            bundleURL: URL(filePath: "/Applications/Google Chrome.app"), isHidden: true)
        let chrome2 = FakeTabRunningApp(
            pid: 6262, bundleID: "com.google.Chrome",
            bundleURL: URL(filePath: "/Applications/Google Chrome.app"))
        runningApps.apps = [chrome1, chrome2]
        openedURLs.removeAll()
        hiddenPids.removeAll()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        platform.sendHandler.withLock { handler in
            handler = { req in
                let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                if req.eventID == AEEventID(kAEGetData), prop == "ID  " {
                    return AppleEventReply(status: 0, list: [.text("tab-1")])
                }
                if req.eventID == AEEventID(kAEGetData), prop == "URL " {
                    return AppleEventReply(status: 0, text: "https://chromium.org/")
                }
                return AppleEventReply(status: 0)
            }
        }
        var done2 = false
        commands.perform(arg: "switch\ncom.google.Chrome\nw1\ntab-1\nhttps://chromium.org/", origin: .panel) {
            done2 = true
        }
        #expect(await eventually { done2 })
        #expect(chrome1.unhideCount == 1)
        #expect(chrome1.activateCount == 1)
        #expect(openedURLs.isEmpty)
        #expect(hiddenPids == [6161])
    }

    @Test func tabCommandsRaiseFailureReportsAndNeverActivates() async {
        let platform = FakeTabAppleEventPlatform()
        platform.runningBundles.withLock { $0 = ["com.google.Chrome"] }
        let chrome = FakeTabRunningApp(
            pid: 7171, bundleID: "com.google.Chrome",
            bundleURL: URL(filePath: "/Applications/Google Chrome.app"))
        var openedURLs: [URL] = []
        var hiddenPids: [pid_t] = []
        var panelHides = 0
        var refreshes = 0
        var statuses: [String?] = []
        let scheduler = ManualScheduler()
        let commands = TabCommands(
            channel: AppleEventChannel(platform: platform, scheduler: scheduler),
            consentReader: ConsentReader(platform: platform, scheduler: scheduler, log: RecordingLogSink()),
            runningApps: FakeTabRunningApps([chrome]),
            openApplication: { openedURLs.append($0) },
            hidePanel: { panelHides += 1 },
            hideHandingOver: { hiddenPids.append($0) },
            onRefreshTabs: { refreshes += 1 },
            onStatus: { text, _, _ in statuses.append(text) },
            onAutomationDenied: { _, _ in },
            log: RecordingLogSink())

        for (statusCode, expectedMsg, expectedRefreshes) in [
            (Int32(errAETimeout), TabCommands.switchFailedMessage, 0),
            (Int32(errAENoSuchObject), TabCommands.goneMessage, 1),
        ] {
            refreshes = 0
            platform.sendHandler.withLock { handler in
                handler = { req in
                    let prop = Self.propertyCode(of: req).map(Self.fourCharString)
                    if req.eventID == AEEventID(kAEGetData), prop == "ID  " {
                        return AppleEventReply(status: 0, list: [.text("tab-1")])
                    }
                    if req.eventID == AEEventID(kAEGetData), prop == "URL " {
                        return AppleEventReply(status: 0, text: "https://chromium.org/")
                    }
                    if req.eventID == AEEventID(kAESetData), prop == "pidx" {
                        return AppleEventReply(status: statusCode)
                    }
                    return AppleEventReply(status: 0)
                }
            }
            var done = false
            commands.perform(arg: "switch\ncom.google.Chrome\nw1\ntab-1\nhttps://chromium.org/", origin: .panel) {
                done = true
            }
            #expect(await eventually { done })
            #expect(statuses.last == expectedMsg)
            #expect(refreshes == expectedRefreshes)
            #expect(hiddenPids.isEmpty)
            #expect(panelHides == 0)
            #expect(chrome.activateCount == 0)
            #expect(openedURLs.isEmpty)
        }
    }

    @Test func emptyTabsWithAllListedStatesShowsNoOpenTabs() async throws {
        let scratch = Scratch("tabs-empty-harness")
        let fixtureURL = scratch.url.appendingPathComponent("fixture.tsv")
        try "tabs_state\tcom.apple.Safari\tlisted\n".write(to: fixtureURL, atomically: true, encoding: .utf8)

        let harness = DelegateHarness(scratch: scratch)
        let timingPath = scratch.url.appendingPathComponent("timing.log").path(percentEncoded: false)
        harness.services.arguments.append(contentsOf: [
            "--timing-file", timingPath,
            "--app-objects-fixture", fixtureURL.path(percentEncoded: false),
        ])
        harness.services.makeCore = { (dataDir, handler) throws(FlashCore.FlashError) -> CoreClient in
            try Core(dataDirectory: dataDir, features: [.browsers, .browserTabs], onEvent: handler)
        }
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let controller = try #require(delegate.controller)
        controller.show()
        #expect(controller.enterScope(named: "browser-tabs"))

        let settled = await eventually {
            guard let block = controller.session.block else { return false }
            return block.queryNo == controller.session.latestQueryNo
                && controller.appObjects.browserTabsEmptyText == "No open tabs"
        }
        #expect(settled)
        #expect(controller.content.message.stringValue == "No open tabs")
    }

    @Test func browserTabsSymbolsExist() {
        for key in ["browsers.tabs", "browsers.tab", "browsers.allow", "browsers.denied"] {
            let symbol = CommandSymbols.symbol(forIconKey: key)
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil)
        }
        #expect(CommandSymbols.ownSymbol(forIconKey: "browsers.tab") == "globe")
    }

    @Test func extFocusPayloadParsesAndMapsBrowserBundleIDs() {
        let parsed = ParsedTabCommand.parse("ext_focus\nchrome\n10\n42\nhttps://example.com")
        #expect(parsed == .extFocus(browser: "chrome", window: "10", tab: "42", url: "https://example.com"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "chrome").contains("com.google.Chrome"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "arc").contains("company.thebrowser.Browser"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "brave").contains("com.brave.Browser"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "edge").contains("com.microsoft.edgemac"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "firefox").contains("org.mozilla.firefox"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "zen").contains("app.zen-browser.zen"))
        #expect(TabCommands.bundleIDs(forExtensionBrowser: "chromium").contains("org.chromium.Chromium"))
    }
}
