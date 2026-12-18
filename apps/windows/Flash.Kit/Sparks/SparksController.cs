using Flash.Core;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;

namespace Flash.Kit.Sparks;

/// <summary>The core's Flash Sparks calls; production wraps <see cref="ICoreClient"/>, tests can fake it.</summary>
public interface ISparksCore
{
    /// <summary>Returns the redacted Flash Sparks state JSON.</summary>
    string State();

    /// <summary>Executes one Flash Sparks JSON command.</summary>
    string Command(string json);
}

/// <summary><see cref="ISparksCore"/> backed by <see cref="ICoreClient"/>.</summary>
public sealed class CoreSparks(ICoreClient core) : ISparksCore
{
    /// <inheritdoc />
    public string State() => core.AgentsStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.AgentsCommandJson(json);
}

/// <summary>
/// Windows Flash Sparks controller over Rust core's <c>AgentsService</c>. Keeps all business logic,
/// worktree isolation, policy ceilings, pairing crypto, and storage in Rust; never logs prompts,
/// diffs, paths, or secrets. Network/subprocess remote commands run off the UI thread via <c>Task.Run</c>.
/// </summary>
public sealed partial class SparksController
{
    private readonly ISparksCore _core;
    private readonly Action<string> _status;
    private bool _loaded;

    /// <summary>Creates a Sparks controller over <paramref name="core"/>.</summary>
    public SparksController(ISparksCore core, Action<string> status)
    {
        _core = core;
        _status = status;
    }

    /// <summary>Raised on every refreshed <see cref="State"/>.</summary>
    public event Action<SparksState>? StateChanged;

    /// <summary>Latest parsed Sparks state snapshot.</summary>
    public SparksState State { get; private set; } = SparksState.Empty;

    /// <summary>Local driver availability reported by <c>driver_status</c>.</summary>
    public IReadOnlyList<SparksDriverInfo> Drivers { get; private set; } = [];

    /// <summary>Latest user-facing command error, or null when the last operation succeeded.</summary>
    public string? ErrorText { get; private set; }

    /// <summary>Paired environments that can be targeted for outbound RPCs.</summary>
    public IReadOnlyList<SparksEnvironment> OutboundEnvironments =>
        State.Environments.Where(static e => e.IsOutboundReachable).ToList();

    /// <summary>Registered local workspaces (excluding virtual mirrored remote projects).</summary>
    public IReadOnlyList<SparksProject> LocalProjects =>
        State.Projects.Where(static p => p.IsLocalWorkspace).ToList();

    /// <summary>Human name of a registered or mirrored project id.</summary>
    public string ProjectName(string? projectId) =>
        string.IsNullOrEmpty(projectId)
            ? ""
            : State.Projects.FirstOrDefault(p => p.Id == projectId)?.Name ?? "";

    /// <summary>Looks up a paired environment by id.</summary>
    public SparksEnvironment? EnvironmentOf(string? envId) =>
        string.IsNullOrEmpty(envId) || envId == "local"
            ? null
            : State.Environments.FirstOrDefault(e => e.Id == envId);

    /// <summary>Human label for <paramref name="envId"/> (<c>This PC</c> for local).</summary>
    public string EnvironmentLabel(string? envId)
    {
        if (string.IsNullOrEmpty(envId) || envId == "local")
        {
            return "This PC";
        }
        return EnvironmentOf(envId)?.Label ?? envId;
    }

    /// <summary>Returns the explicitly linked remote project id for a local project + environment, if any.</summary>
    public string? LinkedRemoteProjectId(string localProjectId, string environmentId) =>
        State.ProjectLinks.FirstOrDefault(l => l.LocalProjectId == localProjectId && l.EnvironmentId == environmentId)?.RemoteProjectId;

    /// <summary>Builds the path-free ambient presence payload for <c>flash-shell</c> Island.</summary>
    public ShellSparksActivity? BuildShellActivity()
    {
        if (!State.Enabled || !State.Settings.AmbientHudEnabled || State.Presence.IsIdle)
        {
            return null;
        }
        var p = State.Presence;
        var remoteEnvId = p.PendingApproval?.EnvironmentId;
        var remoteLabel = !string.IsNullOrEmpty(remoteEnvId) && remoteEnvId != "local"
            ? EnvironmentLabel(remoteEnvId)
            : null;
        var label = remoteLabel is { Length: > 0 }
            ? $"{remoteLabel} \u00B7 {p.PillTitle}"
            : p.PillTitle;
        return new ShellSparksActivity(
            p.Attention,
            label,
            p.PendingApproval?.ApprovalId,
            p.PendingApproval?.ToolName,
            remoteLabel,
            p.PrimaryThreadId);
    }

