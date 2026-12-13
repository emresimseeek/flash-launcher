import Foundation

/// Navigation tabs in the floating Flash MCP Hub window.
public enum McpHubTab: String, CaseIterable, Identifiable, Sendable {
    case overview = "Overview"
    case sync = "Client Sync"
    case acl = "Access Control"
    case watch = "Live Watch"
    case doctor = "Doctor"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .overview: return "server.rack"
        case .sync: return "arrow.triangle.2.circlepath"
        case .acl: return "lock.shield"
        case .watch: return "waveform.path.ecg"
        case .doctor: return "stethoscope"
        }
    }

    public var axName: String {
        switch self {
        case .overview: return "overview"
        case .sync: return "sync"
        case .acl: return "acl"
        case .watch: return "watch"
        case .doctor: return "doctor"
        }
    }
}

/// Tool allow/deny/drift policy shared by servers and clients.
public struct McpToolRules: Codable, Equatable, Sendable {
    public var allow: [String]
    public var deny: [String]
    public var drift: String

    public init(allow: [String] = [], deny: [String] = [], drift: String = "warn") {
        self.allow = allow
        self.deny = deny
        self.drift = drift
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        allow = try c.decodeIfPresent([String].self, forKey: .allow) ?? []
        deny = try c.decodeIfPresent([String].self, forKey: .deny) ?? []
        drift = try c.decodeIfPresent(String.self, forKey: .drift) ?? "warn"
    }

    enum CodingKeys: String, CodingKey {
        case allow, deny, drift
    }

    var jsonObject: [String: Any] {
        ["allow": allow, "deny": deny, "drift": drift]
    }
}

/// One configured MCP server summary returned by `mcpStateJSON` / `server_list`.
/// Never carries secret env values, header values, or OAuth tokens.
public struct McpServerSummary: Codable, Equatable, Sendable, Identifiable {
    public var id: String { name }
    public var name: String
    public var enabled: Bool
    public var transportType: String
    public var target: String
    public var args: [String]
    public var envKeys: [String]
    public var headerKeys: [String]
    public var tags: [String]
    public var callsPerMinute: Int?
    public var tools: McpToolRules

    public init(
        name: String, enabled: Bool = true, transportType: String = "stdio", target: String = "",
        args: [String] = [], envKeys: [String] = [], headerKeys: [String] = [], tags: [String] = [],
        callsPerMinute: Int? = nil, tools: McpToolRules = McpToolRules()
    ) {
        self.name = name
        self.enabled = enabled
        self.transportType = transportType
        self.target = target
        self.args = args
        self.envKeys = envKeys
        self.headerKeys = headerKeys
        self.tags = tags
        self.callsPerMinute = callsPerMinute
        self.tools = tools
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        transportType = try c.decodeIfPresent(String.self, forKey: .transportType) ?? "stdio"
        target = try c.decodeIfPresent(String.self, forKey: .target) ?? ""
        args = try c.decodeIfPresent([String].self, forKey: .args) ?? []
        envKeys = try c.decodeIfPresent([String].self, forKey: .envKeys) ?? []
        headerKeys = try c.decodeIfPresent([String].self, forKey: .headerKeys) ?? []
        tags = try c.decodeIfPresent([String].self, forKey: .tags) ?? []
        callsPerMinute = try c.decodeIfPresent(Int.self, forKey: .callsPerMinute)
        tools = try c.decodeIfPresent(McpToolRules.self, forKey: .tools) ?? McpToolRules()
    }

    enum CodingKeys: String, CodingKey {
        case name, enabled, target, args, tags, tools
        case transportType = "transport_type"
        case envKeys = "env_keys"
        case headerKeys = "header_keys"
        case callsPerMinute = "calls_per_minute"
    }
}

/// One detected or supported MCP client (Claude Code, Cursor, VS Code, etc.).
public struct McpClientSummary: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var detected: Bool
    public var synced: Bool
    public var configPath: String
    public var managedServers: [String]
    public var maxTools: Int?

    public init(
        id: String, name: String, detected: Bool = false, synced: Bool = false, configPath: String = "",
        managedServers: [String] = [], maxTools: Int? = nil
    ) {
        self.id = id
        self.name = name
        self.detected = detected
        self.synced = synced
        self.configPath = configPath
        self.managedServers = managedServers
        self.maxTools = maxTools
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? id
        detected = try c.decodeIfPresent(Bool.self, forKey: .detected) ?? false
        synced = try c.decodeIfPresent(Bool.self, forKey: .synced) ?? false
        configPath = try c.decodeIfPresent(String.self, forKey: .configPath) ?? ""
        managedServers = try c.decodeIfPresent([String].self, forKey: .managedServers) ?? []
        maxTools = try c.decodeIfPresent(Int.self, forKey: .maxTools)
    }

    enum CodingKeys: String, CodingKey {
        case id, name, detected, synced
        case configPath = "config_path"
        case managedServers = "managed_servers"
        case maxTools = "max_tools"
    }
}

