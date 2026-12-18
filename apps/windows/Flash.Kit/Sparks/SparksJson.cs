using System.Buffers;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.Sparks;

/// <summary>NativeAOT-safe JSON readers and writers for Flash Sparks (zero reflection).</summary>
public static class SparksJson
{
    /// <summary>Writes a compact UTF-8 JSON object via <see cref="Utf8JsonWriter"/>.</summary>
    public static string WriteObject(Action<Utf8JsonWriter> writeFields)
    {
        var buffer = new ArrayBufferWriter<byte>(256);
        using (var w = new Utf8JsonWriter(buffer))
        {
            w.WriteStartObject();
            writeFields(w);
            w.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    /// <summary>Parses <c>AgentsStateJson()</c> into <see cref="SparksState"/>.</summary>
    public static SparksState? ParseState(string raw)
    {
        try
        {
            using var doc = JsonDocument.Parse(raw);
            var r = doc.RootElement;
            if (r.ValueKind != JsonValueKind.Object)
            {
                return null;
            }
            return new SparksState(
                Enabled: Bool(r, "enabled", true),
                Settings: r.TryGetProperty("settings", out var s) && s.ValueKind == JsonValueKind.Object
                    ? ReadSettings(s)
                    : SparksState.Empty.Settings,
                Presence: r.TryGetProperty("presence", out var p) && p.ValueKind == JsonValueKind.Object
                    ? ReadPresence(p)
                    : SparksState.Empty.Presence,
                Projects: ReadArray(r, "projects", ReadProject),
                Inbox: ReadArray(r, "inbox", ReadThread),
                PendingApprovals: ReadArray(r, "pending_approvals", ReadApproval),
                ActiveRunIds: ReadStringArray(r, "active_run_ids"),
                Automations: ReadArray(r, "automations", ReadAutomation),
                Environments: ReadArray(r, "environments", ReadEnvironment),
                ProjectLinks: ReadArray(r, "project_links", ReadProjectLink),
                RemoteHostRunning: Bool(r, "remote_host_running"),
                TailscaleServeUrl: OptStr(r, "tailscale_serve_url"),
                PendingPairApprovals: ReadArray(r, "pending_pair_approvals", ReadPendingPairApproval),
                SchedulerRunning: Bool(r, "scheduler_running"));
        }
        catch (JsonException)
        {
            return null;
        }
    }

    /// <summary>Parses <c>thread_get</c> reply JSON.</summary>
    public static SparksThreadDetail? ParseThreadDetail(string raw)
    {
        try
        {
            using var doc = JsonDocument.Parse(raw);
            var r = doc.RootElement;
            if (!r.TryGetProperty("thread", out var t) || t.ValueKind != JsonValueKind.Object)
            {
                return null;
            }
            var project = r.TryGetProperty("project", out var pr) && pr.ValueKind == JsonValueKind.Object
                ? ReadProject(pr)
                : null;
            var diff = r.TryGetProperty("diff", out var df) && df.ValueKind == JsonValueKind.Object
                ? ReadDiffSummary(df)
                : null;
            return new SparksThreadDetail(
                Thread: ReadThread(t),
                Project: project,
                Runs: ReadArray(r, "runs", ReadRun),
                Approvals: ReadArray(r, "approvals", ReadApproval),
                EventsByRun: ReadEventsMap(r, "events_by_run"),
                LiveEvents: ReadEventsMap(r, "live_events"),
                LiveText: ReadStringMap(r, "live_text"),
                Diff: diff);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    internal static SparksProject? ParseWrappedProject(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.TryGetProperty("project", out var p) && p.ValueKind == JsonValueKind.Object
            ? ReadProject(p)
            : null;
    }

    internal static SparksThread? ParseWrappedThread(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.TryGetProperty("thread", out var t) && t.ValueKind == JsonValueKind.Object
            ? ReadThread(t)
            : null;
    }

    internal static SparksRun? ParseWrappedRun(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.TryGetProperty("run", out var r) && r.ValueKind == JsonValueKind.Object
            ? ReadRun(r)
            : null;
    }

    internal static SparksDiffSummary? ParseDiffSummary(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.ValueKind == JsonValueKind.Object
            ? ReadDiffSummary(doc.RootElement)
            : null;
    }

    internal static SparksDiffFilePatch? ParseDiffFilePatch(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        return new SparksDiffFilePatch(
            Str(r, "path"),
            Str(r, "status"),
            Bool(r, "is_binary"),
            Bool(r, "truncated"),
            Str(r, "patch"));
    }

    internal static IReadOnlyList<SparksDriverInfo> ParseDrivers(string raw)
    {
        using var doc = TryParse(raw);
        return doc is null ? [] : ReadArray(doc.RootElement, "drivers", ReadDriver);
    }

    internal static IReadOnlyList<SparksChildThread> ParseChildren(string raw)
    {
        using var doc = TryParse(raw);
        return doc is null ? [] : ReadArray(doc.RootElement, "children", ReadChild);
    }

    internal static IReadOnlyList<SparksSkillSummary> ParseSkills(string raw)
    {
        using var doc = TryParse(raw);
        return doc is null ? [] : ReadArray(doc.RootElement, "skills", ReadSkill);
    }

    internal static SparksProjectMcpStatus? ParseProjectMcpStatus(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        string? sha = null;
        var count = 0;
        if (r.TryGetProperty("untrusted_manifest", out var um) && um.ValueKind == JsonValueKind.Object)
        {
            sha = OptStr(um, "sha256_hex");
            if (um.TryGetProperty("servers", out var sv) && sv.ValueKind == JsonValueKind.Array)
            {
                count = sv.GetArrayLength();
            }
        }
        return new SparksProjectMcpStatus(
            Str(r, "project_id"),
            ReadStringArray(r, "global_enabled_servers"),
            ReadStringArray(r, "active_servers"),
            Bool(r, "repo_manifest_trusted"),
            sha,
            count);
    }

    internal static SparksHostStatus? ParseHostStatus(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        return new SparksHostStatus(
            Bool(r, "running"),
            Bool(r, "daemon_enabled"),
            U16(r, "configured_port", 8139),
            U16(r, "tailscale_port", 18443),
            OptU16(r, "local_port"),
            OptStr(r, "loopback_url"),
            OptStr(r, "tailscale_https_url"),
            OptStr(r, "environment_id"),
            OptStr(r, "fingerprint_hex"),
            Str(r, "os"),
            Str(r, "host_name"),
            Str(r, "remote_policy_ceiling", "workspace_auto"),
            ReadArray(r, "pending_pair_approvals", ReadPendingPairApproval));
    }

    internal static SparksTailscaleStatus? ParseTailscaleStatus(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || !doc.RootElement.TryGetProperty("tailscale", out var t) || t.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        return new SparksTailscaleStatus(
            Bool(t, "cli_found"),
            Bool(t, "running"),
            OptStr(t, "self_ipv4"),
            OptStr(t, "self_dns_name"),
            ReadArray(t, "peers", ReadTailscalePeer));
    }

    internal static SparksTailscaleServeInfo? ParseTailscaleServe(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || !doc.RootElement.TryGetProperty("serve", out var s) || s.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        return new SparksTailscaleServeInfo(
            Str(s, "https_url"),
            U16(s, "https_port", 18443),
            U16(s, "local_port", 8139),
            Bool(s, "funnel_enabled"));
    }

    internal static SparksFlashLinkResult? ParseFlashLink(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        return new SparksFlashLinkResult(
            Str(r, "flash_link"),
            Str(r, "endpoint_url"),
            Str(r, "host_fingerprint_hex"),
            I64(r, "expires_at_ms"));
    }

    internal static SparksPairBeginResult? ParsePairBegin(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        return new SparksPairBeginResult(
            Str(r, "pair_id"),
            Str(r, "state"),
            Str(r, "sas_code"),
            Str(r, "sas_code_8"),
            Str(r, "host_name"),
            Str(r, "host_os"),
            Str(r, "host_fingerprint_hex"));
    }

    internal static SparksPairPollResult? ParsePairPoll(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        var env = r.TryGetProperty("environment", out var e) && e.ValueKind == JsonValueKind.Object
            ? ReadEnvironment(e)
            : null;
        return new SparksPairPollResult(Str(r, "pair_id"), Str(r, "state"), env);
    }

    internal static SparksEnvironment? ParseWrappedEnvironment(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.TryGetProperty("environment", out var e) && e.ValueKind == JsonValueKind.Object
            ? ReadEnvironment(e)
            : null;
    }

    internal static SparksPingResult? ParsePing(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        var caps = r.TryGetProperty("capabilities", out var c) && c.ValueKind == JsonValueKind.Object
            ? ReadCapabilities(c)
            : null;
        return new SparksPingResult(Bool(r, "ok"), U64(r, "latency_ms"), caps, OptStr(r, "error"));
    }

    internal static SparksEnvCapabilities? ParseCapabilities(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.ValueKind == JsonValueKind.Object
            ? ReadCapabilities(doc.RootElement)
            : null;
    }

    internal static SparksEnvSyncResult? ParseEnvSyncResult(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        return new SparksEnvSyncResult(
            Str(r, "environment_id"),
            I32(r, "synced_threads"),
            I32(r, "removed_threads"),
            Bool(r, "share_local_sessions"));
    }

    internal static IReadOnlyList<SparksRemoteProjectSummary>? ParseRemoteProjects(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || !doc.RootElement.TryGetProperty("projects", out var arr) || arr.ValueKind != JsonValueKind.Array)
        {
            return null;
        }
        var list = new List<SparksRemoteProjectSummary>(arr.GetArrayLength());
        foreach (var el in arr.EnumerateArray())
        {
            if (el.ValueKind == JsonValueKind.Object)
            {
                list.Add(new SparksRemoteProjectSummary(
                    Str(el, "id"),
                    Str(el, "name"),
                    Str(el, "default_branch"),
                    Str(el, "git_remote_norm"),
                    Str(el, "worktree_mode"),
                    Str(el, "default_driver"),
                    Str(el, "default_model"),
                    I64(el, "updated_at_ms")));
            }
        }
        return list;
    }

    internal static SparksHandoffResult? ParseHandoff(string raw)
    {
        using var doc = TryParse(raw);
        if (doc is null || doc.RootElement.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var r = doc.RootElement;
        if (!r.TryGetProperty("target_thread", out var target) || target.ValueKind != JsonValueKind.Object)
        {
            return null;
        }
        var source = r.TryGetProperty("source_thread", out var s) && s.ValueKind == JsonValueKind.Object
            ? ReadThread(s)
            : null;
        var run = r.TryGetProperty("run", out var rn) && rn.ValueKind == JsonValueKind.Object
            ? ReadRun(rn)
            : null;
        return new SparksHandoffResult(source, ReadThread(target), Str(r, "target_environment_label"), run);
    }

    internal static long? ParseExpiresAtMs(string raw)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.ValueKind == JsonValueKind.Object
            ? OptI64(doc.RootElement, "expires_at_ms")
            : null;
    }

    internal static string? ParseStringField(string raw, string field)
    {
        using var doc = TryParse(raw);
        return doc is not null && doc.RootElement.ValueKind == JsonValueKind.Object
            ? OptStr(doc.RootElement, field)
            : null;
    }

    // ---- Element readers ----

    private static JsonDocument? TryParse(string raw)
    {
        try
        {
            return JsonDocument.Parse(raw);
        }
        catch (JsonException)
        {
            return null;
        }
    }

    private static SparksSettings ReadSettings(JsonElement e) => new(
        Bool(e, "enabled", true),
        Str(e, "default_driver", "native"),
        Str(e, "default_model"),
        Str(e, "default_provider"),
        Str(e, "default_worktree_mode", "isolated"),
        I32(e, "max_concurrent_runs", 4),
        I32(e, "max_steps_per_run", 24),
        U64(e, "run_timeout_ms", 300_000),
        Bool(e, "ambient_hud_enabled"),
        Bool(e, "mcp_bridge_enabled", true),
        I32(e, "retention_days", 30),
        Bool(e, "remote_daemon_enabled"),
        U16(e, "remote_daemon_port", 8139),
        U16(e, "remote_tailscale_port", 18443),
        Str(e, "remote_policy_ceiling", "workspace_auto"),
        Bool(e, "remote_auto_wake_parent", true));

    private static SparksPresence ReadPresence(JsonElement e)
    {
        SparksPresenceApprovalPreview? appr = null;
        if (e.TryGetProperty("pending_approval", out var pa) && pa.ValueKind == JsonValueKind.Object)
        {
            appr = new SparksPresenceApprovalPreview(
                Str(pa, "approval_id"),
                Str(pa, "thread_id"),
                Str(pa, "environment_id", "local"),
                Str(pa, "tool_name"),
                Str(pa, "risk"),
                Bool(pa, "can_allow_thread"));
        }
        return new SparksPresence(
            Str(e, "attention", "idle"),
            I32(e, "running_count"),
            I32(e, "pending_approval_count"),
            I32(e, "completed_unread_count"),
            I32(e, "failed_unread_count"),
            OptStr(e, "primary_thread_id"),
            Str(e, "pill_title"),
            Str(e, "pill_subtitle"),
            appr);
    }

    private static SparksProject ReadProject(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "name"),
        Str(e, "root_path"),
        Str(e, "default_branch", "main"),
        Str(e, "worktree_mode", "isolated"),
        Str(e, "approval_policy", "ask_on_write"),
        Str(e, "default_driver", "native"),
        Str(e, "default_model"),
        Bool(e, "mcp_write_enabled"),
        Str(e, "environment_id", "local"),
        Str(e, "git_remote_norm"),
        Bool(e, "remote_exposed", true),
        I64(e, "created_at_ms"),
        I64(e, "updated_at_ms"));

    private static SparksThread ReadThread(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "project_id"),
        OptStr(e, "parent_thread_id"),
        Str(e, "environment_id", "local"),
        OptStr(e, "remote_thread_id"),
        OptStr(e, "remote_run_id"),
        Bool(e, "wake_parent"),
        Str(e, "role"),
        Str(e, "title"),
        Str(e, "status", "idle"),
        Str(e, "driver", "native"),
        Str(e, "model"),
        Str(e, "interaction_mode", "default"),
        Str(e, "reasoning_effort", "medium"),
        Str(e, "worktree_mode", "isolated"),
        Str(e, "approval_policy", "ask_on_write"),
        OptStr(e, "worktree_path"),
        OptStr(e, "branch_name"),
        OptStr(e, "base_commit"),
        Bool(e, "has_session"),
        OptStr(e, "linked_pr_url"),
        Bool(e, "pr_watch_enabled"),
        OptStr(e, "pr_last_state_json"),
        Bool(e, "unread"),
        Bool(e, "pinned"),
        Bool(e, "archived"),
        I64(e, "created_at_ms"),
        I64(e, "updated_at_ms"));

    private static SparksRun ReadRun(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "thread_id"),
        Str(e, "driver", "native"),
        Str(e, "model"),
        Str(e, "interaction_mode", "default"),
        Str(e, "reasoning_effort", "medium"),
        Str(e, "status", "idle"),
        Str(e, "prompt"),
        OptStr(e, "error_message"),
        U64(e, "input_tokens"),
        U64(e, "output_tokens"),
        I64(e, "started_at_ms"),
        OptI64(e, "finished_at_ms"));

