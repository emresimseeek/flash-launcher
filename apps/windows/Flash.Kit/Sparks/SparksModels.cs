namespace Flash.Kit.Sparks;

/// <summary>Core <c>[agents]</c> settings slice returned in <c>AgentsStateJson()</c>.</summary>
public sealed record SparksSettings(
    bool Enabled,
    string DefaultDriver,
    string DefaultModel,
    string DefaultProvider,
    string DefaultWorktreeMode,
    int MaxConcurrentRuns,
    int MaxStepsPerRun,
    ulong RunTimeoutMs,
    bool AmbientHudEnabled,
    bool McpBridgeEnabled,
    int RetentionDays,
    bool RemoteDaemonEnabled,
    ushort RemoteDaemonPort,
    ushort RemoteTailscalePort,
    string RemotePolicyCeiling,
    bool RemoteAutoWakeParent);

/// <summary>Compact approval preview embedded in ambient presence.</summary>
public sealed record SparksPresenceApprovalPreview(
    string ApprovalId,
    string ThreadId,
    string EnvironmentId,
    string ToolName,
    string Risk,
    bool CanAllowThread);

/// <summary>Path-free, secret-free ambient presence summary for Flash Island and Top Bar.</summary>
public sealed record SparksPresence(
    string Attention,
    int RunningCount,
    int PendingApprovalCount,
    int CompletedUnreadCount,
    int FailedUnreadCount,
    string? PrimaryThreadId,
    string PillTitle,
    string PillSubtitle,
    SparksPresenceApprovalPreview? PendingApproval)
{
    /// <summary>True when no agents require attention.</summary>
    public bool IsIdle => Attention == "idle";

    /// <summary>True when an approval request is awaiting user decision.</summary>
    public bool NeedsApproval => Attention == "needs_approval";
}

/// <summary>Registered local git repository or folder workspace.</summary>
public sealed record SparksProject(
    string Id,
    string Name,
    string RootPath,
    string DefaultBranch,
    string WorktreeMode,
    string ApprovalPolicy,
    string DefaultDriver,
    string DefaultModel,
    bool McpWriteEnabled,
    string EnvironmentId,
    string GitRemoteNorm,
    bool RemoteExposed,
    long CreatedAtMs,
    long UpdatedAtMs)
{
    /// <summary>True for real local workspaces; false for virtual mirrored remote projects.</summary>
    public bool IsLocalWorkspace =>
        (string.IsNullOrEmpty(EnvironmentId) || EnvironmentId == "local")
        && !string.IsNullOrEmpty(RootPath);
}

/// <summary>Persistent Flash Sparks thread (local root, delegated child, or remote proxy).</summary>
public sealed record SparksThread(
    string Id,
    string ProjectId,
    string? ParentThreadId,
    string EnvironmentId,
    string? RemoteThreadId,
    string? RemoteRunId,
    bool WakeParent,
    string Role,
    string Title,
    string Status,
    string Driver,
    string Model,
    string InteractionMode,
    string ReasoningEffort,
    string WorktreeMode,
    string ApprovalPolicy,
    string? WorktreePath,
    string? BranchName,
    string? BaseCommit,
    bool HasSession,
    string? LinkedPrUrl,
    bool PrWatchEnabled,
    string? PrLastStateJson,
    bool Unread,
    bool Pinned,
    bool Archived,
    long CreatedAtMs,
    long UpdatedAtMs)
{
    /// <summary>True when this thread targets a paired remote peer.</summary>
    public bool IsRemote => !string.IsNullOrEmpty(EnvironmentId) && EnvironmentId != "local";

    /// <summary>True while a run is actively executing or waiting on approval.</summary>
    public bool IsRunning => Status is "running" or "waiting_approval";
}

/// <summary>One executed turn inside a thread.</summary>
public sealed record SparksRun(
    string Id,
    string ThreadId,
    string Driver,
    string Model,
    string InteractionMode,
    string ReasoningEffort,
    string Status,
    string Prompt,
    string? ErrorMessage,
    ulong InputTokens,
    ulong OutputTokens,
    long StartedAtMs,
    long? FinishedAtMs);

