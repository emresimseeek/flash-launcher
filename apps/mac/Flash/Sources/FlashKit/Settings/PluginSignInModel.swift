import AppKit
import FlashCore
import Foundation
import Observation

/// View model for the Sign-In section of Settings > Plugins.
///
/// All OAuth state comes exclusively from `CoreClient.pluginOAuth(plugin:)`: the app never derives
/// sign-in or error states of its own.
@MainActor
@Observable
public final class PluginSignInModel {
    public typealias URLOpener = AccountModel.URLOpener
    public typealias TransientCopy = AccountModel.TransientCopy

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let openURL: URLOpener
    @ObservationIgnored private let copyTransient: TransientCopy
    @ObservationIgnored private var lastOpenedURL: String?

    public private(set) var pluginId: String = ""
    public private(set) var record: OAuthGrantRecord = OAuthGrantRecord()
    public private(set) var hasSignIn = false
    public private(set) var actionError: String?
    public var shouldFocusSignIn = false

    public init(
        core: CoreClient,
        openURL: @escaping URLOpener = AccountModel.liveOpenURL,
        copyTransient: @escaping TransientCopy = AccountModel.liveCopyTransient
    ) {
        self.core = core
        self.openURL = openURL
        self.copyTransient = copyTransient
    }

    public func detach() {
        core = UnavailableCore()
    }

    /// Selects `pluginId` (and whether it declares OAuth) and reloads its snapshot.
    public func select(pluginId: String, hasSignIn: Bool, focusSignIn: Bool = false) {
        if self.pluginId != pluginId {
            lastOpenedURL = nil
        }
        self.pluginId = pluginId
        self.hasSignIn = hasSignIn
        self.shouldFocusSignIn = focusSignIn && hasSignIn
        reload()
    }

    /// Re-reads the lock-free OAuth snapshot for the selected plugin.
    public func reload() {
        guard hasSignIn, !pluginId.isEmpty else {
            record = OAuthGrantRecord()
            actionError = nil
            lastOpenedURL = nil
            return
        }
        do {
            let fresh = try core.pluginOAuth(plugin: pluginId)
            record = fresh
            actionError = nil
            autoOpenIfNewURL(fresh)
        } catch {
            record = OAuthGrantRecord()
            actionError = nil
        }
    }

    /// Handles a `.oauthChanged(plugin:)` event from the core.
    public func handleOAuthChanged(plugin: String) {
        guard plugin == pluginId else { return }
        reload()
    }

    public func signIn() {
        guard !pluginId.isEmpty else { return }
        actionError = nil
        do {
            try core.signInPlugin(pluginId)
            reload()
        } catch {
            actionError = error.message
        }
    }

    public func signOut() {
        guard !pluginId.isEmpty else { return }
        actionError = nil
        do {
            try core.signOutPlugin(pluginId)
            reload()
        } catch {
            actionError = error.message
        }
    }

    public func openBrowserAgain() {
        guard let url = validOpenURL(record.openURL) else { return }
        openURL(url)
    }

    public func openManageURL() {
        guard let url = validOpenURL(record.manageURL) else { return }
        openURL(url)
    }

    public func copyCode() {
        guard !record.userCode.isEmpty else { return }
        copyTransient(record.userCode)
    }

    public func copySetupRedirectURI() {
        guard !record.setupRedirectURI.isEmpty else { return }
        copyTransient(record.setupRedirectURI)
    }

    public var providerName: String {
        record.providerName.isEmpty ? "the service" : record.providerName
    }

    /// Primary status sentence for `record.state`.
    public var statusLine: String {
        switch record.state {
        case .signedOut:
            return "Not signed in to \(providerName)."
        case .starting:
            return "Getting ready\u{2026}"
        case .inBrowser:
            return "Finish signing in in your browser."
        case .codeShown:
            return "Enter this code at \(record.shownURI)"
        case .finishing:
            return "Finishing\u{2026}"
        case .signedIn:
            if record.signedInAt > 0 {
                let date = Self.formatDate(record.signedInAt)
                return "Signed in to \(providerName) on \(date)."
            }
            return "Signed in to \(providerName)."
        case .signingOut:
            return "Signing out\u{2026}"
        }
    }

    /// Formatted expiry time for device-flow codes, or nil when not showing a code.
    public var codeExpiresText: String? {
        guard record.state == .codeShown, record.codeExpiresAt > 0 else { return nil }
        let date = Date(timeIntervalSince1970: TimeInterval(record.codeExpiresAt))
        let formatted = date.formatted(Date.FormatStyle(date: .omitted, time: .shortened))
        return "The code works until \(formatted)"
    }

    /// Fixed user-facing line for `record.reason`, or nil when `.none`.
    public var reasonText: String? {
        Self.text(for: record.reason, provider: providerName, hostStatus: record.hostStatus)
    }

    /// Informational flag lines shown under the primary status.
    public var flagNotes: [String] {
        var notes: [String] = []
        if record.flags.contains(.throughFlashServer) {
            notes.append(
                "\(providerName) sign-in passes through Flash's server, which adds Flash's app key and keeps nothing."
            )
        }
        if record.flags.contains(.developmentRegistration) {
            notes.append("Development registration")
        }
        if record.flags.contains(.scopesPartial) {
            notes.append("Some permissions were not granted. The plugin may not work fully.")
        }
        return notes
    }

