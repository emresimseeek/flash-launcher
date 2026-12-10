import AppKit
import FlashCore
import Foundation

/// Minimal core interface needed by `WebPanelController`, enabling isolated logic tests.
public protocol WebPanelCoreClient: Sendable {
    func webCheck(_ url: String) throws(FlashError) -> WebCheck
    func webActions(state: WebState) throws(FlashError) -> [RowAction]
    func webVisit(url: String, title: String, flags: WebVisitFlags) throws(FlashError)
}

extension Core: WebPanelCoreClient {}

/// Controls the lifecycle, navigation policy, keep-alive timer, visit reporting, and actions of
/// Flash's in-app web panel.
@MainActor
public final class WebPanelController {
    public enum StatusWords {
        public static let refused = "Flash opens only web pages here. ⌘↵ opens it in your browser."
        public static let download = "Flash does not download files. ⌘↵ opens it in your browser."
        public static let failed = "This page could not be opened."
        public static let offline = "You're offline."
        public static let terminated = "This page stopped working."
    }

    private enum Lifecycle {
        case idle
        case shown
        case kept
    }

    private let core: any WebPanelCoreClient
    private let hostFactory: @MainActor () -> any WebPanelHost
    private let scheduler: any Scheduler
    private let keepOverrideMs: UInt32?
    private let deferHostCreation: Bool

    public var onOpenExternalURL: (@MainActor (String) -> Void)?
    public var onCopyURL: (@MainActor (String) -> Void)?
    public var onSaveAsQuicklink: (@MainActor (_ title: String, _ url: String) -> Void)?
    public var onStateChanged: (@MainActor () -> Void)?
    public var onFreedWhileHidden: (@MainActor () -> Void)?
    public var onTiming: (@MainActor (String) -> Void)?

    private var lifecycle: Lifecycle = .idle
    private var host: (any WebPanelHost)?
    private var keepWork: (any ScheduledWork)?
    private var deferredLoadWork: (any ScheduledWork)?
    private var currentKeepMs: UInt32 = 0
    private var lastNavigationType: WebPanelNavigationType = .other
    private var isNavigationInFlight = false
    private var lastRecordedTitle: String = ""

    public private(set) var currentURL: String = ""
    public private(set) var displayTitle: String = ""
    public private(set) var hostLabel: String = ""
    public private(set) var isNotSecure: Bool = false
    public private(set) var canGoBack: Bool = false
    public private(set) var canGoForward: Bool = false
    public private(set) var isLoading: Bool = false
    public private(set) var estimatedProgress: Double = 0
    public private(set) var pageZoom: CGFloat = SurfaceCraftMetrics.webDefaultZoom
    public private(set) var statusMessage: String?

    public var isShown: Bool { lifecycle == .shown }
    public var isKept: Bool { lifecycle == .kept }
    public var hasPresentation: Bool {
        isShown || statusMessage == StatusWords.terminated || statusMessage == StatusWords.refused
    }
    public var hasHost: Bool { host != nil }
    public var hostView: NSView? { host?.view }

    public var webState: WebState {
        var state: WebState = []
        if canGoBack { state.insert(.canGoBack) }
        if canGoForward { state.insert(.canGoForward) }
        if isLoading { state.insert(.loading) }
        return state
    }

    public init(
        core: any WebPanelCoreClient,
        hostFactory: @escaping @MainActor () -> any WebPanelHost = { WebKitHost() },
        scheduler: any Scheduler = MainScheduler(),
        keepOverrideMs: UInt32? = nil,
        deferHostCreation: Bool = true
    ) {
        self.core = core
        self.hostFactory = hostFactory
        self.scheduler = scheduler
        self.keepOverrideMs = keepOverrideMs
        self.deferHostCreation = deferHostCreation
    }

