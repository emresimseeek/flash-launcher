using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class CameraMirrorTests
{
    private sealed class FakeCameraMirrorDriver : ICameraMirrorDriver
    {
        public CameraMirrorPermission PermissionResult { get; set; } = CameraMirrorPermission.Authorized;
        public bool ThrowOnStart { get; set; }
        public int StartCount { get; private set; }
        public int StopCount { get; private set; }
        public bool PrivacyOpened { get; private set; }

        public Task<CameraMirrorPermission> StartSessionAsync(CancellationToken ct = default)
        {
            StartCount++;
            if (ThrowOnStart)
            {
                throw new InvalidOperationException("Capture device busy");
            }
            return Task.FromResult(PermissionResult);
        }

        public Task StopSessionAsync()
        {
            StopCount++;
            return Task.CompletedTask;
        }

        public bool OpenPrivacySettings()
        {
            PrivacyOpened = true;
            return true;
        }
    }

    private sealed class FakeCameraMirrorHost : ICameraMirrorHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public async Task Handles_authorized_denied_unavailable_and_error_permission_flows()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeCameraMirrorHost();
        var driver = new FakeCameraMirrorDriver();
        var model = new CameraMirrorModel();

        // Authorized -> Running
        driver.PermissionResult = CameraMirrorPermission.Authorized;
        await model.OpenAsync(driver, host, ct);
        Assert.True(model.IsVisible);
        Assert.True(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.Running, model.State);

        // Denied -> PermissionRequired, session not running
        driver.PermissionResult = CameraMirrorPermission.Denied;
        await model.OpenAsync(driver, host, ct);
        Assert.False(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.PermissionRequired, model.State);

        // Unavailable -> NoCamera
        driver.PermissionResult = CameraMirrorPermission.Unavailable;
        await model.OpenAsync(driver, host, ct);
        Assert.False(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.NoCamera, model.State);

        // Exception -> Error and driver StopSessionAsync invoked
        driver.ThrowOnStart = true;
        await model.OpenAsync(driver, host, ct);
        Assert.False(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.Error, model.State);
        Assert.True(driver.StopCount >= 1);
    }

    [Fact]
    public void Cycles_shape_size_mirror_and_ring_light_deterministically()
    {
        var host = new FakeCameraMirrorHost();
        var model = new CameraMirrorModel();

        Assert.True(model.IsMirrored);
        Assert.Equal(CameraMirrorShape.RoundedRect, model.Shape);
        Assert.Equal(CameraMirrorSize.Medium, model.Size);
        Assert.False(model.IsRingLightOn);

        model.ToggleMirror(host);
        Assert.False(model.IsMirrored);
        model.ToggleMirror(host);
        Assert.True(model.IsMirrored);

        model.CycleShape(host);
        Assert.Equal(CameraMirrorShape.Circle, model.Shape);
        model.CycleShape(host);
        Assert.Equal(CameraMirrorShape.RoundedRect, model.Shape);

        Assert.Equal((320, 320), CameraMirrorMetrics.PreviewDimensionsFor(model.Size));
        model.CycleSize(host);
        Assert.Equal(CameraMirrorSize.Wide, model.Size);
        Assert.Equal((400, 260), CameraMirrorMetrics.PreviewDimensionsFor(model.Size));
        model.CycleSize(host);
        Assert.Equal(CameraMirrorSize.Compact, model.Size);
        Assert.Equal((240, 240), CameraMirrorMetrics.PreviewDimensionsFor(model.Size));
        model.CycleSize(host);
        Assert.Equal(CameraMirrorSize.Medium, model.Size);

        model.ToggleRingLight(host);
        Assert.True(model.IsRingLightOn);
    }

    [Fact]
    public async Task Close_and_shutdown_immediately_stop_camera_session()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeCameraMirrorHost();
        var driver = new FakeCameraMirrorDriver();
        var model = new CameraMirrorModel();

        await model.OpenAsync(driver, host, ct);
        Assert.True(model.IsSessionRunning);

        await model.CloseAsync(driver, host);
        Assert.False(model.IsVisible);
        Assert.False(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.Idle, model.State);
        Assert.Equal(1, driver.StopCount);

        await model.OpenAsync(driver, host, ct);
        Assert.True(model.IsSessionRunning);

        await model.ShutdownAsync(driver, host);
        Assert.False(model.IsVisible);
        Assert.False(model.IsSessionRunning);
        Assert.Equal(CameraMirrorState.Idle, model.State);
        Assert.Equal(2, driver.StopCount);
    }

    [Fact]
    public void Privacy_logs_never_leak_camera_identity_and_shortcut_is_conflict_free()
    {
        var model = new CameraMirrorModel();
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();

        Assert.Contains("camera_mirror", logLine, StringComparison.Ordinal);
        Assert.Contains("mirrored=True", logLine, StringComparison.Ordinal);
        Assert.Contains("shape=RoundedRect", logLine, StringComparison.Ordinal);
        Assert.Contains("ringLight=False", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("USB\\VID", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("Logitech", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("USB\\VID", summary, StringComparison.OrdinalIgnoreCase);

        var actions = CameraMirrorAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(CameraMirrorActionKind.ToggleHud, CameraMirrorAction.Match(actions[0]));
        Assert.Equal(CameraMirrorActionKind.ToggleMirror, CameraMirrorAction.Match(actions[1]));
        Assert.Equal(CameraMirrorActionKind.CycleShape, CameraMirrorAction.Match(actions[2]));
        Assert.Equal(CameraMirrorActionKind.ToggleRingLight, CameraMirrorAction.Match(actions[3]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('W', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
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
}
