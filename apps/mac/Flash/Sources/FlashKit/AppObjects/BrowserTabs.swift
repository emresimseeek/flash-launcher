import AppKit
import CFlash
import Carbon
import CoreServices
import FlashCore
import Foundation

/// Browser tab kept in memory on the Swift side for live action verification and quicklink drafting.
public struct KeptBrowserTab: Equatable, Sendable {
    public var app: String
    public var window: String
    public var tab: String
    public var title: String
    public var url: String
    public var isActive: Bool
    public var isFrontWindow: Bool

    public init(
        app: String,
        window: String,
        tab: String,
        title: String,
        url: String,
        isActive: Bool = false,
        isFrontWindow: Bool = false
    ) {
        self.app = app
        self.window = window
        self.tab = tab
        self.title = title
        self.url = url
        self.isActive = isActive
        self.isFrontWindow = isFrontWindow
    }

    /// Stable suffix matching `<app>/<window>/<tab>` inside core item keys (`browsertabs:<app>/<window>/<tab>`).
    public var stableID: String { "\(app)/\(window)/\(tab)" }

    /// Converts to the core feed record when every field meets ABI caps and control-char rules.
    public func toCoreRecord() -> BrowserTabRecord? {
        guard BrowserTabsReader.isValidField(app, maxBytes: BrowserTabsReader.maxAppBytes),
            BrowserTabsReader.isValidField(window, maxBytes: BrowserTabsReader.maxRefBytes),
            BrowserTabsReader.isValidField(tab, maxBytes: BrowserTabsReader.maxRefBytes),
            BrowserTabsReader.isValidField(url, maxBytes: BrowserTabsReader.maxURLBytes)
        else { return nil }
        let safeTitle = BrowserTabsReader.sanitizeTitle(title, maxBytes: BrowserTabsReader.maxTitleBytes)
        var flags: BrowserTabFlags = []
        if isActive { flags.insert(.active) }
        if isFrontWindow { flags.insert(.frontWindow) }
        return BrowserTabRecord(
            app: app,
            window: window,
            tab: tab,
            title: safeTitle,
            url: url,
            flags: flags)
    }
}

/// Progressive or final tab-list snapshot produced by `BrowserTabsReader` / `FixtureAppObjectReader`.
public struct BrowserTabsFeedUpdate: Equatable, Sendable {
    public var tabs: [BrowserTabRecord]
    public var states: [BrowserStateRecord]
    public var keptTabs: [KeptBrowserTab]
    public var isFinal: Bool
    public var durationMs: Int
    public var firstFeedMs: Int
    public var listedCount: Int

    public init(
        tabs: [BrowserTabRecord],
        states: [BrowserStateRecord],
        keptTabs: [KeptBrowserTab],
        isFinal: Bool,
        durationMs: Int,
        firstFeedMs: Int = 0,
        listedCount: Int? = nil
    ) {
        self.tabs = tabs
        self.states = states
        self.keptTabs = keptTabs
        self.isFinal = isFinal
        self.durationMs = durationMs
        self.firstFeedMs = firstFeedMs
        self.listedCount = listedCount ?? states.count(where: { $0.state == .listed })
    }
}

/// Supported macOS tab-listable browser metadata.
public struct SupportedTabBrowser: Equatable, Sendable {
    public enum Kind: Equatable, Sendable {
        case safari
        case chromium
    }

    public var targetID: String
    public var bundleID: String
    public var displayName: String
    public var canReload: Bool
    public var kind: Kind
    public var consentRequest: AppleEventRequest

    public init(
        targetID: String,
        bundleID: String,
        displayName: String,
        canReload: Bool,
        kind: Kind,
        consentRequest: AppleEventRequest
    ) {
        self.targetID = targetID
        self.bundleID = bundleID
        self.displayName = displayName
        self.canReload = canReload
        self.kind = kind
        self.consentRequest = consentRequest
    }
}

