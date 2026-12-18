import Foundation

/// Sidebar navigation tabs inside the standalone Flash Sparks window.
public enum SparksSidebarTab: String, CaseIterable, Identifiable, Sendable {
    case threads = "Threads"
    case mcp = "MCP"
    case automations = "Automations"
    case skills = "Skills"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .threads: return "bubble.left.and.text.bubble.right"
        case .mcp: return "server.rack"
        case .automations: return "clock.arrow.2.circlepath"
        case .skills: return "wand.and.stars"
        }
    }
}

/// Right collapsible drawer tabs inside Flash Sparks.
public enum SparksRightTab: String, CaseIterable, Identifiable, Sendable {
    case changes = "Changes"
    case subagents = "Subagents"
    case terminal = "Terminal"

    public var id: String { rawValue }

    public var symbol: String {
        switch self {
        case .changes: return "doc.text.magnifyingglass"
        case .subagents: return "point.3.connected.trianglepath.dotted"
        case .terminal: return "terminal"
        }
    }
}

/// Thread inbox filter pills in the left sidebar.
public enum SparksInboxFilter: String, CaseIterable, Identifiable, Sendable {
    case all = "All"
    case running = "Running"
    case approval = "Approval"
    case unread = "Unread"

    public var id: String { rawValue }
}

/// Core `[agents]` settings slice returned in `agentsStateJSON()`.
public struct SparksSettings: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var defaultDriver: String
    public var defaultModel: String
    public var defaultProvider: String
    public var defaultWorktreeMode: String
    public var maxConcurrentRuns: Int
    public var maxStepsPerRun: Int
    public var runTimeoutMs: UInt64
    public var ambientHudEnabled: Bool
    public var mcpBridgeEnabled: Bool
    public var retentionDays: Int
    public var remoteDaemonEnabled: Bool
    public var remoteDaemonPort: UInt16
    public var remoteTailscalePort: UInt16
    public var remotePolicyCeiling: String
    public var remoteAutoWakeParent: Bool

    enum CodingKeys: String, CodingKey {
        case enabled
        case defaultDriver = "default_driver"
        case defaultModel = "default_model"
        case defaultProvider = "default_provider"
        case defaultWorktreeMode = "default_worktree_mode"
        case maxConcurrentRuns = "max_concurrent_runs"
        case maxStepsPerRun = "max_steps_per_run"
        case runTimeoutMs = "run_timeout_ms"
        case ambientHudEnabled = "ambient_hud_enabled"
        case mcpBridgeEnabled = "mcp_bridge_enabled"
        case retentionDays = "retention_days"
        case remoteDaemonEnabled = "remote_daemon_enabled"
        case remoteDaemonPort = "remote_daemon_port"
        case remoteTailscalePort = "remote_tailscale_port"
        case remotePolicyCeiling = "remote_policy_ceiling"
        case remoteAutoWakeParent = "remote_auto_wake_parent"
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decode(Bool.self, forKey: .enabled)
        defaultDriver = try c.decode(String.self, forKey: .defaultDriver)
        defaultModel = try c.decode(String.self, forKey: .defaultModel)
        defaultProvider = try c.decode(String.self, forKey: .defaultProvider)
        defaultWorktreeMode = try c.decode(String.self, forKey: .defaultWorktreeMode)
        maxConcurrentRuns = try c.decode(Int.self, forKey: .maxConcurrentRuns)
        maxStepsPerRun = try c.decode(Int.self, forKey: .maxStepsPerRun)
        runTimeoutMs = try c.decode(UInt64.self, forKey: .runTimeoutMs)
        ambientHudEnabled = try c.decode(Bool.self, forKey: .ambientHudEnabled)
        mcpBridgeEnabled = try c.decode(Bool.self, forKey: .mcpBridgeEnabled)
        retentionDays = try c.decode(Int.self, forKey: .retentionDays)
        remoteDaemonEnabled = try c.decodeIfPresent(Bool.self, forKey: .remoteDaemonEnabled) ?? false
        remoteDaemonPort = try c.decodeIfPresent(UInt16.self, forKey: .remoteDaemonPort) ?? 8139
        remoteTailscalePort = try c.decodeIfPresent(UInt16.self, forKey: .remoteTailscalePort) ?? 18443
        remotePolicyCeiling = try c.decodeIfPresent(String.self, forKey: .remotePolicyCeiling) ?? "workspace_auto"
        remoteAutoWakeParent = try c.decodeIfPresent(Bool.self, forKey: .remoteAutoWakeParent) ?? true
    }
}

