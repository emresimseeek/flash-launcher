using Flash.Kit.App;
using Flash.Kit.DesktopShell;
using Flash.Kit.Icons;
using Flash.Kit.Secrets;
using Flash.Kit.Sparks;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// Windows Flash Sparks Phase 1 + Phase 2 tests over real hermetic <see cref="Flash.Core.Core"/> instances:
/// projects, threads, mode/effort, automations, repo <c>.mcp.json</c> SHA-256 trust, two-node live loopback
/// E2EE <c>flash-link://</c> pairing, interactive Vaudenay visual SAS pairing, direct remote <c>thread_create</c>,
/// cross-machine <c>thread_handoff</c>, <c>remote_exposed</c> revocation, <c>env_unlink</c>, <c>ShellActivityJson</c>
/// Sparks ambient payload, and <see cref="RowGlyphs"/> coverage for all 4 Windows Sparks launcher commands.
/// </summary>
public sealed class SparksTests
{
    private static (Flash.Core.Core Core, SparksController Controller, string RepoDir) HermeticSparks(Scratch scratch, string label)
    {
        var dataDir = Path.Combine(scratch.Path, label + "-data");
        var repoDir = Path.Combine(scratch.Path, label + "-repo");
        _ = Directory.CreateDirectory(dataDir);
        _ = Directory.CreateDirectory(repoDir);
        File.WriteAllText(
            Path.Combine(repoDir, ".mcp.json"),
            """{ "mcpServers": { "stitch": { "url": "https://stitch.example.com/mcp" } } }""");

        var start = CoreStart.Open(dataDir, _ => { }, null, SecretVault.InMemory());
        Assert.Null(start.Error);
        var core = start.Core!;
        var controller = new SparksController(new CoreSparks(new CoreClient(core)), _ => { });
        controller.EnsureLoaded();
        return (core, controller, repoDir);
    }

    [Fact]
    public void SparksLocalLifecycleProjectsThreadsMcpTrustAndAutomations()
    {
        using var scratch = new Scratch("sparks-win-local");
        var (core, sparks, repoDir) = HermeticSparks(scratch, "local");
        using (core)
        {
            Assert.True(sparks.State.Enabled);
            var proj = sparks.AddProject(repoDir, "WinRepo", "in_place");
            Assert.NotNull(proj);
            Assert.Single(sparks.State.Projects);

            // Repo .mcp.json starts untrusted until explicitly approved by SHA-256.
            var mcp0 = sparks.ProjectMcpStatus(proj.Id);
            Assert.NotNull(mcp0);
            Assert.False(mcp0.RepoManifestTrusted);
            Assert.NotNull(mcp0.UntrustedSha256Hex);
            Assert.Equal(1, mcp0.UntrustedServerCount);

            Assert.True(sparks.ApproveProjectMcpTrust(proj.Id, mcp0.UntrustedSha256Hex));
            var mcp1 = sparks.ProjectMcpStatus(proj.Id);
            Assert.NotNull(mcp1);
            Assert.True(mcp1.RepoManifestTrusted);
            Assert.Contains("stitch", mcp1.ActiveServers);

            Assert.True(sparks.SetProjectMcpOverride(proj.Id, "stitch", enabled: false));
            var mcp2 = sparks.ProjectMcpStatus(proj.Id);
            Assert.NotNull(mcp2);
            Assert.DoesNotContain("stitch", mcp2.ActiveServers);

            Assert.True(sparks.RevokeProjectMcpTrust(proj.Id));
            var mcp3 = sparks.ProjectMcpStatus(proj.Id);
            Assert.NotNull(mcp3);
            Assert.False(mcp3.RepoManifestTrusted);

            // Thread CRUD + mode/effort + driver switch.
            var thr = sparks.CreateThread(proj.Id, "Windows Sparks Build", worktreeMode: "in_place", interactionMode: "plan", reasoningEffort: "high");
            Assert.NotNull(thr);
            Assert.Equal("plan", thr.InteractionMode);
            Assert.Equal("high", thr.ReasoningEffort);

            Assert.True(sparks.UpdateThread(thr.Id, interactionMode: "default", reasoningEffort: "xhigh"));
            Assert.True(sparks.SwitchDriver(thr.Id, "codex_cli", "gpt-5.4"));
            var detail = sparks.ThreadDetail(thr.Id);
            Assert.NotNull(detail);
            Assert.Equal("default", detail.Thread.InteractionMode);
            Assert.Equal("xhigh", detail.Thread.ReasoningEffort);
            Assert.Equal("codex_cli", detail.Thread.Driver);

            // Automations CRUD.
            Assert.True(sparks.SaveAutomation(proj.Id, "Nightly Audit", "Audit commits", "native", 3600, "read_only"));
            Assert.Single(sparks.State.Automations);
            var autoId = sparks.State.Automations[0].Id;
            Assert.True(sparks.ToggleAutomation(autoId, enabled: false));
            Assert.True(sparks.DeleteAutomation(autoId));
            Assert.True(sparks.DeleteThread(thr.Id, force: true));
        }
    }

