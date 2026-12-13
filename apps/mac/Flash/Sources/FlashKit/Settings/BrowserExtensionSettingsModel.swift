import FlashCore
import Foundation
import Observation

/// Settings > Browser Extension: reads and writes all 6 `[browser]` settings through the core,
/// controls the loopback Native Messaging bridge, installs/uninstalls per-browser manifests, and
/// reflects live connected browser and Focus blocking status from `browserStateJSON()`.
@MainActor
@Observable
public final class BrowserExtensionSettingsModel {
    public static let tabMatchModes: [(value: String, label: String)] = [
        ("exact", "Exact URL"),
        ("origin_path", "Origin & Path"),
        ("host", "Same Host"),
    ]
    public static let allowedTabMatchModes: Set<String> = ["exact", "origin_path", "host"]
    public static let maxSensitiveDomains = 64
    public static let maxDomainBytes = 253

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var flashBinPathProvider: () -> String?

    public var isEnabled = true
    public var allowPageContent = true
    public var allowIncognitoContext = false
    public var focusWebsiteBlocking = true
    public var preferExistingTabMatch = "origin_path"
    public var sensitiveDomains: [String] = []
    public var sensitiveDomainInput = ""
    public var customExtensionID = ""

    public private(set) var bridgeState: BrowserExtensionState?
    public private(set) var detectedBrowsers: [DetectedBrowserInfo] = []
    public var errorText: String?
    public var noticeText: String?

    public init(
        core: CoreClient,
        flashBinPathProvider: @escaping () -> String? = { BrowserExtensionBridge.bundledFlashBinaryPath() }
    ) {
        self.core = core
        self.flashBinPathProvider = flashBinPathProvider
        reload()
    }

    public func detach() {
        core = UnavailableCore()
    }

    // MARK: Derived Status

    public var isBridgeRunning: Bool { bridgeState?.running ?? false }
    public var bridgePort: UInt16 { bridgeState?.port ?? 0 }
    public var connectedBrowsers: [ConnectedBrowserInfo] { bridgeState?.connectedBrowsers ?? [] }
    public var connectedCount: Int { bridgeState?.connectedCount ?? 0 }
    public var focusRulesActive: Bool { bridgeState?.focusRulesActive ?? false }
    public var focusMode: String { bridgeState?.focusMode ?? "block" }
    public var focusDomainCount: Int { bridgeState?.focusDomainCount ?? 0 }

    public var statusBadgeTitle: String {
        if connectedCount > 0 {
            return connectedCount == 1 ? "1 Connected" : "\(connectedCount) Connected"
        }
        if isBridgeRunning {
            return "Listening"
        }
        return "Stopped"
    }

    public var statusSubtitle: String {
        if connectedCount > 0 {
            let names = connectedBrowsers.map { $0.browser.capitalized }.joined(separator: ", ")
            return "Loopback :\(bridgePort) \u{00B7} \(names)"
        }
        if isBridgeRunning {
            return "Loopback :\(bridgePort) \u{00B7} Waiting for browser extension"
        }
        return isEnabled
            ? "Starts automatically once a browser host is installed"
            : "Bridge disabled"
    }

    // MARK: Reload

    public func reload() {
        isEnabled = core.boolSetting("browser.enabled") ?? true
        allowPageContent = core.boolSetting("browser.allow_page_content") ?? true
        allowIncognitoContext = core.boolSetting("browser.allow_incognito_context") ?? false
        focusWebsiteBlocking = core.boolSetting("browser.focus_website_blocking") ?? true
        let matchMode = core.stringSetting("browser.prefer_existing_tab_match") ?? "origin_path"
        preferExistingTabMatch = Self.allowedTabMatchModes.contains(matchMode) ? matchMode : "origin_path"
        if let raw = try? core.setting("browser.sensitive_domains") {
            sensitiveDomains = TomlList.decode(raw) ?? []
        } else {
            sensitiveDomains = []
        }
        reloadState()
    }

    public func reloadState() {
        guard let json = try? core.browserStateJSON(),
            let state = BrowserExtensionJSON.decode(BrowserExtensionState.self, json)
        else { return }
        apply(state)
    }

    private func apply(_ state: BrowserExtensionState) {
        bridgeState = state
        detectedBrowsers = state.detectedBrowsers
    }

    // MARK: Settings Writers

    public func setEnabled(_ on: Bool) {
        if write("browser.enabled", TomlList.encodeBool(on)) { isEnabled = on }
    }

    public func setAllowPageContent(_ on: Bool) {
        if write("browser.allow_page_content", TomlList.encodeBool(on)) { allowPageContent = on }
    }

    public func setAllowIncognitoContext(_ on: Bool) {
        if write("browser.allow_incognito_context", TomlList.encodeBool(on)) { allowIncognitoContext = on }
    }

    public func setFocusWebsiteBlocking(_ on: Bool) {
        if write("browser.focus_website_blocking", TomlList.encodeBool(on)) { focusWebsiteBlocking = on }
    }

    public func setPreferExistingTabMatch(_ mode: String) {
        guard Self.allowedTabMatchModes.contains(mode) else {
            errorText = "Tab matching mode must be exact, origin_path, or host"
            return
        }
        if write("browser.prefer_existing_tab_match", TomlList.encodeString(mode)) {
            preferExistingTabMatch = mode
        }
    }