/// Summary counters on `McpState`.
public struct McpCounts: Codable, Equatable, Sendable {
    public var servers: Int
    public var enabledServers: Int
    public var tools: Int
    public var syncedClients: Int
    public var watchEvents: Int
    public var driftWarnings: Int

    public init(
        servers: Int = 0, enabledServers: Int = 0, tools: Int = 0, syncedClients: Int = 0,
        watchEvents: Int = 0, driftWarnings: Int = 0
    ) {
        self.servers = servers
        self.enabledServers = enabledServers
        self.tools = tools
        self.syncedClients = syncedClients
        self.watchEvents = watchEvents
        self.driftWarnings = driftWarnings
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        servers = try c.decodeIfPresent(Int.self, forKey: .servers) ?? 0
        enabledServers = try c.decodeIfPresent(Int.self, forKey: .enabledServers) ?? 0
        tools = try c.decodeIfPresent(Int.self, forKey: .tools) ?? 0
        syncedClients = try c.decodeIfPresent(Int.self, forKey: .syncedClients) ?? 0
        watchEvents = try c.decodeIfPresent(Int.self, forKey: .watchEvents) ?? 0
        driftWarnings = try c.decodeIfPresent(Int.self, forKey: .driftWarnings) ?? 0
    }

    enum CodingKeys: String, CodingKey {
        case servers, tools
        case enabledServers = "enabled_servers"
        case syncedClients = "synced_clients"
        case watchEvents = "watch_events"
        case driftWarnings = "drift_warnings"
    }
}

/// Full MCP Hub state returned by `core.mcpStateJSON()`.
public struct McpState: Codable, Equatable, Sendable {
    public var mode: String
    public var enabled: Bool
    public var running: Bool
    public var bindHost: String
    public var port: Int
    public var requireAuth: Bool
    public var hasToken: Bool
    public var localServerEnabled: Bool
    public var localServerWriteEnabled: Bool
    public var aiToolsEnabled: Bool
    public var captureMode: String
    public var configPath: String
    public var servers: [McpServerSummary]
    public var clients: [McpClientSummary]
    public var drifts: [String: [String]]
    public var counts: McpCounts

    public init(
        mode: String = "stopped", enabled: Bool = true, running: Bool = false, bindHost: String = "127.0.0.1",
        port: Int = 8137, requireAuth: Bool = true, hasToken: Bool = false, localServerEnabled: Bool = true,
        localServerWriteEnabled: Bool = false, aiToolsEnabled: Bool = true, captureMode: String = "redacted",
        configPath: String = "", servers: [McpServerSummary] = [], clients: [McpClientSummary] = [],
        drifts: [String: [String]] = [:], counts: McpCounts = McpCounts()
    ) {
        self.mode = mode
        self.enabled = enabled
        self.running = running
        self.bindHost = bindHost
        self.port = port
        self.requireAuth = requireAuth
        self.hasToken = hasToken
        self.localServerEnabled = localServerEnabled
        self.localServerWriteEnabled = localServerWriteEnabled
        self.aiToolsEnabled = aiToolsEnabled
        self.captureMode = captureMode
        self.configPath = configPath
        self.servers = servers
        self.clients = clients
        self.drifts = drifts
        self.counts = counts
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        mode = try c.decodeIfPresent(String.self, forKey: .mode) ?? "stopped"
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        running = try c.decodeIfPresent(Bool.self, forKey: .running) ?? false
        bindHost = try c.decodeIfPresent(String.self, forKey: .bindHost) ?? "127.0.0.1"
        port = try c.decodeIfPresent(Int.self, forKey: .port) ?? 8137
        requireAuth = try c.decodeIfPresent(Bool.self, forKey: .requireAuth) ?? true
        hasToken = try c.decodeIfPresent(Bool.self, forKey: .hasToken) ?? false
        localServerEnabled = try c.decodeIfPresent(Bool.self, forKey: .localServerEnabled) ?? true
        localServerWriteEnabled = try c.decodeIfPresent(Bool.self, forKey: .localServerWriteEnabled) ?? false
        aiToolsEnabled = try c.decodeIfPresent(Bool.self, forKey: .aiToolsEnabled) ?? true
        captureMode = try c.decodeIfPresent(String.self, forKey: .captureMode) ?? "redacted"
        configPath = try c.decodeIfPresent(String.self, forKey: .configPath) ?? ""
        servers = try c.decodeIfPresent([McpServerSummary].self, forKey: .servers) ?? []
        clients = try c.decodeIfPresent([McpClientSummary].self, forKey: .clients) ?? []
        drifts = try c.decodeIfPresent([String: [String]].self, forKey: .drifts) ?? [:]
        counts = try c.decodeIfPresent(McpCounts.self, forKey: .counts) ?? McpCounts()
    }