    [Fact]
    public async Task TwoNodeLoopbackFlashLinkPairingRemoteThreadCreateHandoffAndUnlink()
    {
        using var scratch = new Scratch("sparks-win-remote-link");
        var (hostCore, host, hostRepo) = HermeticSparks(scratch, "host");
        var (clientCore, client, clientRepo) = HermeticSparks(scratch, "client");
        using (hostCore)
        using (clientCore)
        {
            try
            {
                var hostProj = host.AddProject(hostRepo, "MacRepo", "in_place");
                var clientProj = client.AddProject(clientRepo, "WinRepo", "in_place");
                Assert.NotNull(hostProj);
                Assert.NotNull(clientProj);

                var status = host.EnvHostStart(port: 0);
                Assert.NotNull(status);
                Assert.True(status.Running);
                Assert.True(host.State.RemoteHostRunning);

                var link = host.EnvPairFlashLink();
                Assert.NotNull(link);
                Assert.StartsWith("flash-link://pair/v1?", link.FlashLink, StringComparison.Ordinal);

                var env = await client.EnvPairLinkAsync(link.FlashLink, "Mac Studio");
                Assert.NotNull(env);
                Assert.Equal("Mac Studio", env.Label);
                Assert.Equal("Mac Studio", client.EnvironmentLabel(env.Id));

                // Host inbound record must not appear in OutboundEnvironments.
                host.Refresh();
                Assert.NotEmpty(host.State.Environments);
                Assert.Empty(host.OutboundEnvironments);

                var ping = await client.EnvPingAsync(env.Id);
                Assert.NotNull(ping);
                Assert.True(ping.Ok);

                var caps = await client.EnvCapabilitiesAsync(env.Id);
                Assert.NotNull(caps);
                Assert.Equal(1u, caps.ProtocolVersion);

                var projects = await client.EnvProjectsListAsync(env.Id);
                Assert.NotNull(projects);
                Assert.Contains(projects, p => p.Id == hostProj.Id);

                Assert.True(client.ProjectLinkRemote(clientProj.Id, env.Id, hostProj.Id));
                Assert.Equal(hostProj.Id, client.LinkedRemoteProjectId(clientProj.Id, env.Id));

                // Direct remote thread creation.
                var remoteThread = await client.CreateThreadAsync(clientProj.Id, "Run on Mac", environmentId: env.Id);
                Assert.NotNull(remoteThread);
                Assert.True(remoteThread.IsRemote);
                Assert.Equal(env.Id, remoteThread.EnvironmentId);

                // Cross-machine handoff archives source thread and creates remote proxy.
                var localThread = client.CreateThread(clientProj.Id, "Handoff Source", worktreeMode: "in_place");
                Assert.NotNull(localThread);
                var handoff = await client.ThreadHandoffAsync(localThread.Id, env.Id, includePatch: false);
                Assert.NotNull(handoff);
                Assert.True(handoff.TargetThread.IsRemote);
                Assert.True(handoff.SourceThread?.Archived);

                // Hiding host project returns an explicit empty list [].
                Assert.True(host.UpdateProject(hostProj.Id, remoteExposed: false));
                var afterHide = await client.EnvProjectsListAsync(env.Id);
                Assert.NotNull(afterHide);
                Assert.Empty(afterHide);

                Assert.True(await client.EnvUnlinkAsync(env.Id));
                Assert.Empty(client.State.Environments);
            }
            finally
            {
                _ = await host.EnvHostStopAsync();
            }
        }
    }