    public func addSensitiveDomain(_ raw: String? = nil) {
        let candidate = (raw ?? sensitiveDomainInput).trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !candidate.isEmpty else {
            errorText = "Enter a domain such as example.com"
            return
        }
        guard candidate.utf8.count <= Self.maxDomainBytes,
            !candidate.unicodeScalars.contains(where: { CharacterSet.controlCharacters.contains($0) })
        else {
            errorText = "Each sensitive domain must be a single-line hostname (max \(Self.maxDomainBytes) bytes)"
            return
        }
        guard !sensitiveDomains.contains(where: { $0.caseInsensitiveCompare(candidate) == .orderedSame }) else {
            sensitiveDomainInput = ""
            errorText = nil
            return
        }
        guard sensitiveDomains.count < Self.maxSensitiveDomains else {
            errorText = "Sensitive domains allows at most \(Self.maxSensitiveDomains) entries"
            return
        }
        var updated = sensitiveDomains
        updated.append(candidate)
        if write("browser.sensitive_domains", TomlList.encode(updated)) {
            sensitiveDomains = updated
            sensitiveDomainInput = ""
            noticeText = "Excluded \(candidate)"
        }
    }

    public func removeSensitiveDomain(_ domain: String) {
        let updated = sensitiveDomains.filter { $0.caseInsensitiveCompare(domain) != .orderedSame }
        if write("browser.sensitive_domains", TomlList.encode(updated)) {
            sensitiveDomains = updated
            noticeText = "Removed \(domain)"
        }
    }

    // MARK: Bridge & Host Commands

    @discardableResult
    public func detectBrowsers() -> [DetectedBrowserInfo] {
        do {
            let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("detect_browsers"))
            if let reply = BrowserExtensionJSON.decode(BrowserDetectReply.self, raw), reply.ok {
                detectedBrowsers = reply.browsers
                errorText = nil
                return reply.browsers
            }
            errorText = "Could not detect installed browsers"
        } catch {
            errorText = error.message
        }
        return detectedBrowsers
    }

    @discardableResult
    public func startBridge() -> Bool {
        do {
            let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("start_bridge"))
            if let reply = BrowserExtensionJSON.decode(BrowserBridgeToggleReply.self, raw), reply.ok {
                if let state = reply.state { apply(state) } else { reloadState() }
                errorText = nil
                noticeText = "Browser bridge started on loopback :\(reply.port ?? bridgePort)"
                return true
            }
            errorText = "Could not start browser bridge"
        } catch {
            errorText = error.message
        }
        return false
    }

    @discardableResult
    public func stopBridge() -> Bool {
        do {
            let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("stop_bridge"))
            if let reply = BrowserExtensionJSON.decode(BrowserBridgeToggleReply.self, raw), reply.ok {
                if let state = reply.state { apply(state) } else { reloadState() }
                errorText = nil
                noticeText = "Browser bridge stopped"
                return true
            }
            errorText = "Could not stop browser bridge"
        } catch {
            errorText = error.message
        }
        return false
    }

    @discardableResult
    public func toggleBridge() -> Bool {
        isBridgeRunning ? stopBridge() : startBridge()
    }

    @discardableResult
    public func installHost(browsers: [String] = []) -> BrowserInstallHostReply? {
        do {
            let extID = customExtensionID.trimmingCharacters(in: .whitespacesAndNewlines)
            let reply = try BrowserExtensionBridge.installHost(
                core: core,
                browsers: browsers,
                extensionID: extID.isEmpty ? nil : extID,
                flashBinPath: flashBinPathProvider())
            guard let reply, reply.ok else {
                errorText = "Could not install Native Messaging host"
                return nil
            }
            if let state = reply.state { apply(state) } else { reloadState() }
            if !reply.failed.isEmpty {
                let reasons = reply.failed.map { "\($0.browser): \($0.reason)" }.joined(separator: "; ")
                errorText = reasons
            } else {
                errorText = nil
            }
            if !reply.installed.isEmpty {
                let names = reply.installed.joined(separator: ", ")
                noticeText = "Installed native host for \(names)"
            } else if reply.failed.isEmpty {
                noticeText = "No detected browsers needed installation"
            }
            return reply
        } catch {
            errorText = error.message
            return nil
        }
    }

    @discardableResult
    public func uninstallHost(browsers: [String] = []) -> BrowserUninstallHostReply? {
        var fields: [String: Any] = [:]
        if !browsers.isEmpty {
            fields["browsers"] = browsers
        }
        do {
            let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("uninstall_host", fields))
            guard let reply = BrowserExtensionJSON.decode(BrowserUninstallHostReply.self, raw), reply.ok else {
                errorText = "Could not uninstall Native Messaging host"
                return nil
            }
            if let state = reply.state { apply(state) } else { reloadState() }
            errorText = nil
            noticeText =
                reply.removed.isEmpty
                ? "No native host manifests were installed"
                : "Removed native host for \(reply.removed.joined(separator: ", "))"
            return reply
        } catch {
            errorText = error.message
            return nil
        }
    }

    @discardableResult
    public func pushFocusRules() -> BrowserPushFocusRulesReply? {
        do {
            let raw = try core.browserCommandJSON(BrowserExtensionJSON.command("push_focus_rules"))
            guard let reply = BrowserExtensionJSON.decode(BrowserPushFocusRulesReply.self, raw), reply.ok else {
                errorText = "Could not push Focus rules"
                return nil
            }
            reloadState()
            errorText = nil
            noticeText =
                reply.active
                ? "Pushed \(reply.domainCount) Focus \(reply.mode) rule(s)"
                : "Cleared browser Focus blocking rules"
            return reply
        } catch {
            errorText = error.message
            return nil
        }
    }

    // MARK: Helpers

    private func write(_ key: String, _ fragment: String) -> Bool {
        do {
            try core.setSetting(key, fragment)
            errorText = nil
            reloadState()
            return true
        } catch {
            errorText = error.message
            return false
        }
    }
}