/// Compact approval preview embedded in ambient presence.
public struct SparksPresenceApprovalPreview: Codable, Equatable, Sendable {
    public var approvalId: String
    public var threadId: String
    public var environmentId: String?
    public var toolName: String
    public var risk: String
    public var canAllowThread: Bool

    enum CodingKeys: String, CodingKey {
        case approvalId = "approval_id"
        case threadId = "thread_id"
        case environmentId = "environment_id"
        case toolName = "tool_name"
        case risk
        case canAllowThread = "can_allow_thread"
    }
}

/// Path-free, secret-free ambient presence summary for Menu Bar and opt-in HUD pill.
public struct SparksPresence: Codable, Equatable, Sendable {
    public var attention: String
    public var runningCount: Int
    public var pendingApprovalCount: Int
    public var completedUnreadCount: Int
    public var failedUnreadCount: Int
    public var primaryThreadId: String?
    public var pillTitle: String
    public var pillSubtitle: String
    public var pendingApproval: SparksPresenceApprovalPreview?

    enum CodingKeys: String, CodingKey {
        case attention
        case runningCount = "running_count"
        case pendingApprovalCount = "pending_approval_count"
        case completedUnreadCount = "completed_unread_count"
        case failedUnreadCount = "failed_unread_count"
        case primaryThreadId = "primary_thread_id"
        case pillTitle = "pill_title"
        case pillSubtitle = "pill_subtitle"
        case pendingApproval = "pending_approval"
    }

    public var pillLabel: String { pillTitle }
    public var topApproval: SparksPresenceApprovalPreview? { pendingApproval }
    public var isIdle: Bool { attention == "idle" }
    public var needsApproval: Bool { attention == "needs_approval" }
}

/// Registered git repository / folder workspace.
public struct SparksProject: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var rootPath: String
    public var defaultBranch: String
    public var worktreeMode: String
    public var approvalPolicy: String
    public var defaultDriver: String
    public var defaultModel: String
    public var mcpWriteEnabled: Bool
    public var environmentId: String
    public var gitRemoteNorm: String?
    public var remoteExposed: Bool?
    public var createdAtMs: Int64
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id, name
        case rootPath = "root_path"
        case defaultBranch = "default_branch"
        case worktreeMode = "worktree_mode"
        case approvalPolicy = "approval_policy"
        case defaultDriver = "default_driver"
        case defaultModel = "default_model"
        case mcpWriteEnabled = "mcp_write_enabled"
        case environmentId = "environment_id"
        case gitRemoteNorm = "git_remote_norm"
        case remoteExposed = "remote_exposed"
        case createdAtMs = "created_at_ms"
        case updatedAtMs = "updated_at_ms"
    }

    public var isRemoteExposed: Bool { remoteExposed ?? true }

    /// True for real local workspaces; false for virtual mirrored remote projects.
    public var isLocalWorkspace: Bool {
        (environmentId.isEmpty || environmentId == "local") && !rootPath.isEmpty
    }
}

