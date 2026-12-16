using System.Globalization;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.DesktopShell;

/// <summary>
/// The desktop shell switches: the island and the top bar are both off until the user turns them on, the
/// island hides itself while nothing runs, and a new bar stays calm: volume, battery (hidden without one) and
/// the clock. Every other chip is opt-in.
/// </summary>
public sealed record DesktopShellSettings
{
    /// <summary>Everything at its default.</summary>
    public static DesktopShellSettings Default { get; } = new();

    /// <summary>Whether the floating island shows at the top center.</summary>
    public bool IslandEnabled { get; init; }

    /// <summary>Whether the island hides while no live activity runs (otherwise it rests as a compact pill). Off by
    /// default, so a new island is there to see; a hidden one still shows when the pointer touches the top center.</summary>
    public bool IslandAutoHide { get; init; }

    /// <summary>Whether the thin top bar shows.</summary>
    public bool TopBarEnabled { get; init; }

    /// <summary>Whether the bar reserves its strip of the screen, so maximized windows sit beneath it.</summary>
    public bool TopBarReserveSpace { get; init; }

    /// <summary>Whether a bar shows on every monitor instead of the primary one only.</summary>
    public bool TopBarAllMonitors { get; init; }

    /// <summary>Whether the bar shows the AI quick ask button.</summary>
    public bool ShowAiChip { get; init; }

    /// <summary>Whether the bar shows the system tray popover button.</summary>
    public bool ShowTrayChip { get; init; } = true;

    /// <summary>Whether the bar shows the audio indicator.</summary>
    public bool ShowAudioChip { get; init; } = true;

    /// <summary>Whether the bar shows the timer chip: a running countdown, or quick presets when none runs.</summary>
    public bool ShowTimerChip { get; init; }

    /// <summary>Whether the bar shows CPU and memory use.</summary>
    public bool ShowStatsChip { get; init; }

    /// <summary>Whether the bar shows the clock and date.</summary>
    public bool ShowClockChip { get; init; } = true;

    /// <summary>Whether resting the pointer on the island opens its detail card (the helper's island).</summary>
    public bool IslandHoverExpand { get; init; } = true;

    /// <summary>Whether a faint warm sheen sits behind the island while something runs (the helper's island).</summary>
    public bool IslandAmbient { get; init; } = true;

    /// <summary>Whether the bar shows the name of the app in front.</summary>
    public bool TopBarAppName { get; init; } = true;

    /// <summary>Whether the bar shows the next calendar event.</summary>
    public bool ShowCalendarChip { get; init; }

    /// <summary>Whether the bar shows the monitor brightness (monitors that answer DDC/CI).</summary>
    public bool ShowBrightnessChip { get; init; }

    /// <summary>Whether the bar shows the battery (hidden on machines without one).</summary>
    public bool ShowBatteryChip { get; init; } = true;

    /// <summary>Whether the bar shows the network and its live throughput, with the Wi-Fi and Bluetooth switches
    /// in its card.</summary>
    public bool ShowNetworkChip { get; init; }

    /// <summary>Whether the bar shows the weather when one is provided.</summary>
    public bool ShowWeatherChip { get; init; }

    /// <summary>The city the weather chip reads; empty until the user types one.</summary>
    public string WeatherCity { get; init; } = "";

    /// <summary>Whether the bar shows the unread notification count (when notification access is allowed).</summary>
    public bool ShowNotificationsChip { get; init; }

    /// <summary>Whether the bar shows a small dot while the microphone or the camera is in use.</summary>
    public bool ShowPrivacyDots { get; init; }

    /// <summary>Whether the bar shows the keep awake switch.</summary>
    public bool ShowKeepAwakeChip { get; init; }

    /// <summary>Whether the bar shows the lowest charge of the connected wireless devices.</summary>
    public bool ShowWirelessBatteryChip { get; init; }

    /// <summary>The dock's switches, pinned apps and folder stacks.</summary>
    public DockSettings Dock { get; init; } = DockSettings.Default;

    /// <summary>The state only, for the log.</summary>
    public string LogFields() => string.Create(CultureInfo.InvariantCulture,
        $"island={IslandEnabled} auto_hide={IslandAutoHide} top_bar={TopBarEnabled} reserve={TopBarReserveSpace} all_monitors={TopBarAllMonitors} {Dock.LogFields()}");
}

/// <summary>Where the desktop shell switches are saved.</summary>
public interface IDesktopShellStore
{
    /// <summary>The saved switches; the defaults when nothing is saved or the file is unreadable.</summary>
    DesktopShellSettings Load();

    /// <summary>Saves the switches; a failed write keeps them for this run only.</summary>
    void Save(DesktopShellSettings settings);
}

