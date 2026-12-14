using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class AudioMixerTests
{
    private sealed class FakeAudioMixerDriver : IAudioMixerDriver
    {
        public bool ThrowOnRead { get; set; }
        public AudioMixerSnapshot Snapshot { get; set; } = new([], []);
        public List<(string Id, int Volume)> AppVolumeCalls { get; } = [];
        public List<(string Id, bool Muted)> AppMuteCalls { get; } = [];
        public List<(string Id, int Volume)> DeviceVolumeCalls { get; } = [];
        public List<(string Id, bool Muted)> DeviceMuteCalls { get; } = [];

        public AudioMixerSnapshot ReadSnapshot()
        {
            if (ThrowOnRead)
            {
                throw new InvalidOperationException("Core Audio unavailable");
            }
            return Snapshot;
        }

        public bool SetAppVolume(string sessionId, int volumePercent)
        {
            ThrowFor(sessionId);
            AppVolumeCalls.Add((sessionId, volumePercent));
            return true;
        }

        public bool SetAppMute(string sessionId, bool muted)
        {
            AppMuteCalls.Add((sessionId, muted));
            return true;
        }

        public bool SetDeviceVolume(string deviceId, int volumePercent)
        {
            DeviceVolumeCalls.Add((deviceId, volumePercent));
            return true;
        }

        public bool SetDeviceMute(string deviceId, bool muted)
        {
            DeviceMuteCalls.Add((deviceId, muted));
            return true;
        }

        public HashSet<string> ThrowingIds { get; } = new(StringComparer.Ordinal);
        public bool RefuseDefault { get; set; }
        public List<(string Id, AudioDeviceFlow Flow)> DefaultCalls { get; } = [];

        public bool SetDefaultDevice(string deviceId, AudioDeviceFlow flow)
        {
            DefaultCalls.Add((deviceId, flow));
            return !RefuseDefault;
        }

        public void ThrowFor(string id)
        {
            if (ThrowingIds.Contains(id))
            {
                throw new InvalidOperationException("session went away");
            }
        }
    }

    private sealed class FakeAudioMixerHost : IAudioMixerHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public void Sorts_apps_and_devices_and_switches_tabs_with_clamped_selection()
    {
        var host = new FakeAudioMixerHost();
        var driver = new FakeAudioMixerDriver
        {
            Snapshot = new AudioMixerSnapshot(
                Apps:
                [
                    new AudioAppSessionInfo("sys", 0, "System Sounds", 120, false, IsSystemSounds: true),
                    new AudioAppSessionInfo("s-spot", 200, "Spotify", 60, false),
                    new AudioAppSessionInfo("s-chrome", 100, "Chrome", -10, false),
                ],
                Devices:
                [
                    new AudioDeviceEndpointInfo("d-mic", "USB Mic", AudioDeviceFlow.Input, IsDefault: true, 80, false),
                    new AudioDeviceEndpointInfo("d-mon", "Monitor Audio", AudioDeviceFlow.Output, IsDefault: false, 50, false),
                    new AudioDeviceEndpointInfo("d-hp", "Studio Headphones", AudioDeviceFlow.Output, IsDefault: true, 75, false),
                ]),
        };

        var model = new AudioMixerModel();
        model.Open(driver, host);

        Assert.True(model.IsVisible);
        Assert.Equal(AudioMixerTab.Apps, model.ActiveTab);
        Assert.Equal(0, model.SelectedIndex);

        // Non-system apps sorted alphabetically first, System Sounds last, volumes clamped 0..100
        Assert.Equal(["s-chrome", "s-spot", "sys"], model.Apps.Select(a => a.SessionId).ToArray());
        Assert.Equal(0, model.Apps[0].VolumePercent);
        Assert.Equal(60, model.Apps[1].VolumePercent);
        Assert.Equal(100, model.Apps[2].VolumePercent);

        // Devices sorted Output before Input, Default first within flow
        Assert.Equal(["d-hp", "d-mon", "d-mic"], model.Devices.Select(d => d.DeviceId).ToArray());

        // Row selection clamps cleanly
        model.MoveSelection(-5, host);
        Assert.Equal(0, model.SelectedIndex);
        model.MoveSelection(10, host);
        Assert.Equal(2, model.SelectedIndex);

        // ToggleTab switches Apps -> Devices -> Apps
        model.ToggleTab(host);
        Assert.Equal(AudioMixerTab.Devices, model.ActiveTab);
        model.ToggleTab(host);
        Assert.Equal(AudioMixerTab.Apps, model.ActiveTab);
    }

    [Fact]
    public void Adjusts_volumes_with_steps_clamping_presets_and_mute_for_apps_and_devices()
    {
        var host = new FakeAudioMixerHost();
        var driver = new FakeAudioMixerDriver
        {
            Snapshot = new AudioMixerSnapshot(
                Apps: [new AudioAppSessionInfo("s-app", 500, "Browser", 50, false)],
                Devices: [new AudioDeviceEndpointInfo("d-out", "Speakers", AudioDeviceFlow.Output, true, 98, false)]),
        };

        var model = new AudioMixerModel();
        model.Open(driver, host);

        // +5% step, -1% fine step, preset 25%, clamp at 0 and 100
        Assert.True(model.AdjustSelectedVolume(AudioMixerMetrics.DefaultVolumeStep, driver, host));
        Assert.Equal(55, model.Apps[0].VolumePercent);
        Assert.True(model.AdjustSelectedVolume(-AudioMixerMetrics.FineVolumeStep, driver, host));
        Assert.Equal(54, model.Apps[0].VolumePercent);
        Assert.True(model.SetAppVolume("s-app", 25, driver, host));
        Assert.Equal(25, model.Apps[0].VolumePercent);
        Assert.True(model.SetAppVolume("s-app", -40, driver, host));
        Assert.Equal(0, model.Apps[0].VolumePercent);

        // Mute toggle on selected app
        Assert.True(model.ToggleSelectedMute(driver, host));
        Assert.True(model.Apps[0].IsMuted);
        Assert.Equal(("s-app", true), driver.AppMuteCalls[0]);

        // Switch to Devices tab: +5% clamps at 100, mute toggles device
        model.SetTab(AudioMixerTab.Devices, host);
        Assert.True(model.AdjustSelectedVolume(AudioMixerMetrics.DefaultVolumeStep, driver, host));
        Assert.Equal(100, model.Devices[0].VolumePercent);
        Assert.Equal(("d-out", 100), driver.DeviceVolumeCalls[0]);

        Assert.True(model.ToggleSelectedMute(driver, host));
        Assert.True(model.Devices[0].IsMuted);
        Assert.Equal(("d-out", true), driver.DeviceMuteCalls[0]);
    }

    [Fact]
    public void Privacy_logs_never_leak_app_or_device_names_and_unavailable_degrades_gracefully()
    {
        var host = new FakeAudioMixerHost();
        var driver = new FakeAudioMixerDriver
        {
            Snapshot = new AudioMixerSnapshot(
                Apps: [new AudioAppSessionInfo("sess-{SECRET-GUID-999}", 321, "PrivateZoomMeetingApp", 70, false)],
                Devices: [new AudioDeviceEndpointInfo("{0.0.0.00000000}.{DEADBEEF}", "ExecutiveBoseQuietComfort", AudioDeviceFlow.Output, true, 80, false)]),
        };

        var model = new AudioMixerModel();
        model.Open(driver, host);

        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("audio_mixer", logLine, StringComparison.Ordinal);
        Assert.Contains("apps=1", logLine, StringComparison.Ordinal);
        Assert.Contains("devices=1", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("PrivateZoomMeetingApp", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ExecutiveBose", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("SECRET-GUID", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("DEADBEEF", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("PrivateZoomMeetingApp", summary, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ExecutiveBose", summary, StringComparison.OrdinalIgnoreCase);

        // Core Audio exception degrades gracefully
        driver.ThrowOnRead = true;
        model.Refresh(driver, host);
        Assert.False(model.IsAvailable);
        Assert.Empty(model.Apps);
        Assert.Empty(model.Devices);
        Assert.Equal("Audio Mixer: Unavailable", model.FormatSummary());
    }

    [Fact]
    public void Hide_shutdown_cleanup_and_conflict_free_shortcut_work()
    {
        var host = new FakeAudioMixerHost();
        var driver = new FakeAudioMixerDriver();
        var model = new AudioMixerModel();

        model.Open(driver, host);
        Assert.True(model.IsVisible);
        model.Hide(host);
        Assert.False(model.IsVisible);

        model.Open(driver, host);
        model.Shutdown();
        Assert.False(model.IsVisible);
        Assert.Empty(model.Apps);
        Assert.Empty(model.Devices);

        var actions = AudioMixerAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(AudioMixerActionKind.ToggleHud, AudioMixerAction.Match(actions[0]));
        Assert.Equal(AudioMixerActionKind.OpenDevicesTab, AudioMixerAction.Match(actions[1]));
        Assert.Equal(AudioMixerActionKind.RefreshMixer, AudioMixerAction.Match(actions[2]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('J', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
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

    private static FakeAudioMixerDriver TwoOutputsOneInput() => new()
    {
        Snapshot = new AudioMixerSnapshot(
            Apps:
            [
                new AudioAppSessionInfo("s-a", 10, "alpha player", 40, false),
                new AudioAppSessionInfo("s-b", 11, "Beta Chat", 70, false),
            ],
            Devices:
            [
                new AudioDeviceEndpointInfo("out-1", "Speakers", AudioDeviceFlow.Output, IsDefault: true, 30, false),
                new AudioDeviceEndpointInfo("out-2", "Headset", AudioDeviceFlow.Output, IsDefault: false, 60, false),
                new AudioDeviceEndpointInfo("in-1", "Mic", AudioDeviceFlow.Input, IsDefault: true, 80, false),
            ]),
    };

    [Fact]
    public void Switching_the_default_device_moves_only_that_direction_and_resorts()
    {
        var host = new FakeAudioMixerHost();
        var driver = TwoOutputsOneInput();
        var model = new AudioMixerModel();
        model.Open(driver, host);
        Assert.Equal("out-1", model.DefaultOutput?.DeviceId);

        Assert.True(model.SetDefaultDevice("out-2", driver, host));
        Assert.Equal(("out-2", AudioDeviceFlow.Output), driver.DefaultCalls.Single());
        Assert.Equal("out-2", model.DefaultOutput?.DeviceId);
        Assert.Equal(["out-2", "out-1"], model.Outputs.Select(d => d.DeviceId).ToArray());
        Assert.Equal("in-1", model.DefaultInput?.DeviceId);
        Assert.Single(model.Outputs, d => d.IsDefault);
        Assert.Contains("action=default_out", model.FormatLogLine(), StringComparison.Ordinal);

        // Already the default: no driver call, still success.
        Assert.True(model.SetDefaultDevice("out-2", driver, host));
        Assert.Single(driver.DefaultCalls);
        Assert.False(model.SetDefaultDevice("missing", driver, host));
    }

    [Fact]
    public void A_refused_default_switch_keeps_the_old_default()
    {
        var host = new FakeAudioMixerHost();
        var driver = TwoOutputsOneInput();
        driver.RefuseDefault = true;
        var model = new AudioMixerModel();
        model.Open(driver, host);

        Assert.False(model.SetDefaultDevice("out-2", driver, host));
        Assert.Equal("out-1", model.DefaultOutput?.DeviceId);
    }

    [Fact]
    public void Master_row_drives_the_default_output_with_clamping_and_mute_toggle()
    {
        var host = new FakeAudioMixerHost();
        var driver = TwoOutputsOneInput();
        var model = new AudioMixerModel();
        model.Open(driver, host);

        Assert.True(model.SetMasterVolume(140, driver, host));
        Assert.Equal(("out-1", 100), driver.DeviceVolumeCalls.Last());
        Assert.True(model.SetMasterVolume(-3, driver, host));
        Assert.Equal(0, model.DefaultOutput?.VolumePercent);

        Assert.True(model.ToggleMasterMute(driver, host));
        Assert.True(model.DefaultOutput?.IsMuted);
        Assert.True(model.ToggleMasterMute(driver, host));
        Assert.False(model.DefaultOutput?.IsMuted);
        Assert.Equal([("out-1", true), ("out-1", false)], driver.DeviceMuteCalls);

        // No output at all: the master row refuses instead of guessing a device.
        driver.Snapshot = new AudioMixerSnapshot([], []);
        model.Refresh(driver, host);
        Assert.Null(model.DefaultOutput);
        Assert.False(model.SetMasterVolume(50, driver, host));
        Assert.False(model.ToggleMasterMute(driver, host));
    }

    [Fact]
    public void A_session_that_throws_fails_alone()
    {
        var host = new FakeAudioMixerHost();
        var driver = TwoOutputsOneInput();
        driver.ThrowingIds.Add("s-a");
        var model = new AudioMixerModel();
        model.Open(driver, host);

        Assert.False(model.SetAppVolume("s-a", 90, driver, host));
        Assert.Equal(40, model.Apps.Single(a => a.SessionId == "s-a").VolumePercent);
        Assert.True(model.SetAppVolume("s-b", 20, driver, host));
        Assert.Equal(20, model.Apps.Single(a => a.SessionId == "s-b").VolumePercent);
    }

    [Fact]
    public void The_collector_skips_and_counts_unreadable_sessions()
    {
        var (sessions, skipped) = AudioSessionCollector.Collect(4, i => i switch
        {
            0 => new AudioAppSessionInfo("ok-0", 1, "Zero", 10, false),
            1 => throw new InvalidOperationException("access denied"),
            2 => null,
            _ => new AudioAppSessionInfo("ok-3", 3, "Three", 30, true),
        });
        Assert.Equal(["ok-0", "ok-3"], sessions.Select(s => s.SessionId).ToArray());
        Assert.Equal(1, skipped);

        var model = new AudioMixerModel();
        model.Refresh(new FakeAudioMixerDriver { Snapshot = new AudioMixerSnapshot(sessions, [], SkippedSessions: skipped) });
        Assert.Equal(1, model.SkippedSessions);
        Assert.Contains("skipped=1", model.FormatLogLine(), StringComparison.Ordinal);
    }

    [Theory]
    [InlineData("alpha player", "A")]
    [InlineData("  7zip", "7")]
    [InlineData("", "•")]
    [InlineData("--", "•")]
    public void Badges_use_the_first_letter_or_digit(string name, string badge) =>
        Assert.Equal(badge, new AudioAppSessionInfo("s", 1, name, 0, false).Badge);
}