/// Persistent Flash Sparks thread (root or delegated child).
public struct SparksThread: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var projectId: String
    public var parentThreadId: String?
    public var environmentId: String?
    public var remoteThreadId: String?
    public var remoteRunId: String?
    public var wakeParent: Bool?
    public var role: String?
    public var title: String
    public var status: String
    public var driver: String
    public var model: String
    public var interactionMode: String?
    public var reasoningEffort: String?
    public var worktreeMode: String
    public var approvalPolicy: String
    public var worktreePath: String?
    public var branchName: String?
    public var baseCommit: String?
    public var hasSession: Bool?
    public var linkedPrUrl: String?
    public var prWatchEnabled: Bool?
    public var prLastStateJson: String?
    public var unread: Bool
    public var pinned: Bool
    public var archived: Bool
    public var createdAtMs: Int64
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id
        case projectId = "project_id"
        case parentThreadId = "parent_thread_id"
        case environmentId = "environment_id"
        case remoteThreadId = "remote_thread_id"
        case remoteRunId = "remote_run_id"
        case wakeParent = "wake_parent"
        case role, title, status, driver, model
        case interactionMode = "interaction_mode"
        case reasoningEffort = "reasoning_effort"
        case worktreeMode = "worktree_mode"
        case approvalPolicy = "approval_policy"
        case worktreePath = "worktree_path"
        case branchName = "branch_name"
        case baseCommit = "base_commit"
        case hasSession = "has_session"
        case linkedPrUrl = "linked_pr_url"
        case prWatchEnabled = "pr_watch_enabled"
        case prLastStateJson = "pr_last_state_json"
        case unread, pinned, archived
        case createdAtMs = "created_at_ms"
        case updatedAtMs = "updated_at_ms"
    }

    public var effectiveEnvironmentId: String {
        guard let eid = environmentId, !eid.isEmpty else { return "local" }
        return eid
    }

    public var isRemote: Bool { effectiveEnvironmentId != "local" }
    public var effectiveMode: String { interactionMode ?? "default" }
    public var effectiveEffort: String { reasoningEffort ?? "medium" }
    public var isRunning: Bool { status == "running" || status == "waiting_approval" }

    public var parsedPrSnapshot: SparksPrSnapshot? {
        guard let raw = prLastStateJson, let data = raw.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(SparksPrSnapshot.self, from: data)
    }
}

/// One executed turn inside a thread.
public struct SparksRun: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var threadId: String
    public var driver: String
    public var model: String
    public var interactionMode: String?
    public var reasoningEffort: String?
    public var status: String
    public var prompt: String
    public var errorMessage: String?
    public var inputTokens: UInt64
    public var outputTokens: UInt64
    public var startedAtMs: Int64
    public var finishedAtMs: Int64?

    enum CodingKeys: String, CodingKey {
        case id
        case threadId = "thread_id"
        case driver, model
        case interactionMode = "interaction_mode"
        case reasoningEffort = "reasoning_effort"
        case status, prompt
        case errorMessage = "error_message"
        case inputTokens = "input_tokens"
        case outputTokens = "output_tokens"
        case startedAtMs = "started_at_ms"
        case finishedAtMs = "finished_at_ms"
    }
}

/// Pending or resolved tool approval record.
public struct SparksApproval: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var runId: String
    public var threadId: String
    public var callId: String
    public var toolName: String
    public var source: String
    public var risk: String
    public var summary: String
    public var canAllowThread: Bool
    public var decision: String
    public var createdAtMs: Int64
    public var resolvedAtMs: Int64?

    enum CodingKeys: String, CodingKey {
        case id
        case runId = "run_id"
        case threadId = "thread_id"
        case callId = "call_id"
        case toolName = "tool_name"
        case source, risk, summary
        case canAllowThread = "can_allow_thread"
        case decision
        case createdAtMs = "created_at_ms"
        case resolvedAtMs = "resolved_at_ms"
    }

    public var isPending: Bool { decision == "pending" }
}

/// Scheduled automation record (`interval`, `cron`, `one_shot`).
public struct SparksAutomation: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var projectId: String
    public var name: String
    public var prompt: String
    public var driver: String
    public var model: String
    public var approvalPolicy: String
    public var missPolicy: String
    public var enabled: Bool
    public var nextRunAtMs: Int64?
    public var lastRunAtMs: Int64?
    public var lastThreadId: String?

    enum CodingKeys: String, CodingKey {
        case id
        case projectId = "project_id"
        case name, prompt, driver, model
        case approvalPolicy = "approval_policy"
        case missPolicy = "miss_policy"
        case enabled
        case nextRunAtMs = "next_run_at_ms"
        case lastRunAtMs = "last_run_at_ms"
        case lastThreadId = "last_thread_id"
    }
}

/// Counts summary inside `SparksState`.
public struct SparksCounts: Codable, Equatable, Sendable {
    public var projects: Int
    public var threads: Int
    public var archivedThreads: Int
    public var activeRuns: Int
    public var pendingApprovals: Int
    public var enabledAutomations: Int

    enum CodingKeys: String, CodingKey {
        case projects, threads
        case archivedThreads = "archived_threads"
        case activeRuns = "active_runs"
        case pendingApprovals = "pending_approvals"
        case enabledAutomations = "enabled_automations"
    }
}

