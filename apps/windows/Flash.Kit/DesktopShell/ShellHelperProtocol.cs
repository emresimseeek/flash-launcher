using System.Buffers;
using System.Globalization;
using System.Text;
using System.Text.Json;

namespace Flash.Kit.DesktopShell;

/// <summary>The kinds of line the shell helper writes.</summary>
public enum ShellHelperMessageKind
{
    /// <summary>The first line: the helper's process id.</summary>
    Hello,

    /// <summary>The helper applied the first <c>config</c>.</summary>
    Ready,

    /// <summary>The answer to <c>ping</c>.</summary>
    Pong,

    /// <summary>A user action for Flash.exe to carry out.</summary>
    Action,

    /// <summary>A settings change made in a helper surface.</summary>
    SettingsPatch,

    /// <summary>What the helper holds of the native shell.</summary>
    State,

    /// <summary>Something went wrong; a code only.</summary>
    Fault,
}

/// <summary>One line from the shell helper. Fields a kind does not carry keep their defaults.</summary>
public sealed record ShellHelperMessage(ShellHelperMessageKind Kind)
{
    /// <summary>The helper's process id (<see cref="ShellHelperMessageKind.Hello"/>).</summary>
    public int Pid { get; init; }

    /// <summary>The echoed sequence number (<see cref="ShellHelperMessageKind.Pong"/>).</summary>
    public ulong Seq { get; init; }

    /// <summary>Whether the helper holds the taskbar hidden (<see cref="ShellHelperMessageKind.State"/>).</summary>
    public bool TaskbarHidden { get; init; }

    /// <summary>The reserved work-area strip in physical pixels (<see cref="ShellHelperMessageKind.State"/>).</summary>
    public int AppBarPx { get; init; }

    /// <summary>How far below the primary monitor's top the helper's top bar and resting island reach, in physical
    /// pixels (<see cref="ShellHelperMessageKind.State"/>; 0 when neither shows).</summary>
    public int TopPx { get; init; }

    /// <summary>The fault code or the action name.</summary>
    public string? Code { get; init; }

    /// <summary>The action's arguments or the settings patch, as JSON text (null when absent or JSON null).</summary>
    public string? Payload { get; init; }
}

/// <summary>
/// The shell helper's stdio protocol (version 1): one JSON object per line, each with <c>"t"</c> (its type) and
/// <c>"v"</c> (the version). The writers produce exactly the lines the helper's own tests decode; the reader
/// turns a line it cannot use (broken, too long, another version, an unknown type) into null, never an exception.
/// </summary>
public static class ShellHelperProtocol
{
    /// <summary>The protocol version on every line.</summary>
    public const int Version = 1;

    /// <summary>The longest line either side accepts, in bytes.</summary>
    public const int MaxLineBytes = 256 * 1024;

    /// <summary><c>{"t":"ping","v":1,"seq":N}</c>.</summary>
    public static string Ping(ulong seq) => Write("ping", w => w.WriteNumber("seq", seq));

    /// <summary><c>{"t":"quit","v":1}</c>: restore everything and exit.</summary>
    public static string Quit() => Write("quit", null);

    /// <summary><c>{"t":"restore_taskbar","v":1}</c>: give the native taskbar back now.</summary>
    public static string RestoreTaskbar() => Write("restore_taskbar", null);

    /// <summary><c>{"t":"game_mode","v":1,"on":B}</c>.</summary>
    public static string GameMode(bool on) => Write("game_mode", w => w.WriteBoolean("on", on));

    /// <summary><c>{"t":"config","v":1,"journal":P}</c>: the recovery journal the helper must use.</summary>
    public static string Config(string? journalPath) => Config(journalPath, null, watchdog: false);

