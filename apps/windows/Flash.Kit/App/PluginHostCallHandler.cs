using System.Globalization;
using System.Text;
using System.Text.Json;
using Flash.Core;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;

namespace Flash.Kit.App;

/// <summary>Snapshot of one open window returned by a Windows platform adapter.</summary>
public readonly record struct PluginWindowSnapshot(
    string Id,
    string Title,
    string AppName,
    string AppId,
    uint Pid,
    bool Focused,
    bool Minimized);

/// <summary>Platform seams injected into <see cref="PluginHostCallHandler"/> so <c>Flash.Kit</c> stays Win32-free and testable.</summary>
public sealed class PluginHostCallPlatform
{
    /// <summary>Lists open top-level desktop windows.</summary>
    public Func<IReadOnlyList<PluginWindowSnapshot>>? ListWindows { get; init; }

    /// <summary>Applies a placement command name (e.g. <c>left-half</c>) to a window id.</summary>
    public Func<string, string, bool>? PlaceWindow { get; init; }

    /// <summary>Focuses a window by opaque id.</summary>
    public Func<string, bool>? FocusWindow { get; init; }

    /// <summary>Runs a media key command (<c>play_pause</c>, <c>next_track</c>, <c>previous_track</c>).</summary>
    public Func<string, bool>? SendMediaCommand { get; init; }

    /// <summary>Moves a verified path to the OS Recycle Bin.</summary>
    public Func<string, bool>? TrashFile { get; init; }

    /// <summary>Opens a verified path or URL with a specific app id.</summary>
    public Func<string, string, bool>? OpenWithApp { get; init; }

    /// <summary>Reads the system's current media session; null when there is none.</summary>
    public Func<Task<NowPlayingInfo?>>? GetNowPlaying { get; init; }

    /// <summary>Sends a transport command to the current media session (media key when there is none);
    /// false when the session refused it. Wins over <see cref="SendMediaCommand"/> when set.</summary>
    public Func<MediaCommand, Task<bool>>? NowPlayingCommand { get; init; }
}

/// <summary>
/// Handles asynchronous <see cref="PluginHostCallEvent"/> OS RPC calls from external plugins.
/// Uses <see cref="Utf8JsonWriter"/> and <see cref="JsonDocument"/> exclusively for NativeAOT safety.
/// Under <c>recordMode</c>, returns deterministic fake replies without touching real OS state.
/// </summary>
public sealed class PluginHostCallHandler
{
    private readonly Action<ulong, PluginHostReplyStatus, string> _reply;
    private readonly bool _recordMode;
    private readonly Action<string>? _timingLine;
    private readonly PluginHostCallPlatform _platform;

    /// <summary>Creates a handler backed by a reply callback and platform seams.</summary>
    public PluginHostCallHandler(
        Action<ulong, PluginHostReplyStatus, string> reply,
        bool recordMode,
        Action<string>? timingLine = null,
        PluginHostCallPlatform? platform = null)
    {
        ArgumentNullException.ThrowIfNull(reply);
        _reply = reply;
        _recordMode = recordMode;
        _timingLine = timingLine;
        _platform = platform ?? new PluginHostCallPlatform();
    }

    /// <summary>Builds a live <see cref="PluginEnv"/> snapshot from the current Windows culture and timezone.</summary>
    public static PluginEnv CurrentEnv(bool isDark)
    {
        var culture = CultureInfo.CurrentCulture;
        var locale = string.IsNullOrEmpty(culture.Name) ? "en-US" : culture.Name;
        var tz = TimeZoneInfo.Local.Id;
        if (TimeZoneInfo.TryConvertWindowsIdToIanaId(tz, out var iana) && !string.IsNullOrEmpty(iana))
        {
            tz = iana;
        }
        var pattern = culture.DateTimeFormat.ShortTimePattern;
        var hourCycle = pattern.Contains('H', StringComparison.Ordinal) ? "24h" : "12h";
        return new PluginEnv(isDark ? "dark" : "light", locale, string.IsNullOrEmpty(tz) ? "UTC" : tz, hourCycle);
    }

    /// <summary>Dispatches one <see cref="PluginHostCallEvent"/> asynchronously without blocking the UI thread.</summary>
    public void Handle(PluginHostCallEvent request)
    {
        if (_recordMode)
        {
            HandleRecordMode(request);
            return;
        }
        _ = Task.Run(() => HandleLive(request));
    }