    [Fact]
    public async Task TwoNodeInteractiveVisualSasPairingApprovesCleanly()
    {
        using var scratch = new Scratch("sparks-win-sas");
        var (hostCore, host, _) = HermeticSparks(scratch, "sas-host");
        var (clientCore, client, _) = HermeticSparks(scratch, "sas-client");
        using (hostCore)
        using (clientCore)
        {
            try
            {
                var status = host.EnvHostStart(port: 0);
                Assert.NotNull(status?.LoopbackUrl);
                Assert.NotNull(host.EnvPairWindowOpen());

                var begun = await client.EnvPairBeginAsync(status.LoopbackUrl, "Build Mac");
                Assert.NotNull(begun);
                Assert.Equal(7, begun.SasCode.Length);

                var hostNow = host.EnvHostStatus();
                Assert.NotNull(hostNow);
                var pending = Assert.Single(hostNow.PendingPairApprovals, p => p.PairId == begun.PairId);
                Assert.Equal(begun.SasCode, pending.SasCode);

                Assert.True(host.EnvPairApprove(begun.PairId));

                var polled = await client.EnvPairPollAsync(begun.PairId);
                Assert.NotNull(polled);
                Assert.Equal("approved", polled.State);
                Assert.NotNull(polled.Environment);
                Assert.Equal("Build Mac", polled.Environment.Label);
                Assert.True(await client.EnvUnlinkAsync(polled.Environment.Id));
            }
            finally
            {
                _ = await host.EnvHostStopAsync();
            }
        }
    }

    [Fact]
    public void SparksRowGlyphsAndShellActivityJsonAreValid()
    {
        foreach (var key in new[] { "sparks.open", "sparks.new", "sparks.automations", "sparks.mcp" })
        {
            Assert.True(RowGlyphs.ByIconKey.ContainsKey(key), $"missing RowGlyphs entry for {key}");
        }

        var sparks = new ShellSparksActivity("needs_approval", "Mac \u00B7 Approve run_shell", "apr_1", "run_shell", "Mac", "thr_1");
        var json = ShellActivityJson.Full(ShellDictationPhase.Idle, 0, ShellTimer.None, ShellMedia.None, null, null, null, sparks);
        Assert.Contains("\"sparks\":{\"attention\":\"needs_approval\"", json, StringComparison.Ordinal);
        Assert.Contains("\"approval_id\":\"apr_1\"", json, StringComparison.Ordinal);

        var cleared = ShellActivityJson.Full(ShellDictationPhase.Idle, 0, ShellTimer.None, ShellMedia.None, null, null, null, null);
        Assert.Contains("\"sparks\":null", cleared, StringComparison.Ordinal);
    }