/// <summary>Pending or resolved tool approval request.</summary>
public sealed record SparksApproval(
    string Id,
    string RunId,
    string ThreadId,
    string CallId,
    string ToolName,
    string Source,
    string Risk,
    string Summary,
    bool CanAllowThread,
    string Decision,
    long CreatedAtMs,
    long? ResolvedAtMs)
{
    /// <summary>True when the approval still awaits user action.</summary>
    public bool IsPending => Decision == "pending";
}

/// <summary>Unified streaming event emitted during a Sparks run.</summary>
public sealed record SparksAgentEvent(
    string Type,
    string? RunId,
    string? ThreadId,
    string? Status,
    string? Detail,
    string? Delta,
    string? CallId,
    string? ToolName,
    string? Summary,
    bool? Ok,
    ulong? DurationMs,
    string? OutputSummary,
    string? Message,
    string? RequestId,
    string? Label,
    string? Reason,
    string? Delivery,
    string? EnvKey,
    string? ChildThreadId,
    string? Role);

/// <summary>Pending zero-persistence masked secret request surfaced inline in a thread.</summary>
public sealed record SparksPendingSecretPrompt(
    string RunId,
    string RequestId,
    string Label,
    string Reason,
    string Delivery,
    string? EnvKey)
{
    /// <summary>Stable key isolating per-request masked input drafts.</summary>
    public string Key => $"{RunId}:{RequestId}";
}

/// <summary>Workspace diff file entry.</summary>
public sealed record SparksDiffFileEntry(
    string Path,
    string Status,
    uint Insertions,
    uint Deletions,
    bool IsBinary);

/// <summary>Workspace diff summary.</summary>
public sealed record SparksDiffSummary(
    IReadOnlyList<SparksDiffFileEntry> Files,
    uint TotalInsertions,
    uint TotalDeletions);

/// <summary>Unified diff patch for one changed file.</summary>
public sealed record SparksDiffFilePatch(
    string Path,
    string Status,
    bool IsBinary,
    bool Truncated,
    string Patch);

