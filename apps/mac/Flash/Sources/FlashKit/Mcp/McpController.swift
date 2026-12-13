import AppKit
import FlashCore
import Foundation
import Observation

/// Coordinates Flash MCP Hub state and commands on macOS.
///
/// Privacy & idle invariants:
/// - Never logs bearer tokens, env values, headers, or tool arguments/responses.
/// - Holds zero background timers; Live Watch polling runs in core ONLY while `setWatchActive(true)`
///   is active (while the Hub window is open) and stops immediately on close.
@MainActor
@Observable
public final class McpController {
    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let log: LogSink
    /// Writes a concealed secret to the pasteboard (swappable in tests).
    @ObservationIgnored public var copySecretToPasteboard: @MainActor (String) -> Void

    public private(set) var state: McpState?
    public private(set) var probedTools: [String: McpServerProbeReply] = [:]
    public private(set) var syncPreviews: [McpSyncPreview] = []
    public private(set) var syncOutcomes: [McpSyncOutcome] = []
    public private(set) var acl: McpAclSnapshot = McpAclSnapshot()
    public private(set) var watchEvents: [McpWatchEvent] = []
    public private(set) var doctorReport: McpDoctorReport?
    public private(set) var localTools: McpLocalToolsReply?
    public private(set) var isWatchActive = false
    public private(set) var isBusy = false
    public var errorText: String?
    public var noticeText: String?

    /// Notifies `AppDelegate` when gateway status changes so the Menu Bar indicator stays fresh.
    @ObservationIgnored public var onStateChanged: (@MainActor (McpState) -> Void)?
    /// Short status line for launcher feedback.
    @ObservationIgnored public var onStatus: (@MainActor (String) -> Void)?

    public init(core: CoreClient, log: LogSink) {
        self.core = core
        self.log = log
        self.copySecretToPasteboard = Self.writeConcealedPasteboard
    }

    public func ensureLoaded() {
        if state == nil { refresh() }
    }

    public func detach() {
        if isWatchActive {
            setWatchActive(false)
        }
        core = UnavailableCore()
        onStateChanged = nil
        onStatus = nil
    }

    // MARK: State

    public var isGatewayRunning: Bool { state?.isGatewayActive ?? false }

    public var menuSummary: String {
        guard let state else { return "MCP Gateway \u{00B7} Stopped" }
        if state.isGatewayActive {
            return "MCP Gateway \u{00B7} \(state.modeLabel) (:\(state.port))"
        }
        return "MCP Gateway \u{00B7} Stopped"
    }

    public func refresh() {
        guard let json = try? core.mcpStateJSON(), let next = McpJSON.decode(McpState.self, json) else { return }
        state = next
        onStateChanged?(next)
    }

    /// Handles `.mcpChanged` from core: reloads state and refreshes Live Watch feed if active.
    public func coreChanged() {
        refresh()
        if isWatchActive {
            refreshWatch()
        }
    }

    // MARK: Gateway & Token

    @discardableResult
    public func startGateway(port: Int? = nil) -> Bool {
        var fields: [String: Any] = [:]
        if let port { fields["port"] = port }
        guard let reply = run(McpJSON.command("gateway_start", fields)),
            let parsed = McpJSON.decode(McpGatewayOpReply.self, reply)
        else { return false }
        let mode = parsed.mode ?? "embedded"
        let activePort = parsed.port ?? state?.port ?? McpMetrics.defaultPort
        noticeText = "MCP Gateway running (\(mode) on :\(activePort))"
        onStatus?(noticeText ?? "")
        refresh()
        return true
    }

    @discardableResult
    public func stopGateway() -> Bool {
        guard run(McpJSON.command("gateway_stop")) != nil else { return false }
        noticeText = "MCP Gateway stopped"
        onStatus?(noticeText ?? "")
        refresh()
        return true
    }

    @discardableResult
    public func restartGateway(port: Int? = nil) -> Bool {
        var fields: [String: Any] = [:]
        if let port { fields["port"] = port }
        guard run(McpJSON.command("gateway_restart", fields)) != nil else { return false }
        noticeText = "MCP Gateway restarted"
        refresh()
        return true
    }

    @discardableResult
    public func toggleGateway() -> Bool {
        ensureLoaded()
        return isGatewayRunning ? stopGateway() : startGateway()
    }

