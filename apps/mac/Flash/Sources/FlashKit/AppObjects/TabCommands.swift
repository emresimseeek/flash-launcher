import AppKit
import Carbon
import CoreServices
import FlashCore
import Foundation

/// Parsed `Action.browserTab` payload.
public enum ParsedTabCommand: Equatable, Sendable {
    public enum Mode: String, Equatable, Sendable {
        case `switch`
        case reload
        case close

        var recordVerb: String {
            switch self {
            case .switch: return "switch_tab"
            case .reload: return "reload_tab"
            case .close: return "close_tab"
            }
        }
    }

    case act(mode: Mode, app: String, window: String, tab: String, url: String)
    case allow(app: String)
    case extFocus(browser: String, window: String, tab: String, url: String)

    public static func parse(_ arg: String) -> ParsedTabCommand? {
        let parts = arg.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        guard let head = parts.first else { return nil }
        if head == "allow" {
            guard parts.count == 2, !parts[1].isEmpty else { return nil }
            return .allow(app: parts[1])
        }
        if head == "ext_focus" {
            guard parts.count >= 5, !parts[1].isEmpty else { return nil }
            return .extFocus(browser: parts[1], window: parts[2], tab: parts[3], url: parts[4])
        }
        guard let mode = Mode(rawValue: head), parts.count == 5,
            !parts[1].isEmpty, !parts[2].isEmpty, !parts[3].isEmpty
        else { return nil }
        return .act(mode: mode, app: parts[1], window: parts[2], tab: parts[3], url: parts[4])
    }
}

/// Executes `Action.browserTab` (`switch`, `reload`, `close`, `allow`) on the `flash.appobjects`
/// serial queue after re-verifying that the target tab's URL/ID still match live browser state.
@MainActor
public final class TabCommands {
    public static let goneMessage = "That tab is no longer open"
    public static let switchFailedMessage = "Could not switch to that tab"
    public static let reloadFailedMessage = "Could not reload that tab"
    public static let closeFailedMessage = "Could not close that tab"

    private let channel: AppleEventChannel
    private let consentReader: ConsentReader
    private let recordMode: Bool
    private let runningApps: RunningApps
    private let openApplication: @MainActor (URL) -> Void
    private let hidePanel: @MainActor () -> Void
    private let hideHandingOver: @MainActor (pid_t) -> Void
    private let onRefreshTabs: @MainActor () -> Void
    private let onStatus: @MainActor (_ message: String?, _ kind: ActionFailureKind, _ origin: ActionOrigin) -> Void
    private let onAutomationDenied: @MainActor (_ targetID: String, _ title: String) -> Void
    private let timingLine: (@Sendable (String) -> Void)?
    private let log: LogSink

    public init(
        channel: AppleEventChannel,
        consentReader: ConsentReader,
        recordMode: Bool = false,
        runningApps: RunningApps = SystemRunningApps(),
        openApplication: @escaping @MainActor (URL) -> Void = { url in
            let config = NSWorkspace.OpenConfiguration()
            config.activates = true
            NSWorkspace.shared.openApplication(at: url, configuration: config)
        },
        hidePanel: @escaping @MainActor () -> Void,
        hideHandingOver: @escaping @MainActor (pid_t) -> Void,
        onRefreshTabs: @escaping @MainActor () -> Void,
        onStatus: @escaping @MainActor (_ message: String?, _ kind: ActionFailureKind, _ origin: ActionOrigin) -> Void,
        onAutomationDenied: @escaping @MainActor (_ targetID: String, _ title: String) -> Void,
        timingLine: (@Sendable (String) -> Void)? = nil,
        log: LogSink
    ) {
        self.channel = channel
        self.consentReader = consentReader
        self.recordMode = recordMode
        self.runningApps = runningApps
        self.openApplication = openApplication
        self.hidePanel = hidePanel
        self.hideHandingOver = hideHandingOver
        self.onRefreshTabs = onRefreshTabs
        self.onStatus = onStatus
        self.onAutomationDenied = onAutomationDenied
        self.timingLine = timingLine
        self.log = log
    }