    /// <summary><c>{"t":"config","v":1,"journal":P,"settings":{..},"watchdog":true}</c>: the journal, the shell
    /// settings (<see cref="Settings(DesktopShellSettings, bool?, IReadOnlyDictionary{string, string}?)"/>) and whether the watchdog runs (only then may the helper hide the
    /// taskbar).</summary>
    public static string Config(string? journalPath, string? settingsJson, bool watchdog) => Write("config", w =>
    {
        if (journalPath is not null)
        {
            w.WriteString("journal", journalPath);
        }
        if (settingsJson is not null)
        {
            w.WritePropertyName("settings");
            w.WriteRawValue(settingsJson);
        }
        if (watchdog)
        {
            w.WriteBoolean("watchdog", true);
        }
    });

    /// <summary>The <c>settings</c> object of <c>config</c>: the dock (with the icon file of each pin the
    /// launcher already drew) and the theme; <paramref name="dark"/> null lets the helper follow the system.</summary>
    public static string Settings(DockSettings dock, bool? dark, IReadOnlyDictionary<string, string>? icons)
    {
        ArgumentNullException.ThrowIfNull(dock);
        var buffer = new ArrayBufferWriter<byte>(512);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            DockSettingsJson.Write(writer, "dock", dock, icons);
            writer.WriteStartObject("theme");
            if (dark is { } d)
            {
                writer.WriteBoolean("dark", d);
            }
            writer.WriteEndObject();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    /// <summary>The <c>settings</c> object of <c>config</c> for every helper surface: the dock (as
    /// <see cref="Settings(DockSettings, bool?, IReadOnlyDictionary{string, string}?)"/>), the island and the top bar
    /// with its chips.</summary>
    public static string Settings(DesktopShellSettings shell, bool? dark, IReadOnlyDictionary<string, string>? icons) =>
        Settings(shell, dark, icons, accent: null);

    /// <summary>As <see cref="Settings(DesktopShellSettings, bool?, IReadOnlyDictionary{string, string}?)"/>, with
    /// Flash's accent (0xRRGGBB) in <c>theme.accent</c> so the shell surfaces match the app's theme.</summary>
    public static string Settings(DesktopShellSettings shell, bool? dark, IReadOnlyDictionary<string, string>? icons, uint? accent)
    {
        ArgumentNullException.ThrowIfNull(shell);
        var buffer = new ArrayBufferWriter<byte>(768);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            DockSettingsJson.Write(writer, "dock", shell.Dock, icons);
            writer.WriteStartObject("theme");
            if (dark is { } d)
            {
                writer.WriteBoolean("dark", d);
            }
            if (accent is { } rgb)
            {
                writer.WriteString("accent", "#" + (rgb & 0xFFFFFF).ToString("X6", CultureInfo.InvariantCulture));
            }
            writer.WriteEndObject();
            writer.WriteStartObject("island");
            writer.WriteBoolean("enabled", shell.IslandEnabled);
            writer.WriteBoolean("hide_idle", shell.IslandAutoHide);
            writer.WriteBoolean("hover_expand", shell.IslandHoverExpand);
            writer.WriteBoolean("ambient", shell.IslandAmbient);
            writer.WriteEndObject();
            writer.WriteStartObject("top_bar");
            writer.WriteBoolean("enabled", shell.TopBarEnabled);
            writer.WriteBoolean("reserve", shell.TopBarReserveSpace);
            writer.WriteBoolean("app_name", shell.TopBarAppName);
            writer.WriteStartObject("chips");
            writer.WriteBoolean("clock", shell.ShowClockChip);
            writer.WriteBoolean("calendar", shell.ShowCalendarChip);
            writer.WriteBoolean("audio", shell.ShowAudioChip);
            writer.WriteBoolean("brightness", shell.ShowBrightnessChip);
            writer.WriteBoolean("battery", shell.ShowBatteryChip);
            writer.WriteBoolean("network", shell.ShowNetworkChip);
            writer.WriteBoolean("telemetry", shell.ShowStatsChip);
            writer.WriteBoolean("weather", shell.ShowWeatherChip);
            writer.WriteBoolean("notifications", shell.ShowNotificationsChip);
            writer.WriteBoolean("privacy", shell.ShowPrivacyDots);
            writer.WriteBoolean("keep_awake", shell.ShowKeepAwakeChip);
            writer.WriteBoolean("wireless_battery", shell.ShowWirelessBatteryChip);
            writer.WriteBoolean("ai", shell.ShowAiChip);
            writer.WriteBoolean("tray", shell.ShowTrayChip);
            writer.WriteBoolean("timer", shell.ShowTimerChip);
            writer.WriteEndObject();
            writer.WriteEndObject();
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    /// <summary><c>{"t":"activity","v":1,"activity":{..}}</c> carrying <paramref name="activityJson"/> (see
    /// <see cref="ShellActivityJson"/>).</summary>
    public static string Activity(string activityJson) => Write("activity", w =>
    {
        w.WritePropertyName("activity");
        w.WriteRawValue(activityJson);
    });

    /// <summary>The message in <paramref name="line"/>, or null when it is not one this host can use.</summary>
    public static ShellHelperMessage? Parse(string line)
    {
        if (string.IsNullOrWhiteSpace(line) || Encoding.UTF8.GetByteCount(line) > MaxLineBytes)
        {
            return null;
        }
        try
        {
            using var doc = JsonDocument.Parse(line);
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object
                || !root.TryGetProperty("v", out var v) || v.ValueKind != JsonValueKind.Number
                || !v.TryGetInt32(out var version) || version != Version
                || !root.TryGetProperty("t", out var t) || t.ValueKind != JsonValueKind.String)
            {
                return null;
            }
            return t.GetString() switch
            {
                "hello" => new ShellHelperMessage(ShellHelperMessageKind.Hello) { Pid = Int(root, "pid") },
                "ready" => new ShellHelperMessage(ShellHelperMessageKind.Ready),
                "pong" => new ShellHelperMessage(ShellHelperMessageKind.Pong) { Seq = ULong(root, "seq") },
                "action" => new ShellHelperMessage(ShellHelperMessageKind.Action) { Code = Str(root, "name"), Payload = Raw(root, "args") },
                "settings_patch" => new ShellHelperMessage(ShellHelperMessageKind.SettingsPatch) { Payload = Raw(root, "patch") },
                "state" => new ShellHelperMessage(ShellHelperMessageKind.State)
                {
                    TaskbarHidden = root.TryGetProperty("taskbar_hidden", out var h) && h.ValueKind == JsonValueKind.True,
                    AppBarPx = Int(root, "appbar_px"),
                    TopPx = Int(root, "top_px"),
                },
                "fault" => new ShellHelperMessage(ShellHelperMessageKind.Fault) { Code = Str(root, "code") },
                _ => null,
            };
        }
        catch (JsonException)
        {
            return null;
        }
    }

    private static string Write(string type, Action<Utf8JsonWriter>? body)
    {
        var buffer = new ArrayBufferWriter<byte>(64);
        using (var writer = new Utf8JsonWriter(buffer))
        {
            writer.WriteStartObject();
            writer.WriteString("t", type);
            writer.WriteNumber("v", Version);
            body?.Invoke(writer);
            writer.WriteEndObject();
        }
        return Encoding.UTF8.GetString(buffer.WrittenSpan);
    }

    private static int Int(JsonElement root, string name) =>
        root.TryGetProperty(name, out var e) && e.ValueKind == JsonValueKind.Number && e.TryGetInt32(out var n) ? n : 0;

    private static ulong ULong(JsonElement root, string name) =>
        root.TryGetProperty(name, out var e) && e.ValueKind == JsonValueKind.Number && e.TryGetUInt64(out var n) ? n : 0;

    private static string? Raw(JsonElement root, string name) =>
        root.TryGetProperty(name, out var e) && e.ValueKind is JsonValueKind.Object or JsonValueKind.Array ? e.GetRawText() : null;

    private static string? Str(JsonElement root, string name) =>
        root.TryGetProperty(name, out var e) && e.ValueKind == JsonValueKind.String ? e.GetString() : null;
}
