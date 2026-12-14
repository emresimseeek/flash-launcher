using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Active view tab in the Per-App and Per-Device Audio Mixer HUD.</summary>
public enum AudioMixerTab
{
    /// <summary>Per-application audio sessions on the default output device.</summary>
    Apps,

    /// <summary>Active output and input audio endpoints.</summary>
    Devices,
}

/// <summary>Audio endpoint direction.</summary>
public enum AudioDeviceFlow
{
    /// <summary>Playback / render output device.</summary>
    Output,

    /// <summary>Capture / microphone input device.</summary>
    Input,
}

/// <summary>Actions exposed in the launcher Actions panel for the Audio Mixer HUD.</summary>
public enum AudioMixerActionKind
{
    /// <summary>Toggle the Audio Mixer HUD window.</summary>
    ToggleHud,

    /// <summary>Open the Audio Mixer HUD directly on the Devices tab.</summary>
    OpenDevicesTab,

    /// <summary>Refresh active audio sessions and endpoints.</summary>
    RefreshMixer,
}

/// <summary>Sizing, step, and preset constants for the Audio Mixer HUD.</summary>
public static class AudioMixerMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 480;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 640;

    /// <summary>Standard keyboard volume adjustment step (Left/Right arrows).</summary>
    public const int DefaultVolumeStep = 5;

    /// <summary>Fine keyboard volume adjustment step (Shift+Left/Right arrows).</summary>
    public const int FineVolumeStep = 1;

    /// <summary>Quick volume preset percentages.</summary>
    public static readonly int[] QuickPresets = [0, 25, 50, 75, 100];
}

/// <summary>Immutable snapshot of an active per-application audio session.</summary>
public sealed record AudioAppSessionInfo(
    string SessionId,
    int Pid,
    string DisplayName,
    int VolumePercent,
    bool IsMuted,
    bool IsSystemSounds = false)
{
    /// <summary>The one-letter badge drawn in place of an app icon (the name's first letter or digit).</summary>
    public string Badge => AudioMixerBadge.For(DisplayName);
}

/// <summary>Builds the letter badge a session row shows.</summary>
public static class AudioMixerBadge
{
    /// <summary>The first letter or digit of <paramref name="name"/>, upper-cased; a dot when it has none.</summary>
    public static string For(string? name)
    {
        if (!string.IsNullOrEmpty(name))
        {
            foreach (var c in name)
            {
                if (char.IsLetterOrDigit(c))
                {
                    return char.ToUpperInvariant(c).ToString();
                }
            }
        }
        return "•";
    }
}

/// <summary>
/// Reads sessions one by one so a session that fails (it ended, or its process denied a query) is skipped and
/// counted while every other session is still listed.
/// </summary>
public static class AudioSessionCollector
{
    /// <summary>Reads sessions 0 to <paramref name="count"/> - 1; null from <paramref name="read"/> means "not an
    /// app session" (expired), an exception means a failed read.</summary>
    public static (List<AudioAppSessionInfo> Sessions, int Skipped) Collect(int count, Func<int, AudioAppSessionInfo?> read)
    {
        ArgumentNullException.ThrowIfNull(read);
        var sessions = new List<AudioAppSessionInfo>(Math.Max(0, count));
        var skipped = 0;
        for (var i = 0; i < count; i++)
        {
            try
            {
                if (read(i) is { } session)
                {
                    sessions.Add(session);
                }
            }
            catch (Exception e) when (e is not OutOfMemoryException)
            {
                skipped++;
            }
        }
        return (sessions, skipped);
    }
}

/// <summary>Immutable snapshot of an active audio output or input endpoint.</summary>
public sealed record AudioDeviceEndpointInfo(
    string DeviceId,
    string DisplayName,
    AudioDeviceFlow Flow,
    bool IsDefault,
    int VolumePercent,
    bool IsMuted)
{
    /// <summary>Short badge label showing endpoint direction and default status.</summary>
    public string FlowBadge => IsDefault
        ? (Flow == AudioDeviceFlow.Output ? "Output - Default" : "Input - Default")
        : (Flow == AudioDeviceFlow.Output ? "Output" : "Input");
}

/// <summary>Complete audio mixer snapshot returned by <see cref="IAudioMixerDriver.ReadSnapshot"/>.</summary>
public sealed record AudioMixerSnapshot(
    IReadOnlyList<AudioAppSessionInfo> Apps,
    IReadOnlyList<AudioDeviceEndpointInfo> Devices,
    bool IsAvailable = true,
    int SkippedSessions = 0);