/// Reads open tabs across running Safari and Chromium browsers on `flash.appobjects` with
/// consent pre-checks, progressive snapshot delivery, and bounded timeouts.
@MainActor
public final class BrowserTabsReader {
    public nonisolated static let tabEventTimeout: TimeInterval = 1.0
    public nonisolated static let firstFeedAfter: Duration = .milliseconds(100)
    public nonisolated static let readDeadline: Duration = .seconds(3)
    public nonisolated static let maxAppBytes = 255
    public nonisolated static let maxRefBytes = 64
    public nonisolated static let maxTitleBytes = 1024
    public nonisolated static let maxURLBytes = 8192
    public nonisolated static let maxTotalTabs = 2000

    public static let safari = SupportedTabBrowser(
        targetID: AutomationTarget.safariID,
        bundleID: "com.apple.Safari",
        displayName: "Safari",
        canReload: false,
        kind: .safari,
        consentRequest: consentRequest(bundleID: "com.apple.Safari"))

    public static let chrome = SupportedTabBrowser(
        targetID: AutomationTarget.chromeID,
        bundleID: "com.google.Chrome",
        displayName: "Google Chrome",
        canReload: true,
        kind: .chromium,
        consentRequest: consentRequest(bundleID: "com.google.Chrome"))

    public static let supportedBrowsers: [SupportedTabBrowser] = [safari, chrome]

    public static func supportedBrowser(bundleID: String) -> SupportedTabBrowser? {
        supportedBrowsers.first { $0.bundleID == bundleID }
    }

