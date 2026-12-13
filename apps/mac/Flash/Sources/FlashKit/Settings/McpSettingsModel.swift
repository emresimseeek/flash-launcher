import FlashCore
import Foundation
import Observation

/// Settings > MCP Hub: reads and writes all 10 `[mcp]` settings through the core and reflects
/// live gateway status from `mcpStateJSON()`.
@MainActor
@Observable
public final class McpSettingsModel {
    public static let captureModes = ["redacted", "off"]
    public static let loopbackHosts: Set<String> = ["127.0.0.1", "localhost", "::1"]

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private var loadedText: [String: String] = [:]
    @ObservationIgnored public var onOpenMcpHub: (@MainActor () -> Void)?

    public var isEnabled = true
    public var gatewayAutostart = false
    public var bindHost = "127.0.0.1"
    public var portText = "8137"
    public var requireAuth = true
    public var localServerEnabled = true
    public var localServerWriteEnabled = false
    public var aiToolsEnabled = true
    public var captureMode = "redacted"
    public var configPath = ""

    public private(set) var gatewayState: McpState?
    public var errorText: String?
    public var noticeText: String?

    public init(core: CoreClient) {
        self.core = core
        reload()
    }

    public func detach() {
        core = UnavailableCore()
        onOpenMcpHub = nil
    }

    public func reload() {
        isEnabled = core.boolSetting("mcp.enabled") ?? true
        gatewayAutostart = core.boolSetting("mcp.gateway_autostart") ?? false
        bindHost = adopt("mcp.bind_host", current: bindHost, fallback: "127.0.0.1")
        let port = core.intSetting("mcp.port") ?? McpMetrics.defaultPort
        portText = adoptValue("mcp.port", fresh: String(port), current: portText)
        requireAuth = core.boolSetting("mcp.require_auth") ?? true
        localServerEnabled = core.boolSetting("mcp.local_server_enabled") ?? true
        localServerWriteEnabled = core.boolSetting("mcp.local_server_write_enabled") ?? false
        aiToolsEnabled = core.boolSetting("mcp.ai_tools_enabled") ?? true
        captureMode = core.stringSetting("mcp.capture_mode") ?? "redacted"
        configPath = adopt("mcp.config_path", current: configPath, fallback: "")
        reloadState()
    }

    public func reloadState() {
        if let json = try? core.mcpStateJSON(), let state = McpJSON.decode(McpState.self, json) {
            gatewayState = state
        }
    }

    // MARK: Validation

    public static func isValidBindHost(_ raw: String) -> Bool {
        loopbackHosts.contains(raw.trimmingCharacters(in: .whitespaces).lowercased())
    }

    public static func parsePort(_ raw: String) -> Int? {
        guard let value = Int(raw.trimmingCharacters(in: .whitespaces)),
            (McpMetrics.minPort...McpMetrics.maxPort).contains(value)
        else { return nil }
        return value
    }

    // MARK: Writers

    public func setEnabled(_ on: Bool) {
        if write("mcp.enabled", TomlList.encodeBool(on)) { isEnabled = on }
    }

    public func setGatewayAutostart(_ on: Bool) {
        if write("mcp.gateway_autostart", TomlList.encodeBool(on)) { gatewayAutostart = on }
    }

    public func saveBindHost() {
        let trimmed = bindHost.trimmingCharacters(in: .whitespaces).lowercased()
        guard Self.isValidBindHost(trimmed) else {
            errorText = "Bind host must be loopback only (127.0.0.1, localhost, or ::1)"
            return
        }
        if write("mcp.bind_host", TomlList.encodeString(trimmed)) {
            bindHost = trimmed
            loadedText["mcp.bind_host"] = trimmed
            noticeText = "Bind host saved"
        }
    }

    public func savePort() {
        guard let port = Self.parsePort(portText) else {
            errorText = "Port must be between \(McpMetrics.minPort) and \(McpMetrics.maxPort)"
            return
        }
        if write("mcp.port", String(port)) {
            let formatted = String(port)
            portText = formatted
            loadedText["mcp.port"] = formatted
            noticeText = "Port saved"
        }
    }

    public func setRequireAuth(_ on: Bool) {
        if write("mcp.require_auth", TomlList.encodeBool(on)) { requireAuth = on }
    }

    public func setLocalServerEnabled(_ on: Bool) {
        if write("mcp.local_server_enabled", TomlList.encodeBool(on)) { localServerEnabled = on }
    }

    public func setLocalServerWriteEnabled(_ on: Bool) {
        if write("mcp.local_server_write_enabled", TomlList.encodeBool(on)) { localServerWriteEnabled = on }
    }

    public func setAiToolsEnabled(_ on: Bool) {
        if write("mcp.ai_tools_enabled", TomlList.encodeBool(on)) { aiToolsEnabled = on }
    }

    public func setCaptureMode(_ mode: String) {
        guard Self.captureModes.contains(mode) else { return }
        if write("mcp.capture_mode", TomlList.encodeString(mode)) { captureMode = mode }
    }

    public func saveConfigPath() {
        let trimmed = configPath.trimmingCharacters(in: .whitespacesAndNewlines)
        if write("mcp.config_path", TomlList.encodeString(trimmed)) {
            configPath = trimmed
            loadedText["mcp.config_path"] = trimmed
            noticeText = trimmed.isEmpty ? "Using default ~/.config/mcpgw/config.toml" : "Config path saved"
            reloadState()
        }
    }

    public func openHub() {
        onOpenMcpHub?()
    }

    // MARK: Helpers

    private func adopt(_ key: String, current: String, fallback: String) -> String {
        let fresh = core.stringSetting(key) ?? fallback
        return adoptValue(key, fresh: fresh, current: current)
    }

    private func adoptValue(_ key: String, fresh: String, current: String) -> String {
        let edited = loadedText[key].map { $0 != current } ?? false
        loadedText[key] = fresh
        return edited ? current : fresh
    }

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
