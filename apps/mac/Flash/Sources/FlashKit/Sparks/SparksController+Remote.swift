import FlashCore
import Foundation

/// Phase 2 multi-machine remote environment commands on [`SparksController`]:
/// - Host daemon & Tailscale Serve lifecycle (`envHost*`, `envTailscale*`)
/// - Vaudenay visual SAS & one-paste `flash-link://` pairing (`envPair*`)
/// - Paired machine management, capabilities, remote project linking, and cross-machine handoff
///
/// Network-bound commands provide `async` variants that execute off `@MainActor` so the macOS UI
/// stays responsive even over high-latency Tailscale DERP / WAN / tunnel links.
extension SparksController {
    // MARK: Environment Lookup Helpers

    public var outboundEnvironments: [SparksEnvironment] {
        environments.filter(\.isOutboundReachable)
    }

    /// Local filesystem workspaces (excluding remote-only mirrored virtual projects).
    public var localProjects: [SparksProject] {
        projects.filter { $0.environmentId == "local" && !$0.rootPath.isEmpty }
    }

    public func environment(for id: String?) -> SparksEnvironment? {
        guard let id, !id.isEmpty, id != "local" else { return nil }
        return environments.first { $0.id == id }
    }

    public func environmentLabel(for id: String?) -> String {
        guard let id, !id.isEmpty, id != "local" else { return "This Mac" }
        return environments.first { $0.id == id }?.label ?? id
    }

    public func linkedRemoteProjectId(localProjectId: String, environmentId: String) -> String? {
        projectLinks.first {
            $0.localProjectId == localProjectId && $0.environmentId == environmentId
        }?.remoteProjectId
    }

    // MARK: Host Daemon & Tailscale Serve

    public func envHostStatus() -> SparksHostStatus? {
        guard let raw = send(["op": "env_host_status"]) else { return nil }
        return SparksJSON.decode(SparksHostStatus.self, raw)
    }

    @discardableResult
    public func envHostStart(port: UInt16? = nil) -> SparksHostStatus? {
        var payload: [String: Any] = ["op": "env_host_start"]
        if let port { payload["port"] = Int(port) }
        guard let raw = send(payload),
            let status = SparksJSON.decode(SparksHostStatus.self, raw)
        else { return nil }
        refresh()
        return status
    }

    @discardableResult
    public func envHostStop() -> SparksHostStatus? {
        guard let raw = send(["op": "env_host_stop"]),
            let status = SparksJSON.decode(SparksHostStatus.self, raw)
        else { return nil }
        refresh()
        return status
    }

    @discardableResult
    public func envHostStopAsync() async -> SparksHostStatus? {
        guard let raw = await sendAsync(["op": "env_host_stop"]),
            let status = SparksJSON.decode(SparksHostStatus.self, raw)
        else { return nil }
        refresh()
        return status
    }