/// Top-level redacted state returned by `core.agentsStateJSON()`.
public struct SparksState: Codable, Equatable, Sendable {
    public var enabled: Bool
    public var settings: SparksSettings
    public var presence: SparksPresence
    public var projects: [SparksProject]
    public var inbox: [SparksThread]
    public var pendingApprovals: [SparksApproval]
    public var activeRunIds: [String]
    public var automations: [SparksAutomation]
    public var environments: [SparksEnvironment]
    public var projectLinks: [SparksProjectLink]
    public var remoteHostRunning: Bool
    public var tailscaleServeUrl: String?
    public var pendingPairApprovals: [SparksPendingPairApproval]
    public var counts: SparksCounts
    public var schedulerRunning: Bool

    enum CodingKeys: String, CodingKey {
        case enabled, settings, presence, projects, inbox
        case pendingApprovals = "pending_approvals"
        case activeRunIds = "active_run_ids"
        case automations
        case environments
        case projectLinks = "project_links"
        case remoteHostRunning = "remote_host_running"
        case tailscaleServeUrl = "tailscale_serve_url"
        case pendingPairApprovals = "pending_pair_approvals"
        case counts
        case schedulerRunning = "scheduler_running"
    }

    public init(from decoder: any Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        enabled = try c.decode(Bool.self, forKey: .enabled)
        settings = try c.decode(SparksSettings.self, forKey: .settings)
        presence = try c.decode(SparksPresence.self, forKey: .presence)
        projects = try c.decode([SparksProject].self, forKey: .projects)
        inbox = try c.decode([SparksThread].self, forKey: .inbox)
        pendingApprovals = try c.decode([SparksApproval].self, forKey: .pendingApprovals)
        activeRunIds = try c.decode([String].self, forKey: .activeRunIds)
        automations = try c.decode([SparksAutomation].self, forKey: .automations)
        environments = try c.decodeIfPresent([SparksEnvironment].self, forKey: .environments) ?? []
        projectLinks = try c.decodeIfPresent([SparksProjectLink].self, forKey: .projectLinks) ?? []
        remoteHostRunning = try c.decodeIfPresent(Bool.self, forKey: .remoteHostRunning) ?? false
        tailscaleServeUrl = try c.decodeIfPresent(String.self, forKey: .tailscaleServeUrl)
        pendingPairApprovals =
            try c.decodeIfPresent([SparksPendingPairApproval].self, forKey: .pendingPairApprovals) ?? []
        counts = try c.decode(SparksCounts.self, forKey: .counts)
        schedulerRunning = try c.decode(Bool.self, forKey: .schedulerRunning)
    }
}

/// Unified streaming event emitted during an agent run.
public struct SparksAgentEvent: Codable, Equatable, Identifiable, Sendable {
    public var type: String
    public var runId: String?
    public var threadId: String?
    public var status: String?
    public var detail: String?
    public var delta: String?
    public var callId: String?
    public var toolName: String?
    public var source: String?
    public var risk: String?
    public var summary: String?
    public var ok: Bool?
    public var durationMs: UInt64?
    public var outputSummary: String?
    public var code: String?
    public var message: String?
    public var requestId: String?
    public var label: String?
    public var reason: String?
    public var delivery: String?
    public var envKey: String?
    public var fulfilled: Bool?
    public var childThreadId: String?
    public var childRunId: String?
    public var role: String?
    public var driver: String?
    public var model: String?
    public var projectId: String?
    public var relPath: String?
    public var sha256Hex: String?
    public var serverCount: UInt32?

    public var id: String {
        "\(type)-\(runId ?? "")-\(callId ?? requestId ?? childRunId ?? sha256Hex ?? "")-\(durationMs ?? 0)"
    }

    enum CodingKeys: String, CodingKey {
        case type
        case runId = "run_id"
        case threadId = "thread_id"
        case status, detail, delta
        case callId = "call_id"
        case toolName = "tool_name"
        case source, risk, summary, ok
        case durationMs = "duration_ms"
        case outputSummary = "output_summary"
        case code, message
        case requestId = "request_id"
        case label, reason, delivery
        case envKey = "env_key"
        case fulfilled
        case childThreadId = "child_thread_id"
        case childRunId = "child_run_id"
        case role, driver, model
        case projectId = "project_id"
        case relPath = "rel_path"
        case sha256Hex = "sha256_hex"
        case serverCount = "server_count"
    }
}

