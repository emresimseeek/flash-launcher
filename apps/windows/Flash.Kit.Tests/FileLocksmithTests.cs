using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class FileLocksmithTests
{
    private sealed class FakeFileLocksmithDriver : IFileLocksmithDriver
    {
        public FileLockScanResult NextResult { get; set; } = new(1, []);
        public List<int> GracefulClosedPids { get; } = [];
        public List<int> ForceEndedPids { get; } = [];
        public List<long> ReceivedStartTimes { get; } = [];
        public List<string> RevealedPaths { get; } = [];
        public Func<string, CancellationToken, Task<FileLockScanResult>>? CustomScanAsync { get; set; }

        public Task<FileLockScanResult> ScanAsync(string targetPath, CancellationToken ct = default) =>
            CustomScanAsync is not null ? CustomScanAsync(targetPath, ct) : Task.FromResult(NextResult);

        public bool CloseAppGracefully(int pid, long expectedStartTimeFileTime = 0)
        {
            GracefulClosedPids.Add(pid);
            ReceivedStartTimes.Add(expectedStartTimeFileTime);
            return true;
        }

        public bool ForceEndProcess(int pid, long expectedStartTimeFileTime = 0)
        {
            ForceEndedPids.Add(pid);
            ReceivedStartTimes.Add(expectedStartTimeFileTime);
            return true;
        }

        public bool RevealInExplorer(string targetPath)
        {
            RevealedPaths.Add(targetPath);
            return true;
        }
    }

    private sealed class FakeFileLocksmithHost : IFileLocksmithHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public void Protected_process_shield_blocks_system_critical_services_and_self_pid()
    {
        const int selfPid = 9999;

        Assert.True(FileLocksmithModel.IsProtectedProcess(4, "System", FileLockHolderKind.OtherApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(0, "Idle", FileLockHolderKind.OtherApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(selfPid, "Flash", FileLockHolderKind.MainWindowApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1200, "custom", FileLockHolderKind.CriticalSystem, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1201, "custom", FileLockHolderKind.Service, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1202, "dwm.exe", FileLockHolderKind.MainWindowApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1203, "csrss", FileLockHolderKind.OtherApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1204, "lsass", FileLockHolderKind.OtherApp, selfPid));
        Assert.True(FileLocksmithModel.IsProtectedProcess(1205, "svchost.exe", FileLockHolderKind.OtherApp, selfPid));

        Assert.False(FileLocksmithModel.IsProtectedProcess(4242, "notepad", FileLockHolderKind.MainWindowApp, selfPid));
        Assert.False(FileLocksmithModel.IsProtectedProcess(4243, "EXCEL.EXE", FileLockHolderKind.MainWindowApp, selfPid));
    }

    [Fact]
    public async Task Enforces_shield_graceful_close_and_two_step_force_end_confirmation()
    {
        const int selfPid = 8888;
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeFileLocksmithHost();
        var driver = new FakeFileLocksmithDriver
        {
            NextResult = new FileLockScanResult(
                ScannedFileCount: 12,
                Holders:
                [
                    new FileLockHolder(4, "System", "System", FileLockHolderKind.CriticalSystem, false, false),
                    new FileLockHolder(selfPid, "Flash", "Flash", FileLockHolderKind.MainWindowApp, true, false),
                    new FileLockHolder(5100, "Desktop Window Manager", "dwm", FileLockHolderKind.OtherApp, false, false),
                    new FileLockHolder(7777, "Microsoft Excel", "EXCEL", FileLockHolderKind.MainWindowApp, true, false),
                ],
                Truncated: true),
        };

        var model = new FileLocksmithModel(currentPidOverride: selfPid);
        Assert.True(await model.ScanPathAsync(@"C:\Projects\Q4Budget", driver, host, ct));
        Assert.Equal(12, model.ScannedFileCount);
        Assert.True(model.WasTruncated);
        Assert.Equal(4, model.Holders.Count);
        Assert.Equal(3, model.ProtectedCount);

        // Protected processes are strictly blocked from both close and force end
        Assert.False(model.RequestCloseApp(4, driver, host));
        Assert.False(model.RequestForceEnd(4, driver, host));
        Assert.False(model.RequestCloseApp(selfPid, driver, host));
        Assert.False(model.RequestForceEnd(selfPid, driver, host));
        Assert.False(model.RequestCloseApp(5100, driver, host));
        Assert.False(model.RequestForceEnd(5100, driver, host));
        Assert.Empty(driver.GracefulClosedPids);
        Assert.Empty(driver.ForceEndedPids);

        // Unprotected user app: graceful close succeeds
        Assert.True(model.RequestCloseApp(7777, driver, host));
        Assert.Equal([7777], driver.GracefulClosedPids);

        // Unprotected user app: Force End requires explicit 2-step confirmation
        Assert.False(model.RequestForceEnd(7777, driver, host));
        Assert.Equal(7777, model.PendingForceEndPid);
        Assert.Empty(driver.ForceEndedPids);

        Assert.True(model.RequestForceEnd(7777, driver, host));
        Assert.Null(model.PendingForceEndPid);
        Assert.Equal([7777], driver.ForceEndedPids);
    }

    [Fact]
    public async Task Rejects_traversal_and_never_logs_file_paths_or_process_names()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeFileLocksmithHost();
        var driver = new FakeFileLocksmithDriver
        {
            NextResult = new FileLockScanResult(
                ScannedFileCount: 1,
                Holders:
                [
                    new FileLockHolder(6001, "ConfidentialTaxSoftware", "TaxApp2026", FileLockHolderKind.MainWindowApp, true, false),
                ]),
        };

        var model = new FileLocksmithModel(currentPidOverride: 1000);
        Assert.False(FileLocksmithModel.ValidateTargetPath(@"C:\Users\..\secret.docx"));
        Assert.False(await model.ScanPathAsync(@"..\escape.txt", driver, host, ct));

        var secretPath = @"C:\Users\Executive\TopSecretMerger_2026.xlsx";
        Assert.True(await model.ScanPathAsync(secretPath, driver, host, ct));

        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("file_locksmith", logLine, StringComparison.Ordinal);
        Assert.Contains("scanned=1", logLine, StringComparison.Ordinal);
        Assert.Contains("holders=1", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("Executive", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("TopSecretMerger", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ConfidentialTaxSoftware", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("TaxApp2026", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("TopSecretMerger", summary, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("TaxApp2026", summary, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Hide_shutdown_cleanup_and_conflict_free_shortcut_work()
    {
        var host = new FakeFileLocksmithHost();
        var model = new FileLocksmithModel(currentPidOverride: 1000);

        model.Show(host);
        Assert.True(model.IsVisible);
        model.Hide(host);
        Assert.False(model.IsVisible);
        Assert.Null(model.PendingForceEndPid);

        model.Show(host);
        model.Shutdown();
        Assert.False(model.IsVisible);
        Assert.Empty(model.Holders);

        var actions = FileLocksmithAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(FileLocksmithActionKind.ToggleHud, FileLocksmithAction.Match(actions[0]));
        Assert.Equal(FileLocksmithActionKind.RefreshScan, FileLocksmithAction.Match(actions[1]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('I', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            VisualSwitcherAction.ToggleShortcut,
            CameraMirrorAction.ToggleShortcut,
            BatteryHealthAction.ToggleShortcut,
            VideoToolsAction.ToggleShortcut,
            BluetoothHudAction.ToggleShortcut,
            AutoThemeAction.CreateRowActions()[0].Shortcut,
            AmbientNoiseAction.CreateRowActions()[0].Shortcut,
            QuickChecklistAction.CreateRowActions()[0].Shortcut,
            WorldClockAction.CreateRowActions()[0].Shortcut,
            ScreenDrawAction.CreateRowActions()[0].Shortcut,
            TeleprompterAction.CreateRowActions()[0].Shortcut,
            BreakCurtainAction.CreateRowActions()[0].Shortcut,
            CleanKeyboardAction.CreateRowActions()[0].Shortcut,
        };
        Assert.DoesNotContain(toggleShortcut, otherShortcuts);
    }

    [Fact]
    public async Task Stale_scan_cannot_overwrite_newer_scan_hide_clears_holders_and_guard_prevents_double_click_kill()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeFileLocksmithHost();
        var slowFirstTcs = new TaskCompletionSource<FileLockScanResult>(TaskCreationOptions.RunContinuationsAsynchronously);
        var driver = new FakeFileLocksmithDriver
        {
            CustomScanAsync = (path, _) => path.EndsWith("old.txt", StringComparison.OrdinalIgnoreCase)
                ? slowFirstTcs.Task
                : Task.FromResult(new FileLockScanResult(
                    1,
                    [new FileLockHolder(4321, "NewApp", "newapp", FileLockHolderKind.MainWindowApp, true, false, ProcessStartTimeFileTime: 133_500_000_000_000_000L)])),
        };

        long nowMs = 1000;
        var model = new FileLocksmithModel(currentPidOverride: 1000, clockMs: () => nowMs, forceConfirmGuardMs: 400);

        var oldScan = model.ScanPathAsync(@"C:\Temp\old.txt", driver, host, ct);
        Assert.True(await model.ScanPathAsync(@"C:\Temp\new.txt", driver, host, ct));
        Assert.Single(model.Holders);
        Assert.Equal(4321, model.Holders[0].Pid);

        // Complete the older scan after the newer one finished: must NOT overwrite Holders.
        slowFirstTcs.SetResult(new FileLockScanResult(
            1,
            [new FileLockHolder(9999, "StaleApp", "stale", FileLockHolderKind.MainWindowApp, true, false)]));
        Assert.False(await oldScan);
        Assert.Single(model.Holders);
        Assert.Equal(4321, model.Holders[0].Pid);

        // Double-click guard blocks immediate second click, then succeeds after 400ms and forwards ProcessStartTimeFileTime.
        Assert.False(model.RequestForceEnd(4321, driver, host));
        nowMs = 1100;
        Assert.False(model.RequestForceEnd(4321, driver, host));
        Assert.Empty(driver.ForceEndedPids);
        nowMs = 1500;
        Assert.True(model.RequestForceEnd(4321, driver, host));
        Assert.Equal([4321], driver.ForceEndedPids);
        Assert.Equal([133_500_000_000_000_000L], driver.ReceivedStartTimes);

        // Hide clears stale holders so PIDs cannot be acted upon later.
        model.Hide(host);
        Assert.Empty(model.Holders);
    }
}