/// <summary>The switches kept in memory (tests and the memory-store switch).</summary>
public sealed class InMemoryDesktopShellStore(DesktopShellSettings? settings = null) : IDesktopShellStore
{
    /// <summary>The value last saved.</summary>
    public DesktopShellSettings Settings { get; private set; } = settings ?? DesktopShellSettings.Default;

    /// <summary>How many times <see cref="Save"/> ran.</summary>
    public int Saves { get; private set; }

    /// <inheritdoc />
    public DesktopShellSettings Load() => Settings;

    /// <inheritdoc />
    public void Save(DesktopShellSettings settings)
    {
        Settings = settings;
        Saves++;
    }
}

/// <summary>The switches as a small JSON file in the data folder, read and written without reflection.</summary>
public sealed class FileDesktopShellStore(string path) : IDesktopShellStore
{
    /// <summary>The file layout written now. Files before revision 2 kept a dock that floated over apps above a visible
    /// taskbar (both switches off); they read as one bar that reserves its strip.</summary>
    public const int Revision = 2;

    /// <summary><paramref name="dock"/> as a file older than <see cref="Revision"/> 2 should run: an enabled dock hides
    /// the taskbar, and an always-visible one also reserves its strip.</summary>
    public static DockSettings Upgraded(DockSettings dock)
    {
        ArgumentNullException.ThrowIfNull(dock);
        if (!dock.Enabled)
        {
            return dock;
        }
        return dock.AutoHide == DockAutoHideMode.AlwaysVisible
            ? dock with { HideNativeTaskbar = true, ReserveSpace = true }
            : dock with { HideNativeTaskbar = true };
    }

    /// <inheritdoc />
    public DesktopShellSettings Load()
    {
        try
        {
            return File.Exists(path) ? Parse(File.ReadAllBytes(path)) : DesktopShellSettings.Default;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            return DesktopShellSettings.Default;
        }
    }