    /// Opens `url` in the web panel. Re-checks `url` through `core.webCheck(_:)` before loading.
    /// Draws the panel frame immediately (title + host + loading state) and starts the web view on
    /// the next turn when `deferHostCreation` is true.
    @discardableResult
    public func open(url: String, initialTitle: String = "") -> Bool {
        guard let checked = try? core.webCheck(url), checked.target == .panel else {
            free()
            currentURL = url
            displayTitle = initialTitle
            statusMessage = StatusWords.refused
            onStateChanged?()
            return false
        }
        if lifecycle == .kept, let existing = self.host, url == currentURL {
            cancelTimers()
            lifecycle = .shown
            currentKeepMs = keepOverrideMs ?? checked.keepMs
            statusMessage = nil
            existing.resumeMedia()
            reportMediaState()
            onStateChanged?()
            return true
        }
        cancelTimers()
        if let existing = self.host {
            existing.teardown()
            self.host = nil
        }
        lifecycle = .shown
        currentURL = url
        displayTitle = initialTitle.isEmpty ? checked.host : initialTitle
        lastRecordedTitle = ""
        hostLabel = checked.host
        isNotSecure = checked.flags.contains(.notSecure)
        currentKeepMs = keepOverrideMs ?? checked.keepMs
        canGoBack = false
        canGoForward = false
        isLoading = true
        estimatedProgress = 0
        statusMessage = nil
        isNavigationInFlight = true
        lastNavigationType = .other
        onStateChanged?()

        let startLoad: @MainActor () -> Void = { [weak self] in
            guard let self, self.lifecycle == .shown else { return }
            let created = self.hostFactory()
            created.delegate = self
            self.host = created
            created.load(url: url)
            self.onStateChanged?()
        }

        if deferHostCreation {
            deferredLoadWork = scheduler.schedule(after: .zero, startLoad)
        } else {
            startLoad()
        }
        return true
    }

    /// Called when the launcher window hides. Pauses and suspends media, detaches the web view,
    /// and starts the keep-alive timer (or frees immediately if `keepMs == 0`).
    public func onHide() {
        guard lifecycle == .shown else { return }
        deferredLoadWork?.cancel()
        deferredLoadWork = nil
        guard let host else {
            free()
            return
        }
        host.suspendMediaAndDetach()
        reportMediaState()

        if currentKeepMs == 0 {
            free()
            return
        }
        lifecycle = .kept
        onTiming?("web=kept")
        let delay = Duration.milliseconds(Int64(currentKeepMs))
        keepWork?.cancel()
        keepWork = scheduler.schedule(after: delay) { [weak self] in
            guard let self else { return }
            let wasKept = self.lifecycle == .kept
            self.free()
            if wasKept {
                self.onFreedWhileHidden?()
            }
        }
        onStateChanged?()
    }

    /// Called when the launcher window shows again. Restores a kept web panel if still within the
    /// keep interval and resumes media playback. Returns `true` if a kept panel was restored.
    @discardableResult
    public func onShow() -> Bool {
        guard lifecycle == .kept, let host else { return false }
        keepWork?.cancel()
        keepWork = nil
        lifecycle = .shown
        host.resumeMedia()
        reportMediaState()
        onStateChanged?()
        return true
    }

    /// Closes the web panel immediately (e.g. Esc back to list) and frees all WebKit references.
    public func close() {
        free()
    }

    /// Frees the web view, cancels timers, and clears all panel state.
    public func free() {
        let hadPanel = lifecycle != .idle || host != nil
        cancelTimers()
        host?.teardown()
        host = nil
        lifecycle = .idle
        lastNavigationType = .other
        currentURL = ""
        displayTitle = ""
        lastRecordedTitle = ""
        hostLabel = ""
        isNotSecure = false
        canGoBack = false
        canGoForward = false
        isLoading = false
        estimatedProgress = 0
        pageZoom = SurfaceCraftMetrics.webDefaultZoom
        statusMessage = nil
        isNavigationInFlight = false
        if hadPanel {
            onTiming?("web=freed")
            onStateChanged?()
        }
    }

    /// Returns the core's action list for the current page state.
    public func actions() -> [RowAction] {
        (try? core.webActions(state: webState)) ?? []
    }

    /// Executes one of the panel's ⌘K / shortcut actions.
    public func performAction(_ kind: RowActionKind) {
        switch kind {
        case .webBack:
            if canGoBack { host?.goBack() }
        case .webForward:
            if canGoForward { host?.goForward() }
        case .webReload:
            if isLoading {
                host?.stopLoading()
            } else {
                lastNavigationType = .reload
                isNavigationInFlight = true
                host?.reload()
            }
        case .openInBrowser:
            if !currentURL.isEmpty {
                onOpenExternalURL?(currentURL)
            }
        case .copyUrl:
            if isShown, !currentURL.isEmpty {
                onCopyURL?(currentURL)
            }
        case .saveAsQuicklink:
            if isShown, !currentURL.isEmpty {
                onSaveAsQuicklink?(displayTitle, currentURL)
            }
        default:
            break
        }
    }

