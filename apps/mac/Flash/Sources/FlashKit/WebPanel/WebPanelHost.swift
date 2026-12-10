import AppKit
import Foundation
import WebKit

/// Navigation action category relevant to web panel policy and visit recording.
public enum WebPanelNavigationType: Sendable, Equatable {
    case linkActivated
    case reload
    case other
}

/// Main-frame or new-window navigation request presented by a `WebPanelHost`.
public struct WebPanelNavigationRequest: Sendable, Equatable {
    public let url: String
    public let isMainFrame: Bool
    public let isNewWindow: Bool
    public let shouldPerformDownload: Bool
    public let navigationType: WebPanelNavigationType

    public init(
        url: String,
        isMainFrame: Bool = true,
        isNewWindow: Bool = false,
        shouldPerformDownload: Bool = false,
        navigationType: WebPanelNavigationType = .other
    ) {
        self.url = url
        self.isMainFrame = isMainFrame
        self.isNewWindow = isNewWindow
        self.shouldPerformDownload = shouldPerformDownload
        self.navigationType = navigationType
    }
}

/// Navigation response metadata presented by a `WebPanelHost`.
public struct WebPanelResponseInfo: Sendable, Equatable {
    public let isMainFrame: Bool
    public let canShowMIMEType: Bool

    public init(isMainFrame: Bool = true, canShowMIMEType: Bool = true) {
        self.isMainFrame = isMainFrame
        self.canShowMIMEType = canShowMIMEType
    }
}

/// Media playback state reported by the web view (used for timing telemetry).
public enum WebPanelMediaState: String, Sendable, Equatable {
    case none
    case playing
    case paused
    case suspended
}

/// Policy decision returned by `WebPanelHostDelegate`.
public enum WebPanelNavigationDecision: Sendable, Equatable {
    case allow
    case cancel
}

/// Delegate callbacks delivered by a `WebPanelHost` on the main actor.
@MainActor
public protocol WebPanelHostDelegate: AnyObject {
    func webHost(_ host: any WebPanelHost, decideNavigation request: WebPanelNavigationRequest)
        -> WebPanelNavigationDecision
    func webHost(_ host: any WebPanelHost, decideResponse response: WebPanelResponseInfo) -> WebPanelNavigationDecision
    func webHost(_ host: any WebPanelHost, didRequestNewWindow request: WebPanelNavigationRequest)
    func webHost(_ host: any WebPanelHost, didCommit url: String, title: String)
    func webHost(_ host: any WebPanelHost, didFail domain: String, code: Int)
    func webHostDidTerminate(_ host: any WebPanelHost)
    func webHost(
        _ host: any WebPanelHost,
        didUpdateState title: String,
        url: String,
        canGoBack: Bool,
        canGoForward: Bool,
        isLoading: Bool,
        estimatedProgress: Double
    )
}

/// Abstraction over `WKWebView` so logic tests can drive every policy and lifecycle path without
/// creating a real browser engine or putting a window on screen.
@MainActor
public protocol WebPanelHost: AnyObject {
    var view: NSView { get }
    var delegate: (any WebPanelHostDelegate)? { get set }
    func load(url: String)
    func goBack()
    func goForward()
    func reload()
    func stopLoading()
    func suspendMediaAndDetach()
    func resumeMedia()
    func requestMediaState(_ completion: @escaping @MainActor (WebPanelMediaState) -> Void)
    func setPageZoom(_ zoom: CGFloat)
    func teardown()
}

extension WebPanelHost {
    public func setPageZoom(_ zoom: CGFloat) {}
}

/// Production `WKWebView` host with a dedicated persistent profile store, no script bridge, no
/// generative text assistance, and strict permission/dialog/download refusals.
@MainActor
public final class WebKitHost: NSObject, WebPanelHost {
    /// Fixed profile identifier for Flash's dedicated persistent `WKWebsiteDataStore`.
    public static let dataStoreIdentifier = UUID(uuidString: "A3F7D2E1-8B4C-4F6A-9E1D-2C5B7A8F0D3E")!