    /// Runs a `browserTab` action string (`switch`, `reload`, `close`, or `allow`).
    public func perform(
        arg: String,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)? = nil
    ) {
        guard let command = ParsedTabCommand.parse(arg) else {
            log.write(.info, "tab command malformed")
            completion?()
            return
        }
        switch command {
        case .allow(let app):
            performAllow(bundleID: app, origin: origin, completion: completion)
        case .extFocus(let browser, _, _, _):
            performExtFocus(browser: browser, origin: origin, completion: completion)
        case .act(let mode, let app, let window, let tab, let url):
            performTabAction(
                mode: mode, app: app, window: window, tab: tab, url: url, origin: origin, completion: completion)
        }
    }

    /// Maps browser extension slugs to macOS bundle identifiers for foreground activation after
    /// Rust core has already sent `focus_tab` to the browser extension.
    public static func bundleIDs(forExtensionBrowser browser: String) -> [String] {
        let normalized = browser.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        switch normalized {
        case "chrome", "google-chrome", "google chrome":
            return ["com.google.Chrome", "com.google.Chrome.canary", "com.google.Chrome.beta"]
        case "arc":
            return ["company.thebrowser.Browser"]
        case "brave", "brave-browser":
            return ["com.brave.Browser", "com.brave.Browser.beta", "com.brave.Browser.nightly"]
        case "edge", "msedge", "microsoft-edge":
            return ["com.microsoft.edgemac", "com.microsoft.edgemac.Beta", "com.microsoft.edgemac.Canary"]
        case "firefox":
            return ["org.mozilla.firefox", "org.mozilla.firefoxdeveloperedition", "org.mozilla.nightly"]
        case "zen", "zen-browser":
            return ["app.zen-browser.zen", "io.github.zen-browser.zen"]
        case "chromium":
            return ["org.chromium.Chromium"]
        case "vivaldi":
            return ["com.vivaldi.Vivaldi"]
        case "opera":
            return ["com.operasoftware.Opera"]
        case "safari":
            return ["com.apple.Safari"]
        default:
            return browser.contains(".") ? [browser] : []
        }
    }

    private func performExtFocus(
        browser: String,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        if recordMode {
            hidePanel()
            timingLine?("app_object ext_focus_tab items=1")
            onStatus(nil, .appObject, origin)
            completion?()
            return
        }
        let candidates = Self.bundleIDs(forExtensionBrowser: browser)
        for bundleID in candidates {
            let instances = runningApps.instances(of: bundleID).filter { !$0.isTerminated }
            if !instances.isEmpty {
                bringBrowserForward(bundleID: bundleID)
                onStatus(nil, .appObject, origin)
                completion?()
                return
            }
        }
        for bundleID in candidates {
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
                hidePanel()
                openApplication(url)
                onStatus(nil, .appObject, origin)
                completion?()
                return
            }
        }
        hidePanel()
        onStatus(nil, .appObject, origin)
        completion?()
    }

    private func performAllow(
        bundleID: String,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        hidePanel()
        if recordMode {
            timingLine?("app_object allow_tabs items=1")
            onStatus(nil, .appObject, origin)
            completion?()
            return
        }
        guard let browser = BrowserTabsReader.supportedBrowser(bundleID: bundleID) else {
            completion?()
            return
        }
        consentReader.ask(browser.consentRequest) { [weak self] reading in
            guard let self else { return }
            switch reading.state {
            case .allowed:
                self.onStatus(nil, .appObject, origin)
            case .denied:
                let message = AutomationText.deniedStatus(appName: browser.displayName, panes: .current)
                self.onStatus(message, .automationDenied, origin)
                self.onAutomationDenied(browser.targetID, "Search Tabs")
            case .noAnswer, .notRunning, .notAsked, .failed:
                self.onStatus(nil, .appObject, origin)
            }
            completion?()
        }
    }

    private func performTabAction(
        mode: ParsedTabCommand.Mode,
        app: String,
        window: String,
        tab: String,
        url: String,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        if recordMode {
            if mode == .switch {
                hidePanel()
            }
            timingLine?("app_object \(mode.recordVerb) items=1")
            onStatus(nil, .appObject, origin)
            if mode == .close {
                onRefreshTabs()
            }
            completion?()
            return
        }
        guard let browser = BrowserTabsReader.supportedBrowser(bundleID: app) else {
            onStatus(Self.goneMessage, .appObject, origin)
            completion?()
            return
        }
        recheckTab(browser: browser, window: window, tab: tab, expectedURL: url) { [weak self] check in
            guard let self else { return }
            switch check {
            case .matched(let resolvedSafariIndex, let chromeIndex):
                self.executeVerifiedAction(
                    mode: mode, browser: browser, window: window,
                    tab: resolvedSafariIndex.map(String.init) ?? tab,
                    chromeIndex: chromeIndex,
                    origin: origin, completion: completion)
            case .gone:
                self.onStatus(Self.goneMessage, .appObject, origin)
                self.onRefreshTabs()
                completion?()
            case .denied:
                let message = AutomationText.deniedStatus(appName: browser.displayName, panes: .current)
                self.onStatus(message, .automationDenied, origin)
                self.onAutomationDenied(browser.targetID, "Search Tabs")
                completion?()
            case .failed(let message):
                self.onStatus(message, .appObject, origin)
                completion?()
            }
        }
    }

    private enum RecheckOutcome {
        case matched(safariIndex: Int32?, chromeIndex: Int32?)
        case gone
        case denied
        case failed(String)
    }

    private func recheckTab(
        browser: SupportedTabBrowser,
        window: String,
        tab: String,
        expectedURL: String,
        done: @escaping @MainActor (RecheckOutcome) -> Void
    ) {
        switch browser.kind {
        case .safari:
            recheckSafariTab(
                browser: browser, window: window, tab: tab, expectedURL: expectedURL, done: done)
        case .chromium:
            recheckChromiumTab(
                browser: browser, window: window, tab: tab, expectedURL: expectedURL, done: done)
        }
    }

    private func recheckSafariTab(
        browser: SupportedTabBrowser,
        window: String,
        tab: String,
        expectedURL: String,
        done: @escaping @MainActor (RecheckOutcome) -> Void
    ) {
        guard let winID = Int32(window), let tabIdx = Int32(tab), !expectedURL.isEmpty else {
            done(.gone)
            return
        }
        let winStep = SpecifierStep.element(fourCharCode("cwin"), id: .integer(winID))
        let req = AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(browser.bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [
                    winStep,
                    .element(fourCharCode("bTab"), index: tabIdx),
                    .property(fourCharCode("pURL")),
                ])),
            expectedReply: .text,
            queue: .appObjects,
            timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        channel.send(req) { [weak self] outcome in
            guard let self else { return }
            switch outcome {
            case .sent(let reply):
                if reply.text == expectedURL {
                    done(.matched(safariIndex: tabIdx, chromeIndex: nil))
                    return
                }
                self.scanSafariWindowTabs(
                    browser: browser, winStep: winStep, expectedURL: expectedURL, done: done)
            case .denied:
                done(.denied)
            case .notRunning, .didNotStart:
                done(.gone)
            case .failed(let code):
                if code == Int32(errAENoSuchObject) {
                    self.scanSafariWindowTabs(
                        browser: browser, winStep: winStep, expectedURL: expectedURL, done: done)
                } else {
                    done(.failed("\(browser.displayName) did not answer"))
                }
            }
        }
    }

    private func scanSafariWindowTabs(
        browser: SupportedTabBrowser,
        winStep: SpecifierStep,
        expectedURL: String,
        done: @escaping @MainActor (RecheckOutcome) -> Void
    ) {
        let req = AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(browser.bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [
                    winStep,
                    .element(fourCharCode("bTab"), .all),
                    .property(fourCharCode("pURL")),
                ])),
            expectedReply: .list,
            queue: .appObjects,
            timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        channel.send(req) { outcome in
            switch outcome {
            case .sent(let reply):
                let urls = (reply.list ?? []).map { item -> String? in
                    if case .text(let url) = item { return url }
                    return nil
                }
                if let match = urls.firstIndex(where: { $0 == expectedURL }) {
                    done(.matched(safariIndex: Int32(match + 1), chromeIndex: nil))
                } else {
                    done(.gone)
                }
            case .denied:
                done(.denied)
            case .notRunning, .didNotStart:
                done(.gone)
            case .failed(let code):
                done(code == Int32(errAENoSuchObject) ? .gone : .failed("\(browser.displayName) did not answer"))
            }
        }
    }

    private func recheckChromiumTab(
        browser: SupportedTabBrowser,
        window: String,
        tab: String,
        expectedURL: String,
        done: @escaping @MainActor (RecheckOutcome) -> Void
    ) {
        let winStep = SpecifierStep.element(fourCharCode("cwin"), id: .text(window))
        let idsReq = AppleEventRequest(
            eventClass: AEEventClass(kAECoreSuite),
            eventID: AEEventID(kAEGetData),
            target: .bundle(browser.bundleID),
            waitsForReply: true,
            directObject: .specifier(
                SpecifierPath(steps: [
                    winStep, .element(fourCharCode("CrTb"), .all), .property(fourCharCode("ID  ")),
                ])),
            expectedReply: .list,
            queue: .appObjects,
            timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        channel.send(idsReq) { [weak self] idOut in
            guard let self else { return }
            switch idOut {
            case .sent(let idReply):
                let ids = (idReply.list ?? []).map { val -> String? in
                    if case .text(let s) = val { return s }
                    return nil
                }
                guard let pos = ids.firstIndex(where: { $0 == tab }) else {
                    done(.gone)
                    return
                }
                let urlReq = AppleEventRequest(
                    eventClass: AEEventClass(kAECoreSuite),
                    eventID: AEEventID(kAEGetData),
                    target: .bundle(browser.bundleID),
                    waitsForReply: true,
                    directObject: .specifier(
                        SpecifierPath(steps: [
                            winStep,
                            .element(fourCharCode("CrTb"), id: .text(tab)),
                            .property(fourCharCode("URL ")),
                        ])),
                    expectedReply: .text,
                    queue: .appObjects,
                    timeoutSeconds: BrowserTabsReader.tabEventTimeout)
                self.channel.send(urlReq) { urlOut in
                    switch urlOut {
                    case .sent(let urlReply):
                        if let currentURL = urlReply.text, !expectedURL.isEmpty, currentURL == expectedURL {
                            done(.matched(safariIndex: nil, chromeIndex: Int32(pos + 1)))
                        } else {
                            done(.gone)
                        }
                    case .denied:
                        done(.denied)
                    case .notRunning, .didNotStart:
                        done(.gone)
                    case .failed(let code):
                        done(
                            code == Int32(errAENoSuchObject)
                                ? .gone
                                : .failed("\(browser.displayName) did not answer"))
                    }
                }
            case .denied:
                done(.denied)
            case .notRunning, .didNotStart:
                done(.gone)
            case .failed(let code):
                done(code == Int32(errAENoSuchObject) ? .gone : .failed("\(browser.displayName) did not answer"))
            }
        }
    }

    private func executeVerifiedAction(
        mode: ParsedTabCommand.Mode,
        browser: SupportedTabBrowser,
        window: String,
        tab: String,
        chromeIndex: Int32?,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        switch mode {
        case .switch:
            sendSwitchRequests(
                browser: browser, window: window, tab: tab, chromeIndex: chromeIndex,
                origin: origin, completion: completion)
        case .reload:
            guard browser.kind == .chromium else {
                onStatus(Self.reloadFailedMessage, .appObject, origin)
                completion?()
                return
            }
            let req = AppleEventRequest(
                eventClass: AEEventClass(fourCharCode("CrSu")),
                eventID: AEEventID(fourCharCode("Rlod")),
                target: .bundle(browser.bundleID),
                waitsForReply: true,
                directObject: .specifier(
                    SpecifierPath(steps: [
                        .element(fourCharCode("cwin"), id: .text(window)),
                        .element(fourCharCode("CrTb"), id: .text(tab)),
                    ])),
                expectedReply: .none,
                queue: .system,
                timeoutSeconds: BrowserTabsReader.tabEventTimeout)
            sendMutation(
                req, browser: browser, failureText: Self.reloadFailedMessage, refreshOnOk: false, origin: origin,
                completion: completion)
        case .close:
            let directSteps: [SpecifierStep] =
                switch browser.kind {
                case .safari:
                    [
                        .element(fourCharCode("cwin"), id: .integer(Int32(window) ?? 0)),
                        .element(fourCharCode("bTab"), index: Int32(tab) ?? 1),
                    ]
                case .chromium:
                    [
                        .element(fourCharCode("cwin"), id: .text(window)),
                        .element(fourCharCode("CrTb"), id: .text(tab)),
                    ]
                }
            let req = AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAEClose),
                target: .bundle(browser.bundleID),
                waitsForReply: true,
                directObject: .specifier(SpecifierPath(steps: directSteps)),
                expectedReply: .none,
                queue: .system,
                timeoutSeconds: BrowserTabsReader.tabEventTimeout)
            sendMutation(
                req, browser: browser, failureText: Self.closeFailedMessage, refreshOnOk: true, origin: origin,
                completion: completion)
        }
    }

    private func sendSwitchRequests(
        browser: SupportedTabBrowser,
        window: String,
        tab: String,
        chromeIndex: Int32?,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        let winStep: SpecifierStep
        let selectReq: AppleEventRequest
        switch browser.kind {
        case .safari:
            guard let winID = Int32(window), let tabIdx = Int32(tab) else {
                onStatus(Self.goneMessage, .appObject, origin)
                completion?()
                return
            }
            winStep = .element(fourCharCode("cwin"), id: .integer(winID))
            selectReq = AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAESetData),
                target: .bundle(browser.bundleID),
                waitsForReply: true,
                directObject: .specifier(SpecifierPath(steps: [winStep, .property(fourCharCode("cTab"))])),
                parameters: [
                    AEKeyword(keyAEData): .specifier(
                        SpecifierPath(steps: [winStep, .element(fourCharCode("bTab"), index: tabIdx)]))
                ],
                expectedReply: .none,
                queue: .system,
                timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        case .chromium:
            guard let tabIdx = chromeIndex else {
                onStatus(Self.goneMessage, .appObject, origin)
                completion?()
                return
            }
            winStep = .element(fourCharCode("cwin"), id: .text(window))
            selectReq = AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAESetData),
                target: .bundle(browser.bundleID),
                waitsForReply: true,
                directObject: .specifier(SpecifierPath(steps: [winStep, .property(fourCharCode("acTI"))])),
                parameters: [AEKeyword(keyAEData): .integer(tabIdx)],
                expectedReply: .none,
                queue: .system,
                timeoutSeconds: BrowserTabsReader.tabEventTimeout)
        }

        channel.send(selectReq) { [weak self] selectOut in
            guard let self else { return }
            guard case .sent = selectOut else {
                self.handleSendFailure(
                    selectOut, browser: browser, failureText: Self.switchFailedMessage, origin: origin)
                completion?()
                return
            }
            let raiseReq = AppleEventRequest(
                eventClass: AEEventClass(kAECoreSuite),
                eventID: AEEventID(kAESetData),
                target: .bundle(browser.bundleID),
                waitsForReply: true,
                directObject: .specifier(SpecifierPath(steps: [winStep, .property(fourCharCode("pidx"))])),
                parameters: [AEKeyword(keyAEData): .integer(1)],
                expectedReply: .none,
                queue: .system,
                timeoutSeconds: BrowserTabsReader.tabEventTimeout)
            self.channel.send(raiseReq) { [weak self] raiseOut in
                guard let self else { return }
                guard case .sent = raiseOut else {
                    self.handleSendFailure(
                        raiseOut, browser: browser, failureText: Self.switchFailedMessage, origin: origin)
                    completion?()
                    return
                }
                self.bringBrowserForward(bundleID: browser.bundleID)
                self.onStatus(nil, .appObject, origin)
                completion?()
            }
        }
    }

    private func bringBrowserForward(bundleID: String) {
        let instances = runningApps.instances(of: bundleID).filter { !$0.isTerminated }
        guard let app = instances.first else {
            hidePanel()
            return
        }
        hideHandingOver(app.processIdentifier)
        if app.isHidden {
            _ = app.unhide()
        }
        if instances.count == 1, let url = app.bundleURL {
            openApplication(url)
        } else {
            _ = app.activate()
        }
    }

    private func sendMutation(
        _ req: AppleEventRequest,
        browser: SupportedTabBrowser,
        failureText: String,
        refreshOnOk: Bool,
        origin: ActionOrigin,
        completion: (@MainActor () -> Void)?
    ) {
        channel.send(req) { [weak self] outcome in
            guard let self else { return }
            if case .sent = outcome {
                self.onStatus(nil, .appObject, origin)
                if refreshOnOk {
                    self.onRefreshTabs()
                }
            } else {
                self.handleSendFailure(outcome, browser: browser, failureText: failureText, origin: origin)
            }
            completion?()
        }
    }

    private func handleSendFailure(
        _ outcome: SendOutcome,
        browser: SupportedTabBrowser,
        failureText: String,
        origin: ActionOrigin
    ) {
        switch outcome {
        case .sent:
            break
        case .denied:
            let message = AutomationText.deniedStatus(appName: browser.displayName, panes: .current)
            onStatus(message, .automationDenied, origin)
            onAutomationDenied(browser.targetID, "Search Tabs")
        case .notRunning, .didNotStart:
            onStatus(Self.goneMessage, .appObject, origin)
            onRefreshTabs()
        case .failed(let code):
            if code == Int32(errAENoSuchObject) {
                onStatus(Self.goneMessage, .appObject, origin)
                onRefreshTabs()
            } else {
                onStatus(failureText, .appObject, origin)
            }
        }
    }
}