    /// Normalizes a typed URL or search query and loads it directly inside the active web panel.
    @discardableResult
    public func navigate(input: String) -> Bool {
        let normalized = Self.normalizeAddressInput(input)
        guard !normalized.isEmpty else { return false }
        guard let checked = try? core.webCheck(normalized), checked.target == .panel else {
            statusMessage = StatusWords.refused
            onStateChanged?()
            return false
        }
        guard lifecycle == .shown, let host else {
            return open(url: normalized)
        }
        statusMessage = nil
        currentURL = normalized
        hostLabel = checked.host
        isNotSecure = checked.flags.contains(.notSecure)
        currentKeepMs = keepOverrideMs ?? checked.keepMs
        lastNavigationType = .other
        isNavigationInFlight = true
        isLoading = true
        estimatedProgress = 0
        host.load(url: normalized)
        onStateChanged?()
        return true
    }

    /// Converts raw user input from the ⌘L address bar into an HTTPS URL or Google search URL.
    public static func normalizeAddressInput(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "" }
        let lower = trimmed.lowercased()
        if lower.hasPrefix("https://") || lower.hasPrefix("http://") {
            return trimmed
        }
        if lower.hasPrefix("localhost") || lower.hasPrefix("127.0.0.1") {
            return "http://\(trimmed)"
        }
        let hasWhitespace = trimmed.rangeOfCharacter(from: .whitespacesAndNewlines) != nil
        if !hasWhitespace, trimmed.contains("."), !trimmed.hasPrefix("."), !trimmed.hasSuffix(".") {
            return "https://\(trimmed)"
        }
        let encoded = trimmed.addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed) ?? trimmed
        return "https://www.google.com/search?q=\(encoded)"
    }

    /// Increases web page zoom by one step.
    public func zoomIn() {
        applyZoom(pageZoom + SurfaceCraftMetrics.webZoomStep)
    }

    /// Decreases web page zoom by one step.
    public func zoomOut() {
        applyZoom(pageZoom - SurfaceCraftMetrics.webZoomStep)
    }

    /// Resets web page zoom back to 100%.
    public func zoomReset() {
        applyZoom(SurfaceCraftMetrics.webDefaultZoom)
    }

    private func applyZoom(_ next: CGFloat) {
        let clamped = min(max(next, SurfaceCraftMetrics.webMinZoom), SurfaceCraftMetrics.webMaxZoom)
        let rounded =
            (clamped * SurfaceCraftMetrics.webZoomPercentScale).rounded()
            / SurfaceCraftMetrics.webZoomPercentScale
        guard abs(rounded - pageZoom) >= SurfaceCraftMetrics.webZoomEpsilon else { return }
        pageZoom = rounded
        host?.setPageZoom(rounded)
        onStateChanged?()
    }

    private func cancelTimers() {
        keepWork?.cancel()
        keepWork = nil
        deferredLoadWork?.cancel()
        deferredLoadWork = nil
    }

    private func reportMediaState() {
        guard let onTiming else { return }
        host?.requestMediaState { state in
            onTiming("web_media=\(state.rawValue)")
        }
    }
}

extension WebPanelController: WebPanelHostDelegate {
    public func webHost(_ host: any WebPanelHost, decideNavigation request: WebPanelNavigationRequest)
        -> WebPanelNavigationDecision
    {
        if request.shouldPerformDownload {
            statusMessage = StatusWords.download
            onStateChanged?()
            return .cancel
        }
        if !request.isMainFrame {
            return .allow
        }
        guard let checked = try? core.webCheck(request.url) else {
            statusMessage = StatusWords.refused
            onStateChanged?()
            return .cancel
        }
        switch checked.target {
        case .panel:
            statusMessage = nil
            lastNavigationType = request.navigationType
            isNavigationInFlight = true
            currentKeepMs = keepOverrideMs ?? checked.keepMs
            return .allow
        case .os:
            if request.navigationType == .linkActivated {
                onOpenExternalURL?(request.url)
            }
            return .cancel
        case .refused:
            statusMessage = StatusWords.refused
            onStateChanged?()
            return .cancel
        }
    }

