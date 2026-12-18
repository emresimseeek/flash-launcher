import FlashCore
import Foundation
import Observation

/// Thin `@MainActor` bridge between Rust core's `AgentsService` (`agentsStateJSON` /
/// `agentsCommandJSON`) and Flash Sparks macOS UI surfaces (standalone desktop window, Menu Bar
/// inbox, and opt-in Ambient Presence HUD).
///
/// Never duplicates search/policy/storage logic and never logs prompts, diffs, paths, or secrets.
@MainActor
@Observable
public final class SparksController {
    @ObservationIgnored var core: (any CoreClient)?
    @ObservationIgnored let log: LogSink

    public internal(set) var state: SparksState?
    public private(set) var drivers: [SparksDriverInfo] = []
    public var errorText: String?

    @ObservationIgnored public var onStateChanged: (@MainActor (SparksState) -> Void)?
    @ObservationIgnored public var onStatus: (@MainActor (String) -> Void)?

    public init(core: any CoreClient, log: LogSink) {
        self.core = core
        self.log = log
    }

    public var isEnabled: Bool { state?.enabled ?? true }
    public var projects: [SparksProject] { state?.projects ?? [] }
    public var inbox: [SparksThread] { state?.inbox ?? [] }
    public var pendingApprovals: [SparksApproval] { state?.pendingApprovals ?? [] }
    public var automations: [SparksAutomation] { state?.automations ?? [] }
    public var presence: SparksPresence? { state?.presence }
    public var environments: [SparksEnvironment] { state?.environments ?? [] }
    public var projectLinks: [SparksProjectLink] { state?.projectLinks ?? [] }
    public var remoteHostRunning: Bool { state?.remoteHostRunning ?? false }
    public var tailscaleServeUrl: String? { state?.tailscaleServeUrl }
    public var pendingPairApprovals: [SparksPendingPairApproval] { state?.pendingPairApprovals ?? [] }

    public func ensureLoaded() {
        if state == nil {
            refresh()
            refreshDrivers()
        }
    }

    public func refresh() {
        guard let core else { return }
        do {
            let raw = try core.agentsStateJSON()
            if let decoded = SparksJSON.decode(SparksState.self, raw) {
                state = decoded
                errorText = nil
                onStateChanged?(decoded)
            }
        } catch {
            errorText = error.message
        }
    }

    public func refreshDrivers() {
        struct DriverReply: Decodable { let drivers: [SparksDriverInfo] }
        if let raw = send(["op": "driver_status"]),
            let reply = SparksJSON.decode(DriverReply.self, raw)
        {
            drivers = reply.drivers
        }
    }

    public func coreChanged() {
        refresh()
    }

    public func detach() {
        core = nil
        onStateChanged = nil
        onStatus = nil
    }

    // MARK: Projects & MCP Scope

    @discardableResult
    public func addProject(rootPath: String, name: String? = nil, worktreeMode: String? = nil) -> SparksProject? {
        struct Reply: Decodable { let project: SparksProject }
        var payload: [String: Any] = ["op": "project_add", "root_path": rootPath]
        if let name, !name.isEmpty { payload["name"] = name }
        if let worktreeMode, !worktreeMode.isEmpty { payload["worktree_mode"] = worktreeMode }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        refresh()
        return reply.project
    }