/// <summary>Native Core Audio driver for per-app session and per-device endpoint volume/mute control.</summary>
public interface IAudioMixerDriver
{
    /// <summary>Enumerates active per-app audio sessions and output/input endpoints.</summary>
    AudioMixerSnapshot ReadSnapshot();

    /// <summary>Sets volume (0..100) for the specified application audio session.</summary>
    bool SetAppVolume(string sessionId, int volumePercent);

    /// <summary>Sets mute state for the specified application audio session.</summary>
    bool SetAppMute(string sessionId, bool muted);

    /// <summary>Sets master volume (0..100) for the specified audio device endpoint.</summary>
    bool SetDeviceVolume(string deviceId, int volumePercent);

    /// <summary>Sets master mute state for the specified audio device endpoint.</summary>
    bool SetDeviceMute(string deviceId, bool muted);

    /// <summary>Makes <paramref name="deviceId"/> the default device of its direction for every role.</summary>
    bool SetDefaultDevice(string deviceId, AudioDeviceFlow flow);
}

/// <summary>Host callback for rendering updates to the Audio Mixer HUD window.</summary>
public interface IAudioMixerHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Audio Mixer HUD.</summary>
public static class AudioMixerAction
{
    /// <summary>Icon key for toggling the Audio Mixer HUD.</summary>
    public const string ToggleIcon = "audio-mixer-toggle";

    /// <summary>Icon key for opening the Audio Mixer on the Devices tab.</summary>
    public const string DevicesIcon = "audio-mixer-devices";

    /// <summary>Icon key for refreshing audio sessions and devices.</summary>
    public const string RefreshIcon = "audio-mixer-refresh";

    /// <summary>Global shortcut to toggle the Audio Mixer HUD (Ctrl+Alt+J, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('J', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Audio Mixer HUD.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Per-App & Device Audio Mixer HUD",
            Footer: "Audio Mixer",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Audio Mixer: Devices",
            Footer: "Audio Devices",
            NamesFrontApp: false,
            Icon: DevicesIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Audio Mixer: Refresh",
            Footer: "Refresh Mixer",
            NamesFrontApp: false,
            Icon: RefreshIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="AudioMixerActionKind"/>.</summary>
    public static AudioMixerActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => AudioMixerActionKind.ToggleHud,
        DevicesIcon => AudioMixerActionKind.OpenDevicesTab,
        RefreshIcon => AudioMixerActionKind.RefreshMixer,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Per-App and Per-Device Audio Mixer HUD.
/// Supports Apps/Devices tab switching, keyboard row navigation, +/-5% and +/-1% clamped volume control,
/// quick presets, mute toggling, and strictly privacy-safe count-only logging.
/// </summary>
public sealed class AudioMixerModel
{
    private List<AudioAppSessionInfo> _apps = [];
    private List<AudioDeviceEndpointInfo> _devices = [];

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Whether Windows Core Audio enumeration succeeded.</summary>
    public bool IsAvailable { get; private set; } = true;

    /// <summary>Active tab (Apps or Devices).</summary>
    public AudioMixerTab ActiveTab { get; private set; } = AudioMixerTab.Apps;

    /// <summary>Selected row index inside the active tab (-1 when empty).</summary>
    public int SelectedIndex { get; private set; } = -1;

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Sorted per-app audio sessions.</summary>
    public IReadOnlyList<AudioAppSessionInfo> Apps => _apps;

    /// <summary>Sorted output and input audio endpoints.</summary>
    public IReadOnlyList<AudioDeviceEndpointInfo> Devices => _devices;

    /// <summary>Sessions the last refresh could not read; every other session is still listed.</summary>
    public int SkippedSessions { get; private set; }

    /// <summary>The active output devices, default first.</summary>
    public IReadOnlyList<AudioDeviceEndpointInfo> Outputs => _devices.Where(d => d.Flow == AudioDeviceFlow.Output).ToList();

    /// <summary>The active input devices, default first.</summary>
    public IReadOnlyList<AudioDeviceEndpointInfo> Inputs => _devices.Where(d => d.Flow == AudioDeviceFlow.Input).ToList();

    /// <summary>The default output device, whose volume and mute the master row drives; null when there is none.</summary>
    public AudioDeviceEndpointInfo? DefaultOutput => _devices.FirstOrDefault(d => d.Flow == AudioDeviceFlow.Output && d.IsDefault);

    /// <summary>The default input device; null when there is none.</summary>
    public AudioDeviceEndpointInfo? DefaultInput => _devices.FirstOrDefault(d => d.Flow == AudioDeviceFlow.Input && d.IsDefault);

    /// <summary>Number of rows in the currently active tab.</summary>
    public int ActiveCount => ActiveTab == AudioMixerTab.Apps ? _apps.Count : _devices.Count;