    private var webView: WKWebView?
    private var observations: [NSKeyValueObservation] = []
    public weak var delegate: (any WebPanelHostDelegate)?

    public var view: NSView {
        if let webView {
            return webView
        }
        let created = makeWebView()
        self.webView = created
        return created
    }

    public override init() {
        super.init()
    }

    private func makeWebView() -> WKWebView {
        let config = WKWebViewConfiguration()
        config.websiteDataStore = WKWebsiteDataStore(forIdentifier: Self.dataStoreIdentifier)
        config.writingToolsBehavior = .none
        config.allowsInlinePredictions = false
        config.mediaTypesRequiringUserActionForPlayback = .all
        config.upgradeKnownHostsToHTTPS = true
        config.preferences.javaScriptCanOpenWindowsAutomatically = false
        config.preferences.isElementFullscreenEnabled = false
        config.preferences.isFraudulentWebsiteWarningEnabled = true
        config.preferences.inactiveSchedulingPolicy = .suspend

        let wv = WKWebView(frame: .zero, configuration: config)
        wv.isInspectable = false
        wv.allowsBackForwardNavigationGestures = false
        wv.navigationDelegate = self
        wv.uiDelegate = self
        installObservers(on: wv)
        return wv
    }

    private func notifyStateChange(_ view: WKWebView) {
        delegate?.webHost(
            self,
            didUpdateState: view.title ?? "",
            url: view.url?.absoluteString ?? "",
            canGoBack: view.canGoBack,
            canGoForward: view.canGoForward,
            isLoading: view.isLoading,
            estimatedProgress: view.estimatedProgress
        )
    }

    private func installObservers(on wv: WKWebView) {
        observations = [
            wv.observe(\.title, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
            wv.observe(\.url, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
            wv.observe(\.canGoBack, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
            wv.observe(\.canGoForward, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
            wv.observe(\.isLoading, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
            wv.observe(\.estimatedProgress, options: [.new]) { [weak self] view, _ in
                MainActor.assumeIsolated { self?.notifyStateChange(view) }
            },
        ]
    }

    public func load(url: String) {
        guard let parsed = URL(string: url) else { return }
        let wv = (webView ?? makeWebView())
        webView = wv
        wv.load(URLRequest(url: parsed))
    }

    public func goBack() {
        webView?.goBack()
    }

    public func goForward() {
        webView?.goForward()
    }

    public func reload() {
        webView?.reload()
    }

    public func stopLoading() {
        webView?.stopLoading()
    }

    public func setPageZoom(_ zoom: CGFloat) {
        webView?.pageZoom = zoom
    }

    public func suspendMediaAndDetach() {
        guard let wv = webView else { return }
        wv.pauseAllMediaPlayback(completionHandler: nil)
        wv.closeAllMediaPresentations(completionHandler: nil)
        wv.setAllMediaPlaybackSuspended(true, completionHandler: nil)
        wv.removeFromSuperview()
    }

    public func resumeMedia() {
        webView?.setAllMediaPlaybackSuspended(false, completionHandler: nil)
    }

    public func requestMediaState(_ completion: @escaping @MainActor (WebPanelMediaState) -> Void) {
        guard let wv = webView else {
            completion(.none)
            return
        }
        wv.requestMediaPlaybackState { state in
            let mapped: WebPanelMediaState =
                switch state {
                case .playing: .playing
                case .paused: .paused
                case .suspended: .suspended
                case .none: .none
                @unknown default: .none
                }
            completion(mapped)
        }
    }

    public func teardown() {
        for observation in observations {
            observation.invalidate()
        }
        observations.removeAll()
        if let wv = webView {
            wv.stopLoading()
            wv.navigationDelegate = nil
            wv.uiDelegate = nil
            wv.removeFromSuperview()
        }
        webView = nil
    }

    /// Removes Flash's dedicated persistent website data store from disk. Every `WKWebView` using
    /// the store must be released before calling this method.
    public static func clearWebsiteData() async throws {
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, any Error>) in
            WKWebsiteDataStore.remove(forIdentifier: Self.dataStoreIdentifier) { error in
                if let error {
                    cont.resume(throwing: error)
                } else {
                    cont.resume()
                }
            }
        }
    }
}

extension WebKitHost: WKNavigationDelegate {
    public func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        preferences: WKWebpagePreferences,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy, WKWebpagePreferences) -> Void
    ) {
        let isMainFrame = navigationAction.targetFrame?.isMainFrame ?? true
        let isNewWindow = navigationAction.targetFrame == nil
        let navType: WebPanelNavigationType =
            switch navigationAction.navigationType {
            case .linkActivated: .linkActivated
            case .reload: .reload
            default: .other
            }
        let req = WebPanelNavigationRequest(
            url: navigationAction.request.url?.absoluteString ?? "",
            isMainFrame: isMainFrame,
            isNewWindow: isNewWindow,
            shouldPerformDownload: navigationAction.shouldPerformDownload,
            navigationType: navType
        )
        let decision = delegate?.webHost(self, decideNavigation: req) ?? .cancel
        decisionHandler(decision == .allow ? .allow : .cancel, preferences)
    }

    public func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void
    ) {
        let info = WebPanelResponseInfo(
            isMainFrame: navigationResponse.isForMainFrame,
            canShowMIMEType: navigationResponse.canShowMIMEType
        )
        let decision = delegate?.webHost(self, decideResponse: info) ?? .cancel
        decisionHandler(decision == .allow ? .allow : .cancel)
    }