    /// <summary>The switches in <paramref name="json"/>; a missing or mistyped field keeps its default.</summary>
    public static DesktopShellSettings Parse(ReadOnlySpan<byte> json)
    {
        try
        {
            using var doc = JsonDocument.Parse(json.ToArray());
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                return DesktopShellSettings.Default;
            }
            var root = doc.RootElement;
            var d = DesktopShellSettings.Default;
            var dock = root.TryGetProperty("dock", out var saved) ? DockSettingsJson.Read(saved) : d.Dock;
            var revision = root.TryGetProperty("revision", out var r) && r.TryGetInt32(out var n) ? n : 1;
            return new DesktopShellSettings
            {
                IslandEnabled = Flag(root, "island", d.IslandEnabled),
                IslandAutoHide = Flag(root, "island_auto_hide", d.IslandAutoHide),
                TopBarEnabled = Flag(root, "top_bar", d.TopBarEnabled),
                TopBarReserveSpace = Flag(root, "top_bar_reserve", d.TopBarReserveSpace),
                TopBarAllMonitors = Flag(root, "top_bar_all_monitors", d.TopBarAllMonitors),
                ShowAiChip = Flag(root, "chip_ai", d.ShowAiChip),
                ShowTrayChip = Flag(root, "chip_tray", d.ShowTrayChip),
                ShowAudioChip = Flag(root, "chip_audio", d.ShowAudioChip),
                ShowTimerChip = Flag(root, "chip_timer", d.ShowTimerChip),
                ShowStatsChip = Flag(root, "chip_stats", d.ShowStatsChip),
                ShowClockChip = Flag(root, "chip_clock", d.ShowClockChip),
                IslandHoverExpand = Flag(root, "island_hover_expand", d.IslandHoverExpand),
                IslandAmbient = Flag(root, "island_ambient", d.IslandAmbient),
                TopBarAppName = Flag(root, "top_bar_app_name", d.TopBarAppName),
                ShowCalendarChip = Flag(root, "chip_calendar", d.ShowCalendarChip),
                ShowBrightnessChip = Flag(root, "chip_brightness", d.ShowBrightnessChip),
                ShowBatteryChip = Flag(root, "chip_battery", d.ShowBatteryChip),
                ShowNetworkChip = Flag(root, "chip_network", d.ShowNetworkChip),
                ShowWeatherChip = Flag(root, "chip_weather", d.ShowWeatherChip),
                ShowNotificationsChip = Flag(root, "chip_notifications", d.ShowNotificationsChip),
                ShowPrivacyDots = Flag(root, "chip_privacy", d.ShowPrivacyDots),
                ShowKeepAwakeChip = Flag(root, "chip_keep_awake", d.ShowKeepAwakeChip),
                ShowWirelessBatteryChip = Flag(root, "chip_wireless_battery", d.ShowWirelessBatteryChip),
                WeatherCity = root.TryGetProperty("weather_city", out var city) && city.ValueKind == JsonValueKind.String
                    ? DesktopShellSession.CleanCity(city.GetString()) : d.WeatherCity,
                Dock = revision < Revision ? Upgraded(dock) : dock,
            };
        }
        catch (JsonException)
        {
            return DesktopShellSettings.Default;
        }
    }

    /// <summary>The switches as the file holds them.</summary>
    public static byte[] Serialize(DesktopShellSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
        {
            writer.WriteStartObject();
            writer.WriteNumber("revision", Revision);
            writer.WriteBoolean("island", settings.IslandEnabled);
            writer.WriteBoolean("island_auto_hide", settings.IslandAutoHide);
            writer.WriteBoolean("top_bar", settings.TopBarEnabled);
            writer.WriteBoolean("top_bar_reserve", settings.TopBarReserveSpace);
            writer.WriteBoolean("top_bar_all_monitors", settings.TopBarAllMonitors);
            writer.WriteBoolean("chip_ai", settings.ShowAiChip);
            writer.WriteBoolean("chip_tray", settings.ShowTrayChip);
            writer.WriteBoolean("chip_audio", settings.ShowAudioChip);
            writer.WriteBoolean("chip_timer", settings.ShowTimerChip);
            writer.WriteBoolean("chip_stats", settings.ShowStatsChip);
            writer.WriteBoolean("chip_clock", settings.ShowClockChip);
            writer.WriteBoolean("island_hover_expand", settings.IslandHoverExpand);
            writer.WriteBoolean("island_ambient", settings.IslandAmbient);
            writer.WriteBoolean("top_bar_app_name", settings.TopBarAppName);
            writer.WriteBoolean("chip_calendar", settings.ShowCalendarChip);
            writer.WriteBoolean("chip_brightness", settings.ShowBrightnessChip);
            writer.WriteBoolean("chip_battery", settings.ShowBatteryChip);
            writer.WriteBoolean("chip_network", settings.ShowNetworkChip);
            writer.WriteBoolean("chip_weather", settings.ShowWeatherChip);
            writer.WriteBoolean("chip_notifications", settings.ShowNotificationsChip);
            writer.WriteBoolean("chip_privacy", settings.ShowPrivacyDots);
            writer.WriteBoolean("chip_keep_awake", settings.ShowKeepAwakeChip);
            writer.WriteBoolean("chip_wireless_battery", settings.ShowWirelessBatteryChip);
            writer.WriteString("weather_city", settings.WeatherCity);
            DockSettingsJson.Write(writer, "dock", settings.Dock);
            writer.WriteEndObject();
        }
        return stream.ToArray();
    }

    /// <inheritdoc />
    public void Save(DesktopShellSettings settings)
    {
        var temp = path + ".tmp";
        try
        {
            if (Path.GetDirectoryName(path) is { Length: > 0 } dir)
            {
                _ = Directory.CreateDirectory(dir);
            }
            File.WriteAllBytes(temp, Serialize(settings));
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"desktop shell settings not saved type={e.GetType().Name}");
        }
    }

    private static bool Flag(JsonElement root, string name, bool fallback) =>
        root.TryGetProperty(name, out var value) && value.ValueKind is JsonValueKind.True or JsonValueKind.False
            ? value.GetBoolean()
            : fallback;
}

/// <summary>
/// The desktop shell switches as the app and the settings page share them: every change is saved and raises
/// <see cref="Changed"/> once. Nothing but switch states is ever logged.
/// </summary>
public sealed partial class DesktopShellSession(IDesktopShellStore store)
{
    /// <summary>The switches now.</summary>
    public DesktopShellSettings Settings { get; private set; } = store.Load();

    /// <summary>Raised after any switch changed.</summary>
    public event Action? Changed;

    /// <summary>The status line for the island switch.</summary>
    public static string IslandLine(bool on) => on ? "Flash Island on" : "Flash Island off";

    /// <summary>The status line for the top bar switch.</summary>
    public static string TopBarLine(bool on) => on ? "Flash Top Bar on" : "Flash Top Bar off";

    /// <summary>Applies <paramref name="change"/>; an edit that changes nothing saves nothing.</summary>
    public void Update(Func<DesktopShellSettings, DesktopShellSettings> change)
    {
        ArgumentNullException.ThrowIfNull(change);
        var next = change(Settings);
        if (next == Settings)
        {
            return;
        }
        Settings = next;
        store.Save(next);
        Changed?.Invoke();
    }