    /// True when the user should see the portless redirect URI to paste into their own provider app.
    public var showsSetupRedirectURI: Bool {
        record.flags.contains(.userClientId) && !record.setupRedirectURI.isEmpty
    }

    /// True when the last sign-out could not revoke at the provider and a manage link is available.
    public var showsRevokeUnreachedLink: Bool {
        record.flags.contains(.revokeUnreached) && !record.manageURL.isEmpty
    }

    /// Maps an `OAuthReason` to fixed user-facing words, sharing transport/keychain/rate-limit
    /// copy with `AccountModel`.
    public static func text(for reason: OAuthReason, provider: String, hostStatus: Int32) -> String? {
        switch reason {
        case .none:
            return nil
        case .offline:
            return AccountModel.text(for: .offline, hostStatus: hostStatus)
        case .proxy:
            return AccountModel.text(for: .proxy, hostStatus: hostStatus)
        case .proxyAutoUnsupported:
            return AccountModel.text(for: .proxyAutoUnsupported, hostStatus: hostStatus)
        case .tls:
            return AccountModel.text(for: .tls, hostStatus: hostStatus)
        case .secretStore:
            return AccountModel.text(for: .secretStore, hostStatus: hostStatus)
        case .rateLimited:
            return AccountModel.text(for: .rateLimited, hostStatus: hostStatus)
        case .declined:
            return "Access was not allowed in the browser."
        case .timedOut:
            return "Sign-in took too long. Try again."
        case .codeExpired:
            return "The code expired. Try again."
        case .expired:
            return "\(provider) ended this sign-in. Sign in again."
        case .scopesChanged:
            return "This version needs more permissions. Sign in again."
        case .clientIdChanged:
            return "The Client ID changed. Sign in again."
        case .clientIdMissing:
            return "Enter your Client ID first."
        case .portInUse:
            return "Another app is using the port Flash needs for this sign-in."
        case .provider:
            return "\(provider) refused the sign-in."
        case .server:
            return "Flash's server or \(provider) had a problem. Try again later."
        case .unavailable:
            return "Sign-in to \(provider) is not available in this build yet."
        case .adminConsent:
            return "Your organization must approve Flash first."
        }
    }

    private func autoOpenIfNewURL(_ fresh: OAuthGrantRecord) {
        if fresh.state == .inBrowser || fresh.state == .codeShown, !fresh.openURL.isEmpty {
            if lastOpenedURL != fresh.openURL {
                lastOpenedURL = fresh.openURL
                if let url = validOpenURL(fresh.openURL) {
                    openURL(url)
                }
            }
        } else {
            lastOpenedURL = nil
        }
    }

    private func validOpenURL(_ raw: String) -> URL? {
        guard !raw.isEmpty, let url = URL(string: raw) else { return nil }
        guard let scheme = url.scheme?.lowercased() else { return nil }
        if scheme == "https" {
            return url
        }
        if scheme == "http", url.host?.lowercased() == "127.0.0.1" {
            return url
        }
        return nil
    }

    private static func formatDate(_ unixSeconds: Int64) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(unixSeconds))
        return date.formatted(Date.FormatStyle(date: .abbreviated, time: .omitted))
    }
}

/// Timing-mode `--url-opener loopback-follow` opener: fetches only `127.0.0.1` URLs with
/// `URLSession` and follows at most one redirect, also restricted to `127.0.0.1`.
public final class LoopbackFollowOpener: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private let maxRedirects = 1
    private let lock = NSLock()
    private var redirectsByTask: [ObjectIdentifier: Int] = [:]
    private var standaloneRedirects = 0

    /// Returns true if `url` is allowed for loopback-follow (`http`/`https` on `127.0.0.1` only).
    public static func isAllowedLoopbackURL(_ url: URL) -> Bool {
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else {
            return false
        }
        return url.host?.lowercased() == "127.0.0.1"
    }

    /// Initiates an asynchronous loopback fetch if `url` targets `127.0.0.1`; ignores all others.
    public func open(_ url: URL, completion: (@Sendable (Bool) -> Void)? = nil) {
        guard Self.isAllowedLoopbackURL(url) else {
            completion?(false)
            return
        }
        let config = URLSessionConfiguration.ephemeral
        let session = URLSession(configuration: config, delegate: self, delegateQueue: nil)
        let task = session.dataTask(with: url) { _, response, error in
            let ok = error == nil && (response as? HTTPURLResponse) != nil
            completion?(ok)
            session.finishTasksAndInvalidate()
        }
        task.resume()
    }

    /// Evaluates whether a redirect target should be followed (at most once per task, only to `127.0.0.1`).
    public func decideRedirect(to newRequest: URLRequest, taskKey: ObjectIdentifier? = nil) -> URLRequest? {
        guard let nextURL = newRequest.url, Self.isAllowedLoopbackURL(nextURL) else {
            return nil
        }
        return lock.withLock {
            if let taskKey {
                let count = redirectsByTask[taskKey] ?? 0
                guard count < maxRedirects else { return nil }
                redirectsByTask[taskKey] = count + 1
                return newRequest
            }
            guard standaloneRedirects < maxRedirects else { return nil }
            standaloneRedirects += 1
            return newRequest
        }
    }

    public func urlSession(
        _ session: URLSession,
        task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(decideRedirect(to: request, taskKey: ObjectIdentifier(task)))
    }

    public func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        let key = ObjectIdentifier(task)
        _ = lock.withLock { redirectsByTask.removeValue(forKey: key) }
    }
}