    public func webView(_ webView: WKWebView, didCommit navigation: WKNavigation!) {
        delegate?.webHost(
            self,
            didCommit: webView.url?.absoluteString ?? "",
            title: webView.title ?? ""
        )
    }

    public func webView(
        _ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error
    ) {
        let ns = error as NSError
        delegate?.webHost(self, didFail: ns.domain, code: ns.code)
    }

    public func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        let ns = error as NSError
        delegate?.webHost(self, didFail: ns.domain, code: ns.code)
    }

    public func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        delegate?.webHostDidTerminate(self)
    }
}

extension WebKitHost: WKUIDelegate {
    public func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures: WKWindowFeatures
    ) -> WKWebView? {
        let req = WebPanelNavigationRequest(
            url: navigationAction.request.url?.absoluteString ?? "",
            isMainFrame: true,
            isNewWindow: true,
            shouldPerformDownload: navigationAction.shouldPerformDownload,
            navigationType: navigationAction.navigationType == .linkActivated ? .linkActivated : .other
        )
        delegate?.webHost(self, didRequestNewWindow: req)
        return nil
    }

    public func webView(
        _ webView: WKWebView,
        requestMediaCapturePermissionFor origin: WKSecurityOrigin,
        initiatedByFrame frame: WKFrameInfo,
        type: WKMediaCaptureType,
        decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void
    ) {
        decisionHandler(.deny)
    }

    @available(macOS 27.0, *)
    public func webView(
        _ webView: WKWebView,
        requestGeolocationPermissionFor origin: WKSecurityOrigin,
        initiatedByFrame frame: WKFrameInfo,
        decisionHandler: @escaping @MainActor (WKPermissionDecision) -> Void
    ) {
        decisionHandler(.deny)
    }

    public func webView(
        _ webView: WKWebView,
        runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor () -> Void
    ) {
        completionHandler()
    }

    public func webView(
        _ webView: WKWebView,
        runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor (Bool) -> Void
    ) {
        completionHandler(false)
    }

    public func webView(
        _ webView: WKWebView,
        runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor (String?) -> Void
    ) {
        completionHandler(nil)
    }
}