/// <summary>Full thread detail returned by <c>thread_get</c>.</summary>
public sealed record SparksThreadDetail(
    SparksThread Thread,
    SparksProject? Project,
    IReadOnlyList<SparksRun> Runs,
    IReadOnlyList<SparksApproval> Approvals,
    IReadOnlyDictionary<string, IReadOnlyList<SparksAgentEvent>> EventsByRun,
    IReadOnlyDictionary<string, IReadOnlyList<SparksAgentEvent>> LiveEvents,
    IReadOnlyDictionary<string, string> LiveText,
    SparksDiffSummary? Diff)
{
    /// <summary>Merges persisted SQLite events with the in-memory live tail without duplicating overlap.</summary>
    public IReadOnlyList<SparksAgentEvent> MergedEvents(string runId)
    {
        var persisted = EventsByRun.GetValueOrDefault(runId) ?? [];
        var live = LiveEvents.GetValueOrDefault(runId) ?? [];
        if (persisted.Count == 0)
        {
            return live;
        }
        if (live.Count == 0)
        {
            return persisted;
        }
        if (live.Count <= persisted.Count)
        {
            for (var start = persisted.Count - live.Count; start >= 0; start--)
            {
                var match = true;
                for (var i = 0; i < live.Count; i++)
                {
                    if (!Equals(persisted[start + i], live[i]))
                    {
                        match = false;
                        break;
                    }
                }
                if (match)
                {
                    return persisted;
                }
            }
        }
        var maxOverlap = Math.Min(persisted.Count, live.Count);
        for (var overlap = maxOverlap; overlap >= 1; overlap--)
        {
            var match = true;
            for (var i = 0; i < overlap; i++)
            {
                if (!Equals(persisted[persisted.Count - overlap + i], live[i]))
                {
                    match = false;
                    break;
                }
            }
            if (match)
            {
                var merged = new List<SparksAgentEvent>(persisted.Count + live.Count - overlap);
                merged.AddRange(persisted);
                for (var i = overlap; i < live.Count; i++)
                {
                    merged.Add(live[i]);
                }
                return merged;
            }
        }
        var combined = new List<SparksAgentEvent>(persisted.Count + live.Count);
        combined.AddRange(persisted);
        combined.AddRange(live);
        return combined;
    }

    /// <summary>Extracts unresolved secret prompts from currently active runs only.</summary>
    public IReadOnlyList<SparksPendingSecretPrompt> PendingSecretPrompts(IReadOnlySet<string> activeRunIds)
    {
        var order = new List<string>();
        var requested = new Dictionary<string, SparksPendingSecretPrompt>(StringComparer.Ordinal);
        var resolved = new HashSet<string>(StringComparer.Ordinal);
        foreach (var run in Runs)
        {
            if (run.Status is not ("running" or "waiting_approval") && !activeRunIds.Contains(run.Id))
            {
                continue;
            }
            foreach (var ev in MergedEvents(run.Id))
            {
                if (ev.Type == "secret_requested" && ev.RunId is { Length: > 0 } rid && ev.RequestId is { Length: > 0 } reqId)
                {
                    if (!requested.ContainsKey(reqId))
                    {
                        order.Add(reqId);
                    }
                    requested[reqId] = new SparksPendingSecretPrompt(
                        rid,
                        reqId,
                        ev.Label ?? "Secret",
                        ev.Reason ?? "Required by active command",
                        ev.Delivery ?? "env",
                        ev.EnvKey);
                }
                else if (ev.Type == "secret_resolved" && ev.RequestId is { Length: > 0 } resId)
                {
                    resolved.Add(resId);
                }
            }
        }
        var list = new List<SparksPendingSecretPrompt>();
        foreach (var reqId in order)
        {
            if (!resolved.Contains(reqId) && requested.TryGetValue(reqId, out var prompt))
            {
                list.Add(prompt);
            }
        }
        return list;
    }

    /// <summary>
    /// Preserves previously hydrated remote conversation history (<see cref="Runs"/> and
    /// <see cref="EventsByRun"/>) when a local <c>sync_remote: false</c> refresh arrives on a
    /// streaming or state-change tick.
    /// </summary>
    public SparksThreadDetail MergeHydratedHistory(SparksThreadDetail? previous)
    {
        if (!Thread.IsRemote || previous is null || previous.Thread.Id != Thread.Id)
        {
            return this;
        }
        if (previous.Runs.Count == 0 && previous.EventsByRun.Count == 0)
        {
            return this;
        }

        var mergedRuns = new List<SparksRun>(previous.Runs);
        var indexById = new Dictionary<string, int>(mergedRuns.Count, StringComparer.Ordinal);
        for (var i = 0; i < mergedRuns.Count; i++)
        {
            indexById[mergedRuns[i].Id] = i;
        }
        foreach (var run in Runs)
        {
            if (indexById.TryGetValue(run.Id, out var idx))
            {
                mergedRuns[idx] = run;
            }
            else
            {
                indexById[run.Id] = mergedRuns.Count;
                mergedRuns.Add(run);
            }
        }
        mergedRuns.Sort(static (a, b) =>
        {
            var cmp = a.StartedAtMs.CompareTo(b.StartedAtMs);
            return cmp != 0 ? cmp : StringComparer.Ordinal.Compare(a.Id, b.Id);
        });

        var mergedEvents = new Dictionary<string, IReadOnlyList<SparksAgentEvent>>(previous.EventsByRun, StringComparer.Ordinal);
        foreach (var kv in EventsByRun)
        {
            if (kv.Value.Count > 0)
            {
                mergedEvents[kv.Key] = kv.Value;
            }
        }

        return this with
        {
            Project = Project ?? previous.Project,
            Runs = mergedRuns,
            EventsByRun = mergedEvents,
        };
    }
}

/// <summary>Driver availability descriptor.</summary>
public sealed record SparksDriverInfo(string Id, string Label, bool Available);

/// <summary>Discovered <c>SKILL.md</c> summary.</summary>
public sealed record SparksSkillSummary(string Id, string Name, string Description, string Scope);