    @discardableResult
    public func probeGateway() -> McpGatewayProbeReply? {
        guard let reply = run(McpJSON.command("gateway_probe")),
            let parsed = McpJSON.decode(McpGatewayProbeReply.self, reply)
        else { return nil }
        noticeText =
            parsed.reachable
            ? (parsed.isExternal ? "External gateway reachable" : "Embedded gateway reachable")
            : "Gateway not reachable"
        refresh()
        return parsed
    }

    @discardableResult
    public func rotateToken() -> Bool {
        guard run(McpJSON.command("token_rotate")) != nil else { return false }
        noticeText = "Gateway token rotated"
        refresh()
        return true
    }

    /// Copies the gateway bearer token once using concealed pasteboard markers. Never logs token.
    @discardableResult
    public func copyToken() -> Bool {
        guard let reply = run(McpJSON.command("token_copy")),
            let parsed = McpJSON.decode(McpTokenCopyReply.self, reply),
            !parsed.token.isEmpty
        else { return false }
        copySecretToPasteboard(parsed.token)
        noticeText = "Bearer token copied (concealed)"
        return true
    }

    // MARK: Servers

    @discardableResult
    public func saveServer(_ draft: McpServerDraft) -> Bool {
        let name = draft.name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else {
            errorText = "Server name is required"
            return false
        }
        var fields: [String: Any] = [
            "name": name,
            "enabled": draft.enabled,
            "transport_type": draft.transportType,
            "tags": McpServerDraft.parseCSV(draft.tagsText),
        ]
        if let cpm = Int(draft.callsPerMinuteText.trimmingCharacters(in: .whitespaces)), cpm > 0 {
            fields["calls_per_minute"] = cpm
        }
        if draft.transportType == "http" {
            let url = draft.url.trimmingCharacters(in: .whitespacesAndNewlines)
            guard url.hasPrefix("http://") || url.hasPrefix("https://") else {
                errorText = "HTTP server URL must start with http:// or https://"
                return false
            }
            fields["url"] = url
            let headers = McpServerDraft.parseKeyValues(draft.headersText)
            if !headers.isEmpty { fields["headers"] = headers }
        } else {
            let cmd = draft.command.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !cmd.isEmpty else {
                errorText = "Command binary is required for stdio servers"
                return false
            }
            fields["command"] = cmd
            fields["args"] = McpServerDraft.parseArgs(draft.argsText)
            let env = McpServerDraft.parseKeyValues(draft.envText)
            if !env.isEmpty { fields["env"] = env }
        }
        guard run(McpJSON.command("server_save", fields)) != nil else { return false }
        noticeText = "Saved server \(name)"
        refresh()
        return true
    }

    @discardableResult
    public func deleteServer(name: String) -> Bool {
        guard run(McpJSON.command("server_delete", ["name": name])) != nil else { return false }
        probedTools.removeValue(forKey: name)
        noticeText = "Deleted server \(name)"
        refresh()
        return true
    }

