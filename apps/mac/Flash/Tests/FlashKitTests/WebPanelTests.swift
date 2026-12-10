import AppKit
import Carbon.HIToolbox
import FlashCore
import Foundation
import Synchronization
import Testing

@testable import FlashKit

@MainActor
private final class FocusableHostView: NSView {
    override var acceptsFirstResponder: Bool { true }
}

@MainActor
private final class FakeWebPanelHost: WebPanelHost {
    let view: NSView = FocusableHostView()
    weak var delegate: (any WebPanelHostDelegate)?

    var loadedURLs: [String] = []
    var goBackCount = 0
    var goForwardCount = 0
    var reloadCount = 0
    var stopCount = 0
    var suspendCount = 0
    var resumeCount = 0
    var teardownCount = 0
    var mediaState: WebPanelMediaState = .none

    func load(url: String) { loadedURLs.append(url) }
    func goBack() { goBackCount += 1 }
    func goForward() { goForwardCount += 1 }
    func reload() { reloadCount += 1 }
    func stopLoading() { stopCount += 1 }
    func suspendMediaAndDetach() { suspendCount += 1 }
    func resumeMedia() { resumeCount += 1 }
    func requestMediaState(_ completion: @escaping @MainActor (WebPanelMediaState) -> Void) {
        completion(mediaState)
    }
    func teardown() { teardownCount += 1 }
}

private final class FakeWebCore: WebPanelCoreClient, Sendable {
    struct State {
        var keepMs: UInt32 = 120_000
        var visits: [(url: String, title: String, flags: WebVisitFlags)] = []
        var actions: [RowAction] = []
    }

    let state = Mutex(State())

    func webCheck(_ url: String) throws(FlashError) -> WebCheck {
        let keepMs = state.withLock { $0.keepMs }
        let host = URL(string: url)?.host() ?? ""
        if url.hasPrefix("https://") {
            return WebCheck(target: .panel, flags: [], host: host, keepMs: keepMs)
        }
        if url.hasPrefix("http://localhost") || url.hasPrefix("http://127.0.0.1") {
            return WebCheck(target: .panel, flags: [.notSecure], host: host, keepMs: keepMs)
        }
        if url.hasPrefix("mailto:") {
            return WebCheck(target: .os, flags: [], host: "", keepMs: keepMs)
        }
        return WebCheck(target: .refused, flags: [], host: "", keepMs: keepMs)
    }

    func webActions(state webState: WebState) throws(FlashError) -> [RowAction] {
        state.withLock { $0.actions }
    }

    func webVisit(url: String, title: String, flags: WebVisitFlags) throws(FlashError) {
        state.withLock { $0.visits.append((url, title, flags)) }
    }
}