    /// <summary>Flips the island and returns its status line.</summary>
    public string ToggleIsland()
    {
        Update(s => s with { IslandEnabled = !s.IslandEnabled });
        return IslandLine(Settings.IslandEnabled);
    }

    /// <summary>Flips the top bar and returns its status line.</summary>
    public string ToggleTopBar()
    {
        Update(s => s with { TopBarEnabled = !s.TopBarEnabled });
        return TopBarLine(Settings.TopBarEnabled);
    }

    /// <summary>Turns the island on or off.</summary>
    public void SetIsland(bool on) => Update(s => s with { IslandEnabled = on });

    /// <summary>Sets whether the idle island hides.</summary>
    public void SetIslandAutoHide(bool on) => Update(s => s with { IslandAutoHide = on });

    /// <summary>Turns the top bar on or off.</summary>
    public void SetTopBar(bool on) => Update(s => s with { TopBarEnabled = on });

    /// <summary>Sets whether the bar reserves its strip of the screen.</summary>
    public void SetReserveSpace(bool on) => Update(s => s with { TopBarReserveSpace = on });

    /// <summary>Sets whether a bar shows on every monitor.</summary>
    public void SetAllMonitors(bool on) => Update(s => s with { TopBarAllMonitors = on });

    /// <summary>Shows or hides the AI chip.</summary>
    public void SetAiChip(bool on) => Update(s => s with { ShowAiChip = on });

    /// <summary>Shows or hides the system tray chip.</summary>
    public void SetTrayChip(bool on) => Update(s => s with { ShowTrayChip = on });

    /// <summary>Shows or hides the audio chip.</summary>
    public void SetAudioChip(bool on) => Update(s => s with { ShowAudioChip = on });

    /// <summary>Shows or hides the timer chip.</summary>
    public void SetTimerChip(bool on) => Update(s => s with { ShowTimerChip = on });

    /// <summary>Shows or hides the stats chip.</summary>
    public void SetStatsChip(bool on) => Update(s => s with { ShowStatsChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.IslandHoverExpand"/>.</summary>
    public void SetIslandHoverExpand(bool on) => Update(s => s with { IslandHoverExpand = on });

    /// <summary>Sets <see cref="DesktopShellSettings.IslandAmbient"/>.</summary>
    public void SetIslandAmbient(bool on) => Update(s => s with { IslandAmbient = on });

    /// <summary>Sets <see cref="DesktopShellSettings.TopBarAppName"/>.</summary>
    public void SetTopBarAppName(bool on) => Update(s => s with { TopBarAppName = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowCalendarChip"/>.</summary>
    public void SetCalendarChip(bool on) => Update(s => s with { ShowCalendarChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowBrightnessChip"/>.</summary>
    public void SetBrightnessChip(bool on) => Update(s => s with { ShowBrightnessChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowBatteryChip"/>.</summary>
    public void SetBatteryChip(bool on) => Update(s => s with { ShowBatteryChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowNetworkChip"/>.</summary>
    public void SetNetworkChip(bool on) => Update(s => s with { ShowNetworkChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowWeatherChip"/>.</summary>
    public void SetWeatherChip(bool on) => Update(s => s with { ShowWeatherChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.WeatherCity"/>, trimmed and kept short.</summary>
    public void SetWeatherCity(string? city) => Update(s => s with { WeatherCity = CleanCity(city) });

    /// <summary>A typed city as it is kept: trimmed, at most 80 characters.</summary>
    public static string CleanCity(string? city)
    {
        var t = (city ?? "").Trim();
        return t.Length > 80 ? t[..80] : t;
    }

    /// <summary>Sets <see cref="DesktopShellSettings.ShowNotificationsChip"/>.</summary>
    public void SetNotificationsChip(bool on) => Update(s => s with { ShowNotificationsChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowPrivacyDots"/>.</summary>
    public void SetPrivacyDots(bool on) => Update(s => s with { ShowPrivacyDots = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowKeepAwakeChip"/>.</summary>
    public void SetKeepAwakeChip(bool on) => Update(s => s with { ShowKeepAwakeChip = on });

    /// <summary>Sets <see cref="DesktopShellSettings.ShowWirelessBatteryChip"/>.</summary>
    public void SetWirelessBatteryChip(bool on) => Update(s => s with { ShowWirelessBatteryChip = on });

    /// <summary>Shows or hides the clock chip.</summary>
    public void SetClockChip(bool on) => Update(s => s with { ShowClockChip = on });

    /// <summary>A log line with the switch states only.</summary>
    public string LogLine() => $"desktop_shell {Settings.LogFields()}";
}