    enum CodingKeys: String, CodingKey {
        case mode, enabled, running, port, servers, clients, drifts, counts
        case bindHost = "bind_host"
        case requireAuth = "require_auth"
        case hasToken = "has_token"
        case localServerEnabled = "local_server_enabled"
        case localServerWriteEnabled = "local_server_write_enabled"
        case aiToolsEnabled = "ai_tools_enabled"
        case captureMode = "capture_mode"
        case configPath = "config_path"
    }

    public var isGatewayActive: Bool { running || mode == "embedded" || mode == "attached" }

    public var modeLabel: String {
        switch mode {
        case "embedded": return "Embedded"
        case "attached": return "Attached"
        default: return "Stopped"
        }
    }
}

/// One probed or local MCP tool descriptor.
public struct McpToolDescriptor: Codable, Equatable, Sendable, Identifiable {
    public var id: String { name }
    public var name: String
    public var description: String
    public var isMutating: Bool

    public init(name: String, description: String = "", isMutating: Bool = false) {
        self.name = name
        self.description = description
        self.isMutating = isMutating
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        name = try c.decode(String.self, forKey: .name)
        description = try c.decodeIfPresent(String.self, forKey: .description) ?? ""
        isMutating = try c.decodeIfPresent(Bool.self, forKey: .isMutating) ?? false
    }

    enum CodingKeys: String, CodingKey {
        case name, description
        case isMutating = "is_mutating"
    }
}

/// Reply to `server_probe`.
public struct McpServerProbeReply: Codable, Equatable, Sendable {
    public var server: String
    public var tools: [McpToolDescriptor]
    public var drift: [String]

    public init(server: String, tools: [McpToolDescriptor] = [], drift: [String] = []) {
        self.server = server
        self.tools = tools
        self.drift = drift
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        server = try c.decode(String.self, forKey: .server)
        tools = try c.decodeIfPresent([McpToolDescriptor].self, forKey: .tools) ?? []
        drift = try c.decodeIfPresent([String].self, forKey: .drift) ?? []
    }

    enum CodingKeys: String, CodingKey {
        case server, tools, drift
    }
}

/// Dry-run diff preview for syncing one MCP client.
public struct McpSyncPreview: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var name: String
    public var configPath: String
    public var detected: Bool
    public var add: [String]
    public var update: [String]
    public var remove: [String]
    public var foreignPreserved: [String]
    public var warnings: [String]

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        name = try c.decodeIfPresent(String.self, forKey: .name) ?? id
        configPath = try c.decodeIfPresent(String.self, forKey: .configPath) ?? ""
        detected = try c.decodeIfPresent(Bool.self, forKey: .detected) ?? false
        add = try c.decodeIfPresent([String].self, forKey: .add) ?? []
        update = try c.decodeIfPresent([String].self, forKey: .update) ?? []
        remove = try c.decodeIfPresent([String].self, forKey: .remove) ?? []
        foreignPreserved = try c.decodeIfPresent([String].self, forKey: .foreignPreserved) ?? []
        warnings = try c.decodeIfPresent([String].self, forKey: .warnings) ?? []
    }

    enum CodingKeys: String, CodingKey {
        case id, name, detected, add, update, remove, warnings
        case configPath = "config_path"
        case foreignPreserved = "foreign_preserved"
    }
}

/// Result of syncing or ejecting one MCP client.
public struct McpSyncOutcome: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var ok: Bool
    public var backupPath: String?
    public var added: Int
    public var updated: Int
    public var removed: Int
    public var error: String?

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        ok = try c.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        backupPath = try c.decodeIfPresent(String.self, forKey: .backupPath)
        added = try c.decodeIfPresent(Int.self, forKey: .added) ?? 0
        updated = try c.decodeIfPresent(Int.self, forKey: .updated) ?? 0
        removed = try c.decodeIfPresent(Int.self, forKey: .removed) ?? 0
        error = try c.decodeIfPresent(String.self, forKey: .error)
    }

    enum CodingKeys: String, CodingKey {
        case id, ok, added, updated, removed, error
        case backupPath = "backup_path"
    }
}