    public func webHost(_ host: any WebPanelHost, decideResponse response: WebPanelResponseInfo)
        -> WebPanelNavigationDecision
    {
        if response.isMainFrame && !response.canShowMIMEType {
            statusMessage = StatusWords.download
            onStateChanged?()
            return .cancel
        }
        return .allow
    }

    public func webHost(_ host: any WebPanelHost, didRequestNewWindow request: WebPanelNavigationRequest) {
        if request.shouldPerformDownload {
            statusMessage = StatusWords.download
            onStateChanged?()
            return
        }
        guard let checked = try? core.webCheck(request.url) else {
            statusMessage = StatusWords.refused
            onStateChanged?()
            return
        }
        if checked.target == .panel {
            statusMessage = nil
            lastNavigationType = .other
            isNavigationInFlight = true
            currentKeepMs = keepOverrideMs ?? checked.keepMs
            host.load(url: request.url)
        } else if checked.target == .os && request.navigationType == .linkActivated {
            onOpenExternalURL?(request.url)
        } else {
            statusMessage = StatusWords.refused
            onStateChanged?()
        }
    }

    public func webHost(_ host: any WebPanelHost, didCommit url: String, title: String) {
        isNavigationInFlight = false
        guard let checked = try? core.webCheck(url), checked.target == .panel else {
            host.stopLoading()
            isLoading = false
            statusMessage = StatusWords.refused
            onStateChanged?()
            return
        }
        currentURL = url
        hostLabel = checked.host
        isNotSecure = checked.flags.contains(.notSecure)
        if !title.isEmpty {
            displayTitle = title
        }
        if lastNavigationType != .reload {
            lastRecordedTitle = title
            try? core.webVisit(url: url, title: title, flags: [])
        } else if !title.isEmpty {
            lastRecordedTitle = title
        }
        lastNavigationType = .other
        onStateChanged?()
    }

    public func webHost(_ host: any WebPanelHost, didFail domain: String, code: Int) {
        isNavigationInFlight = false
        isLoading = false
        // Ignore user-cancelled navigations and WebKit frame-load-interrupted (policy cancel).
        if (domain == NSURLErrorDomain && code == NSURLErrorCancelled)
            || (domain == "WebKitErrorDomain" && code == 102)
        {
            onStateChanged?()
            return
        }
        if domain == NSURLErrorDomain && code == NSURLErrorNotConnectedToInternet {
            statusMessage = StatusWords.offline
        } else {
            statusMessage = StatusWords.failed
        }
        onStateChanged?()
    }

    public func webHostDidTerminate(_ host: any WebPanelHost) {
        cancelTimers()
        host.teardown()
        self.host = nil
        lifecycle = .idle
        lastRecordedTitle = ""
        isLoading = false
        isNavigationInFlight = false
        statusMessage = StatusWords.terminated
        onTiming?("web=freed")
        onStateChanged?()
    }

    public func webHost(
        _ host: any WebPanelHost,
        didUpdateState title: String,
        url: String,
        canGoBack: Bool,
        canGoForward: Bool,
        isLoading: Bool,
        estimatedProgress: Double
    ) {
        let previousURL = currentURL
        self.canGoBack = canGoBack
        self.canGoForward = canGoForward
        self.isLoading = isLoading
        self.estimatedProgress = estimatedProgress

        if !isNavigationInFlight, !url.isEmpty, url != previousURL {
            if let checked = try? core.webCheck(url), checked.target == .panel {
                currentURL = url
                hostLabel = checked.host
                isNotSecure = checked.flags.contains(.notSecure)
                lastRecordedTitle = title
                // Same-document navigation (e.g. history.pushState) records a new visit.
                try? core.webVisit(url: url, title: title, flags: [])
            } else {
                host.stopLoading()
                self.isLoading = false
                statusMessage = StatusWords.refused
            }
        }
        if !title.isEmpty {
            displayTitle = title
            if !isNavigationInFlight, !currentURL.isEmpty, title != lastRecordedTitle {
                lastRecordedTitle = title
                try? core.webVisit(url: currentURL, title: title, flags: [.titleOnly])
            }
        }
        onStateChanged?()
    }
}
