using System.Buffers;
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

    /// <summary>The fault code or the action name.</summary>
    public string? Code { get; init; }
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
    public static string Config(string? journalPath) => Write("config", w =>
    {
        if (journalPath is not null)
        {
            w.WriteString("journal", journalPath);
        }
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
                "action" => new ShellHelperMessage(ShellHelperMessageKind.Action) { Code = Str(root, "name") },
                "settings_patch" => new ShellHelperMessage(ShellHelperMessageKind.SettingsPatch),
                "state" => new ShellHelperMessage(ShellHelperMessageKind.State)
                {
                    TaskbarHidden = root.TryGetProperty("taskbar_hidden", out var h) && h.ValueKind == JsonValueKind.True,
                    AppBarPx = Int(root, "appbar_px"),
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

    private static string? Str(JsonElement root, string name) =>
        root.TryGetProperty(name, out var e) && e.ValueKind == JsonValueKind.String ? e.GetString() : null;
}