/// Per-client ACL rule from `acl_get` / `acl_save`.
public struct McpClientAcl: Codable, Equatable, Sendable {
    public var servers: [String]
    public var maxTools: Int?
    public var tools: McpToolRules

    public init(servers: [String] = [], maxTools: Int? = nil, tools: McpToolRules = McpToolRules()) {
        self.servers = servers
        self.maxTools = maxTools
        self.tools = tools
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        servers = try c.decodeIfPresent([String].self, forKey: .servers) ?? []
        maxTools = try c.decodeIfPresent(Int.self, forKey: .maxTools)
        tools = try c.decodeIfPresent(McpToolRules.self, forKey: .tools) ?? McpToolRules()
    }

    enum CodingKeys: String, CodingKey {
        case servers, tools
        case maxTools = "max_tools"
    }

    var jsonObject: [String: Any] {
        var obj: [String: Any] = ["servers": servers, "tools": tools.jsonObject]
        if let maxTools { obj["max_tools"] = maxTools }
        return obj
    }
}

/// Full ACL snapshot from `acl_get`.
public struct McpAclSnapshot: Codable, Equatable, Sendable {
    public var clients: [String: McpClientAcl]
    public var servers: [String: McpToolRules]

    public init(clients: [String: McpClientAcl] = [:], servers: [String: McpToolRules] = [:]) {
        self.clients = clients
        self.servers = servers
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        clients = try c.decodeIfPresent([String: McpClientAcl].self, forKey: .clients) ?? [:]
        servers = try c.decodeIfPresent([String: McpToolRules].self, forKey: .servers) ?? [:]
    }

    enum CodingKeys: String, CodingKey {
        case clients, servers
    }
}

/// One redacted traffic event returned by `watch_recent`.
public struct McpWatchEvent: Codable, Equatable, Sendable, Identifiable {
    public var id: String { "\(ts)-\(session)-\(server)-\(tool ?? "")-\(kind)-\(durationMs)" }
    public var ts: String
    public var session: String
    public var client: String?
    public var endpoint: String?
    public var server: String
    public var tool: String?
    public var kind: String
    public var durationMs: UInt64
    public var ok: Bool
    public var error: String?
    public var args: String?
    public var response: String?

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        ts = try c.decodeIfPresent(String.self, forKey: .ts) ?? ""
        session = try c.decodeIfPresent(String.self, forKey: .session) ?? ""
        client = try c.decodeIfPresent(String.self, forKey: .client)
        endpoint = try c.decodeIfPresent(String.self, forKey: .endpoint)
        server = try c.decodeIfPresent(String.self, forKey: .server) ?? ""
        tool = try c.decodeIfPresent(String.self, forKey: .tool)
        kind = try c.decodeIfPresent(String.self, forKey: .kind) ?? ""
        durationMs = try c.decodeIfPresent(UInt64.self, forKey: .durationMs) ?? 0
        ok = try c.decodeIfPresent(Bool.self, forKey: .ok) ?? false
        error = try c.decodeIfPresent(String.self, forKey: .error)
        args = try c.decodeIfPresent(String.self, forKey: .args)
        response = try c.decodeIfPresent(String.self, forKey: .response)
    }

    enum CodingKeys: String, CodingKey {
        case ts, session, client, endpoint, server, tool, kind, ok, error, args, response
        case durationMs = "duration_ms"
    }
}

/// One diagnostic check returned by `doctor_run`.
public struct McpDoctorCheck: Codable, Equatable, Sendable, Identifiable {
    public var id: String
    public var category: String
    public var severity: String
    public var title: String
    public var detail: String
    public var fixHint: String?

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        category = try c.decodeIfPresent(String.self, forKey: .category) ?? ""
        severity = try c.decodeIfPresent(String.self, forKey: .severity) ?? "ok"
        title = try c.decodeIfPresent(String.self, forKey: .title) ?? ""
        detail = try c.decodeIfPresent(String.self, forKey: .detail) ?? ""
        fixHint = try c.decodeIfPresent(String.self, forKey: .fixHint)
    }

    enum CodingKeys: String, CodingKey {
        case id, category, severity, title, detail
        case fixHint = "fix_hint"
    }
}

/// Summary counts returned by `doctor_run`.
public struct McpDoctorSummary: Codable, Equatable, Sendable {
    public var ok: Int
    public var warn: Int
    public var error: Int

