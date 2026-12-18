namespace Flash.Kit.Sparks;

/// <summary>Phase 2 multi-machine remote Host daemon, Tailscale Serve, pairing, and handoff commands.</summary>
public sealed partial class SparksController
{
    /// <summary>Returns local Host daemon status and pending visual SAS requests.</summary>
    public SparksHostStatus? EnvHostStatus()
    {
        var raw = Send(SparksJson.WriteObject(static w => w.WriteString("op", "env_host_status")));
        return raw is null ? null : SparksJson.ParseHostStatus(raw);
    }

    /// <summary>Starts the loopback remote Host daemon.</summary>
    public SparksHostStatus? EnvHostStart(ushort? port = null)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_host_start");
            if (port is { } p)
            {
                w.WriteNumber("port", p);
            }
        }));
        if (raw is null)
        {
            return null;
        }
        Refresh();
        return SparksJson.ParseHostStatus(raw);
    }

    /// <summary>Stops the loopback remote Host daemon and tears down dedicated Tailscale Serve off the UI thread.</summary>
    public async Task<SparksHostStatus?> EnvHostStopAsync()
    {
        var raw = await SendAsync(SparksJson.WriteObject(static w => w.WriteString("op", "env_host_stop")));
        if (raw is null)
        {
            return null;
        }
        Refresh();
        return SparksJson.ParseHostStatus(raw);
    }

    /// <summary>Probes local Tailscale daemon and peers asynchronously.</summary>
    public async Task<SparksTailscaleStatus?> EnvTailscaleProbeAsync()
    {
        var raw = await SendAsync(SparksJson.WriteObject(static w => w.WriteString("op", "env_tailscale_probe")));
        return raw is null ? null : SparksJson.ParseTailscaleStatus(raw);
    }

    /// <summary>Enables private Tailscale Serve for Flash's dedicated HTTPS port asynchronously.</summary>
    public async Task<SparksTailscaleServeInfo?> EnvTailscaleServeEnableAsync(ushort? httpsPort = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_tailscale_serve_enable");
            if (httpsPort is { } p)
            {
                w.WriteNumber("https_port", p);
            }
        }));
        if (raw is null)
        {
            return null;
        }
        _status("Enabled private Tailscale Serve");
        Refresh();
        return SparksJson.ParseTailscaleServe(raw);
    }

    /// <summary>Disables Flash's dedicated Tailscale Serve port asynchronously.</summary>
    public async Task<bool> EnvTailscaleServeDisableAsync(ushort? httpsPort = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_tailscale_serve_disable");
            if (httpsPort is { } p)
            {
                w.WriteNumber("https_port", p);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Disabled Tailscale Serve");
        Refresh();
        return true;
    }

    /// <summary>Opens a 120-second interactive visual SAS pairing window on this Host.</summary>
    public long? EnvPairWindowOpen()
    {
        var raw = Send(SparksJson.WriteObject(static w => w.WriteString("op", "env_pair_window_open")));
        if (raw is null)
        {
            return null;
        }
        _status("Pairing window open for 120 seconds");
        Refresh();
        return SparksJson.ParseExpiresAtMs(raw);
    }

    /// <summary>Generates a single-use 5-minute 256-bit <c>flash-link://</c> pairing URI.</summary>
    public SparksFlashLinkResult? EnvPairFlashLink(string? endpointUrl = null)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_flash_link");
            if (!string.IsNullOrWhiteSpace(endpointUrl))
            {
                w.WriteString("endpoint_url", endpointUrl);
            }
        }));
        if (raw is null)
        {
            return null;
        }
        Refresh();
        return SparksJson.ParseFlashLink(raw);
    }

    /// <summary>Approves a pending Host-side Vaudenay visual SAS pairing request.</summary>
    public bool EnvPairApprove(string pairId, bool? shareLocalSessions = null)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_approve");
            w.WriteString("pair_id", pairId);
            if (shareLocalSessions is { } share)
            {
                w.WriteBoolean("share_local_sessions", share);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Approved remote machine link");
        Refresh();
        return true;
    }

    /// <summary>Rejects a pending Host-side Vaudenay visual SAS pairing request.</summary>
    public bool EnvPairReject(string pairId)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_reject");
            w.WriteString("pair_id", pairId);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Rejected pairing request");
        Refresh();
        return true;
    }

    /// <summary>Initiates interactive visual SAS pairing with a remote Host asynchronously.</summary>
    public async Task<SparksPairBeginResult?> EnvPairBeginAsync(string endpointUrl, string? label = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_begin");
            w.WriteString("endpoint_url", endpointUrl);
            if (!string.IsNullOrWhiteSpace(label))
            {
                w.WriteString("label", label);
            }
        }));
        return raw is null ? null : SparksJson.ParsePairBegin(raw);
    }

    /// <summary>Polls Host approval status for an in-flight visual SAS pairing asynchronously.</summary>
    public async Task<SparksPairPollResult?> EnvPairPollAsync(string pairId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_poll");
            w.WriteString("pair_id", pairId);
        }));
        var reply = raw is null ? null : SparksJson.ParsePairPoll(raw);
        if (reply?.State == "approved")
        {
            Refresh();
        }
        return reply;
    }

    /// <summary>Completes one-paste <c>flash-link://</c> pairing asynchronously.</summary>
    public async Task<SparksEnvironment?> EnvPairLinkAsync(string flashLink, string? label = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_pair_link");
            w.WriteString("flash_link", flashLink);
            if (!string.IsNullOrWhiteSpace(label))
            {
                w.WriteString("label", label);
            }
        }));
        var env = raw is null ? null : SparksJson.ParseWrappedEnvironment(raw);
        if (env is not null)
        {
            _status($"Linked {env.Label}");
            Refresh();
        }
        return env;
    }

    /// <summary>Probes E2EE reachability and latency for a paired peer asynchronously.</summary>
    public async Task<SparksPingResult?> EnvPingAsync(string environmentId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_ping");
            w.WriteString("environment_id", environmentId);
        }));
        return raw is null ? null : SparksJson.ParsePing(raw);
    }

    /// <summary>Updates mutable settings on a paired peer asynchronously.</summary>
    public async Task<SparksEnvironment?> EnvUpdateAsync(
        string environmentId,
        string? remoteMaxPolicy = null,
        bool? autoConnect = null,
        bool? shareLocalSessions = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_update");
            w.WriteString("environment_id", environmentId);
            if (remoteMaxPolicy is not null)
            {
                w.WriteString("remote_max_policy", remoteMaxPolicy);
            }
            if (autoConnect is { } ac)
            {
                w.WriteBoolean("auto_connect", ac);
            }
            if (shareLocalSessions is { } share)
            {
                w.WriteBoolean("share_local_sessions", share);
            }
        }));
        var env = raw is null ? null : SparksJson.ParseWrappedEnvironment(raw);
        if (env is not null)
        {
            Refresh();
        }
        return env;
    }

    /// <summary>Synchronizes all T3 Connect shared sessions from a paired remote machine asynchronously.</summary>
    public async Task<SparksEnvSyncResult?> EnvSyncSessionsAsync(string environmentId, bool suppressError = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_sync_sessions");
            w.WriteString("environment_id", environmentId);
        }), suppressError);
        var res = raw is null ? null : SparksJson.ParseEnvSyncResult(raw);
        if (res is not null)
        {
            Refresh();
        }
        return res;
    }

    /// <summary>Unlinks and revokes a paired peer asynchronously.</summary>
    public async Task<bool> EnvUnlinkAsync(string environmentId)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_unlink");
            w.WriteString("environment_id", environmentId);
        }));
        if (raw is null)
        {
            return false;
        }
        _status("Unlinked remote machine");
        Refresh();
        return true;
    }

    /// <summary>Queries capabilities for a paired remote peer asynchronously.</summary>
    public async Task<SparksEnvCapabilities?> EnvCapabilitiesAsync(string environmentId, bool suppressError = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_capabilities");
            w.WriteString("environment_id", environmentId);
        }), suppressError);
        return raw is null ? null : SparksJson.ParseCapabilities(raw);
    }

    /// <summary>Lists exposed projects on a paired peer asynchronously; returns null on error and empty list when none are exposed.</summary>
    public async Task<IReadOnlyList<SparksRemoteProjectSummary>?> EnvProjectsListAsync(string environmentId, bool suppressError = false)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "env_projects_list");
            w.WriteString("environment_id", environmentId);
        }), suppressError);
        return raw is null ? null : SparksJson.ParseRemoteProjects(raw);
    }

    /// <summary>Links or unlinks a local project to a remote project on a paired peer.</summary>
    public bool ProjectLinkRemote(string localProjectId, string environmentId, string? remoteProjectId = null, bool remove = false)
    {
        var raw = Send(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "project_link_remote");
            w.WriteString("local_project_id", localProjectId);
            w.WriteString("environment_id", environmentId);
            w.WriteBoolean("remove", remove);
            if (!string.IsNullOrWhiteSpace(remoteProjectId))
            {
                w.WriteString("remote_project_id", remoteProjectId);
            }
        }));
        if (raw is null)
        {
            return false;
        }
        Refresh();
        return true;
    }

    /// <summary>Hands off a local thread to a paired remote machine asynchronously.</summary>
    public async Task<SparksHandoffResult?> ThreadHandoffAsync(
        string threadId,
        string targetEnvironmentId,
        string? remoteProjectId = null,
        bool includePatch = false,
        string? prompt = null)
    {
        var raw = await SendAsync(SparksJson.WriteObject(w =>
        {
            w.WriteString("op", "thread_handoff");
            w.WriteString("thread_id", threadId);
            w.WriteString("target_environment_id", targetEnvironmentId);
            w.WriteBoolean("include_patch", includePatch);
            if (!string.IsNullOrWhiteSpace(remoteProjectId))
            {
                w.WriteString("remote_project_id", remoteProjectId);
            }
            if (!string.IsNullOrWhiteSpace(prompt))
            {
                w.WriteString("prompt", prompt);
            }
        }));
        var res = raw is null ? null : SparksJson.ParseHandoff(raw);
        if (res is not null)
        {
            _status($"Handed off thread to {res.TargetEnvironmentLabel}");
            Refresh();
        }
        return res;
    }
}