    public nonisolated static func consentRequest(bundleID: String) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [.element(fourCharCode("cwin"), .all), .property(fourCharCode("ID  "))])),
            expectedReply: .list,
            queue: .appObjects,
            timeoutSeconds: tabEventTimeout)
    }

    public nonisolated static func isValidField(_ value: String, maxBytes: Int) -> Bool {
        !value.isEmpty
            && value.utf8.count <= maxBytes
            && !value.unicodeScalars.contains { $0.properties.generalCategory == .control }
    }

    public nonisolated static func sanitizeTitle(_ title: String, maxBytes: Int = maxTitleBytes) -> String {
        var cleaned = String.UnicodeScalarView()
        cleaned.reserveCapacity(title.unicodeScalars.count)
        for scalar in title.unicodeScalars {
            cleaned.append(scalar.properties.generalCategory == .control ? " " : scalar)
        }
        return FrontTabReadItem.truncateUTF8(String(cleaned), maxBytes: maxBytes)
    }

    private let channel: AppleEventChannel
    private let consentReader: ConsentReader
    private let scheduler: Scheduler
    private let frontBundleID: @MainActor () -> String?
    private let log: LogSink

    public init(
        channel: AppleEventChannel,
        consentReader: ConsentReader,
        scheduler: Scheduler,
        frontBundleID: @escaping @MainActor () -> String? = {
            NSWorkspace.shared.frontmostApplication?.bundleIdentifier
        },
        log: LogSink
    ) {
        self.channel = channel
        self.consentReader = consentReader
        self.scheduler = scheduler
        self.frontBundleID = frontBundleID
        self.log = log
    }

    /// Reads tabs from every running supported browser, returning a cancellation handle.
    public func readTabs(onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void) -> @MainActor () -> Void {
        let active = Self.supportedBrowsers.filter { channel.isRunning(bundleID: $0.bundleID) }
        guard !active.isEmpty else {
            onUpdate(BrowserTabsFeedUpdate(tabs: [], states: [], keptTabs: [], isFinal: true, durationMs: 0))
            return {}
        }
        let front = frontBundleID()
        let running =
            if let front, let idx = active.firstIndex(where: { $0.bundleID == front }), idx > 0 {
                [active[idx]] + active.enumerated().filter { $0.offset != idx }.map(\.element)
            } else {
                active
            }

        let session = TabReadSession(
            browsers: running,
            startedAt: uptimeNanoseconds(),
            log: log,
            onUpdate: onUpdate)
        session.firstFeedTimer = scheduler.schedule(after: Self.firstFeedAfter) {
            session.emitFirstPartialIfNeeded()
        }
        session.deadlineTimer = scheduler.schedule(after: Self.readDeadline) {
            session.expireDeadline()
        }

        for browser in running {
            startConsentAndRead(browser: browser, session: session)
        }
        return { session.cancel() }
    }

    private func startConsentAndRead(browser: SupportedTabBrowser, session: TabReadSession) {
        consentReader.read(browser.consentRequest) { [weak self] reading in
            guard let self, !session.cancelled else { return }
            switch reading.state {
            case .allowed:
                session.markConsentAllowed(for: browser.bundleID)
                self.fetchTabs(
                    for: browser,
                    isCancelled: { [weak session] in session?.cancelled ?? true }
                ) { outcome in
                    guard !session.cancelled else { return }
                    session.finishBrowser(browser.bundleID, outcome: outcome)
                }
            case .notAsked:
                session.finishBrowser(browser.bundleID, outcome: .state(.notAsked))
            case .denied:
                session.finishBrowser(browser.bundleID, outcome: .state(.denied))
            case .noAnswer:
                session.finishBrowser(browser.bundleID, outcome: .state(.noAnswer))
            case .notRunning:
                session.finishBrowser(browser.bundleID, outcome: .notRunning)
            case .failed:
                session.finishBrowser(browser.bundleID, outcome: .state(.failed))
            }
        }
    }

    private enum FetchOutcome {
        case listed([KeptBrowserTab])
        case state(BrowserTabsState)
        case notRunning
    }

    private func fetchTabs(
        for browser: SupportedTabBrowser,
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        switch browser.kind {
        case .safari:
            fetchSafariTabs(bundleID: browser.bundleID, isCancelled: isCancelled, done: done)
        case .chromium:
            fetchChromeTabs(bundleID: browser.bundleID, isCancelled: isCancelled, done: done)
        }
    }

    private func fetchSafariTabs(
        bundleID: String,
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        guard !isCancelled() else { return }
        let winIDsReq = Self.getRequest(
            bundleID: bundleID,
            steps: [.element(fourCharCode("cwin"), .all), .property(fourCharCode("ID  "))])
        channel.send(winIDsReq) { [weak self] winOutcome in
            guard let self, !isCancelled() else { return }
            guard case .sent(let reply) = winOutcome else {
                done(Self.mapOutcome(winOutcome))
                return
            }
            let windowIDs = (reply.list ?? []).compactMap { val -> Int32? in
                if case .integer(let id) = val { return id }
                return nil
            }
            guard !windowIDs.isEmpty else {
                done(.listed([]))
                return
            }
            self.fetchSafariBulkOrFallback(
                bundleID: bundleID, windowIDs: windowIDs, isCancelled: isCancelled, done: done)
        }
    }

    private func fetchSafariBulkOrFallback(
        bundleID: String,
        windowIDs: [Int32],
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        guard !isCancelled() else { return }
        let urlsReq = Self.getRequest(
            bundleID: bundleID,
            steps: [
                .element(fourCharCode("cwin"), .all),
                .element(fourCharCode("bTab"), .all),
                .property(fourCharCode("pURL")),
            ])
        channel.send(urlsReq) { [weak self] urlOutcome in
            guard let self, !isCancelled() else { return }
            if case .failed(Int32(errAENoSuchObject)) = urlOutcome {
                self.fetchSafariWindowsOneByOne(
                    bundleID: bundleID, windowIDs: windowIDs, isCancelled: isCancelled, done: done)
                return
            }
            guard case .sent(let urlReply) = urlOutcome else {
                done(Self.mapOutcome(urlOutcome))
                return
            }
            let titlesReq = Self.getRequest(
                bundleID: bundleID,
                steps: [
                    .element(fourCharCode("cwin"), .all),
                    .element(fourCharCode("bTab"), .all),
                    .property(fourCharCode("pnam")),
                ])
            self.channel.send(titlesReq) { [weak self] titleOutcome in
                guard let self, !isCancelled() else { return }
                if case .failed(Int32(errAENoSuchObject)) = titleOutcome {
                    self.fetchSafariWindowsOneByOne(
                        bundleID: bundleID, windowIDs: windowIDs, isCancelled: isCancelled, done: done)
                    return
                }
                guard case .sent(let titleReply) = titleOutcome else {
                    done(Self.mapOutcome(titleOutcome))
                    return
                }
                let activeReq = Self.getRequest(
                    bundleID: bundleID,
                    steps: [
                        .element(fourCharCode("cwin"), .all),
                        .property(fourCharCode("cTab")),
                        .property(fourCharCode("pidx")),
                    ])
                self.channel.send(activeReq) { [weak self] activeOutcome in
                    guard let self, !isCancelled() else { return }
                    if case .failed(Int32(errAENoSuchObject)) = activeOutcome {
                        self.fetchSafariWindowsOneByOne(
                            bundleID: bundleID, windowIDs: windowIDs, isCancelled: isCancelled, done: done)
                        return
                    }
                    guard case .sent(let activeReply) = activeOutcome else {
                        done(Self.mapOutcome(activeOutcome))
                        return
                    }
                    let urlRows = Self.nestedStrings(urlReply.list)
                    let titleRows = Self.nestedStrings(titleReply.list)
                    let activeIndices = Self.intList(activeReply.list)
                    let tabs = Self.assembleSafariTabs(
                        bundleID: bundleID,
                        windowIDs: windowIDs,
                        urlRows: urlRows,
                        titleRows: titleRows,
                        activeIndices: activeIndices)
                    done(.listed(tabs))
                }
            }
        }
    }

    private func fetchSafariWindowsOneByOne(
        bundleID: String,
        windowIDs: [Int32],
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        var collected: [KeptBrowserTab] = []
        func step(_ winIdx: Int) {
            guard !isCancelled() else { return }
            guard winIdx < windowIDs.count else {
                done(.listed(collected))
                return
            }
            let winID = windowIDs[winIdx]
            let winStep = SpecifierStep.element(fourCharCode("cwin"), id: .integer(winID))
            let urlsReq = Self.getRequest(
                bundleID: bundleID,
                steps: [winStep, .element(fourCharCode("bTab"), .all), .property(fourCharCode("pURL"))])
            channel.send(urlsReq) { [weak self] urlOut in
                guard let self, !isCancelled() else { return }
                if case .failed(Int32(errAENoSuchObject)) = urlOut {
                    step(winIdx + 1)
                    return
                }
                guard case .sent(let urlReply) = urlOut else {
                    done(Self.mapOutcome(urlOut))
                    return
                }
                let titlesReq = Self.getRequest(
                    bundleID: bundleID,
                    steps: [winStep, .element(fourCharCode("bTab"), .all), .property(fourCharCode("pnam"))])
                self.channel.send(titlesReq) { [weak self] titleOut in
                    guard let self, !isCancelled() else { return }
                    let titleReply: AppleEventReply
                    switch titleOut {
                    case .sent(let r): titleReply = r
                    case .failed(Int32(errAENoSuchObject)):
                        step(winIdx + 1)
                        return
                    default:
                        done(Self.mapOutcome(titleOut))
                        return
                    }
                    let activeReq = Self.getRequest(
                        bundleID: bundleID,
                        steps: [winStep, .property(fourCharCode("cTab")), .property(fourCharCode("pidx"))])
                    self.channel.send(activeReq) { [weak self] activeOut in
                        guard let self, !isCancelled() else { return }
                        let activeIdx: Int32?
                        switch activeOut {
                        case .sent(let r):
                            activeIdx = if case .integer(let n)? = r.list?.first { n } else { nil }
                        case .failed(Int32(errAENoSuchObject)):
                            activeIdx = nil
                        default:
                            done(Self.mapOutcome(activeOut))
                            return
                        }
                        let urls = Self.stringList(urlReply.list)
                        let titles = Self.stringList(titleReply.list)
                        collected.append(
                            contentsOf: Self.assembleSafariWindow(
                                bundleID: bundleID,
                                winID: winID,
                                isFront: winIdx == 0,
                                urls: urls,
                                titles: titles,
                                activeIdx: activeIdx))
                        step(winIdx + 1)
                    }
                }
            }
        }
        step(0)
    }

    private func fetchChromeTabs(
        bundleID: String,
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        guard !isCancelled() else { return }
        let winIDsReq = Self.getRequest(
            bundleID: bundleID,
            steps: [.element(fourCharCode("cwin"), .all), .property(fourCharCode("ID  "))])
        channel.send(winIDsReq) { [weak self] winOut in
            guard let self, !isCancelled() else { return }
            guard case .sent(let winReply) = winOut else {
                done(Self.mapOutcome(winOut))
                return
            }
            let rawWinIDs = Self.stringList(winReply.list)
            guard !rawWinIDs.isEmpty else {
                done(.listed([]))
                return
            }
            let winIDs = rawWinIDs.compactMap { $0 }
            guard winIDs.count == rawWinIDs.count else {
                done(.state(.failed))
                return
            }
            let modesReq = Self.getRequest(
                bundleID: bundleID,
                steps: [.element(fourCharCode("cwin"), .all), .property(fourCharCode("mode"))])
            self.channel.send(modesReq) { [weak self] modeOut in
                guard let self, !isCancelled() else { return }
                guard case .sent(let modeReply) = modeOut else {
                    done(Self.mapOutcome(modeOut))
                    return
                }
                let modes = Self.stringList(modeReply.list)
                guard modes.count == winIDs.count else {
                    done(.state(.failed))
                    return
                }
                let activeReq = Self.getRequest(
                    bundleID: bundleID,
                    steps: [.element(fourCharCode("cwin"), .all), .property(fourCharCode("acTI"))])
                self.channel.send(activeReq) { [weak self] activeOut in
                    guard let self, !isCancelled() else { return }
                    guard case .sent(let activeReply) = activeOut else {
                        done(Self.mapOutcome(activeOut))
                        return
                    }
                    let activeIndices = Self.intList(activeReply.list)
                    let windows = winIDs.enumerated().map { idx, id in
                        ChromeWindowMeta(
                            id: id,
                            isFront: idx == 0,
                            isNormal: modes[idx] == "normal",
                            activeIndex: idx < activeIndices.count ? activeIndices[idx] : nil)
                    }
                    let normal = windows.filter(\.isNormal)
                    guard !normal.isEmpty else {
                        done(.listed([]))
                        return
                    }
                    if normal.count == windows.count {
                        self.fetchChromeBulk(
                            bundleID: bundleID, windows: windows, isCancelled: isCancelled, done: done)
                    } else {
                        self.fetchChromeWindowsOneByOne(
                            bundleID: bundleID, windows: normal, isCancelled: isCancelled, done: done)
                    }
                }
            }
        }
    }

    private func fetchChromeBulk(
        bundleID: String,
        windows: [ChromeWindowMeta],
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        guard !isCancelled() else { return }
        let idsReq = Self.getRequest(
            bundleID: bundleID,
            steps: [
                .element(fourCharCode("cwin"), .all),
                .element(fourCharCode("CrTb"), .all),
                .property(fourCharCode("ID  ")),
            ])
        channel.send(idsReq) { [weak self] idsOut in
            guard let self, !isCancelled() else { return }
            if case .failed(Int32(errAENoSuchObject)) = idsOut {
                self.fetchChromeWindowsOneByOne(
                    bundleID: bundleID, windows: windows, isCancelled: isCancelled, done: done)
                return
            }
            guard case .sent(let idsReply) = idsOut else {
                done(Self.mapOutcome(idsOut))
                return
            }
            let urlsReq = Self.getRequest(
                bundleID: bundleID,
                steps: [
                    .element(fourCharCode("cwin"), .all),
                    .element(fourCharCode("CrTb"), .all),
                    .property(fourCharCode("URL ")),
                ])
            self.channel.send(urlsReq) { [weak self] urlsOut in
                guard let self, !isCancelled() else { return }
                if case .failed(Int32(errAENoSuchObject)) = urlsOut {
                    self.fetchChromeWindowsOneByOne(
                        bundleID: bundleID, windows: windows, isCancelled: isCancelled, done: done)
                    return
                }
                guard case .sent(let urlsReply) = urlsOut else {
                    done(Self.mapOutcome(urlsOut))
                    return
                }
                let titlesReq = Self.getRequest(
                    bundleID: bundleID,
                    steps: [
                        .element(fourCharCode("cwin"), .all),
                        .element(fourCharCode("CrTb"), .all),
                        .property(fourCharCode("pnam")),
                    ])
                self.channel.send(titlesReq) { [weak self] titlesOut in
                    guard let self, !isCancelled() else { return }
                    if case .failed(Int32(errAENoSuchObject)) = titlesOut {
                        self.fetchChromeWindowsOneByOne(
                            bundleID: bundleID, windows: windows, isCancelled: isCancelled, done: done)
                        return
                    }
                    guard case .sent(let titlesReply) = titlesOut else {
                        done(Self.mapOutcome(titlesOut))
                        return
                    }
                    let idRows = Self.nestedStrings(idsReply.list)
                    let urlRows = Self.nestedStrings(urlsReply.list)
                    let titleRows = Self.nestedStrings(titlesReply.list)
                    var out: [KeptBrowserTab] = []
                    for (winIdx, win) in windows.enumerated() {
                        let ids = winIdx < idRows.count ? idRows[winIdx] : []
                        let urls = winIdx < urlRows.count ? urlRows[winIdx] : []
                        let titles = winIdx < titleRows.count ? titleRows[winIdx] : []
                        out.append(
                            contentsOf: Self.assembleChromeWindow(
                                bundleID: bundleID, win: win, tabIDs: ids, urls: urls, titles: titles))
                    }
                    done(.listed(out))
                }
            }
        }
    }

    private func fetchChromeWindowsOneByOne(
        bundleID: String,
        windows: [ChromeWindowMeta],
        isCancelled: @escaping @MainActor () -> Bool,
        done: @escaping @MainActor (FetchOutcome) -> Void
    ) {
        var collected: [KeptBrowserTab] = []
        func step(_ idx: Int) {
            guard !isCancelled() else { return }
            guard idx < windows.count else {
                done(.listed(collected))
                return
            }
            let win = windows[idx]
            let winStep = SpecifierStep.element(fourCharCode("cwin"), id: .text(win.id))
            let idsReq = Self.getRequest(
                bundleID: bundleID,
                steps: [winStep, .element(fourCharCode("CrTb"), .all), .property(fourCharCode("ID  "))])
            channel.send(idsReq) { [weak self] idsOut in
                guard let self, !isCancelled() else { return }
                if case .failed(Int32(errAENoSuchObject)) = idsOut {
                    step(idx + 1)
                    return
                }
                guard case .sent(let idsReply) = idsOut else {
                    done(Self.mapOutcome(idsOut))
                    return
                }
                let urlsReq = Self.getRequest(
                    bundleID: bundleID,
                    steps: [winStep, .element(fourCharCode("CrTb"), .all), .property(fourCharCode("URL "))])
                self.channel.send(urlsReq) { [weak self] urlsOut in
                    guard let self, !isCancelled() else { return }
                    guard case .sent(let urlsReply) = urlsOut else {
                        if case .failed(Int32(errAENoSuchObject)) = urlsOut {
                            step(idx + 1)
                            return
                        }
                        done(Self.mapOutcome(urlsOut))
                        return
                    }
                    let titlesReq = Self.getRequest(
                        bundleID: bundleID,
                        steps: [winStep, .element(fourCharCode("CrTb"), .all), .property(fourCharCode("pnam"))])
                    self.channel.send(titlesReq) { titlesOut in
                        guard !isCancelled() else { return }
                        guard case .sent(let titlesReply) = titlesOut else {
                            if case .failed(Int32(errAENoSuchObject)) = titlesOut {
                                step(idx + 1)
                                return
                            }
                            done(Self.mapOutcome(titlesOut))
                            return
                        }
                        collected.append(
                            contentsOf: Self.assembleChromeWindow(
                                bundleID: bundleID,
                                win: win,
                                tabIDs: Self.stringList(idsReply.list),
                                urls: Self.stringList(urlsReply.list),
                                titles: Self.stringList(titlesReply.list)))
                        step(idx + 1)
                    }
                }
            }
        }
        step(0)
    }

    private struct ChromeWindowMeta {
        let id: String
        let isFront: Bool
        let isNormal: Bool
        let activeIndex: Int32?
    }

    private static func getRequest(bundleID: String, steps: [SpecifierStep]) -> AppleEventRequest {
        AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(bundleID),
            waitsForReply: true,
            directObject: .specifier(SpecifierPath(steps: steps)),
            expectedReply: .list,
            queue: .appObjects,
            timeoutSeconds: tabEventTimeout)
    }

    private static func mapOutcome(_ outcome: SendOutcome) -> FetchOutcome {
        switch outcome {
        case .sent: return .state(.failed)
        case .denied: return .state(.denied)
        case .notRunning, .didNotStart: return .notRunning
        case .failed(let code):
            return code == Int32(procNotFound) ? .notRunning : .state(.failed)
        }
    }

    private static func stringList(_ values: [AppleEventReplyValue]?) -> [String?] {
        (values ?? []).map { val in
            if case .text(let s) = val { return s }
            return nil
        }
    }

    private static func intList(_ values: [AppleEventReplyValue]?) -> [Int32?] {
        (values ?? []).map { val in
            if case .integer(let n) = val { return n }
            return nil
        }
    }

    private static func nestedStrings(_ values: [AppleEventReplyValue]?) -> [[String?]] {
        (values ?? []).map { val in
            if case .list(let inner) = val { return stringList(inner) }
            if case .text(let s) = val { return [s] }
            return []
        }
    }

    private static func assembleSafariTabs(
        bundleID: String,
        windowIDs: [Int32],
        urlRows: [[String?]],
        titleRows: [[String?]],
        activeIndices: [Int32?]
    ) -> [KeptBrowserTab] {
        var out: [KeptBrowserTab] = []
        for (winIdx, winID) in windowIDs.enumerated() {
            let urls = winIdx < urlRows.count ? urlRows[winIdx] : []
            let titles = winIdx < titleRows.count ? titleRows[winIdx] : []
            let activeIdx = winIdx < activeIndices.count ? activeIndices[winIdx] : nil
            out.append(
                contentsOf: assembleSafariWindow(
                    bundleID: bundleID,
                    winID: winID,
                    isFront: winIdx == 0,
                    urls: urls,
                    titles: titles,
                    activeIdx: activeIdx))
        }
        return out
    }

    private static func assembleSafariWindow(
        bundleID: String,
        winID: Int32,
        isFront: Bool,
        urls: [String?],
        titles: [String?],
        activeIdx: Int32?
    ) -> [KeptBrowserTab] {
        var out: [KeptBrowserTab] = []
        for (idx, rawURL) in urls.enumerated() {
            guard let url = rawURL, !url.isEmpty else { continue }
            let tabPos = Int32(idx + 1)
            let rawTitle = (idx < titles.count ? titles[idx] : nil) ?? ""
            out.append(
                KeptBrowserTab(
                    app: bundleID,
                    window: "\(winID)",
                    tab: "\(tabPos)",
                    title: rawTitle,
                    url: url,
                    isActive: activeIdx == tabPos,
                    isFrontWindow: isFront))
        }
        return out
    }

    private static func assembleChromeWindow(
        bundleID: String,
        win: ChromeWindowMeta,
        tabIDs: [String?],
        urls: [String?],
        titles: [String?]
    ) -> [KeptBrowserTab] {
        var out: [KeptBrowserTab] = []
        let count = min(tabIDs.count, urls.count)
        for idx in 0..<count {
            guard let tabID = tabIDs[idx], !tabID.isEmpty,
                let url = urls[idx], !url.isEmpty
            else { continue }
            let rawTitle = (idx < titles.count ? titles[idx] : nil) ?? ""
            out.append(
                KeptBrowserTab(
                    app: bundleID,
                    window: win.id,
                    tab: tabID,
                    title: rawTitle,
                    url: url,
                    isActive: win.activeIndex == Int32(idx + 1),
                    isFrontWindow: win.isFront))
        }
        return out
    }

    @MainActor
    private final class TabReadSession {
        private struct BrowserSlot {
            let browser: SupportedTabBrowser
            var state: BrowserTabsState = .reading
            var consentAllowed = false
            var tabs: [KeptBrowserTab] = []
            var removed = false
            var done = false
        }

        private let order: [String]
        private var slots: [String: BrowserSlot] = [:]
        private let startedAt: UInt64
        private let log: LogSink
        private let onUpdate: @MainActor (BrowserTabsFeedUpdate) -> Void
        var firstFeedTimer: (any ScheduledWork)?
        var deadlineTimer: (any ScheduledWork)?
        private var hasFedOnce = false
        private var firstFeedMs: Int?
        private(set) var cancelled = false

        init(
            browsers: [SupportedTabBrowser],
            startedAt: UInt64,
            log: LogSink,
            onUpdate: @escaping @MainActor (BrowserTabsFeedUpdate) -> Void
        ) {
            self.order = browsers.map(\.bundleID)
            for browser in browsers {
                self.slots[browser.bundleID] = BrowserSlot(browser: browser)
            }
            self.startedAt = startedAt
            self.log = log
            self.onUpdate = onUpdate
        }

        func markConsentAllowed(for bundleID: String) {
            slots[bundleID]?.consentAllowed = true
        }

        func finishBrowser(_ bundleID: String, outcome: FetchOutcome) {
            guard !cancelled, var slot = slots[bundleID] else { return }
            switch outcome {
            case .listed(let tabs):
                slot.state = .listed
                slot.tabs = tabs
            case .state(let st):
                slot.state = st
                slot.tabs = []
            case .notRunning:
                slot.removed = true
                slot.tabs = []
            }
            slot.done = true
            slots[bundleID] = slot
            if allDone {
                complete(finalStateEmission: true)
            } else if hasFedOnce {
                emit(isFinal: false)
            }
        }

        func emitFirstPartialIfNeeded() {
            guard !cancelled, !hasFedOnce, !allDone else { return }
            emit(isFinal: false)
        }

        func expireDeadline() {
            guard !cancelled, !allDone else { return }
            for bundleID in order {
                guard var slot = slots[bundleID], !slot.done else { continue }
                slot.state = slot.consentAllowed ? .failed : .noAnswer
                slot.tabs = []
                slot.done = true
                slots[bundleID] = slot
            }
            complete(finalStateEmission: true)
        }

        func cancel() {
            cancelled = true
            firstFeedTimer?.cancel()
            firstFeedTimer = nil
            deadlineTimer?.cancel()
            deadlineTimer = nil
        }

        private var allDone: Bool {
            order.allSatisfy { slots[$0]?.done == true }
        }

        private func complete(finalStateEmission: Bool) {
            firstFeedTimer?.cancel()
            firstFeedTimer = nil
            deadlineTimer?.cancel()
            deadlineTimer = nil
            if finalStateEmission {
                emit(isFinal: true)
            }
            cancelled = true
        }

        private func emit(isFinal: Bool) {
            hasFedOnce = true
            var allKept: [KeptBrowserTab] = []
            var coreTabs: [BrowserTabRecord] = []
            var coreStates: [BrowserStateRecord] = []

            for bundleID in order {
                guard let slot = slots[bundleID], !slot.removed else { continue }
                let flags: BrowserFlags = slot.browser.canReload ? [.canReload] : []
                coreStates.append(BrowserStateRecord(app: bundleID, state: slot.state, flags: flags))
                for tab in slot.tabs {
                    guard coreTabs.count < BrowserTabsReader.maxTotalTabs else { break }
                    guard let rec = tab.toCoreRecord() else { continue }
                    allKept.append(tab)
                    coreTabs.append(rec)
                }
            }

            let elapsedMs = Int((uptimeNanoseconds() - startedAt) / 1_000_000)
            let recordedFirstFeedMs = firstFeedMs ?? elapsedMs
            firstFeedMs = recordedFirstFeedMs
            let listed = coreStates.count(where: { $0.state == .listed })
            log.write(
                .info,
                "browser_tabs feed tabs=\(coreTabs.count) states=\(coreStates.count) final=\(isFinal ? 1 : 0) ms=\(elapsedMs)"
            )
            onUpdate(
                BrowserTabsFeedUpdate(
                    tabs: coreTabs,
                    states: coreStates,
                    keptTabs: allKept,
                    isFinal: isFinal,
                    durationMs: elapsedMs,
                    firstFeedMs: recordedFirstFeedMs,
                    listedCount: listed))
        }
    }
}