    public init(ok: Int = 0, warn: Int = 0, error: Int = 0) {
        self.ok = ok
        self.warn = warn
        self.error = error
    }
}

/// Full Doctor report returned by `doctor_run`.
public struct McpDoctorReport: Codable, Equatable, Sendable {
    public var checks: [McpDoctorCheck]
    public var summary: McpDoctorSummary

    public init(checks: [McpDoctorCheck] = [], summary: McpDoctorSummary = McpDoctorSummary()) {
        self.checks = checks
        self.summary = summary
    }
}

/// Reply to `local_tools_list`.
public struct McpLocalToolsReply: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var writeEnabled: Bool
    public var tools: [McpToolDescriptor]

    public init(enabled: Bool = true, writeEnabled: Bool = false, tools: [McpToolDescriptor] = []) {
        self.enabled = enabled
        self.writeEnabled = writeEnabled
        self.tools = tools
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        writeEnabled = try c.decodeIfPresent(Bool.self, forKey: .writeEnabled) ?? false
        tools = try c.decodeIfPresent([McpToolDescriptor].self, forKey: .tools) ?? []
    }

    enum CodingKeys: String, CodingKey {
        case enabled, tools
        case writeEnabled = "write_enabled"
    }
}

/// Reply to `gateway_probe`.
public struct McpGatewayProbeReply: Codable, Equatable, Sendable {
    public var reachable: Bool
    public var isExternal: Bool

    public init(reachable: Bool = false, isExternal: Bool = false) {
        self.reachable = reachable
        self.isExternal = isExternal
    }

    enum CodingKeys: String, CodingKey {
        case reachable
        case isExternal = "is_external"
    }
}

/// Draft form model for adding or editing a stdio or HTTP MCP server.
/// Never logged: `envText` and `headersText` may hold credentials until sent to core.
public struct McpServerDraft: Equatable, Sendable {
    public var isEditing = false
    public var name = ""
    public var enabled = true
    public var transportType = "stdio"
    public var command = ""
    public var argsText = ""
    public var envText = ""
    public var url = ""
    public var headersText = ""
    public var tagsText = ""
    public var callsPerMinuteText = ""

    public init() {}

    public init(editing server: McpServerSummary) {
        isEditing = true
        name = server.name
        enabled = server.enabled
        transportType = server.transportType
        if server.transportType == "http" {
            url = server.target
        } else {
            command = server.target
        }
        argsText = server.args.joined(separator: " ")
        tagsText = server.tags.joined(separator: ", ")
        callsPerMinuteText = server.callsPerMinute.map(String.init) ?? ""
    }

    /// Parses `KEY=VALUE` lines into a dictionary; blank lines and malformed lines are skipped.
    public static func parseKeyValues(_ raw: String) -> [String: String] {
        var out: [String: String] = [:]
        for line in raw.components(separatedBy: .newlines) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            guard !trimmed.isEmpty, let eq = trimmed.firstIndex(of: "=") else { continue }
            let key = String(trimmed[..<eq]).trimmingCharacters(in: .whitespaces)
            let value = String(trimmed[trimmed.index(after: eq)...]).trimmingCharacters(in: .whitespaces)
            if !key.isEmpty { out[key] = value }
        }
        return out
    }

    /// Parses comma-separated list items cleanly.
    public static func parseCSV(_ raw: String) -> [String] {
        raw.split(whereSeparator: { $0 == "," || $0 == "\n" })
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }

    /// Parses whitespace-separated CLI arguments.
    public static func parseArgs(_ raw: String) -> [String] {
        raw.split(whereSeparator: \.isWhitespace).map(String.init)
    }
}

/// Safe JSON command builder and decoder for MCP Hub. Preserves dictionary keys verbatim
/// (no automatic snake_case mangling of server/client names).
public enum McpJSON {
    public static func command(_ op: String, _ fields: [String: Any] = [:]) -> String {
        FocusJSON.command(op, fields)
    }

    public static func decode<T: Decodable>(_ type: T.Type, _ json: String) -> T? {
        guard let data = json.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }
}

// Internal reply envelopes
struct McpGatewayOpReply: Decodable {
    var ok: Bool?
    var mode: String?
    var port: Int?
}

struct McpTokenCopyReply: Decodable {
    var token: String
}

struct McpSyncPreviewsReply: Decodable {
    var previews: [McpSyncPreview]
}

struct McpSyncOutcomesReply: Decodable {
    var outcomes: [McpSyncOutcome]
}

struct McpWatchReply: Decodable {
    var events: [McpWatchEvent]
}

struct McpWatchActiveReply: Decodable {
    var active: Bool
}