/// <summary>Scheduled automation record.</summary>
public sealed record SparksAutomation(
    string Id,
    string ProjectId,
    string Name,
    string Prompt,
    string Driver,
    string Model,
    string ApprovalPolicy,
    string MissPolicy,
    bool Enabled,
    long? NextRunAtMs,
    long? LastRunAtMs,
    string? LastThreadId);

/// <summary>Direct delegated child thread summary.</summary>
public sealed record SparksChildThread(
    string Id,
    string Role,
    string Title,
    string Status,
    string Driver,
    string Model,
    string InteractionMode,
    string ReasoningEffort,
    string? LatestRunId,
    string? LatestRunStatus,
    string SummaryExcerpt,
    long UpdatedAtMs);

/// <summary>Paired remote machine metadata (zero secrets stored here).</summary>
public sealed record SparksEnvironment(
    string Id,
    string Label,
    string Os,
    string Transport,
    string EndpointUrl,
    string FingerprintHex,
    string Status,
    long? LastSeenAtMs,
    long LastEventSeq,
    string RemoteMaxPolicy,
    bool AutoConnect,
    bool ShareLocalSessions,
    long CreatedAtMs,
    long UpdatedAtMs)
{
    /// <summary>True when the remote peer is online.</summary>
    public bool IsOnline => Status == "online";

    /// <summary>True when this machine can be targeted for outbound RPCs (excludes inbound-only host records).</summary>
    public bool IsOutboundReachable => !string.IsNullOrEmpty(EndpointUrl) && Status != "revoked";

    /// <summary>Short 16-hex-character fingerprint prefix for UI display.</summary>
    public string FingerprintShort => FingerprintHex.Length > 16 ? FingerprintHex[..16] : FingerprintHex;
}

/// <summary>Explicit mapping between a local project and a paired remote host project.</summary>
public sealed record SparksProjectLink(
    string LocalProjectId,
    string EnvironmentId,
    string RemoteProjectId,
    long UpdatedAtMs);

/// <summary>Incoming Host-side interactive Vaudenay visual SAS approval card.</summary>
public sealed record SparksPendingPairApproval(
    string PairId,
    string ClientEnvId,
    string ClientName,
    string ClientOs,
    string SasCode,
    string SasCode8,
    long ExpiresAtMs);

/// <summary>Live local Host daemon status returned by <c>env_host_status</c>.</summary>
public sealed record SparksHostStatus(
    bool Running,
    bool DaemonEnabled,
    ushort ConfiguredPort,
    ushort TailscalePort,
    ushort? LocalPort,
    string? LoopbackUrl,
    string? TailscaleHttpsUrl,
    string? EnvironmentId,
    string? FingerprintHex,
    string Os,
    string HostName,
    string RemotePolicyCeiling,
    IReadOnlyList<SparksPendingPairApproval> PendingPairApprovals);

/// <summary>Discovered Tailscale tailnet peer.</summary>
public sealed record SparksTailscalePeer(
    string Hostname,
    string? DnsName,
    string Os,
    string? Ipv4,
    bool Online)
{
    /// <summary>Builds the recommended HTTPS Tailscale Serve or direct endpoint URL for this peer.</summary>
    public string? SuggestedEndpoint(ushort tailscalePort)
    {
        if (!string.IsNullOrWhiteSpace(DnsName))
        {
            return $"https://{DnsName}:{tailscalePort}";
        }
        if (!string.IsNullOrWhiteSpace(Ipv4))
        {
            return $"http://{Ipv4}:8139";
        }
        return null;
    }
}

/// <summary>Result of probing local Tailscale daemon status.</summary>
public sealed record SparksTailscaleStatus(
    bool CliFound,
    bool Running,
    string? SelfIpv4,
    string? SelfDnsName,
    IReadOnlyList<SparksTailscalePeer> Peers);

/// <summary>Result of enabling dedicated private Tailscale Serve.</summary>
public sealed record SparksTailscaleServeInfo(
    string HttpsUrl,
    ushort HttpsPort,
    ushort LocalPort,
    bool FunnelEnabled);