    private void HandleRecordMode(PluginHostCallEvent request)
    {
        _timingLine?.Invoke($"plugin_host_call op={(uint)request.Op}");
        switch (request.Op)
        {
            case PluginHostOp.FrontApp:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"app":{"id":"notepad.exe","name":"Notepad","pid":1001}}""");
                break;
            case PluginHostOp.FrontTab:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"tab":{"id":"edge/1/1","title":"Example","url":"https://example.com","browser":"Edge","active":true}}""");
                break;
            case PluginHostOp.FileSelection:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"paths":[]}""");
                break;
            case PluginHostOp.ClipboardImage:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"path":null}""");
                break;
            case PluginHostOp.BrowserTabs:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"tabs":[{"id":"edge/1/1","title":"Example","url":"https://example.com","browser":"Edge","active":true}]}""");
                break;
            case PluginHostOp.BrowserBookmarks:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"bookmarks":[]}""");
                break;
            case PluginHostOp.WindowsList:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"windows":[{"id":"rec-win-1","title":"Untitled - Notepad","appName":"Notepad","appId":"notepad.exe","pid":1001,"focused":true,"minimized":false}]}""");
                break;
            case PluginHostOp.NowPlayingGet:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"playing":null}""");
                break;
            case PluginHostOp.AudioList:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"devices":[{"id":"rec-out-1","name":"Speakers","kind":"output","isDefault":true}]}""");
                break;
            case PluginHostOp.FilesPick:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"cancelled":true,"paths":[]}""");
                break;
            case PluginHostOp.RemindersList:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"reminders":[{"id":"rec-rem-1","title":"Sample Reminder","list":"Tasks","completed":false}]}""");
                break;
            case PluginHostOp.RemindersCreate:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"id":"rec-rem-new"}""");
                break;
            case PluginHostOp.ContactsSearch:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"contacts":[{"id":"rec-contact-1","name":"Ada Lovelace","company":"Analytical Engines","emails":["ada@example.com"],"phones":[]}]}""");
                break;
            case PluginHostOp.Translate:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"text":"[en] sample","detectedFrom":"en"}""");
                break;
            case PluginHostOp.DefineWord:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"definition":"Recorded definition"}""");
                break;
            default:
                Reply(request.RequestId, PluginHostReplyStatus.Ok, "{}");
                break;
        }
    }

    private void HandleLive(PluginHostCallEvent request)
    {
        try
        {
            switch (request.Op)
            {
                case PluginHostOp.FrontApp:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"app":null}""");
                    break;
                case PluginHostOp.FrontTab:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"tab":null}""");
                    break;
                case PluginHostOp.FileSelection:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"paths":[]}""");
                    break;
                case PluginHostOp.ClipboardImage:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"path":null}""");
                    break;
                case PluginHostOp.BrowserTabs:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"tabs":[]}""");
                    break;
                case PluginHostOp.BrowserBookmarks:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"bookmarks":[]}""");
                    break;
                case PluginHostOp.WindowsList:
                    HandleWindowsList(request.RequestId);
                    break;
                case PluginHostOp.WindowsPlace:
                    HandleWindowsPlace(request);
                    break;
                case PluginHostOp.WindowsFocus:
                    HandleWindowsFocus(request);
                    break;
                case PluginHostOp.NowPlayingGet:
                    _ = HandleNowPlayingGetAsync(request.RequestId);
                    break;
                case PluginHostOp.NowPlayingCommand:
                    HandleNowPlayingCommand(request);
                    break;
                case PluginHostOp.AudioList:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"devices":[]}""");
                    break;
                case PluginHostOp.AudioSet:
                    Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
                    break;
                case PluginHostOp.FilesPick:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"cancelled":true,"paths":[]}""");
                    break;
                case PluginHostOp.FilesTrash:
                    HandleFilesTrash(request);
                    break;
                case PluginHostOp.AppsOpenWith:
                    HandleAppsOpenWith(request);
                    break;
                case PluginHostOp.NotifySend:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, "{}");
                    break;
                case PluginHostOp.RemindersList:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"reminders":[]}""");
                    break;
                case PluginHostOp.RemindersCreate:
                    Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
                    break;
                case PluginHostOp.ContactsSearch:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"contacts":[]}""");
                    break;
                case PluginHostOp.Translate:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"text":null}""");
                    break;
                case PluginHostOp.DefineWord:
                    Reply(request.RequestId, PluginHostReplyStatus.Ok, """{"definition":null}""");
                    break;
                default:
                    Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
                    break;
            }
        }
        catch (Exception ex)
        {
            AppLog.Warn($"plugin host call failed op={(uint)request.Op} type={ex.GetType().Name}");
            Reply(request.RequestId, PluginHostReplyStatus.Error, "{}");
        }
    }

    private void HandleWindowsList(ulong requestId)
    {
        var list = _platform.ListWindows?.Invoke() ?? [];
        var payload = WriteJson(writer =>
        {
            writer.WriteStartObject();
            writer.WriteStartArray("windows");
            foreach (var w in list)
            {
                writer.WriteStartObject();
                writer.WriteString("id", w.Id);
                writer.WriteString("title", w.Title);
                writer.WriteString("appName", w.AppName);
                writer.WriteString("appId", w.AppId);
                writer.WriteNumber("pid", w.Pid);
                writer.WriteBoolean("focused", w.Focused);
                writer.WriteBoolean("minimized", w.Minimized);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
            writer.WriteEndObject();
        });
        Reply(requestId, PluginHostReplyStatus.Ok, payload);
    }

    private void HandleWindowsPlace(PluginHostCallEvent request)
    {
        if (!TryReadTwoStrings(request.Payload, "id", "placement", out var id, out var placement)
            || MapPlacement(placement) is not { } command
            || _platform.PlaceWindow is null)
        {
            Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
            return;
        }
        var ok = _platform.PlaceWindow(id, command);
        Reply(request.RequestId, ok ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Error, "{}");
    }

    private void HandleWindowsFocus(PluginHostCallEvent request)
    {
        if (!TryReadString(request.Payload, "id", out var id) || _platform.FocusWindow is null)
        {
            Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
            return;
        }
        var ok = _platform.FocusWindow(id);
        Reply(request.RequestId, ok ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Unavailable, "{}");
    }

    /// <summary>How long a plugin's <c>nowPlaying.get</c> waits for the read before it answers nothing playing.</summary>
    public TimeSpan NowPlayingTimeout { get; init; } = TimeSpan.FromSeconds(2);

    // Replies exactly once, whatever the read does: the live switch's catch never sees an async failure.
    private async Task HandleNowPlayingGetAsync(ulong requestId)
    {
        string payload;
        try
        {
            var info = _platform.GetNowPlaying is { } get
                ? await get().WaitAsync(NowPlayingTimeout).ConfigureAwait(false)
                : null;
            payload = NowPlayingJson(info);
        }
        catch (TimeoutException)
        {
            // A media service that never answers reads as nothing playing, so the plugin is not left waiting;
            // the late result goes nowhere because WaitAsync already gave up on it.
            AppLog.Info($"plugin host call timed out op={(uint)PluginHostOp.NowPlayingGet}");
            payload = NowPlayingJson(null);
        }
        catch (Exception ex)
        {
            AppLog.Warn($"plugin host call failed op={(uint)PluginHostOp.NowPlayingGet} type={ex.GetType().Name}");
            Reply(requestId, PluginHostReplyStatus.Error, "{}");
            return;
        }
        Reply(requestId, PluginHostReplyStatus.Ok, payload);
    }

    /// <summary>The <c>nowPlaying.get</c> reply: the Mac's five fields, or <c>{"playing":null}</c>.</summary>
    public static string NowPlayingJson(NowPlayingInfo? info) => WriteJson(writer =>
    {
        writer.WriteStartObject();
        if (info is null)
        {
            writer.WriteNull("playing");
        }
        else
        {
            writer.WriteStartObject("playing");
            writer.WriteString("title", info.Title);
            writer.WriteString("artist", info.Artist);
            writer.WriteString("album", info.Album);
            writer.WriteString("appName", info.AppName);
            writer.WriteBoolean("isPlaying", info.IsPlaying);
            writer.WriteEndObject();
        }
        writer.WriteEndObject();
    });

    private async Task HandleNowPlayingSessionCommandAsync(ulong requestId, Func<MediaCommand, Task<bool>> send, MediaCommand command)
    {
        PluginHostReplyStatus status;
        try
        {
            status = await send(command).ConfigureAwait(false) ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Error;
        }
        catch (Exception ex)
        {
            AppLog.Warn($"plugin host call failed op={(uint)PluginHostOp.NowPlayingCommand} type={ex.GetType().Name}");
            status = PluginHostReplyStatus.Error;
        }
        Reply(requestId, status, "{}");
    }

    private void HandleNowPlayingCommand(PluginHostCallEvent request)
    {
        if (_platform.NowPlayingCommand is { } send
            && TryReadString(request.Payload, "command", out var named)
            && MapSessionCommand(named) is { } command)
        {
            _ = HandleNowPlayingSessionCommandAsync(request.RequestId, send, command);
            return;
        }
        if (!TryReadString(request.Payload, "command", out var cmd)
            || MapMediaCommand(cmd) is not { } mediaName
            || _platform.SendMediaCommand is null)
        {
            Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
            return;
        }
        var ok = _platform.SendMediaCommand(mediaName);
        Reply(request.RequestId, ok ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Error, "{}");
    }

    private void HandleFilesTrash(PluginHostCallEvent request)
    {
        if (!TryReadString(request.Payload, "path", out var path) || _platform.TrashFile is null)
        {
            Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
            return;
        }
        var ok = _platform.TrashFile(path);
        Reply(request.RequestId, ok ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Error, "{}");
    }

    private void HandleAppsOpenWith(PluginHostCallEvent request)
    {
        if (!TryReadTwoStrings(request.Payload, "target", "appId", out var target, out var appId)
            || _platform.OpenWithApp is null)
        {
            Reply(request.RequestId, PluginHostReplyStatus.Unavailable, "{}");
            return;
        }
        var ok = _platform.OpenWithApp(target, appId);
        Reply(request.RequestId, ok ? PluginHostReplyStatus.Ok : PluginHostReplyStatus.Error, "{}");
    }

    private void Reply(ulong requestId, PluginHostReplyStatus status, string payload)
    {
        try
        {
            _reply(requestId, status, payload);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"plugin host reply failed status={(uint)status} kind={e.Kind}");
        }
    }

    private static string WriteJson(Action<Utf8JsonWriter> write)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            write(writer);
        }
        return Encoding.UTF8.GetString(stream.ToArray());
    }

    private static bool TryReadString(string json, string property, out string value)
    {
        value = string.Empty;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty(property, out var prop)
                && prop.ValueKind == JsonValueKind.String
                && prop.GetString() is { Length: > 0 } str)
            {
                value = str;
                return true;
            }
        }
        catch (JsonException)
        {
        }
        return false;
    }

    private static bool TryReadTwoStrings(string json, string first, string second, out string v1, out string v2)
    {
        v1 = string.Empty;
        v2 = string.Empty;
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind == JsonValueKind.Object
                && doc.RootElement.TryGetProperty(first, out var p1) && p1.ValueKind == JsonValueKind.String
                && doc.RootElement.TryGetProperty(second, out var p2) && p2.ValueKind == JsonValueKind.String
                && p1.GetString() is { Length: > 0 } s1
                && p2.GetString() is { Length: > 0 } s2)
            {
                v1 = s1;
                v2 = s2;
                return true;
            }
        }
        catch (JsonException)
        {
        }
        return false;
    }

    private static string? MapPlacement(string placement) => placement switch
    {
        "leftHalf" => "left-half",
        "rightHalf" => "right-half",
        "topHalf" => "top-half",
        "bottomHalf" => "bottom-half",
        "maximize" => "maximize",
        "center" => "center",
        "firstThird" => "first-third",
        "centerThird" => "center-third",
        "lastThird" => "last-third",
        _ => null,
    };

    private static MediaCommand? MapSessionCommand(string command) => command switch
    {
        "playPause" => MediaCommand.Toggle,
        "next" => MediaCommand.Next,
        "previous" => MediaCommand.Previous,
        _ => null,
    };

    private static string? MapMediaCommand(string command) => command switch
    {
        "playPause" => "play_pause",
        "next" => "next_track",
        "previous" => "previous_track",
        _ => null,
    };
}