    @discardableResult
    public func toggleServer(name: String, enabled: Bool? = nil) -> Bool {
        var fields: [String: Any] = ["name": name]
        if let enabled { fields["enabled"] = enabled }
        guard run(McpJSON.command("server_toggle", fields)) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func probeServer(name: String) -> McpServerProbeReply? {
        guard let reply = run(McpJSON.command("server_probe", ["name": name])),
            let parsed = McpJSON.decode(McpServerProbeReply.self, reply)
        else { return nil }
        probedTools[name] = parsed
        let driftNote = parsed.drift.isEmpty ? "" : " (\(parsed.drift.count) drift)"
        noticeText = "Probed \(name): \(parsed.tools.count) tools\(driftNote)"
        refresh()
        return parsed
    }

    @discardableResult
    public func acceptPin(name: String) -> Bool {
        guard run(McpJSON.command("server_accept_pin", ["name": name])) != nil else { return false }
        noticeText = "Accepted tool pins for \(name)"
        refresh()
        return true
    }

    // MARK: Client Sync

    public func previewSync(clients: [String] = []) {
        var fields: [String: Any] = [:]
        if !clients.isEmpty { fields["clients"] = clients }
        guard let reply = run(McpJSON.command("client_sync_preview", fields)),
            let parsed = McpJSON.decode(McpSyncPreviewsReply.self, reply)
        else { return }
        syncPreviews = parsed.previews
    }

    @discardableResult
    public func applySync(clients: [String] = []) -> [McpSyncOutcome] {
        var fields: [String: Any] = [:]
        if !clients.isEmpty { fields["clients"] = clients }
        guard let reply = run(McpJSON.command("client_sync_apply", fields)),
            let parsed = McpJSON.decode(McpSyncOutcomesReply.self, reply)
        else { return [] }
        syncOutcomes = parsed.outcomes
        let okCount = parsed.outcomes.filter(\.ok).count
        noticeText = "Synced \(okCount) of \(parsed.outcomes.count) client(s)"
        refresh()
        previewSync(clients: clients)
        return parsed.outcomes
    }

    @discardableResult
    public func ejectClients(clients: [String] = []) -> [McpSyncOutcome] {
        var fields: [String: Any] = [:]
        if !clients.isEmpty { fields["clients"] = clients }
        guard let reply = run(McpJSON.command("client_eject", fields)),
            let parsed = McpJSON.decode(McpSyncOutcomesReply.self, reply)
        else { return [] }
        syncOutcomes = parsed.outcomes
        let okCount = parsed.outcomes.filter(\.ok).count
        noticeText = "Ejected \(okCount) client(s)"
        refresh()
        previewSync(clients: clients)
        return parsed.outcomes
    }

    // MARK: ACL

    public func loadAcl() {
        guard let reply = run(McpJSON.command("acl_get")),
            let parsed = McpJSON.decode(McpAclSnapshot.self, reply)
        else { return }
        acl = parsed
    }

    @discardableResult
    public func saveAcl(clients: [String: McpClientAcl], servers: [String: McpToolRules]) -> Bool {
        let clientDict = clients.mapValues(\.jsonObject)
        let serverDict = servers.mapValues(\.jsonObject)
        guard run(McpJSON.command("acl_save", ["clients": clientDict, "servers": serverDict])) != nil else {
            return false
        }
        acl = McpAclSnapshot(clients: clients, servers: servers)
        noticeText = "Access control rules saved"
        refresh()
        return true
    }

    // MARK: Live Watch, Doctor & Local Tools

    public func setWatchActive(_ active: Bool) {
        if let reply = run(McpJSON.command("watch_set_active", ["active": active])),
            let parsed = McpJSON.decode(McpWatchActiveReply.self, reply)
        {
            isWatchActive = parsed.active
        } else {
            isWatchActive = false
        }
        if isWatchActive {
            refreshWatch()
        }
    }

    public func refreshWatch(
        limit: Int = McpMetrics.watchDefaultLimit, server: String = "", client: String = "", kind: String = ""
    ) {
        var fields: [String: Any] = ["limit": limit]
        let s = server.trimmingCharacters(in: .whitespaces)
        let c = client.trimmingCharacters(in: .whitespaces)
        let k = kind.trimmingCharacters(in: .whitespaces)
        if !s.isEmpty { fields["server"] = s }
        if !c.isEmpty { fields["client"] = c }
        if !k.isEmpty { fields["kind"] = k }
        guard let reply = run(McpJSON.command("watch_recent", fields)),
            let parsed = McpJSON.decode(McpWatchReply.self, reply)
        else { return }
        watchEvents = parsed.events
    }

    @discardableResult
    public func runDoctor(probe: Bool = false) -> McpDoctorReport? {
        isBusy = true
        defer { isBusy = false }
        guard let reply = run(McpJSON.command("doctor_run", ["probe": probe])),
            let parsed = McpJSON.decode(McpDoctorReport.self, reply)
        else { return nil }
        doctorReport = parsed
        return parsed
    }

    public func refreshLocalTools() {
        guard let reply = run(McpJSON.command("local_tools_list")),
            let parsed = McpJSON.decode(McpLocalToolsReply.self, reply)
        else { return }
        localTools = parsed
    }

    // MARK: Core

    private func run(_ json: String) -> String? {
        do {
            let reply = try core.mcpCommandJSON(json)
            errorText = nil
            return reply
        } catch {
            errorText = error.message
            log.write(.warn, "an mcp command failed kind=\(error.kind)")
            return nil
        }
    }

    /// Marks the pasteboard entry as concealed & transient so clipboard history tools ignore it.
    private static func writeConcealedPasteboard(_ secret: String) {
        let pb = NSPasteboard.general
        pb.clearContents()
        let item = NSPasteboardItem()
        item.setString(secret, forType: .string)
        item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.ConcealedType"))
        item.setData(Data(), forType: NSPasteboard.PasteboardType("org.nspasteboard.TransientType"))
        pb.writeObjects([item])
    }
}
