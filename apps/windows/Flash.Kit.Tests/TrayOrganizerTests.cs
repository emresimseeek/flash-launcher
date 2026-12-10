using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class TrayOrganizerTests
{
    private sealed class FakeTrayOrganizerHost : ITrayOrganizerHost
    {
        public bool StripVisible { get; private set; }
        public int? ActiveTimerSeconds { get; private set; }
        public int RenderCount { get; private set; }
        public List<TrayQuickToolKind> LaunchedTools { get; } = [];

        public void SetStripVisible(bool visible) => StripVisible = visible;
        public void SetAutoRehideTimer(int? seconds) => ActiveTimerSeconds = seconds;
        public void RenderAll() => RenderCount++;
        public void LaunchTool(TrayQuickToolKind tool) => LaunchedTools.Add(tool);
    }

    [Fact]
    public void Defaults_to_disabled_with_zero_strip_and_zero_timer_and_manages_auto_rehide_lifecycle()
    {
        var store = new InMemoryTrayOrganizerStore();
        var host = new FakeTrayOrganizerHost();
        var model = new TrayOrganizerModel(store);

        // Disabled by default: 0 strip, 0 timer
        Assert.False(model.IsEnabled);
        Assert.Equal(TrayOrganizerState.Disabled, model.State);
        Assert.False(model.ShouldRunAutoRehideTimer);
        Assert.False(host.StripVisible);
        Assert.Null(host.ActiveTimerSeconds);

        // Enable strip with AutoRehide Off => Expanded, strip visible, still 0 timer
        model.SetEnabled(true, host);
        Assert.True(model.IsEnabled);
        Assert.Equal(TrayOrganizerState.Expanded, model.State);
        Assert.True(host.StripVisible);
        Assert.Null(host.ActiveTimerSeconds);

        // Set AutoRehide 10s while Expanded => timer starts at 10s
        model.SetAutoRehide(TrayAutoRehideInterval.Seconds10, host);
        Assert.True(model.ShouldRunAutoRehideTimer);
        Assert.Equal(10, host.ActiveTimerSeconds);

        // Collapse cancels timer immediately
        model.Collapse(host);
        Assert.Equal(TrayOrganizerState.Collapsed, model.State);
        Assert.False(model.ShouldRunAutoRehideTimer);
        Assert.Null(host.ActiveTimerSeconds);

        // Expand restarts timer at 10s
        model.Expand(host);
        Assert.Equal(TrayOrganizerState.Expanded, model.State);
        Assert.Equal(10, host.ActiveTimerSeconds);

        // Timer expiration collapses and clears timer
        model.OnAutoRehideElapsed(host);
        Assert.Equal(TrayOrganizerState.Collapsed, model.State);
        Assert.Null(host.ActiveTimerSeconds);

        // Disable hides strip and cancels timer
        model.Expand(host);
        Assert.Equal(10, host.ActiveTimerSeconds);
        model.SetEnabled(false, host);
        Assert.Equal(TrayOrganizerState.Disabled, model.State);
        Assert.False(host.StripVisible);
        Assert.Null(host.ActiveTimerSeconds);
    }

    [Fact]
    public void Pins_unpins_and_invokes_quick_tools_with_minimum_one_pinned()
    {
        var store = new InMemoryTrayOrganizerStore(new TrayOrganizerConfig(
            IsEnabled: true,
            AutoRehide: TrayAutoRehideInterval.Seconds5,
            DockEdge: TrayDockEdge.BottomRight,
            PinnedTools: [TrayQuickToolKind.AudioMixer]));
        var host = new FakeTrayOrganizerHost();
        var model = new TrayOrganizerModel(store);
        model.Expand(host);

        // Cannot unpin the last remaining tool
        Assert.False(model.TogglePinnedTool(TrayQuickToolKind.AudioMixer, host));
        Assert.Single(model.PinnedTools);

        // Pin a second tool, then unpin the first
        Assert.True(model.TogglePinnedTool(TrayQuickToolKind.FileLocksmith, host));
        Assert.Equal(2, model.PinnedTools.Count);
        Assert.True(model.TogglePinnedTool(TrayQuickToolKind.AudioMixer, host));
        Assert.Equal([TrayQuickToolKind.FileLocksmith], model.PinnedTools.ToArray());

        // Invoking a pinned tool launches via host and refreshes auto-rehide timer
        model.InvokePinnedTool(TrayQuickToolKind.FileLocksmith, host);
        Assert.Equal([TrayQuickToolKind.FileLocksmith], host.LaunchedTools);
        Assert.Equal(5, host.ActiveTimerSeconds);
    }

    [Fact]
    public void Atomic_json_store_roundtrips_and_quarantines_corrupt_files()
    {
        var dir = Path.Combine(Path.GetTempPath(), "flash-tray-org-test-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(dir);
        try
        {
            var path = Path.Combine(dir, "tray-organizer.json");
            var store = new FileTrayOrganizerStore(path);

            var def = store.Load();
            Assert.False(def.IsEnabled);
            Assert.Equal(TrayAutoRehideInterval.Off, def.AutoRehide);
            Assert.Equal(TrayDockEdge.TopRight, def.DockEdge);

            store.Save(new TrayOrganizerConfig(
                IsEnabled: true,
                AutoRehide: TrayAutoRehideInterval.Seconds30,
                DockEdge: TrayDockEdge.TopCenter,
                PinnedTools: [TrayQuickToolKind.CameraMirror, TrayQuickToolKind.BatteryHealth]));

            var loaded = store.Load();
            Assert.True(loaded.IsEnabled);
            Assert.Equal(TrayAutoRehideInterval.Seconds30, loaded.AutoRehide);
            Assert.Equal(TrayDockEdge.TopCenter, loaded.DockEdge);
            Assert.Equal([TrayQuickToolKind.CameraMirror, TrayQuickToolKind.BatteryHealth], loaded.PinnedTools.ToArray());

            // Corrupt JSON quarantined with .corrupt suffix
            File.WriteAllText(path, "{ broken json !!!");
            var recovered = store.Load();
            Assert.False(recovered.IsEnabled);
            Assert.True(File.Exists(path + ".corrupt"));
        }
        finally
        {
            try
            {
                Directory.Delete(dir, recursive: true);
            }
            catch
            {
                // Ignore temp cleanup errors.
            }
        }
    }

    [Fact]
    public void Logs_only_counts_and_enums_shuts_down_cleanly_and_shortcut_is_conflict_free()
    {
        var host = new FakeTrayOrganizerHost();
        var model = new TrayOrganizerModel(new InMemoryTrayOrganizerStore());

        model.ShowHud(host);
        Assert.True(model.IsHudVisible);
        model.SetEnabled(true, host);
        model.SetAutoRehide(TrayAutoRehideInterval.Seconds5, host);

        var logLine = model.FormatLogLine();
        Assert.Contains("tray_organizer", logLine, StringComparison.Ordinal);
        Assert.Contains("enabled=True", logLine, StringComparison.Ordinal);
        Assert.Contains("collapsed=False", logLine, StringComparison.Ordinal);
        Assert.Contains("auto_hide=5", logLine, StringComparison.Ordinal);
        Assert.Contains("pinned=5", logLine, StringComparison.Ordinal);
        Assert.Contains("edge=TopRight", logLine, StringComparison.Ordinal);

        model.HideHud(host);
        Assert.False(model.IsHudVisible);

        model.Shutdown(host);
        Assert.False(model.IsHudVisible);
        Assert.Equal(TrayOrganizerState.Disabled, model.State);
        Assert.False(host.StripVisible);
        Assert.Null(host.ActiveTimerSeconds);

        var actions = TrayOrganizerAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(TrayOrganizerActionKind.ToggleHud, TrayOrganizerAction.Match(actions[0]));
        Assert.Equal(TrayOrganizerActionKind.ToggleStripEnabled, TrayOrganizerAction.Match(actions[1]));
        Assert.Equal(TrayOrganizerActionKind.ToggleExpandCollapse, TrayOrganizerAction.Match(actions[2]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('O', Primary: true, Shift: true, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            new Shortcut('R', Primary: true, Shift: true, Alt: true),
            MonitorBrightnessAction.ToggleShortcut,
            AudioMixerAction.ToggleShortcut,
            FileLocksmithAction.ToggleShortcut,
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
}