    /// <summary>Loads state and local driver status once.</summary>
    public void EnsureLoaded()
    {
        if (!_loaded)
        {
            Refresh();
            RefreshDrivers();
        }
    }

    /// <summary>Reloads redacted top-level state from core.</summary>
    public void Refresh()
    {
        try
        {
            var raw = _core.State();
            if (SparksJson.ParseState(raw) is { } parsed)
            {
                _loaded = true;
                State = parsed;
                ErrorText = null;
                StateChanged?.Invoke(parsed);
            }
        }
        catch (FlashException e)
        {
            ErrorText = e.Message;
        }
        catch (ObjectDisposedException)
        {
            // Core was shut down while refresh was in flight.
        }
    }

    /// <summary>Reloads local driver availability.</summary>
    public void RefreshDrivers()
    {
        if (Send(SparksJson.WriteObject(static w => w.WriteString("op", "driver_status"))) is { } raw)
        {
            Drivers = SparksJson.ParseDrivers(raw);
        }
    }

    /// <summary>Called on <see cref="AgentsChangedEvent"/>.</summary>
    public void OnCoreChanged() => Refresh();

    // ---- Projects & MCP ----

    /// <summary>Registers a local repository or workspace folder.</summary>
    public SparksProject? AddProject(string rootPath, string? name = null, string? worktreeMode = null)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_add");
            w.WriteString("root_path", rootPath);
            if (!string.IsNullOrWhiteSpace(name))
            {
                w.WriteString("name", name);
            }
            if (!string.IsNullOrWhiteSpace(worktreeMode))
            {
                w.WriteString("worktree_mode", worktreeMode);
            }
        }));
        if (raw is null || SparksJson.ParseWrappedProject(raw) is not { } proj)
        {
            return null;
        }
        Refresh();
        return proj;
    }

    /// <summary>Updates mutable settings on a registered local project.</summary>
    public bool UpdateProject(string id, string? worktreeMode = null, string? approvalPolicy = null, bool? remoteExposed = null)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_update");
            w.WriteString("id", id);
            if (worktreeMode is not null)
            {
                w.WriteString("worktree_mode", worktreeMode);
            }
            if (approvalPolicy is not null)
            {
                w.WriteString("approval_policy", approvalPolicy);
            }
            if (remoteExposed is { } exp)
            {
                w.WriteBoolean("remote_exposed", exp);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Returns project MCP server scope and repository <c>.mcp.json</c> trust status.</summary>
    public SparksProjectMcpStatus? ProjectMcpStatus(string projectId)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_mcp_status");
            w.WriteString("project_id", projectId);
        }));
        return raw is null ? null : SparksJson.ParseProjectMcpStatus(raw);
    }

    /// <summary>Approves a repository <c>.mcp.json</c> manifest for its exact SHA-256 hash.</summary>
    public bool ApproveProjectMcpTrust(string projectId, string sha256Hex)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_mcp_trust_approve");
            w.WriteString("project_id", projectId);
            w.WriteString("sha256_hex", sha256Hex);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Approved repository .mcp.json");
        Refresh();
        return true;
    }

    /// <summary>Revokes repository <c>.mcp.json</c> trust for a project.</summary>
    public bool RevokeProjectMcpTrust(string projectId)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_mcp_trust_revoke");
            w.WriteString("project_id", projectId);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Revoked repository .mcp.json trust");
        Refresh();
        return true;
    }

    /// <summary>Toggles one global MCP server override for a project.</summary>
    public bool SetProjectMcpOverride(string projectId, string serverName, bool enabled)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_mcp_override");
            w.WriteString("project_id", projectId);
            w.WriteString("server_name", serverName);
            w.WriteBoolean("enabled", enabled);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    // ---- Threads, Runs, Approvals, Secrets & Diffs ----

    /// <summary>Creates a local thread synchronously.</summary>
    public SparksThread? CreateThread(
        string projectId,
        string? title = null,
        string? driver = null,
        string? worktreeMode = null,
        string interactionMode = "default",
        string reasoningEffort = "medium")
    {
        var raw = Send(BuildThreadCreateJson(projectId, title, driver, worktreeMode, interactionMode, reasoningEffort, null, null, null));
        if (raw is null || SparksJson.ParseWrappedThread(raw) is not { } thr)
        {
            return null;
        }
        Refresh();
        return thr;
    }

    /// <summary>Creates a local or remote proxy thread asynchronously off the UI thread.</summary>
    public async Task<SparksThread?> CreateThreadAsync(
        string? projectId,
        string? title = null,
        string? driver = null,
        string? worktreeMode = null,
        string interactionMode = "default",
        string reasoningEffort = "medium",
        string? environmentId = null,
        string? remoteProjectId = null,
        string? remoteProjectName = null)
    {
        var raw = await SendAsync(BuildThreadCreateJson(
            projectId, title, driver, worktreeMode, interactionMode, reasoningEffort, environmentId, remoteProjectId, remoteProjectName));
        if (raw is null || SparksJson.ParseWrappedThread(raw) is not { } thr)
        {
            return null;
        }
        Refresh();
        return thr;
    }

    /// <summary>Loads full thread detail (set <paramref name="includeDiff"/> false on streaming ticks and remote threads).</summary>
    public SparksThreadDetail? ThreadDetail(string threadId, bool includeDiff = false)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_get");
            w.WriteString("thread_id", threadId);
            w.WriteBoolean("include_diff", includeDiff);
        }));
        return raw is null ? null : SparksJson.ParseThreadDetail(raw);
    }

    /// <summary>
    /// Loads full thread detail off the UI thread, optionally hydrating full remote history,
    /// runs, events, approvals, and diff from the owning peer when <paramref name="syncRemote"/> is true.
    /// </summary>
    public async Task<SparksThreadDetail?> ThreadDetailAsync(
        string threadId,
        bool includeDiff = false,
        bool syncRemote = false,
        bool suppressError = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_get");
            w.WriteString("thread_id", threadId);
            w.WriteBoolean("include_diff", includeDiff);
            if (syncRemote)
            {
                w.WriteBoolean("sync_remote", true);
            }
        }), suppressError);
        var detail = raw is null ? null : SparksJson.ParseThreadDetail(raw);
        if (syncRemote && detail is not null)
        {
            Refresh();
        }
        return detail;
    }

    /// <summary>Updates thread metadata synchronously (prefer <see cref="UpdateThreadAsync"/> for remote threads).</summary>
    public bool UpdateThread(
        string threadId,
        bool? pinned = null,
        bool? archived = null,
        bool? unread = null,
        string? approvalPolicy = null,
        string? interactionMode = null,
        string? reasoningEffort = null)
    {
        var raw = Send(BuildThreadUpdateJson(threadId, pinned, archived, unread, approvalPolicy, interactionMode, reasoningEffort));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Updates thread metadata asynchronously off the UI thread (safe for remote proxy threads).</summary>
    public async Task<bool> UpdateThreadAsync(
        string threadId,
        bool? pinned = null,
        bool? archived = null,
        bool? unread = null,
        string? approvalPolicy = null,
        string? interactionMode = null,
        string? reasoningEffort = null)
    {
        var raw = await SendAsync(BuildThreadUpdateJson(threadId, pinned, archived, unread, approvalPolicy, interactionMode, reasoningEffort));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Switches the active execution driver mid-thread synchronously.</summary>
    public bool SwitchDriver(string threadId, string driver, string? model = null)
    {
        var raw = Send(BuildSwitchDriverJson(threadId, driver, model));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Switches the active execution driver asynchronously off the UI thread (safe for remote threads).</summary>
    public async Task<bool> SwitchDriverAsync(string threadId, string driver, string? model = null)
    {
        var raw = await SendAsync(BuildSwitchDriverJson(threadId, driver, model));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Deletes a thread and optionally forces removal of dirty worktrees.</summary>
    public bool DeleteThread(string threadId, bool force = false, bool deleteRemote = false)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_delete");
            w.WriteString("thread_id", threadId);
            w.WriteBoolean("force", force);
            if (deleteRemote)
            {
                w.WriteBoolean("delete_remote", true);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Deletes a local or remote thread asynchronously off the UI thread.</summary>
    public async Task<bool> DeleteThreadAsync(string threadId, bool force = false, bool deleteRemote = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_delete");
            w.WriteString("thread_id", threadId);
            w.WriteBoolean("force", force);
            if (deleteRemote)
            {
                w.WriteBoolean("delete_remote", true);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Starts a turn asynchronously (safe for both local and remote proxy threads).</summary>
    public async Task<SparksRun?> StartRunAsync(string threadId, string prompt)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "run_start");
            w.WriteString("thread_id", threadId);
            w.WriteString("prompt", prompt);
        }));
        if (raw is null || SparksJson.ParseWrappedRun(raw) is not { } run)
        {
            return null;
        }
        Refresh();
        return run;
    }

    /// <summary>Cancels the active run asynchronously.</summary>
    public async Task<bool> CancelRunAsync(string threadId, bool cascadeChildren = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "run_cancel");
            w.WriteString("thread_id", threadId);
            w.WriteBoolean("cascade_children", cascadeChildren);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Decides a pending approval asynchronously.</summary>
    public async Task<bool> DecideApprovalAsync(string approvalId, string decision)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "approval_decide");
            w.WriteString("approval_id", approvalId);
            w.WriteString("decision", decision);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Submits a zero-persistence secret asynchronously (padded E2EE when remote).</summary>
    public async Task<bool> SubmitSecretAsync(string runId, string requestId, string value) =>
        await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "secret_submit");
            w.WriteString("run_id", runId);
            w.WriteString("request_id", requestId);
            w.WriteString("value", value);
        })) is not null;

    /// <summary>Denies a pending secret request asynchronously.</summary>
    public async Task<bool> DenySecretAsync(string runId, string requestId) =>
        await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "secret_deny");
            w.WriteString("run_id", runId);
            w.WriteString("request_id", requestId);
        })) is not null;

    /// <summary>Lists delegated child threads for <paramref name="parentThreadId"/>.</summary>
    public IReadOnlyList<SparksChildThread> ChildThreads(string parentThreadId)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_children");
            w.WriteString("parent_thread_id", parentThreadId);
        }));
        return raw is null ? [] : SparksJson.ParseChildren(raw);
    }

    /// <summary>Cancels one delegated child thread asynchronously.</summary>
    public async Task<bool> CancelChildAsync(string childThreadId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "child_cancel");
            w.WriteString("child_thread_id", childThreadId);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Fetches worktree diff summary asynchronously (safe for remote proxy threads).</summary>
    public async Task<SparksDiffSummary?> DiffSummaryAsync(string threadId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "diff_summary");
            w.WriteString("thread_id", threadId);
        }));
        return raw is null ? null : SparksJson.ParseDiffSummary(raw);
    }

    /// <summary>Fetches one changed file's unified patch asynchronously.</summary>
    public async Task<SparksDiffFilePatch?> DiffFileAsync(string threadId, string path)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "diff_file");
            w.WriteString("thread_id", threadId);
            w.WriteString("path", path);
        }));
        return raw is null ? null : SparksJson.ParseDiffFilePatch(raw);
    }

    /// <summary>Commits worktree changes asynchronously.</summary>
    public async Task<bool> CommitWorktreeAsync(string threadId, string message)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "worktree_commit");
            w.WriteString("thread_id", threadId);
            w.WriteString("message", message);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Committed worktree changes");
        Refresh();
        return true;
    }

    /// <summary>Discards uncommitted worktree changes asynchronously.</summary>
    public async Task<bool> DiscardWorktreeAsync(string threadId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "worktree_discard");
            w.WriteString("thread_id", threadId);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Discarded worktree changes");
        Refresh();
        return true;
    }

    /// <summary>Lists discovered <c>SKILL.md</c> files for a project.</summary>
    public IReadOnlyList<SparksSkillSummary> ListSkills(string? projectId)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "skills_list");
            if (projectId is not null)
            {
                w.WriteString("project_id", projectId);
            }
        }));
        return raw is null ? [] : SparksJson.ParseSkills(raw);
    }

    /// <summary>Saves an interval automation (never allows <c>full_access</c>).</summary>
    public bool SaveAutomation(string projectId, string name, string prompt, string driver, ulong everySecs, string approvalPolicy)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "automation_save");
            w.WriteString("project_id", projectId);
            w.WriteString("name", name);
            w.WriteString("prompt", prompt);
            w.WriteString("driver", driver);
            w.WriteString("approval_policy", approvalPolicy);
            w.WriteStartObject("schedule");
            w.WriteString("kind", "interval");
            w.WriteNumber("every_secs", everySecs);
            w.WriteEndObject();
            w.WriteBoolean("enabled", true);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Saved automation");
        Refresh();
        return true;
    }

    /// <summary>Enables or disables an automation.</summary>
    public bool ToggleAutomation(string id, bool enabled)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "automation_toggle");
            w.WriteString("id", id);
            w.WriteBoolean("enabled", enabled);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Deletes an automation.</summary>
    public bool DeleteAutomation(string id)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "automation_delete");
            w.WriteString("id", id);
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Runs an automation immediately and returns its thread id.</summary>
    public string? RunAutomationNow(string id)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "automation_run_now");
            w.WriteString("id", id);
        }));
        if (raw is null)
        {
            return null;
        }
        Refresh();
        return SparksJson.ParseStringField(raw, "thread_id");
    }

    // ---- Bridge Helpers ----

    private static string BuildThreadCreateJson(
        string? projectId,
        string? title,
        string? driver,
        string? worktreeMode,
        string interactionMode,
        string reasoningEffort,
        string? environmentId,
        string? remoteProjectId,
        string? remoteProjectName) =>
        SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_create");
            if (!string.IsNullOrWhiteSpace(projectId))
            {
                w.WriteString("project_id", projectId);
            }
            w.WriteString("interaction_mode", interactionMode);
            w.WriteString("reasoning_effort", reasoningEffort);
            if (!string.IsNullOrWhiteSpace(title))
            {
                w.WriteString("title", title);
            }
            if (!string.IsNullOrWhiteSpace(driver))
            {
                w.WriteString("driver", driver);
            }
            if (!string.IsNullOrWhiteSpace(worktreeMode))
            {
                w.WriteString("worktree_mode", worktreeMode);
            }
            if (!string.IsNullOrWhiteSpace(environmentId))
            {
                w.WriteString("environment_id", environmentId);
            }
            if (!string.IsNullOrWhiteSpace(remoteProjectId))
            {
                w.WriteString("remote_project_id", remoteProjectId);
            }
            if (!string.IsNullOrWhiteSpace(remoteProjectName))
            {
                w.WriteString("remote_project_name", remoteProjectName);
            }
        });

    private static string BuildThreadUpdateJson(
        string threadId,
        bool? pinned,
        bool? archived,
        bool? unread,
        string? approvalPolicy,
        string? interactionMode,
        string? reasoningEffort) =>
        SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_update");
            w.WriteString("thread_id", threadId);
            if (pinned is { } p)
            {
                w.WriteBoolean("pinned", p);
            }
            if (archived is { } a)
            {
                w.WriteBoolean("archived", a);
            }
            if (unread is { } u)
            {
                w.WriteBoolean("unread", u);
            }
            if (approvalPolicy is not null)
            {
                w.WriteString("approval_policy", approvalPolicy);
            }
            if (interactionMode is not null)
            {
                w.WriteString("interaction_mode", interactionMode);
            }
            if (reasoningEffort is not null)
            {
                w.WriteString("reasoning_effort", reasoningEffort);
            }
        });

    private static string BuildSwitchDriverJson(string threadId, string driver, string? model) =>
        SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_switch_driver");
            w.WriteString("thread_id", threadId);
            w.WriteString("driver", driver);
            if (model is not null)
            {
                w.WriteString("model", model);
            }
        });

    private string? Send(string commandJson)
    {
        try
        {
            var reply = _core.Command(commandJson);
            ErrorText = null;
            return reply;
        }
        catch (FlashException e)
        {
            ErrorText = e.Message;
            return null;
        }
        catch (ObjectDisposedException)
        {
            return null;
        }
    }

    private async Task<string?> SendAsync(string commandJson, bool suppressError = false)
    {
        try
        {
            var reply = await Task.Run(() => _core.Command(commandJson));
            if (!suppressError)
            {
                ErrorText = null;
            }
            return reply;
        }
        catch (FlashException e)
        {
            if (!suppressError)
            {
                ErrorText = e.Message;
            }
            return null;
        }
        catch (ObjectDisposedException)
        {
            return null;
        }
    }
}