    /// <summary>Clamps any volume percentage to 0..100.</summary>
    public static int ClampVolume(int volumePercent) => Math.Clamp(volumePercent, 0, 100);

    /// <summary>Marks the HUD visible and refreshes audio sessions and endpoints.</summary>
    public void Open(IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        IsVisible = true;
        LastAction = "open";
        Refresh(driver, host);
    }

    /// <summary>Hides the HUD cleanly.</summary>
    public void Hide(IAudioMixerHost? host = null)
    {
        IsVisible = false;
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Reads a fresh snapshot from <paramref name="driver"/> and normalizes ordering and bounds.</summary>
    public void Refresh(IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        try
        {
            var snap = driver.ReadSnapshot();
            IsAvailable = snap.IsAvailable;
            SkippedSessions = Math.Max(0, snap.SkippedSessions);
            _apps = snap.Apps
                .Select(a => a with { VolumePercent = ClampVolume(a.VolumePercent) })
                .OrderBy(a => a.IsSystemSounds)
                .ThenBy(a => a.DisplayName, StringComparer.OrdinalIgnoreCase)
                .ThenBy(a => a.Pid)
                .ToList();
            _devices = snap.Devices
                .Select(d => d with { VolumePercent = ClampVolume(d.VolumePercent) })
                .OrderBy(d => d.Flow)
                .ThenByDescending(d => d.IsDefault)
                .ThenBy(d => d.DisplayName, StringComparer.OrdinalIgnoreCase)
                .ToList();
            LastAction = "refresh";
        }
        catch
        {
            IsAvailable = false;
            SkippedSessions = 0;
            _apps = [];
            _devices = [];
            LastAction = "error";
        }

        ClampSelection();
        host?.RenderHud();
    }

    /// <summary>Switches between the Apps and Devices tabs.</summary>
    public void SetTab(AudioMixerTab tab, IAudioMixerHost? host = null)
    {
        ActiveTab = tab;
        LastAction = tab == AudioMixerTab.Apps ? "tab_apps" : "tab_devices";
        ClampSelection();
        host?.RenderHud();
    }

    /// <summary>Toggles between Apps and Devices tabs (Tab key).</summary>
    public void ToggleTab(IAudioMixerHost? host = null) =>
        SetTab(ActiveTab == AudioMixerTab.Apps ? AudioMixerTab.Devices : AudioMixerTab.Apps, host);

    /// <summary>Moves row selection up or down inside the active tab.</summary>
    public void MoveSelection(int delta, IAudioMixerHost? host = null)
    {
        var count = ActiveCount;
        if (count == 0)
        {
            SelectedIndex = -1;
            return;
        }
        var current = SelectedIndex < 0 ? 0 : SelectedIndex;
        SelectedIndex = Math.Clamp(current + delta, 0, count - 1);
        host?.RenderHud();
    }

    /// <summary>Adjusts volume of the selected app or device by <paramref name="delta"/> (+/-5% or +/-1%).</summary>
    public bool AdjustSelectedVolume(int delta, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        if (SelectedIndex < 0 || SelectedIndex >= ActiveCount)
        {
            return false;
        }
        if (ActiveTab == AudioMixerTab.Apps)
        {
            var app = _apps[SelectedIndex];
            return SetAppVolume(app.SessionId, app.VolumePercent + delta, driver, host);
        }
        var dev = _devices[SelectedIndex];
        return SetDeviceVolume(dev.DeviceId, dev.VolumePercent + delta, driver, host);
    }

    /// <summary>Toggles mute on the currently selected app or device (M key).</summary>
    public bool ToggleSelectedMute(IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        if (SelectedIndex < 0 || SelectedIndex >= ActiveCount)
        {
            return false;
        }
        if (ActiveTab == AudioMixerTab.Apps)
        {
            var app = _apps[SelectedIndex];
            return SetAppMute(app.SessionId, !app.IsMuted, driver, host);
        }
        var dev = _devices[SelectedIndex];
        return SetDeviceMute(dev.DeviceId, !dev.IsMuted, driver, host);
    }

    /// <summary>Sets volume (clamped 0..100) for a specific app session.</summary>
    public bool SetAppVolume(string sessionId, int volumePercent, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        var idx = _apps.FindIndex(a => string.Equals(a.SessionId, sessionId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        var clamped = ClampVolume(volumePercent);
        if (!Safe(() => driver.SetAppVolume(sessionId, clamped)))
        {
            return false;
        }
        _apps[idx] = _apps[idx] with { VolumePercent = clamped };
        LastAction = "app_vol";
        host?.RenderHud();
        return true;
    }

    /// <summary>Sets mute state for a specific app session.</summary>
    public bool SetAppMute(string sessionId, bool muted, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        var idx = _apps.FindIndex(a => string.Equals(a.SessionId, sessionId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        if (!Safe(() => driver.SetAppMute(sessionId, muted)))
        {
            return false;
        }
        _apps[idx] = _apps[idx] with { IsMuted = muted };
        LastAction = "app_mute";
        host?.RenderHud();
        return true;
    }

    /// <summary>Sets master volume (clamped 0..100) for a specific audio device endpoint.</summary>
    public bool SetDeviceVolume(string deviceId, int volumePercent, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        var idx = _devices.FindIndex(d => string.Equals(d.DeviceId, deviceId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        var clamped = ClampVolume(volumePercent);
        if (!Safe(() => driver.SetDeviceVolume(deviceId, clamped)))
        {
            return false;
        }
        _devices[idx] = _devices[idx] with { VolumePercent = clamped };
        LastAction = "dev_vol";
        host?.RenderHud();
        return true;
    }

    /// <summary>Sets master mute state for a specific audio device endpoint.</summary>
    public bool SetDeviceMute(string deviceId, bool muted, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        var idx = _devices.FindIndex(d => string.Equals(d.DeviceId, deviceId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        if (!Safe(() => driver.SetDeviceMute(deviceId, muted)))
        {
            return false;
        }
        _devices[idx] = _devices[idx] with { IsMuted = muted };
        LastAction = "dev_mute";
        host?.RenderHud();
        return true;
    }

    /// <summary>Makes <paramref name="deviceId"/> the default device of its direction. Picking the device that is
    /// already the default changes nothing and reports success.</summary>
    public bool SetDefaultDevice(string deviceId, IAudioMixerDriver driver, IAudioMixerHost? host = null)
    {
        var idx = _devices.FindIndex(d => string.Equals(d.DeviceId, deviceId, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        var target = _devices[idx];
        if (target.IsDefault)
        {
            return true;
        }
        if (!Safe(() => driver.SetDefaultDevice(deviceId, target.Flow)))
        {
            return false;
        }
        _devices = _devices
            .Select(d => d.Flow != target.Flow ? d : d with { IsDefault = string.Equals(d.DeviceId, deviceId, StringComparison.Ordinal) })
            .OrderBy(d => d.Flow)
            .ThenByDescending(d => d.IsDefault)
            .ThenBy(d => d.DisplayName, StringComparer.OrdinalIgnoreCase)
            .ToList();
        LastAction = target.Flow == AudioDeviceFlow.Output ? "default_out" : "default_in";
        ClampSelection();
        host?.RenderHud();
        return true;
    }

    /// <summary>Sets the default output device's volume (the master slider); false when there is no default output.</summary>
    public bool SetMasterVolume(int volumePercent, IAudioMixerDriver driver, IAudioMixerHost? host = null) =>
        DefaultOutput is { } output && SetDeviceVolume(output.DeviceId, volumePercent, driver, host);

    /// <summary>Toggles the default output device's mute (the master mute button).</summary>
    public bool ToggleMasterMute(IAudioMixerDriver driver, IAudioMixerHost? host = null) =>
        DefaultOutput is { } output && SetDeviceMute(output.DeviceId, !output.IsMuted, driver, host);

    /// <summary>Clears state cleanly on shutdown.</summary>
    public void Shutdown()
    {
        IsVisible = false;
        _apps = [];
        _devices = [];
        SelectedIndex = -1;
        LastAction = "shutdown";
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts only; zero app or device names).</summary>
    public string FormatSummary() => !IsAvailable
        ? "Audio Mixer: Unavailable"
        : string.Format(
            CultureInfo.InvariantCulture,
            "Audio Mixer: {0} apps, {1} devices",
            _apps.Count,
            _devices.Count);

    /// <summary>Formats a strictly privacy-safe log line (counts and action only; never app/device names or session IDs).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "audio_mixer shown={0} tab={1} apps={2} devices={3} skipped={4} action={5}",
        IsVisible,
        ActiveTab,
        _apps.Count,
        _devices.Count,
        SkippedSessions,
        LastAction);

    // A driver call that throws counts as a refused change: the rows keep their last known values and the
    // other sessions and devices are untouched.
    private static bool Safe(Func<bool> call)
    {
        try
        {
            return call();
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            return false;
        }
    }

    private void ClampSelection()
    {
        var count = ActiveCount;
        if (count == 0)
        {
            SelectedIndex = -1;
        }
        else if (SelectedIndex < 0 || SelectedIndex >= count)
        {
            SelectedIndex = 0;
        }
    }
}