/// Full thread detail returned by `thread_get`.
public struct SparksThreadDetail: Codable, Equatable, Sendable {
    public var thread: SparksThread
    public var project: SparksProject?
    public var runs: [SparksRun]
    public var approvals: [SparksApproval]
    public var eventsByRun: [String: [SparksAgentEvent]]
    public var liveEvents: [String: [SparksAgentEvent]]
    public var liveText: [String: String]
    public var diff: SparksDiffSummary?

    enum CodingKeys: String, CodingKey {
        case thread, project, runs, approvals
        case eventsByRun = "events_by_run"
        case liveEvents = "live_events"
        case liveText = "live_text"
        case diff
    }

    /// Merges persisted SQLite events (`eventsByRun`) with the in-memory live tail (`liveEvents`)
    /// without duplicating overlapping events.
    public func mergedEvents(forRunId runId: String) -> [SparksAgentEvent] {
        let persisted = eventsByRun[runId] ?? []
        let live = liveEvents[runId] ?? []
        if persisted.isEmpty { return live }
        if live.isEmpty { return persisted }
        if live.count <= persisted.count {
            let maxStart = persisted.count - live.count
            for start in stride(from: maxStart, through: 0, by: -1) {
                if persisted[start..<(start + live.count)].elementsEqual(live) {
                    return persisted
                }
            }
        }
        let maxOverlap = min(persisted.count, live.count)
        for overlap in stride(from: maxOverlap, through: 1, by: -1) {
            if persisted.suffix(overlap).elementsEqual(live.prefix(overlap)) {
                return persisted + Array(live.dropFirst(overlap))
            }
        }
        return persisted + live
    }

    /// Preserves previously hydrated remote conversation history (`runs` and `eventsByRun`) when a
    /// local `sync_remote: false` refresh arrives on a streaming/state-change tick.
    public func mergingHydratedHistory(from previous: SparksThreadDetail?) -> SparksThreadDetail {
        guard thread.isRemote, let previous, previous.thread.id == thread.id else {
            return self
        }
        guard !previous.runs.isEmpty || !previous.eventsByRun.isEmpty else {
            return self
        }
        var mergedRuns = previous.runs
        var indexById: [String: Int] = [:]
        for (idx, run) in mergedRuns.enumerated() {
            indexById[run.id] = idx
        }
        for run in runs {
            if let idx = indexById[run.id] {
                mergedRuns[idx] = run
            } else {
                indexById[run.id] = mergedRuns.count
                mergedRuns.append(run)
            }
        }
        mergedRuns.sort { lhs, rhs in
            if lhs.startedAtMs != rhs.startedAtMs { return lhs.startedAtMs < rhs.startedAtMs }
            return lhs.id < rhs.id
        }

        var mergedEvents = previous.eventsByRun
        for (runId, events) in eventsByRun where !events.isEmpty {
            mergedEvents[runId] = events
        }

        return SparksThreadDetail(
            thread: thread,
            project: project ?? previous.project,
            runs: mergedRuns,
            approvals: approvals,
            eventsByRun: mergedEvents,
            liveEvents: liveEvents,
            liveText: liveText,
            diff: diff
        )
    }
}

/// Workspace diff summary returned by `diff_summary` / `thread_get(include_diff: true)`.
public struct SparksDiffFileEntry: Codable, Equatable, Identifiable, Sendable {
    public var path: String
    public var status: String
    public var insertions: UInt32
    public var deletions: UInt32
    public var isBinary: Bool

    public var id: String { path }

    enum CodingKeys: String, CodingKey {
        case path, status, insertions, deletions
        case isBinary = "is_binary"
    }
}

public struct SparksDiffSummary: Codable, Equatable, Sendable {
    public var files: [SparksDiffFileEntry]
    public var totalInsertions: UInt32
    public var totalDeletions: UInt32

    enum CodingKeys: String, CodingKey {
        case files
        case totalInsertions = "total_insertions"
        case totalDeletions = "total_deletions"
    }
}

public struct SparksDiffFilePatch: Codable, Equatable, Sendable {
    public var path: String
    public var status: String
    public var isBinary: Bool
    public var truncated: Bool
    public var patch: String

    enum CodingKeys: String, CodingKey {
        case path, status
        case isBinary = "is_binary"
        case truncated, patch
    }
}

/// Driver availability item returned by `driver_status`.
public struct SparksDriverInfo: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var label: String
    public var available: Bool
}