@Suite("Web Panel")
@MainActor
struct WebPanelTests {
    @Test("Open draws frame first, defers host creation to next turn")
    func firstFrameFirstOpen() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var hosts: [FakeWebPanelHost] = []
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let host = FakeWebPanelHost()
                hosts.append(host)
                return host
            },
            scheduler: scheduler,
            deferHostCreation: true
        )

        #expect(controller.open(url: "https://example.com/docs", initialTitle: "Docs"))
        #expect(controller.isShown)
        #expect(controller.displayTitle == "Docs")
        #expect(controller.hostLabel == "example.com")
        #expect(controller.isLoading)
        #expect(!controller.hasHost)
        #expect(hosts.isEmpty)

        scheduler.advance(by: .zero)
        #expect(controller.hasHost)
        #expect(hosts.count == 1)
        #expect(hosts[0].loadedURLs == ["https://example.com/docs"])
    }

    @Test("Refused URL is never loaded and shows refusal message")
    func refusedURLNeverLoads() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var created = 0
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                created += 1
                return FakeWebPanelHost()
            },
            scheduler: scheduler,
            deferHostCreation: false
        )

        #expect(!controller.open(url: "javascript:alert(1)"))
        #expect(created == 0)
        #expect(controller.statusMessage == WebPanelController.StatusWords.refused)
    }

    @Test("Local http URL sets Not Secure flag")
    func localHttpSetsNotSecure() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        let controller = WebPanelController(
            core: core,
            hostFactory: { FakeWebPanelHost() },
            scheduler: scheduler,
            deferHostCreation: false
        )

        #expect(controller.open(url: "http://localhost:3000/app"))
        #expect(controller.isNotSecure)
        #expect(controller.hostLabel == "localhost")
    }

    @Test("Navigation policy enforces panel, os (link only), refused, download, and MIME")
    func navigationPolicyDecisions() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var host: FakeWebPanelHost!
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                host = h
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        var externalURLs: [String] = []
        controller.onOpenExternalURL = { externalURLs.append($0) }

        #expect(controller.open(url: "https://example.com"))

        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "https://example.com/next", isMainFrame: true, navigationType: .linkActivated)
            ) == .allow
        )

        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "mailto:hi@example.com", isMainFrame: true, navigationType: .linkActivated)
            ) == .cancel
        )
        #expect(externalURLs == ["mailto:hi@example.com"])

        // mailto: on auto-redirect (.other) -> cancel without opening externally
        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "mailto:spam@example.com", isMainFrame: true, navigationType: .other)
            ) == .cancel
        )
        #expect(externalURLs == ["mailto:hi@example.com"])

        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "http://example.com/insecure", isMainFrame: true, navigationType: .linkActivated)
            ) == .cancel
        )
        #expect(controller.statusMessage == WebPanelController.StatusWords.refused)

        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "https://example.com/file.zip", isMainFrame: false, shouldPerformDownload: true,
                    navigationType: .linkActivated)
            ) == .cancel
        )
        #expect(controller.statusMessage == WebPanelController.StatusWords.download)

        #expect(
            controller.webHost(
                host,
                decideNavigation: WebPanelNavigationRequest(
                    url: "https://example.com/file.zip", isMainFrame: true, shouldPerformDownload: true,
                    navigationType: .linkActivated)
            ) == .cancel
        )
        #expect(controller.statusMessage == WebPanelController.StatusWords.download)

        #expect(
            controller.webHost(host, decideResponse: WebPanelResponseInfo(isMainFrame: true, canShowMIMEType: false))
                == .cancel
        )
        #expect(controller.statusMessage == WebPanelController.StatusWords.download)

        // New window (target="_blank") checks download and updates keepMs for valid panel URL
        controller.webHost(
            host,
            didRequestNewWindow: WebPanelNavigationRequest(
                url: "https://example.com/download.zip", shouldPerformDownload: true, navigationType: .linkActivated)
        )
        #expect(controller.statusMessage == WebPanelController.StatusWords.download)
        #expect(!host.loadedURLs.contains("https://example.com/download.zip"))

        core.state.withLock { $0.keepMs = 45_000 }
        controller.webHost(
            host,
            didRequestNewWindow: WebPanelNavigationRequest(
                url: "https://example.com/blank", navigationType: .linkActivated)
        )
        #expect(host.loadedURLs.last == "https://example.com/blank")
        controller.onHide()
        scheduler.advance(by: .seconds(44))
        #expect(controller.isKept)
        scheduler.advance(by: .seconds(1))
        #expect(!controller.isKept)
    }

    @Test("Load failure, refused commit, provisional KVO guard, and termination reset lifecycle")
    func errorRefusalFlightGuardAndTermination() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var host: FakeWebPanelHost!
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                host = h
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        #expect(controller.open(url: "https://example.com", initialTitle: "Initial"))

        // Provisional KVO URL/title update while navigation is in flight must be ignored for URL/visits.
        controller.webHost(
            host,
            didUpdateState: "Redirecting",
            url: "http://example.com/provisional",
            canGoBack: false,
            canGoForward: false,
            isLoading: true,
            estimatedProgress: 0.2
        )
        #expect(controller.currentURL == "https://example.com")
        #expect(controller.statusMessage == nil)
        #expect(core.state.withLock { $0.visits }.isEmpty)

        // Committed refused URL calls stopLoading and clears isLoading.
        controller.webHost(host, didCommit: "javascript:alert(1)", title: "Bad")
        #expect(host.stopCount == 1)
        #expect(!controller.isLoading)
        #expect(controller.statusMessage == WebPanelController.StatusWords.refused)

        controller.webHost(host, didFail: NSURLErrorDomain, code: NSURLErrorNotConnectedToInternet)
        #expect(controller.statusMessage == WebPanelController.StatusWords.offline)

        controller.webHost(host, didFail: NSURLErrorDomain, code: NSURLErrorTimedOut)
        #expect(controller.statusMessage == WebPanelController.StatusWords.failed)

        controller.webHostDidTerminate(host)
        #expect(!controller.isShown)
        #expect(!controller.isKept)
        #expect(!controller.hasHost)
        #expect(controller.statusMessage == WebPanelController.StatusWords.terminated)
    }

    @Test("Hide suspends and keeps for 120s, show resumes, timer expiry frees host")
    func hideKeepResumeAndFree() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        weak var weakHost: FakeWebPanelHost?
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                weakHost = h
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        var freedWhileHiddenCount = 0
        controller.onFreedWhileHidden = { freedWhileHiddenCount += 1 }

        #expect(controller.open(url: "https://example.com"))
        #expect(weakHost != nil)

        controller.onHide()
        #expect(controller.isKept)
        #expect(!controller.isShown)
        #expect(weakHost?.suspendCount == 1)

        scheduler.advance(by: .seconds(60))
        #expect(controller.onShow())
        #expect(controller.isShown)
        #expect(weakHost?.resumeCount == 1)

        scheduler.advance(by: .seconds(90))
        #expect(controller.isShown)
        #expect(weakHost != nil)

        controller.onHide()
        #expect(weakHost?.suspendCount == 2)
        scheduler.advance(by: .seconds(120))
        #expect(!controller.isKept)
        #expect(!controller.hasHost)
        #expect(weakHost == nil)
        #expect(freedWhileHiddenCount == 1)
    }

    @Test("Reopening same kept URL resumes media; opening different URL tears down prior host")
    func keptHostReuseAndTeardown() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var hosts: [FakeWebPanelHost] = []
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )

        #expect(controller.open(url: "https://example.com/one"))
        controller.onHide()
        #expect(controller.isKept)

        // Same URL -> resumes existing kept host without reloading or leaking.
        #expect(controller.open(url: "https://example.com/one"))
        #expect(hosts.count == 1)
        #expect(hosts[0].resumeCount == 1)
        #expect(hosts[0].teardownCount == 0)
        #expect(hosts[0].loadedURLs == ["https://example.com/one"])

        // Different URL -> tears down previous host so history does not leak.
        controller.onHide()
        #expect(controller.open(url: "https://example.com/two"))
        #expect(hosts.count == 2)
        #expect(hosts[0].teardownCount == 1)
        #expect(hosts[1].loadedURLs == ["https://example.com/two"])
    }

    @Test("keepMs == 0 and --web-keep-ms override free on hide")
    func zeroKeepMsAndOverride() {
        let core = FakeWebCore()
        core.state.withLock { $0.keepMs = 0 }
        let scheduler = ManualScheduler()
        var hosts: [FakeWebPanelHost] = []
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )

        #expect(controller.open(url: "https://example.com"))
        controller.onHide()
        #expect(!controller.isKept)
        #expect(!controller.hasHost)
        #expect(hosts[0].teardownCount == 1)

        // Override forces short keepMs regardless of core response.
        core.state.withLock { $0.keepMs = 120_000 }
        let overridden = WebPanelController(
            core: core,
            hostFactory: { FakeWebPanelHost() },
            scheduler: scheduler,
            keepOverrideMs: 50,
            deferHostCreation: false
        )
        #expect(overridden.open(url: "https://example.com"))
        overridden.onHide()
        #expect(overridden.isKept)
        scheduler.advance(by: .milliseconds(50))
        #expect(!overridden.isKept)
    }

    @Test("Visits record commit, titleOnly even matching initialTitle, pushState, and skip reload")
    func visitReportingAndTitleTracking() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var host: FakeWebPanelHost!
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                host = h
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        #expect(controller.open(url: "https://example.com/a", initialTitle: "Page A"))

        _ = controller.webHost(
            host,
            decideNavigation: WebPanelNavigationRequest(url: "https://example.com/a", isMainFrame: true)
        )
        // Commit has empty title initially; later KVO delivers "Page A" matching placeholder initialTitle.
        controller.webHost(host, didCommit: "https://example.com/a", title: "")
        controller.webHost(
            host,
            didUpdateState: "Page A",
            url: "https://example.com/a",
            canGoBack: false,
            canGoForward: false,
            isLoading: false,
            estimatedProgress: 1.0
        )

        // Same-document navigation (pushState)
        controller.webHost(
            host,
            didUpdateState: "Page B",
            url: "https://example.com/b",
            canGoBack: true,
            canGoForward: false,
            isLoading: false,
            estimatedProgress: 1.0
        )

        // Reload must NOT record a new visit
        _ = controller.webHost(
            host,
            decideNavigation: WebPanelNavigationRequest(
                url: "https://example.com/b", isMainFrame: true, navigationType: .reload)
        )
        controller.webHost(host, didCommit: "https://example.com/b", title: "Page B")

        let visits = core.state.withLock { $0.visits }
        #expect(visits.count == 3)
        #expect(visits[0].url == "https://example.com/a")
        #expect(visits[0].title == "")
        #expect(visits[0].flags == [])
        #expect(visits[1].url == "https://example.com/a")
        #expect(visits[1].title == "Page A")
        #expect(visits[1].flags == .titleOnly)
        #expect(visits[2].url == "https://example.com/b")
        #expect(visits[2].flags == [])
    }

    @Test("Actions dispatch back, forward, reload, copy URL, save quicklink, and open in browser")
    func webPanelActionsDispatch() {
        let core = FakeWebCore()
        let scheduler = ManualScheduler()
        var host: FakeWebPanelHost!
        let controller = WebPanelController(
            core: core,
            hostFactory: {
                let h = FakeWebPanelHost()
                host = h
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        var copied: [String] = []
        var openedExternal: [String] = []
        var savedQuicklinks: [(String, String)] = []
        controller.onCopyURL = { copied.append($0) }
        controller.onOpenExternalURL = { openedExternal.append($0) }
        controller.onSaveAsQuicklink = { savedQuicklinks.append(($0, $1)) }

        #expect(controller.open(url: "https://example.com/page", initialTitle: "My Page"))
        controller.webHost(
            host,
            didCommit: "https://example.com/page",
            title: "My Page"
        )
        controller.webHost(
            host,
            didUpdateState: "My Page",
            url: "https://example.com/page",
            canGoBack: true,
            canGoForward: true,
            isLoading: false,
            estimatedProgress: 1.0
        )

        controller.performAction(.webBack)
        controller.performAction(.webForward)
        controller.performAction(.webReload)
        controller.performAction(.copyUrl)
        controller.performAction(.saveAsQuicklink)
        #expect(host.goBackCount == 1)
        #expect(host.goForwardCount == 1)
        #expect(host.reloadCount == 1)
        #expect(copied == ["https://example.com/page"])
        #expect(savedQuicklinks.count == 1)
        #expect(savedQuicklinks[0].0 == "My Page")
        #expect(savedQuicklinks[0].1 == "https://example.com/page")

        controller.performAction(.openInBrowser)
        #expect(openedExternal == ["https://example.com/page"])
        controller.close()
        #expect(!controller.isShown)
        #expect(!controller.hasHost)
    }

    @Test("Launcher routes deferred firstResponder, plugin FollowUp, ⌘K shortcuts/refresh, and keep expiry reset")
    func launcherWebPanelIntegration() {
        let core = FakeCore()
        let performer = FakePerformer()
        let runner = FakeRunner()
        let paster = FakePaster()
        let pasteboard = FakePasteboard()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: NotificationCenter())
        )
        let executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        controller.executor = executor
        controller.core = core

        let webCore = FakeWebCore()
        webCore.state.withLock {
            $0.actions = [
                RowAction(
                    kind: .openInBrowser, pick: .primary, shortcut: Shortcut(.enter, hasPrimary: true),
                    title: "Open in Browser", footer: "Open in Browser"),
                RowAction(
                    kind: .webReload, pick: .primary, shortcut: Shortcut(.letter("R"), hasPrimary: true),
                    title: "Reload", footer: ""),
            ]
        }
        var hosts: [FakeWebPanelHost] = []
        let webPanel = WebPanelController(
            core: webCore,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: true
        )
        var openedExternal: [String] = []
        webPanel.onOpenExternalURL = { openedExternal.append($0) }
        controller.webPanel = webPanel
        executor.onOpenWebPanel = { [weak controller] url, title, _ in
            controller?.openWebPanel(url: url, initialTitle: title)
        }

        let plugin = InstalledPlugin(state: .ready, id: "acme/docs", name: "Docs", keyword: "docs", description: "Docs")
        controller.updatePlugins([plugin])
        controller.show()
        controller.enterPluginScope("acme/docs")
        controller.performPluginAction(.openWebPanel("https://example.com/plugin"), from: "acme/docs")
        #expect(controller.isShown)
        #expect(controller.isShowingWebPanel)
        #expect(hosts.isEmpty)

        // Deferred host creation attaches hostView and makes it firstResponder.
        scheduler.advance(by: .zero)
        #expect(hosts.count == 1)
        #expect(controller.panel.firstResponder === hosts[0].view)

        // Open ⌘K over web panel: web state updates refresh actionList, and ⌘R / ⌘↵ route to web panel.
        controller.openActions()
        #expect(controller.actionsAreOpen)
        webCore.state.withLock {
            $0.actions.append(
                RowAction(
                    kind: .webBack, pick: .primary, shortcut: Shortcut(.bracketLeft, hasPrimary: true), title: "Back",
                    footer: "")
            )
        }
        webPanel.webHost(
            hosts[0],
            didCommit: "https://example.com/plugin",
            title: "Plugin Docs"
        )
        webPanel.webHost(
            hosts[0],
            didUpdateState: "Plugin Docs",
            url: "https://example.com/plugin",
            canGoBack: true,
            canGoForward: false,
            isLoading: false,
            estimatedProgress: 1.0
        )
        #expect(controller.content.actionList.table.numberOfRows == 3)

        #expect(controller.runRowShortcut(Shortcut(.letter("R"), hasPrimary: true)))
        #expect(!controller.actionsAreOpen)
        #expect(hosts[0].reloadCount == 1)

        controller.openActions()
        controller.run(.alternate)
        #expect(!controller.actionsAreOpen)
        #expect(openedExternal == ["https://example.com/plugin"])
        #expect(!controller.isShown)

        // Reopen into webHistory scope, hide -> keeps panel, 120s expiry while hidden resets scope to root.
        controller.enter(.webHistory)
        controller.content.field.stringValue = "swift"
        controller.openWebPanel(url: "https://example.com/keep")
        scheduler.advance(by: .zero)
        controller.hide(.command)
        #expect(webPanel.isKept)
        scheduler.advance(by: .seconds(120))
        #expect(!webPanel.isKept)
        #expect(controller.session.scope == .root)
        #expect(controller.content.field.stringValue.isEmpty)
    }

    @Test("Container view layout recomputes progress bar width and CLI switches parse")
    func containerLayoutAndCliSwitches() {
        let container = WebPanelContainerView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
        container.updateProgress(isLoading: true, fraction: 0.5)
        container.layout()
        #expect(container.progressWidth == 100)

        container.frame = NSRect(x: 0, y: 0, width: 600, height: 100)
        container.layout()
        #expect(container.progressWidth == 300)

        let paths = DataPaths.resolve(arguments: [
            "flash", "--timing-file", "/tmp/t.log", "--web-keep-ms", "250", "--url-opener", "record",
        ])
        #expect(paths.switches.webKeepMs == 250)
        #expect(paths.switches.recordsUrlOpens)

        let inner = FakePerformer()
        let probe = TimingProbe(sink: { _ in })
        let rec = RecordingPerformer(inner: inner, probe: probe, recordAllUrlOpens: true)
        #expect(rec.open(URL(string: "mailto:hi@example.com")!))
        #expect(inner.urls.isEmpty)
    }

    @Test("Clear Website Data frees live web panel before removing data store")
    func clearWebsiteDataFreesPanelFirst() async {
        let events = Mutex<[String]>([])
        let model = WebSettingsModel(
            core: FakeCore(),
            freeWebPanel: { events.withLock { $0.append("free") } },
            removeWebsiteData: { events.withLock { $0.append("remove") } }
        )
        model.confirmClearWebsiteData()
        for _ in 0..<50 where model.websiteDataStatusText == nil {
            await Task.yield()
        }
        #expect(events.withLock { $0 } == ["free", "remove"])
        #expect(model.websiteDataStatusText == "Website data cleared.")
    }

    @Test(
        "Refused open frees kept host, surfaces refusal in launcher, and hide after termination restores search field")
    func refusedOpenAndTerminationRestoreSearchField() {
        let core = FakeCore()
        let performer = FakePerformer()
        let runner = FakeRunner()
        let paster = FakePaster()
        let pasteboard = FakePasteboard()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: NotificationCenter())
        )
        let executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        controller.executor = executor
        controller.core = core

        let webCore = FakeWebCore()
        var hosts: [FakeWebPanelHost] = []
        let webPanel = WebPanelController(
            core: webCore,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        controller.webPanel = webPanel

        // Kept page must be torn down when a subsequent open is refused, and refusal must appear.
        controller.openWebPanel(url: "https://example.com/kept", initialTitle: "Kept Page")
        #expect(hosts.count == 1)
        controller.hide(.command)
        #expect(webPanel.isKept)

        controller.openWebPanel(url: "javascript:alert(1)", initialTitle: "Bad URL")
        #expect(hosts[0].teardownCount == 1)
        #expect(!webPanel.isKept)
        #expect(!webPanel.isShown)
        #expect(controller.isShown)
        #expect(controller.content.showsWebPanel)
        #expect(controller.content.message.stringValue == WebPanelController.StatusWords.refused)
        #expect(!controller.content.message.isHidden)

        // Hiding after refused or terminated page must restore content.field for the next show.
        controller.hide(.command)
        #expect(!controller.content.showsWebPanel)
        #expect(!controller.content.field.isHidden)

        controller.openWebPanel(url: "https://example.com/live", initialTitle: "Live Page")
        #expect(hosts.count == 2)
        webPanel.webHostDidTerminate(hosts[1])
        #expect(!webPanel.isShown)
        #expect(controller.content.showsWebPanel)
        #expect(controller.content.message.stringValue == WebPanelController.StatusWords.terminated)

        controller.hide(.command)
        #expect(!controller.content.showsWebPanel)
        #expect(!controller.content.field.isHidden)
        #expect(webPanel.statusMessage == nil)
        #expect(webPanel.currentURL.isEmpty)

        controller.show()
        #expect(!controller.content.showsWebPanel)
        #expect(!controller.content.field.isHidden)
    }

    @Test("Kept panel restores in expanded mode, non-root scope, and non-empty query; transitions free kept host")
    func keptRestoreModesAndTransitionDismissal() {
        let core = FakeCore()
        let performer = FakePerformer()
        let runner = FakeRunner()
        let paster = FakePaster()
        let pasteboard = FakePasteboard()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: NotificationCenter())
        )
        let webCore = FakeWebCore()
        var hosts: [FakeWebPanelHost] = []
        let webPanel = WebPanelController(
            core: webCore,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: false
        )
        controller.core = core
        controller.executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: pasteboard, log: log)
        controller.webPanel = webPanel

        // Non-root scope (`expanded == true`) + hide -> show restores kept web panel.
        controller.enter(.webHistory)
        controller.openWebPanel(url: "https://example.com/scoped")
        controller.hide(.command)
        #expect(webPanel.isKept)
        controller.show()
        #expect(webPanel.isShown)
        #expect(hosts[0].resumeCount == 1)

        // Expanded mode + non-empty root query -> show restores kept web panel.
        session.isExpanded = true
        controller.closeWebPanel()
        controller.leaveScope()
        controller.content.field.stringValue = "hello"
        session.textChanged("hello")
        controller.openWebPanel(url: "https://example.com/expanded")
        controller.hide(.command)
        #expect(webPanel.isKept)
        controller.show()
        #expect(webPanel.isShown)
        #expect(hosts[1].resumeCount == 1)

        // Scope transition & flash:// link free kept web panel and keep timer expiry cannot wipe new scope.
        controller.hide(.command)
        #expect(webPanel.isKept)
        controller.enter(.clipboard)
        #expect(!webPanel.isKept)
        #expect(hosts[1].teardownCount == 1)
        scheduler.advance(by: .seconds(120))
        #expect(session.scope == .clipboard)

        controller.openWebPanel(url: "https://example.com/linked")
        controller.hide(.command)
        #expect(webPanel.isKept)
        controller.openSearchLink(scope: .files, text: "notes")
        #expect(!webPanel.isKept)
        #expect(session.scope == .files)
        #expect(controller.content.field.stringValue == "notes")
        #expect(!controller.content.showsWebPanel)
    }

    @Test(
        "Refusal allows ⌘↵, blocks hidden list commands, keys follow actions list, and early hide frees deferred host")
    func refusalCommandsDynamicKeysAndEarlyHide() throws {
        let core = FakeCore()
        core.state.withLock {
            $0.itemKeys = ["commands:flash.settings"]
            $0.rowActions["commands:flash.settings"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Open", footer: "Open"),
                RowAction(
                    kind: .activate, pick: .alternate, shortcut: Shortcut(.enter, hasPrimary: true), title: "Alt",
                    footer: "Alt"),
                RowAction(kind: .openWith, pick: .primary, shortcut: nil, title: "Hidden Tertiary", isTertiary: true),
            ]
        }
        let performer = FakePerformer()
        let scheduler = ManualScheduler()
        let log = RecordingLogSink()
        let session = SearchSession(core: core, performer: performer, scheduler: scheduler, log: log)
        session.isExpanded = true
        let controller = LauncherController(
            session: session,
            dependencies: LauncherDependencies(
                presenter: FakePresenter(), decorations: nil, announcer: RecordingAnnouncer(),
                probe: TimingProbe(file: nil), log: log, scheduler: scheduler, notificationCenter: NotificationCenter())
        )
        let webCore = FakeWebCore()
        var hosts: [FakeWebPanelHost] = []
        let webPanel = WebPanelController(
            core: webCore,
            hostFactory: {
                let h = FakeWebPanelHost()
                hosts.append(h)
                return h
            },
            scheduler: scheduler,
            deferHostCreation: true
        )
        var openedExternal: [String] = []
        webPanel.onOpenExternalURL = { openedExternal.append($0) }
        controller.core = core
        controller.webPanel = webPanel
        controller.show()

        // Bug #6: hide while deferHostCreation is pending -> frees cleanly without entering .kept.
        controller.openWebPanel(url: "https://example.com/early")
        #expect(hosts.isEmpty)
        controller.hide(.command)
        #expect(!webPanel.isKept)
        #expect(!webPanel.isShown)

        // Bug #4: handleWebPanelKeyEvent matches webPanel.actions(), ignores omitted Reload.
        controller.openWebPanel(url: "https://example.com/live")
        scheduler.advance(by: .zero)
        let cmdR = try #require(
            NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0, windowNumber: 0,
                context: nil, characters: "r", charactersIgnoringModifiers: "r", isARepeat: false,
                keyCode: UInt16(kVK_ANSI_R)))
        #expect(!controller.handleWebPanelKeyEvent(cmdR))
        #expect(hosts[0].reloadCount == 0)
        webPanel.webHost(hosts[0], didCommit: "https://example.com/live", title: "Live")
        webPanel.webHost(
            hosts[0], didUpdateState: "Live", url: "https://example.com/live",
            canGoBack: false, canGoForward: false, isLoading: false, estimatedProgress: 1.0)
        webCore.state.withLock {
            $0.actions = [
                RowAction(
                    kind: .webReload, pick: .primary, shortcut: Shortcut(.letter("R"), hasPrimary: true),
                    title: "Reload", footer: "")
            ]
        }
        #expect(controller.handleWebPanelKeyEvent(cmdR))
        #expect(hosts[0].reloadCount == 1)

        // Bug #3: refused screen blocks hidden list commands & opens refused URL via ⌘↵.
        controller.closeWebPanel()
        controller.openWebPanel(url: "ftp://files.example/pub", initialTitle: "FTP")
        #expect(controller.isPresentingWebPanel)
        let activationsBefore = core.state.withLock { $0.activations.count }
        controller.run(.openRow(1))
        controller.openActions()
        controller.runTertiaryAction()
        #expect(!controller.actionsAreOpen)
        #expect(core.state.withLock { $0.activations.count } == activationsBefore)
        #expect(openedExternal.isEmpty)

        controller.run(.alternate)
        #expect(openedExternal == ["ftp://files.example/pub"])
        #expect(!controller.isShown)
    }

    @Test func quicklinkCommandEnterFollowsRowActionsAlternate() {
        let fixture = ControllerFixture()
        let executor = ExecutorFixture()
        fixture.controller.executor = executor.executor
        fixture.controller.show()
        fixture.controller.content.field.stringValue = "docs"
        fixture.textChanged()

        let altAction = RowAction(
            kind: .activate, pick: .alternate,
            shortcut: Shortcut(.enter, hasPrimary: true),
            title: "Open in Flash", footer: "Open in Flash")
        let panelQuicklink = [
            RowAction(
                kind: .activate, pick: .primary,
                shortcut: Shortcut(.enter),
                title: "Open in Browser", footer: "Open in Browser"),
            altAction,
        ]
        fixture.core.state.withLock {
            $0.itemKeys = ["quicklinks:1"]
            $0.rowActions = ["quicklinks:1": panelQuicklink]
        }
        fixture.session.deliver(
            FakeBlock(
                queryNo: 1,
                rows: [ResultRow(title: "Docs", iconKey: "quicklink", kind: ResultRow.quicklinkKind)]))
        fixture.controller.panel.perform(.alternate)
        #expect(fixture.core.state.withLock { $0.picks } == [.alternate])

        fixture.controller.show()
        fixture.controller.content.field.stringValue = "docs"
        fixture.textChanged()
        fixture.core.state.withLock {
            $0.picks.removeAll()
            $0.rowActions = ["quicklinks:1": Scripted.quicklinkSearch]
        }
        fixture.session.deliver(
            FakeBlock(
                queryNo: 2,
                rows: [ResultRow(title: "Docs", iconKey: "quicklink", kind: ResultRow.quicklinkKind)]))
        #expect(fixture.controller.isShown)
        #expect(fixture.session.rowCount == 1)
        let actionCallsBefore = fixture.core.state.withLock { $0.rowActionCalls }
        fixture.controller.panel.perform(.alternate)
        #expect(fixture.core.state.withLock { $0.rowActionCalls } > actionCallsBefore)
        #expect(fixture.core.state.withLock { $0.picks.isEmpty })
        #expect(fixture.controller.isShown)
    }
}