    public func envTailscaleProbeAsync() async -> SparksTailscaleStatus? {
        struct Reply: Decodable { let tailscale: SparksTailscaleStatus }
        guard let raw = await sendAsync(["op": "env_tailscale_probe"]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        return reply.tailscale
    }

    public func envTailscaleServeEnableAsync(httpsPort: UInt16? = nil) async -> SparksTailscaleServeInfo? {
        struct Reply: Decodable { let serve: SparksTailscaleServeInfo }
        var payload: [String: Any] = ["op": "env_tailscale_serve_enable"]
        if let httpsPort { payload["https_port"] = Int(httpsPort) }
        guard let raw = await sendAsync(payload),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        onStatus?("Enabled private Tailscale Serve")
        refresh()
        return reply.serve
    }

    @discardableResult
    public func envTailscaleServeDisableAsync(httpsPort: UInt16? = nil) async -> Bool {
        var payload: [String: Any] = ["op": "env_tailscale_serve_disable"]
        if let httpsPort { payload["https_port"] = Int(httpsPort) }
        guard await sendAsync(payload) != nil else { return false }
        onStatus?("Disabled Tailscale Serve")
        refresh()
        return true
    }

    // MARK: Pairing (Vaudenay Visual SAS & One-Paste flash-link://)

    @discardableResult
    public func envPairWindowOpen() -> Int64? {
        struct Reply: Decodable {
            let expiresAtMs: Int64
            enum CodingKeys: String, CodingKey { case expiresAtMs = "expires_at_ms" }
        }
        guard let raw = send(["op": "env_pair_window_open"]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        onStatus?("Pairing window open for 120 seconds")
        refresh()
        return reply.expiresAtMs
    }

    @discardableResult
    public func envPairFlashLink(endpointUrl: String? = nil) -> SparksFlashLinkResult? {
        var payload: [String: Any] = ["op": "env_pair_flash_link"]
        if let endpointUrl, !endpointUrl.isEmpty { payload["endpoint_url"] = endpointUrl }
        guard let raw = send(payload),
            let result = SparksJSON.decode(SparksFlashLinkResult.self, raw)
        else { return nil }
        refresh()
        return result
    }

    @discardableResult
    public func envPairApprove(pairId: String, shareLocalSessions: Bool? = nil) -> Bool {
        var payload: [String: Any] = ["op": "env_pair_approve", "pair_id": pairId]
        if let shareLocalSessions { payload["share_local_sessions"] = shareLocalSessions }
        guard send(payload) != nil else { return false }
        onStatus?("Approved remote machine link")
        refresh()
        return true
    }

    @discardableResult
    public func envPairReject(pairId: String) -> Bool {
        guard send(["op": "env_pair_reject", "pair_id": pairId]) != nil else { return false }
        onStatus?("Rejected pairing request")
        refresh()
        return true
    }

    public func envPairBegin(
        endpointUrl: String,
        label: String? = nil,
        transport: String? = nil
    ) -> SparksPairBeginResult? {
        var payload: [String: Any] = [
            "op": "env_pair_begin",
            "endpoint_url": endpointUrl,
        ]
        if let label, !label.isEmpty { payload["label"] = label }
        if let transport, !transport.isEmpty { payload["transport"] = transport }
        guard let raw = send(payload) else { return nil }
        return SparksJSON.decode(SparksPairBeginResult.self, raw)
    }

    public func envPairBeginAsync(
        endpointUrl: String,
        label: String? = nil,
        transport: String? = nil
    ) async -> SparksPairBeginResult? {
        var payload: [String: Any] = [
            "op": "env_pair_begin",
            "endpoint_url": endpointUrl,
        ]
        if let label, !label.isEmpty { payload["label"] = label }
        if let transport, !transport.isEmpty { payload["transport"] = transport }
        guard let raw = await sendAsync(payload) else { return nil }
        return SparksJSON.decode(SparksPairBeginResult.self, raw)
    }

    public func envPairPoll(pairId: String) -> SparksPairPollResult? {
        guard let raw = send(["op": "env_pair_poll", "pair_id": pairId]),
            let reply = SparksJSON.decode(SparksPairPollResult.self, raw)
        else { return nil }
        if reply.state == "approved" { refresh() }
        return reply
    }

    public func envPairPollAsync(pairId: String) async -> SparksPairPollResult? {
        guard let raw = await sendAsync(["op": "env_pair_poll", "pair_id": pairId]),
            let reply = SparksJSON.decode(SparksPairPollResult.self, raw)
        else { return nil }
        if reply.state == "approved" { refresh() }
        return reply
    }

    @discardableResult
    public func envPairLink(
        flashLink: String,
        label: String? = nil,
        transport: String? = nil
    ) -> SparksEnvironment? {
        struct Reply: Decodable { let environment: SparksEnvironment }
        var payload: [String: Any] = [
            "op": "env_pair_link",
            "flash_link": flashLink,
        ]
        if let label, !label.isEmpty { payload["label"] = label }
        if let transport, !transport.isEmpty { payload["transport"] = transport }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        onStatus?("Linked \(reply.environment.label)")
        refresh()
        return reply.environment
    }

    @discardableResult
    public func envPairLinkAsync(
        flashLink: String,
        label: String? = nil,
        transport: String? = nil
    ) async -> SparksEnvironment? {
        struct Reply: Decodable { let environment: SparksEnvironment }
        var payload: [String: Any] = [
            "op": "env_pair_link",
            "flash_link": flashLink,
        ]
        if let label, !label.isEmpty { payload["label"] = label }
        if let transport, !transport.isEmpty { payload["transport"] = transport }
        guard let raw = await sendAsync(payload),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        onStatus?("Linked \(reply.environment.label)")
        refresh()
        return reply.environment
    }

    // MARK: Paired Machines, Capabilities, Project Links & Handoff

    public func envPingAsync(environmentId: String) async -> SparksPingResult? {
        guard let raw = await sendAsync(["op": "env_ping", "environment_id": environmentId]) else { return nil }
        return SparksJSON.decode(SparksPingResult.self, raw)
    }

    @discardableResult
    public func envUpdate(
        environmentId: String,
        label: String? = nil,
        endpointUrl: String? = nil,
        transport: String? = nil,
        remoteMaxPolicy: String? = nil,
        autoConnect: Bool? = nil,
        shareLocalSessions: Bool? = nil
    ) -> SparksEnvironment? {
        struct Reply: Decodable { let environment: SparksEnvironment }
        var payload: [String: Any] = [
            "op": "env_update",
            "environment_id": environmentId,
        ]
        if let label { payload["label"] = label }
        if let endpointUrl { payload["endpoint_url"] = endpointUrl }
        if let transport { payload["transport"] = transport }
        if let remoteMaxPolicy { payload["remote_max_policy"] = remoteMaxPolicy }
        if let autoConnect { payload["auto_connect"] = autoConnect }
        if let shareLocalSessions { payload["share_local_sessions"] = shareLocalSessions }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        refresh()
        return reply.environment
    }

    @discardableResult
    public func envUpdateAsync(
        environmentId: String,
        label: String? = nil,
        endpointUrl: String? = nil,
        transport: String? = nil,
        remoteMaxPolicy: String? = nil,
        autoConnect: Bool? = nil,
        shareLocalSessions: Bool? = nil
    ) async -> SparksEnvironment? {
        struct Reply: Decodable { let environment: SparksEnvironment }
        var payload: [String: Any] = [
            "op": "env_update",
            "environment_id": environmentId,
        ]
        if let label { payload["label"] = label }
        if let endpointUrl { payload["endpoint_url"] = endpointUrl }
        if let transport { payload["transport"] = transport }
        if let remoteMaxPolicy { payload["remote_max_policy"] = remoteMaxPolicy }
        if let autoConnect { payload["auto_connect"] = autoConnect }
        if let shareLocalSessions { payload["share_local_sessions"] = shareLocalSessions }
        guard let raw = await sendAsync(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        refresh()
        return reply.environment
    }

    @discardableResult
    public func envSyncSessionsAsync(
        environmentId: String,
        suppressError: Bool = false
    ) async -> SparksEnvSyncResult? {
        guard
            let raw = await sendAsync(
                ["op": "env_sync_sessions", "environment_id": environmentId],
                suppressError: suppressError),
            let reply = SparksJSON.decode(SparksEnvSyncResult.self, raw)
        else { return nil }
        refresh()
        return reply
    }

    @discardableResult
    public func updateThreadAsync(
        threadId: String,
        title: String? = nil,
        pinned: Bool? = nil,
        archived: Bool? = nil,
        unread: Bool? = nil,
        approvalPolicy: String? = nil,
        interactionMode: String? = nil,
        reasoningEffort: String? = nil
    ) async -> Bool {
        var payload: [String: Any] = ["op": "thread_update", "thread_id": threadId]
        if let title { payload["title"] = title }
        if let pinned { payload["pinned"] = pinned }
        if let archived { payload["archived"] = archived }
        if let unread { payload["unread"] = unread }
        if let approvalPolicy { payload["approval_policy"] = approvalPolicy }
        if let interactionMode { payload["interaction_mode"] = interactionMode }
        if let reasoningEffort { payload["reasoning_effort"] = reasoningEffort }
        guard await sendAsync(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func switchDriverAsync(threadId: String, driver: String, model: String? = nil) async -> Bool {
        var payload: [String: Any] = [
            "op": "thread_switch_driver",
            "thread_id": threadId,
            "driver": driver,
        ]
        if let model { payload["model"] = model }
        guard await sendAsync(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func deleteThreadAsync(threadId: String, force: Bool = false, deleteRemote: Bool = false) async -> Bool {
        var payload: [String: Any] = ["op": "thread_delete", "thread_id": threadId, "force": force]
        if deleteRemote { payload["delete_remote"] = true }
        guard await sendAsync(payload) != nil else { return false }
        refresh()
        return true
    }

    public func threadDetailAsync(
        threadId: String,
        includeDiff: Bool = false,
        syncRemote: Bool = true,
        suppressError: Bool = true
    ) async -> SparksThreadDetail? {
        guard
            let raw = await sendAsync(
                [
                    "op": "thread_get",
                    "thread_id": threadId,
                    "include_diff": includeDiff,
                    "sync_remote": syncRemote,
                ],
                suppressError: suppressError
            )
        else { return nil }
        return SparksJSON.decode(SparksThreadDetail.self, raw)
    }

    @discardableResult
    public func envUnlink(environmentId: String) -> Bool {
        guard send(["op": "env_unlink", "environment_id": environmentId]) != nil else { return false }
        onStatus?("Unlinked remote machine")
        refresh()
        return true
    }

    @discardableResult
    public func envUnlinkAsync(environmentId: String) async -> Bool {
        guard await sendAsync(["op": "env_unlink", "environment_id": environmentId]) != nil else { return false }
        onStatus?("Unlinked remote machine")
        refresh()
        return true
    }

    public func envCapabilities(environmentId: String = "local") -> SparksEnvCapabilities? {
        guard let raw = send(["op": "env_capabilities", "environment_id": environmentId]) else { return nil }
        return SparksJSON.decode(SparksEnvCapabilities.self, raw)
    }

    public func envCapabilitiesAsync(
        environmentId: String,
        suppressError: Bool = false
    ) async -> SparksEnvCapabilities? {
        guard
            let raw = await sendAsync(
                ["op": "env_capabilities", "environment_id": environmentId], suppressError: suppressError)
        else { return nil }
        return SparksJSON.decode(SparksEnvCapabilities.self, raw)
    }

    public func envProjectsList(environmentId: String) -> [SparksRemoteProjectSummary] {
        struct Reply: Decodable { let projects: [SparksRemoteProjectSummary] }
        guard let raw = send(["op": "env_projects_list", "environment_id": environmentId]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return [] }
        return reply.projects
    }

    /// Returns `nil` on network/RPC error, or an array (possibly empty) on a valid Host reply.
    public func envProjectsListAsync(
        environmentId: String,
        suppressError: Bool = false
    ) async -> [SparksRemoteProjectSummary]? {
        struct Reply: Decodable { let projects: [SparksRemoteProjectSummary] }
        guard
            let raw = await sendAsync(
                ["op": "env_projects_list", "environment_id": environmentId], suppressError: suppressError),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        return reply.projects
    }

    @discardableResult
    public func projectLinkRemote(
        localProjectId: String,
        environmentId: String,
        remoteProjectId: String? = nil,
        remove: Bool = false
    ) -> Bool {
        var payload: [String: Any] = [
            "op": "project_link_remote",
            "local_project_id": localProjectId,
            "environment_id": environmentId,
            "remove": remove,
        ]
        if let remoteProjectId, !remoteProjectId.isEmpty {
            payload["remote_project_id"] = remoteProjectId
        }
        guard send(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func createThreadAsync(
        projectId: String? = nil,
        title: String? = nil,
        driver: String? = nil,
        model: String? = nil,
        worktreeMode: String? = nil,
        interactionMode: String = "default",
        reasoningEffort: String = "medium",
        environmentId: String? = nil,
        remoteProjectId: String? = nil,
        remoteProjectName: String? = nil
    ) async -> SparksThread? {
        struct Reply: Decodable { let thread: SparksThread }
        var payload: [String: Any] = [
            "op": "thread_create",
            "interaction_mode": interactionMode,
            "reasoning_effort": reasoningEffort,
        ]
        if let projectId, !projectId.isEmpty { payload["project_id"] = projectId }
        if let title, !title.isEmpty { payload["title"] = title }
        if let driver, !driver.isEmpty { payload["driver"] = driver }
        if let model, !model.isEmpty { payload["model"] = model }
        if let worktreeMode, !worktreeMode.isEmpty { payload["worktree_mode"] = worktreeMode }
        if let environmentId, !environmentId.isEmpty { payload["environment_id"] = environmentId }
        if let remoteProjectId, !remoteProjectId.isEmpty { payload["remote_project_id"] = remoteProjectId }
        if let remoteProjectName, !remoteProjectName.isEmpty { payload["remote_project_name"] = remoteProjectName }
        guard let raw = await sendAsync(payload),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.thread
    }

    @discardableResult
    public func threadHandoff(
        threadId: String,
        targetEnvironmentId: String,
        remoteProjectId: String? = nil,
        includePatch: Bool = false,
        prompt: String? = nil,
        driver: String? = nil,
        model: String? = nil
    ) -> SparksHandoffResult? {
        var payload: [String: Any] = [
            "op": "thread_handoff",
            "thread_id": threadId,
            "target_environment_id": targetEnvironmentId,
            "include_patch": includePatch,
        ]
        if let remoteProjectId, !remoteProjectId.isEmpty { payload["remote_project_id"] = remoteProjectId }
        if let prompt, !prompt.isEmpty { payload["prompt"] = prompt }
        if let driver, !driver.isEmpty { payload["driver"] = driver }
        if let model, !model.isEmpty { payload["model"] = model }
        guard let raw = send(payload),
            let result = SparksJSON.decode(SparksHandoffResult.self, raw)
        else { return nil }
        onStatus?("Handed off thread to \(result.targetEnvironmentLabel)")
        refresh()
        return result
    }

    @discardableResult
    public func threadHandoffAsync(
        threadId: String,
        targetEnvironmentId: String,
        remoteProjectId: String? = nil,
        includePatch: Bool = false,
        prompt: String? = nil,
        driver: String? = nil,
        model: String? = nil
    ) async -> SparksHandoffResult? {
        var payload: [String: Any] = [
            "op": "thread_handoff",
            "thread_id": threadId,
            "target_environment_id": targetEnvironmentId,
            "include_patch": includePatch,
        ]
        if let remoteProjectId, !remoteProjectId.isEmpty { payload["remote_project_id"] = remoteProjectId }
        if let prompt, !prompt.isEmpty { payload["prompt"] = prompt }
        if let driver, !driver.isEmpty { payload["driver"] = driver }
        if let model, !model.isEmpty { payload["model"] = model }
        guard let raw = await sendAsync(payload),
            let result = SparksJSON.decode(SparksHandoffResult.self, raw)
        else { return nil }
        onStatus?("Handed off thread to \(result.targetEnvironmentLabel)")
        refresh()
        return result
    }

    // MARK: Non-Blocking Async Thread Ops for Remote Proxy Threads

    @discardableResult
    public func startRunAsync(
        threadId: String,
        prompt: String,
        interactionMode: String? = nil,
        reasoningEffort: String? = nil
    ) async -> SparksRun? {
        struct Reply: Decodable { let run: SparksRun }
        var payload: [String: Any] = [
            "op": "run_start",
            "thread_id": threadId,
            "prompt": prompt,
        ]
        if let interactionMode { payload["interaction_mode"] = interactionMode }
        if let reasoningEffort { payload["reasoning_effort"] = reasoningEffort }
        guard let raw = await sendAsync(payload),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.run
    }

    @discardableResult
    public func cancelRunAsync(threadId: String, cascadeChildren: Bool = false) async -> Bool {
        guard
            await sendAsync([
                "op": "run_cancel",
                "thread_id": threadId,
                "cascade_children": cascadeChildren,
            ]) != nil
        else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func decideApprovalAsync(approvalId: String, decision: String) async -> Bool {
        guard
            await sendAsync([
                "op": "approval_decide",
                "approval_id": approvalId,
                "decision": decision,
            ]) != nil
        else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func submitSecretAsync(runId: String, requestId: String, value: String) async -> Bool {
        await sendAsync([
            "op": "secret_submit",
            "run_id": runId,
            "request_id": requestId,
            "value": value,
        ]) != nil
    }

    @discardableResult
    public func denySecretAsync(runId: String, requestId: String) async -> Bool {
        await sendAsync([
            "op": "secret_deny",
            "run_id": runId,
            "request_id": requestId,
        ]) != nil
    }

    public func diffSummaryAsync(threadId: String) async -> SparksDiffSummary? {
        guard let raw = await sendAsync(["op": "diff_summary", "thread_id": threadId]) else { return nil }
        return SparksJSON.decode(SparksDiffSummary.self, raw)
    }

    public func diffFileAsync(threadId: String, path: String) async -> SparksDiffFilePatch? {
        guard let raw = await sendAsync(["op": "diff_file", "thread_id": threadId, "path": path]) else { return nil }
        return SparksJSON.decode(SparksDiffFilePatch.self, raw)
    }

    @discardableResult
    public func commitWorktreeAsync(threadId: String, message: String) async -> Bool {
        guard await sendAsync(["op": "worktree_commit", "thread_id": threadId, "message": message]) != nil else {
            return false
        }
        onStatus?("Committed worktree changes")
        refresh()
        return true
    }

    @discardableResult
    public func discardWorktreeAsync(threadId: String) async -> Bool {
        guard await sendAsync(["op": "worktree_discard", "thread_id": threadId]) != nil else { return false }
        onStatus?("Discarded worktree changes")
        refresh()
        return true
    }

    @discardableResult
    public func refreshPullRequestStatusAsync(threadId: String) async -> SparksPrSnapshot? {
        struct Reply: Decodable { let pr: SparksPrSnapshot }
        guard let raw = await sendAsync(["op": "pr_status", "thread_id": threadId]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.pr
    }

    @discardableResult
    public func createPullRequestAsync(
        threadId: String,
        title: String,
        body: String,
        draft: Bool
    ) async -> String? {
        struct Reply: Decodable { let url: String }
        guard
            let raw = await sendAsync([
                "op": "pr_create",
                "thread_id": threadId,
                "title": title,
                "body": body,
                "draft": draft,
            ]), let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        onStatus?("Created Pull Request")
        refresh()
        return reply.url
    }

    @discardableResult
    public func cancelChildAsync(childThreadId: String) async -> Bool {
        guard await sendAsync(["op": "child_cancel", "child_thread_id": childThreadId]) != nil else { return false }
        refresh()
        return true
    }
}