/// Discovered `SKILL.md` summary returned by `skills_list`.
public struct SparksSkillSummary: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var name: String
    public var description: String
    public var scope: String
}

/// Project MCP scope & repo `.mcp.json` trust status returned by `project_mcp_status`.
public struct SparksProjectMcpOverride: Codable, Equatable, Identifiable, Sendable {
    public var projectId: String
    public var serverName: String
    public var enabled: Bool
    public var updatedAtMs: Int64

    public var id: String { "\(projectId):\(serverName)" }

    enum CodingKeys: String, CodingKey {
        case projectId = "project_id"
        case serverName = "server_name"
        case enabled
        case updatedAtMs = "updated_at_ms"
    }
}

public struct SparksRepoMcpTransport: Codable, Equatable, Sendable {
    public var transport: String
    public var command: String?
    public var args: [String]?
    public var envKeys: [String]?
    public var url: String?
    public var headerKeys: [String]?

    enum CodingKeys: String, CodingKey {
        case transport, command, args, url
        case envKeys = "env_keys"
        case headerKeys = "header_keys"
    }
}

public struct SparksRepoMcpServerEntry: Codable, Equatable, Identifiable, Sendable {
    public var name: String
    public var transport: SparksRepoMcpTransport

    public var id: String { name }
}

public struct SparksRepoMcpManifest: Codable, Equatable, Sendable {
    public var relPath: String
    public var sha256Hex: String
    public var servers: [SparksRepoMcpServerEntry]

    enum CodingKeys: String, CodingKey {
        case relPath = "rel_path"
        case sha256Hex = "sha256_hex"
        case servers
    }
}

public struct SparksProjectMcpStatus: Codable, Equatable, Sendable {
    public var projectId: String
    public var globalEnabledServers: [String]
    public var overrides: [SparksProjectMcpOverride]
    public var activeServers: [String]
    public var repoManifestTrusted: Bool
    public var untrustedManifest: SparksRepoMcpManifest?

    enum CodingKeys: String, CodingKey {
        case projectId = "project_id"
        case globalEnabledServers = "global_enabled_servers"
        case overrides
        case activeServers = "active_servers"
        case repoManifestTrusted = "repo_manifest_trusted"
        case untrustedManifest = "untrusted_manifest"
    }
}

/// Direct delegated child thread summary returned by `thread_children`.
public struct SparksChildThread: Codable, Equatable, Identifiable, Sendable {
    public var id: String
    public var role: String
    public var title: String
    public var status: String
    public var driver: String
    public var model: String
    public var interactionMode: String
    public var reasoningEffort: String
    public var latestRunId: String?
    public var latestRunStatus: String?
    public var summaryExcerpt: String
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case id, role, title, status, driver, model
        case interactionMode = "interaction_mode"
        case reasoningEffort = "reasoning_effort"
        case latestRunId = "latest_run_id"
        case latestRunStatus = "latest_run_status"
        case summaryExcerpt = "summary_excerpt"
        case updatedAtMs = "updated_at_ms"
    }
}

/// GitHub Pull Request status snapshot returned by `pr_status` or stored on `SparksThread`.
public struct SparksPrSnapshot: Codable, Equatable, Sendable {
    public var url: String
    public var state: String
    public var headSha: String
    public var checksState: String
    public var reviewDecision: String
    public var checksPassed: UInt32
    public var checksPending: UInt32
    public var checksFailed: UInt32
    public var updatedAtMs: Int64

    enum CodingKeys: String, CodingKey {
        case url, state
        case headSha = "head_sha"
        case checksState = "checks_state"
        case reviewDecision = "review_decision"
        case checksPassed = "checks_passed"
        case checksPending = "checks_pending"
        case checksFailed = "checks_failed"
        case updatedAtMs = "updated_at_ms"
    }
}

/// Minimal JSON decode/encode helpers for Flash Sparks commands.
public enum SparksJSON {
    public static func decode<T: Decodable>(_ type: T.Type, _ raw: String) -> T? {
        guard let data = raw.data(using: .utf8) else { return nil }
        return try? JSONDecoder().decode(type, from: data)
    }

    public static func encodeObject(_ dict: [String: Any]) -> String? {
        guard JSONSerialization.isValidJSONObject(dict),
            let data = try? JSONSerialization.data(withJSONObject: dict)
        else { return nil }
        return String(data: data, encoding: .utf8)
    }
}