    [Fact]
    public async Task T3ConnectFullSessionSyncMirrorsThreadsAndHydratesDetail()
    {
        using var scratch = new Scratch("sparks-win-t3-connect");
        var (hostCore, host, hostRepo) = HermeticSparks(scratch, "t3c-host");
        var (clientCore, client, _) = HermeticSparks(scratch, "t3c-client");
        using (hostCore)
        using (clientCore)
        {
            try
            {
                var hostProj = host.AddProject(hostRepo, "HostWorkspace", "in_place");
                Assert.NotNull(hostProj);
                var hostThread = host.CreateThread(hostProj.Id, "Existing Host Session", worktreeMode: "in_place", interactionMode: "plan", reasoningEffort: "high");
                Assert.NotNull(hostThread);

                var status = host.EnvHostStart(port: 0);
                Assert.NotNull(status);
                Assert.True(status.Running);
                var link = host.EnvPairFlashLink();
                Assert.NotNull(link);

                var env = await client.EnvPairLinkAsync(link.FlashLink, "MacBook Pro");
                Assert.NotNull(env);

                // Default share_local_sessions is false.
                var capsBefore = await client.EnvCapabilitiesAsync(env.Id);
                Assert.NotNull(capsBefore);
                Assert.False(capsBefore.ShareLocalSessions);
                Assert.Equal(0, capsBefore.SharedThreadCount);

                var syncBefore = await client.EnvSyncSessionsAsync(env.Id);
                Assert.NotNull(syncBefore);
                Assert.Equal(0, syncBefore.SyncedThreads);

                // Host enables T3 Connect local session sharing for this peer.
                host.Refresh();
                var inboundPeer = Assert.Single(host.State.Environments);
                var updated = await host.EnvUpdateAsync(inboundPeer.Id, shareLocalSessions: true);
                Assert.NotNull(updated);
                Assert.True(updated.ShareLocalSessions);

                var capsAfter = await client.EnvCapabilitiesAsync(env.Id);
                Assert.NotNull(capsAfter);
                Assert.True(capsAfter.ShareLocalSessions);
                Assert.Equal(1, capsAfter.ExposedProjectCount);
                Assert.Equal(1, capsAfter.SharedThreadCount);

                var syncAfter = await client.EnvSyncSessionsAsync(env.Id);
                Assert.NotNull(syncAfter);
                Assert.True(syncAfter.ShareLocalSessions);
                Assert.Equal(1, syncAfter.SyncedThreads);

                var mirrored = Assert.Single(client.State.Inbox, t => t.Title == "Existing Host Session");
                Assert.True(mirrored.IsRemote);
                Assert.Equal(hostThread.Id, mirrored.RemoteThreadId);
                Assert.Empty(client.LocalProjects);
                Assert.Equal("HostWorkspace", client.ProjectName(mirrored.ProjectId));

                // Hydrate full remote detail off the UI thread.
                var detail = await client.ThreadDetailAsync(mirrored.Id, includeDiff: false, syncRemote: true);
                Assert.NotNull(detail);
                Assert.Equal("plan", detail.Thread.InteractionMode);

                // Hydrated remote history survives local sync_remote=false refresh ticks.
                var histRun = new SparksRun("run_hist", mirrored.Id, "native", "default", "plan", "high", "completed", "Prompt", null, 5, 10, 100, 200);
                var histEv = new SparksAgentEvent("text_delta", "run_hist", mirrored.Id, null, null, "Answer", null, null, null, null, null, null, null, null, null, null, null, null, null, null);
                var hydrated = detail with
                {
                    Runs = [histRun],
                    EventsByRun = new Dictionary<string, IReadOnlyList<SparksAgentEvent>>(StringComparer.Ordinal) { ["run_hist"] = [histEv] },
                };
                var merged = detail.MergeHydratedHistory(hydrated);
                Assert.Single(merged.Runs, r => r.Id == "run_hist");
                Assert.Equal("Answer", Assert.Single(merged.EventsByRun["run_hist"]).Delta);

                // Remote-only thread creation without a local project link.
                var remoteOnly = await client.CreateThreadAsync(
                    projectId: null,
                    title: "Remote Only Task",
                    environmentId: env.Id,
                    remoteProjectId: hostProj.Id,
                    remoteProjectName: hostProj.Name);
                Assert.NotNull(remoteOnly);
                Assert.True(remoteOnly.IsRemote);
                Assert.Equal(env.Id, remoteOnly.EnvironmentId);

                Assert.True(await client.EnvUnlinkAsync(env.Id));
                Assert.Empty(client.State.Environments);
                Assert.DoesNotContain(client.State.Inbox, t => t.IsRemote);
            }
            finally
            {
                _ = await host.EnvHostStopAsync();
            }
        }
    }
}