    @discardableResult
    public func updateProject(
        id: String,
        worktreeMode: String? = nil,
        approvalPolicy: String? = nil,
        defaultDriver: String? = nil,
        defaultModel: String? = nil,
        mcpWriteEnabled: Bool? = nil,
        remoteExposed: Bool? = nil
    ) -> Bool {
        var payload: [String: Any] = ["op": "project_update", "id": id]
        if let worktreeMode { payload["worktree_mode"] = worktreeMode }
        if let approvalPolicy { payload["approval_policy"] = approvalPolicy }
        if let defaultDriver { payload["default_driver"] = defaultDriver }
        if let defaultModel { payload["default_model"] = defaultModel }
        if let mcpWriteEnabled { payload["mcp_write_enabled"] = mcpWriteEnabled }
        if let remoteExposed { payload["remote_exposed"] = remoteExposed }
        guard send(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func removeProject(id: String) -> Bool {
        guard send(["op": "project_remove", "id": id]) != nil else { return false }
        refresh()
        return true
    }

    public func projectMcpStatus(projectId: String) -> SparksProjectMcpStatus? {
        guard let raw = send(["op": "project_mcp_status", "project_id": projectId]) else { return nil }
        return SparksJSON.decode(SparksProjectMcpStatus.self, raw)
    }

    @discardableResult
    public func setProjectMcpOverride(projectId: String, serverName: String, enabled: Bool) -> Bool {
        guard
            send([
                "op": "project_mcp_override",
                "project_id": projectId,
                "server_name": serverName,
                "enabled": enabled,
            ]) != nil
        else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func approveProjectMcpTrust(projectId: String, sha256Hex: String) -> Bool {
        guard
            send([
                "op": "project_mcp_trust_approve",
                "project_id": projectId,
                "sha256_hex": sha256Hex,
            ]) != nil
        else { return false }
        onStatus?("Approved repository .mcp.json")
        refresh()
        return true
    }

    @discardableResult
    public func revokeProjectMcpTrust(projectId: String) -> Bool {
        guard
            send([
                "op": "project_mcp_trust_revoke",
                "project_id": projectId,
            ]) != nil
        else { return false }
        onStatus?("Revoked repository .mcp.json trust")
        refresh()
        return true
    }

    // MARK: Threads & Runs

    @discardableResult
    public func createThread(
        projectId: String,
        title: String? = nil,
        driver: String? = nil,
        model: String? = nil,
        worktreeMode: String? = nil,
        interactionMode: String = "default",
        reasoningEffort: String = "medium",
        environmentId: String? = nil,
        remoteProjectId: String? = nil
    ) -> SparksThread? {
        struct Reply: Decodable { let thread: SparksThread }
        var payload: [String: Any] = [
            "op": "thread_create",
            "project_id": projectId,
            "interaction_mode": interactionMode,
            "reasoning_effort": reasoningEffort,
        ]
        if let title, !title.isEmpty { payload["title"] = title }
        if let driver, !driver.isEmpty { payload["driver"] = driver }
        if let model, !model.isEmpty { payload["model"] = model }
        if let worktreeMode, !worktreeMode.isEmpty { payload["worktree_mode"] = worktreeMode }
        if let environmentId, !environmentId.isEmpty { payload["environment_id"] = environmentId }
        if let remoteProjectId, !remoteProjectId.isEmpty { payload["remote_project_id"] = remoteProjectId }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        refresh()
        return reply.thread
    }

    public func threadDetail(threadId: String, includeDiff: Bool = false) -> SparksThreadDetail? {
        guard
            let raw = send([
                "op": "thread_get",
                "thread_id": threadId,
                "include_diff": includeDiff,
            ])
        else { return nil }
        return SparksJSON.decode(SparksThreadDetail.self, raw)
    }

    @discardableResult
    public func updateThread(
        threadId: String,
        title: String? = nil,
        pinned: Bool? = nil,
        archived: Bool? = nil,
        unread: Bool? = nil,
        approvalPolicy: String? = nil,
        interactionMode: String? = nil,
        reasoningEffort: String? = nil
    ) -> Bool {
        var payload: [String: Any] = ["op": "thread_update", "thread_id": threadId]
        if let title { payload["title"] = title }
        if let pinned { payload["pinned"] = pinned }
        if let archived { payload["archived"] = archived }
        if let unread { payload["unread"] = unread }
        if let approvalPolicy { payload["approval_policy"] = approvalPolicy }
        if let interactionMode { payload["interaction_mode"] = interactionMode }
        if let reasoningEffort { payload["reasoning_effort"] = reasoningEffort }
        guard send(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func switchDriver(threadId: String, driver: String, model: String? = nil) -> Bool {
        var payload: [String: Any] = [
            "op": "thread_switch_driver",
            "thread_id": threadId,
            "driver": driver,
        ]
        if let model { payload["model"] = model }
        guard send(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func deleteThread(threadId: String, force: Bool = false) -> Bool {
        guard send(["op": "thread_delete", "thread_id": threadId, "force": force]) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func promoteFromChat(chatId: String, projectId: String) -> SparksThread? {
        struct Reply: Decodable { let thread: SparksThread }
        guard
            let raw = send([
                "op": "thread_promote_from_chat",
                "chat_id": chatId,
                "project_id": projectId,
            ]), let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.thread
    }

    @discardableResult
    public func startRun(
        threadId: String,
        prompt: String,
        interactionMode: String? = nil,
        reasoningEffort: String? = nil
    ) -> SparksRun? {
        struct Reply: Decodable { let run: SparksRun }
        var payload: [String: Any] = [
            "op": "run_start",
            "thread_id": threadId,
            "prompt": prompt,
        ]
        if let interactionMode { payload["interaction_mode"] = interactionMode }
        if let reasoningEffort { payload["reasoning_effort"] = reasoningEffort }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return nil }
        refresh()
        return reply.run
    }

    @discardableResult
    public func cancelRun(threadId: String, cascadeChildren: Bool = false) -> Bool {
        guard
            send([
                "op": "run_cancel",
                "thread_id": threadId,
                "cascade_children": cascadeChildren,
            ]) != nil
        else { return false }
        refresh()
        return true
    }

    // MARK: Approvals & Zero-Persistence Secrets

    @discardableResult
    public func decideApproval(approvalId: String, decision: String) -> Bool {
        guard
            send([
                "op": "approval_decide",
                "approval_id": approvalId,
                "decision": decision,
            ]) != nil
        else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func submitSecret(runId: String, requestId: String, value: String) -> Bool {
        send([
            "op": "secret_submit",
            "run_id": runId,
            "request_id": requestId,
            "value": value,
        ]) != nil
    }

    @discardableResult
    public func denySecret(runId: String, requestId: String) -> Bool {
        send([
            "op": "secret_deny",
            "run_id": runId,
            "request_id": requestId,
        ]) != nil
    }

    // MARK: Subagents & Multi-Model Review

    public func childThreads(parentThreadId: String) -> [SparksChildThread] {
        struct Reply: Decodable { let children: [SparksChildThread] }
        guard let raw = send(["op": "thread_children", "parent_thread_id": parentThreadId]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return [] }
        return reply.children
    }

    @discardableResult
    public func delegateChild(
        parentThreadId: String,
        prompt: String,
        role: String,
        driver: String? = nil,
        model: String? = nil,
        isolation: String = "shared",
        environmentId: String? = nil,
        remoteProjectId: String? = nil,
        wakeParent: Bool? = nil
    ) -> Bool {
        var payload: [String: Any] = [
            "op": "thread_delegate",
            "parent_thread_id": parentThreadId,
            "prompt": prompt,
            "role": role,
            "isolation": isolation,
        ]
        if let driver, !driver.isEmpty { payload["driver"] = driver }
        if let model, !model.isEmpty { payload["model"] = model }
        if let environmentId, !environmentId.isEmpty { payload["environment_id"] = environmentId }
        if let remoteProjectId, !remoteProjectId.isEmpty { payload["remote_project_id"] = remoteProjectId }
        if let wakeParent { payload["wake_parent"] = wakeParent }
        guard send(payload) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func cancelChild(childThreadId: String) -> Bool {
        guard send(["op": "child_cancel", "child_thread_id": childThreadId]) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func runMultiReview(threadId: String, reviewers: [(label: String, driver: String, model: String)]) -> Bool {
        let items: [[String: Any]] = reviewers.map {
            ["label": $0.label, "driver": $0.driver, "model": $0.model]
        }
        guard
            send([
                "op": "run_multi_review",
                "thread_id": threadId,
                "reviewers": items,
            ]) != nil
        else { return false }
        onStatus?("Launched \(reviewers.count) parallel reviewer(s)")
        refresh()
        return true
    }

    // MARK: Diff, Worktree & Pull Requests

    public func diffSummary(threadId: String) -> SparksDiffSummary? {
        guard let raw = send(["op": "diff_summary", "thread_id": threadId]) else { return nil }
        return SparksJSON.decode(SparksDiffSummary.self, raw)
    }

    public func diffFile(threadId: String, path: String) -> SparksDiffFilePatch? {
        guard let raw = send(["op": "diff_file", "thread_id": threadId, "path": path]) else { return nil }
        return SparksJSON.decode(SparksDiffFilePatch.self, raw)
    }

    @discardableResult
    public func commitWorktree(threadId: String, message: String) -> Bool {
        guard send(["op": "worktree_commit", "thread_id": threadId, "message": message]) != nil else { return false }
        onStatus?("Committed worktree changes")
        refresh()
        return true
    }

    @discardableResult
    public func discardWorktree(threadId: String) -> Bool {
        guard send(["op": "worktree_discard", "thread_id": threadId]) != nil else { return false }
        onStatus?("Discarded worktree changes")
        refresh()
        return true
    }

    @discardableResult
    public func linkPullRequest(threadId: String, url: String) -> Bool {
        guard send(["op": "thread_link_pr", "thread_id": threadId, "url": url]) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func refreshPullRequestStatus(threadId: String) -> SparksPrSnapshot? {
        struct Reply: Decodable { let pr: SparksPrSnapshot }
        guard let raw = send(["op": "pr_status", "thread_id": threadId]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.pr
    }

    @discardableResult
    public func createPullRequest(threadId: String, title: String, body: String, draft: Bool) -> String? {
        struct Reply: Decodable { let url: String }
        guard
            let raw = send([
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

    // MARK: Skills & Automations

    public func listSkills(projectId: String?) -> [SparksSkillSummary] {
        struct Reply: Decodable { let skills: [SparksSkillSummary] }
        var payload: [String: Any] = ["op": "skills_list"]
        if let projectId { payload["project_id"] = projectId }
        guard let raw = send(payload), let reply = SparksJSON.decode(Reply.self, raw) else { return [] }
        return reply.skills
    }

    public func saveAutomation(
        projectId: String,
        name: String,
        prompt: String,
        driver: String,
        everySecs: UInt64,
        approvalPolicy: String
    ) -> Bool {
        guard
            send([
                "op": "automation_save",
                "project_id": projectId,
                "name": name,
                "prompt": prompt,
                "driver": driver,
                "approval_policy": approvalPolicy,
                "schedule": ["kind": "interval", "every_secs": everySecs],
                "enabled": true,
            ]) != nil
        else { return false }
        onStatus?("Saved automation")
        refresh()
        return true
    }

    @discardableResult
    public func toggleAutomation(id: String, enabled: Bool) -> Bool {
        guard send(["op": "automation_toggle", "id": id, "enabled": enabled]) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func deleteAutomation(id: String) -> Bool {
        guard send(["op": "automation_delete", "id": id]) != nil else { return false }
        refresh()
        return true
    }

    @discardableResult
    public func runAutomationNow(id: String) -> String? {
        struct Reply: Decodable {
            let threadId: String
            enum CodingKeys: String, CodingKey { case threadId = "thread_id" }
        }
        guard let raw = send(["op": "automation_run_now", "id": id]),
            let reply = SparksJSON.decode(Reply.self, raw)
        else { return nil }
        refresh()
        return reply.threadId
    }

    // MARK: Internal Bridge

    func send(_ payload: [String: Any]) -> String? {
        guard let core, let json = SparksJSON.encodeObject(payload) else { return nil }
        do {
            let reply = try core.agentsCommandJSON(json)
            errorText = nil
            return reply
        } catch {
            errorText = error.message
            log.write(.info, "Flash Sparks command failed: \(error.kind)")
            return nil
        }
    }

    /// Executes a potentially blocking remote network command on a global background queue (never
    /// pinning `@MainActor` or the Swift cooperative thread pool) and updates observable error state
    /// back on `@MainActor`. Pass `suppressError: true` for passive background metadata refreshes so
    /// they never clobber user-facing command errors.
    func sendAsync(_ payload: [String: Any], suppressError: Bool = false) async -> String? {
        guard let core, let json = SparksJSON.encodeObject(payload) else { return nil }
        let outcome: (reply: String?, message: String?, kind: String?) = await withCheckedContinuation { cont in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    cont.resume(returning: (try core.agentsCommandJSON(json), nil, nil))
                } catch let err as FlashError {
                    cont.resume(returning: (nil, err.message, "\(err.kind)"))
                } catch {
                    cont.resume(returning: (nil, error.localizedDescription, "unknown"))
                }
            }
        }
        if let reply = outcome.reply {
            if !suppressError { errorText = nil }
            return reply
        }
        if !suppressError {
            errorText = outcome.message
            if let kind = outcome.kind {
                log.write(.info, "Flash Sparks async command failed: \(kind)")
            }
        }
        return nil
    }
}