    private static SparksApproval ReadApproval(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "run_id"),
        Str(e, "thread_id"),
        Str(e, "call_id"),
        Str(e, "tool_name"),
        Str(e, "source"),
        Str(e, "risk"),
        Str(e, "summary"),
        Bool(e, "can_allow_thread"),
        Str(e, "decision", "pending"),
        I64(e, "created_at_ms"),
        OptI64(e, "resolved_at_ms"));

    private static SparksAgentEvent ReadEvent(JsonElement e) => new(
        Str(e, "type"),
        OptStr(e, "run_id"),
        OptStr(e, "thread_id"),
        OptStr(e, "status"),
        OptStr(e, "detail"),
        OptStr(e, "delta"),
        OptStr(e, "call_id"),
        OptStr(e, "tool_name"),
        OptStr(e, "summary"),
        OptBool(e, "ok"),
        OptU64(e, "duration_ms"),
        OptStr(e, "output_summary"),
        OptStr(e, "message"),
        OptStr(e, "request_id"),
        OptStr(e, "label"),
        OptStr(e, "reason"),
        OptStr(e, "delivery"),
        OptStr(e, "env_key"),
        OptStr(e, "child_thread_id"),
        OptStr(e, "role"));

    private static SparksDiffSummary ReadDiffSummary(JsonElement e) => new(
        ReadArray(e, "files", f => new SparksDiffFileEntry(
            Str(f, "path"), Str(f, "status"), U32(f, "insertions"), U32(f, "deletions"), Bool(f, "is_binary"))),
        U32(e, "total_insertions"),
        U32(e, "total_deletions"));

    private static SparksDriverInfo ReadDriver(JsonElement e) =>
        new(Str(e, "id"), Str(e, "label"), Bool(e, "available"));

    private static SparksSkillSummary ReadSkill(JsonElement e) =>
        new(Str(e, "id"), Str(e, "name"), Str(e, "description"), Str(e, "scope"));

    private static SparksAutomation ReadAutomation(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "project_id"),
        Str(e, "name"),
        Str(e, "prompt"),
        Str(e, "driver", "native"),
        Str(e, "model"),
        Str(e, "approval_policy", "ask_on_write"),
        Str(e, "miss_policy", "skip"),
        Bool(e, "enabled"),
        OptI64(e, "next_run_at_ms"),
        OptI64(e, "last_run_at_ms"),
        OptStr(e, "last_thread_id"));

    private static SparksChildThread ReadChild(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "role"),
        Str(e, "title"),
        Str(e, "status"),
        Str(e, "driver"),
        Str(e, "model"),
        Str(e, "interaction_mode", "default"),
        Str(e, "reasoning_effort", "medium"),
        OptStr(e, "latest_run_id"),
        OptStr(e, "latest_run_status"),
        Str(e, "summary_excerpt"),
        I64(e, "updated_at_ms"));

    private static SparksEnvironment ReadEnvironment(JsonElement e) => new(
        Str(e, "id"),
        Str(e, "label"),
        Str(e, "os"),
        Str(e, "transport"),
        Str(e, "endpoint_url"),
        Str(e, "fingerprint_hex"),
        Str(e, "status", "offline"),
        OptI64(e, "last_seen_at_ms"),
        I64(e, "last_event_seq"),
        Str(e, "remote_max_policy", "workspace_auto"),
        Bool(e, "auto_connect", true),
        Bool(e, "share_local_sessions"),
        I64(e, "created_at_ms"),
        I64(e, "updated_at_ms"));

    private static SparksProjectLink ReadProjectLink(JsonElement e) => new(
        Str(e, "local_project_id"),
        Str(e, "environment_id"),
        Str(e, "remote_project_id"),
        I64(e, "updated_at_ms"));

    private static SparksPendingPairApproval ReadPendingPairApproval(JsonElement e) => new(
        Str(e, "pair_id"),
        Str(e, "client_env_id"),
        Str(e, "client_name"),
        Str(e, "client_os"),
        Str(e, "sas_code"),
        Str(e, "sas_code_8"),
        I64(e, "expires_at_ms"));

    private static SparksTailscalePeer ReadTailscalePeer(JsonElement e) => new(
        Str(e, "hostname"),
        OptStr(e, "dns_name"),
        Str(e, "os"),
        OptStr(e, "ipv4"),
        Bool(e, "online"));

    private static SparksEnvCapabilities ReadCapabilities(JsonElement e) => new(
        Str(e, "environment_id"),
        Str(e, "fingerprint_hex"),
        Str(e, "os"),
        Str(e, "host_name"),
        U32(e, "protocol_version", 1),
        Str(e, "remote_policy_ceiling", "workspace_auto"),
        ReadArray(e, "drivers", ReadDriver),
        Bool(e, "share_local_sessions"),
        I32(e, "exposed_project_count"),
        I32(e, "shared_thread_count"));

    private static IReadOnlyList<T> ReadArray<T>(JsonElement obj, string name, Func<JsonElement, T> map)
    {
        if (!obj.TryGetProperty(name, out var arr) || arr.ValueKind != JsonValueKind.Array)
        {
            return [];
        }
        var list = new List<T>(arr.GetArrayLength());
        foreach (var el in arr.EnumerateArray())
        {
            if (el.ValueKind == JsonValueKind.Object)
            {
                list.Add(map(el));
            }
        }
        return list;
    }

    private static IReadOnlyList<string> ReadStringArray(JsonElement obj, string name)
    {
        if (!obj.TryGetProperty(name, out var arr) || arr.ValueKind != JsonValueKind.Array)
        {
            return [];
        }
        var list = new List<string>(arr.GetArrayLength());
        foreach (var el in arr.EnumerateArray())
        {
            if (el.ValueKind == JsonValueKind.String && el.GetString() is { } s)
            {
                list.Add(s);
            }
        }
        return list;
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<SparksAgentEvent>> ReadEventsMap(JsonElement obj, string name)
    {
        var map = new Dictionary<string, IReadOnlyList<SparksAgentEvent>>(StringComparer.Ordinal);
        if (!obj.TryGetProperty(name, out var dict) || dict.ValueKind != JsonValueKind.Object)
        {
            return map;
        }
        foreach (var prop in dict.EnumerateObject())
        {
            if (prop.Value.ValueKind != JsonValueKind.Array)
            {
                continue;
            }
            var list = new List<SparksAgentEvent>(prop.Value.GetArrayLength());
            foreach (var el in prop.Value.EnumerateArray())
            {
                if (el.ValueKind == JsonValueKind.Object)
                {
                    list.Add(ReadEvent(el));
                }
            }
            map[prop.Name] = list;
        }
        return map;
    }

    private static IReadOnlyDictionary<string, string> ReadStringMap(JsonElement obj, string name)
    {
        var map = new Dictionary<string, string>(StringComparer.Ordinal);
        if (!obj.TryGetProperty(name, out var dict) || dict.ValueKind != JsonValueKind.Object)
        {
            return map;
        }
        foreach (var prop in dict.EnumerateObject())
        {
            if (prop.Value.ValueKind == JsonValueKind.String && prop.Value.GetString() is { } s)
            {
                map[prop.Name] = s;
            }
        }
        return map;
    }

    private static string Str(JsonElement e, string name, string fallback = "") =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() ?? fallback : fallback;

    private static string? OptStr(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.String ? v.GetString() : null;

    private static bool Bool(JsonElement e, string name, bool fallback = false) =>
        e.TryGetProperty(name, out var v) && v.ValueKind is JsonValueKind.True or JsonValueKind.False
            ? v.GetBoolean()
            : fallback;

    private static bool? OptBool(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind is JsonValueKind.True or JsonValueKind.False
            ? v.GetBoolean()
            : null;

    private static int I32(JsonElement e, string name, int fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt32(out var n) ? n : fallback;

    private static long I64(JsonElement e, string name, long fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt64(out var n) ? n : fallback;

    private static long? OptI64(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetInt64(out var n) ? n : null;

    private static ushort U16(JsonElement e, string name, ushort fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt16(out var n) ? n : fallback;

    private static ushort? OptU16(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt16(out var n) ? n : null;

    private static uint U32(JsonElement e, string name, uint fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt32(out var n) ? n : fallback;

    private static ulong U64(JsonElement e, string name, ulong fallback = 0) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt64(out var n) ? n : fallback;

    private static ulong? OptU64(JsonElement e, string name) =>
        e.TryGetProperty(name, out var v) && v.ValueKind == JsonValueKind.Number && v.TryGetUInt64(out var n) ? n : null;
}