/// <summary>Capabilities advertised by local or paired remote machine.</summary>
public sealed record SparksEnvCapabilities(
    string EnvironmentId,
    string FingerprintHex,
    string Os,
    string HostName,
    uint ProtocolVersion,
    string RemotePolicyCeiling,
    IReadOnlyList<SparksDriverInfo> Drivers,
    bool ShareLocalSessions = false,
    int ExposedProjectCount = 0,
    int SharedThreadCount = 0);

/// <summary>Result returned by <c>env_sync_sessions</c> after syncing a peer's T3 Connect sessions.</summary>
public sealed record SparksEnvSyncResult(
    string EnvironmentId,
    int SyncedThreads,
    int RemovedThreads,
    bool ShareLocalSessions);

/// <summary>Redacted summary of one <c>remote_exposed</c> project on a paired remote machine.</summary>
public sealed record SparksRemoteProjectSummary(
    string Id,
    string Name,
    string DefaultBranch,
    string GitRemoteNorm,
    string WorktreeMode,
    string DefaultDriver,
    string DefaultModel,
    long UpdatedAtMs);

/// <summary>Reply returned by <c>env_pair_begin</c> showing the 6-digit visual SAS code.</summary>
public sealed record SparksPairBeginResult(
    string PairId,
    string State,
    string SasCode,
    string SasCode8,
    string HostName,
    string HostOs,
    string HostFingerprintHex);

/// <summary>Reply returned by <c>env_pair_poll</c>.</summary>
public sealed record SparksPairPollResult(
    string PairId,
    string State,
    SparksEnvironment? Environment);

/// <summary>One-time <c>flash-link://</c> pairing URI returned by <c>env_pair_flash_link</c>.</summary>
public sealed record SparksFlashLinkResult(
    string FlashLink,
    string EndpointUrl,
    string HostFingerprintHex,
    long ExpiresAtMs);

/// <summary>Latency &amp; capabilities probe returned by <c>env_ping</c>.</summary>
public sealed record SparksPingResult(
    bool Ok,
    ulong LatencyMs,
    SparksEnvCapabilities? Capabilities,
    string? Error);

/// <summary>Result returned by <c>thread_handoff</c>.</summary>
public sealed record SparksHandoffResult(
    SparksThread? SourceThread,
    SparksThread TargetThread,
    string TargetEnvironmentLabel,
    SparksRun? Run);

/// <summary>Project MCP scope &amp; repository <c>.mcp.json</c> trust status.</summary>
public sealed record SparksProjectMcpStatus(
    string ProjectId,
    IReadOnlyList<string> GlobalEnabledServers,
    IReadOnlyList<string> ActiveServers,
    bool RepoManifestTrusted,
    string? UntrustedSha256Hex,
    int UntrustedServerCount);

/// <summary>Top-level redacted state returned by <c>AgentsStateJson()</c>.</summary>
public sealed record SparksState(
    bool Enabled,
    SparksSettings Settings,
    SparksPresence Presence,
    IReadOnlyList<SparksProject> Projects,
    IReadOnlyList<SparksThread> Inbox,
    IReadOnlyList<SparksApproval> PendingApprovals,
    IReadOnlyList<string> ActiveRunIds,
    IReadOnlyList<SparksAutomation> Automations,
    IReadOnlyList<SparksEnvironment> Environments,
    IReadOnlyList<SparksProjectLink> ProjectLinks,
    bool RemoteHostRunning,
    string? TailscaleServeUrl,
    IReadOnlyList<SparksPendingPairApproval> PendingPairApprovals,
    bool SchedulerRunning)
{
    /// <summary>Safe empty state prior to first core load.</summary>
    public static SparksState Empty { get; } = new(
        Enabled: true,
        Settings: new SparksSettings(true, "native", "", "", "isolated", 4, 24, 300_000, false, true, 30, false, 8139, 18443, "workspace_auto", true),
        Presence: new SparksPresence("idle", 0, 0, 0, 0, null, "", "", null),
        Projects: [],
        Inbox: [],
        PendingApprovals: [],
        ActiveRunIds: [],
        Automations: [],
        Environments: [],
        ProjectLinks: [],
        RemoteHostRunning: false,
        TailscaleServeUrl: null,
        PendingPairApprovals: [],
        SchedulerRunning: false);
}
