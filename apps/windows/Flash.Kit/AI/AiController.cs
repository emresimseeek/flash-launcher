using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.AI;

/// <summary>The core's AI calls; production goes through <see cref="ICoreClient"/>, the tests fake it.</summary>
public interface IAiCore
{
    /// <summary>The state payload.</summary>
    string State();

    /// <summary>Runs one command; throws <see cref="FlashException"/> when the core refuses it.</summary>
    string Command(string json);
}

/// <summary><see cref="IAiCore"/> over the core client.</summary>
public sealed class CoreAi(ICoreClient core) : IAiCore
{
    /// <inheritdoc />
    public string State() => core.AiStateJson();

    /// <inheritdoc />
    public string Command(string json) => core.AiCommandJson(json);
}

/// <summary>What the AI needs from the desktop: the selection in the app in front, the paste, the clipboard and a
/// screenshot. The app goes through UI Automation, its paste service and the screen freezer; the tests record.</summary>
public interface IAiHost
{
    /// <summary>The selected text of the app in front, or null; the answer runs on the UI thread.</summary>
    void ReadSelection(Action<string?> answer);

    /// <summary>Pastes into the app in front; <paramref name="done"/> gets a failure line or null.</summary>
    void Paste(string text, Action<string?> done);

    /// <summary>Copies to the clipboard; <paramref name="done"/> gets a failure line or null.</summary>
    void Copy(string text, Action<string?> done);

    /// <summary>Captures the screen under the pointer as a PNG, or null.</summary>
    void CaptureScreen(Action<AiImage?> done);
}

/// <summary>
/// Flash AI on Windows: the state, Quick AI and its streams, the AI Commands (Quick Fix pastes its cleaned answer
/// back over the selection), chats, custom commands, memories, the Quick AI history, provider probes, model
/// fetching and the BYOK keys. Several streams may run at once (inline Quick AI beside a chat turn): each surface
/// keeps the id it started and reads <see cref="StreamOf"/>, so one never shows or stops another's answer. The
/// core owns every rule and every byte kept; a key passes through one command and is never held here. Prompts,
/// answers and context are the user's and are never logged.
/// </summary>
public sealed partial class AiController
{
    // The core keeps the last 16 streams; a surface never needs older ones.
    private const int TrackedStreams = 16;

    private readonly IAiCore _core;
    private readonly IAiHost _host;
    private readonly Action<string> _status;
    private readonly Dictionary<ulong, AiStream> _streams = [];
    private string _fingerprint = "";
    private ulong _pendingFix;

    /// <summary>A controller over the core and the desktop.</summary>
    /// <param name="core">The core's AI calls.</param>
    /// <param name="host">The selection, paste, clipboard and screenshot.</param>
    /// <param name="status">Shows a short status line (never blocks).</param>
    public AiController(IAiCore core, IAiHost host, Action<string> status)
    {
        _core = core;
        _host = host;
        _status = line =>
        {
            LastLine = line;
            status(line);
        };
    }

    /// <summary>The last state the core gave.</summary>
    public AiState Current { get; private set; } = AiState.Empty;

    /// <summary>The latest stream.</summary>
    public AiStream Stream { get; private set; } = AiStream.Idle;

    /// <summary>A screenshot waiting for the next request (<c>@screen</c>).</summary>
    public AiImage? PendingImage { get; private set; }

    /// <summary>The last status line.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Whether a Quick Fix waits for its answer to paste.</summary>
    public bool IsFixing => _pendingFix != 0;

    /// <summary>The app and window the user was in before a Flash surface came up, for <c>@window</c>; the app
    /// captures it as the surface opens, since by the time a prompt is sent Flash is in front.</summary>
    public (string App, string Title) FrontWindow { get; set; } = ("", "");

    /// <summary>The models a picker may offer: those of ready providers only.</summary>
    public IReadOnlyList<AiModel> UsableModels => Current.UsableModels();

    /// <summary>Raised when anything but the stream changed: settings, keys, models, counts.</summary>
    public event Action? Changed;

    /// <summary>Raised when any stream changed (a new answer, more text, the end).</summary>
    public event Action? StreamChanged;

    /// <summary>Raised with a dictation meant for the AI; with no listener it is asked as a Quick AI prompt.</summary>
    public event Action<string>? Dictated;

    /// <summary>The stream with <paramref name="streamId"/> as last seen, or idle.</summary>
    public AiStream StreamOf(ulong streamId) =>
        streamId == 0 ? AiStream.Idle
        : _streams.TryGetValue(streamId, out var stream) ? stream
        : Stream.StreamId == streamId ? Stream : AiStream.Idle;

    /// <summary>The route Quick AI and Selection AI use: the <c>[ai_routing]</c> quick pick, else the chat's.</summary>
    public (string Provider, string Model) QuickRoute()
    {
        var routing = Current.Routing;
        return routing.QuickProvider.Trim().Length > 0
            ? (AiValues.ProviderId(routing.QuickProvider), routing.QuickModel.Trim())
            : ChatRoute();
    }

    /// <summary>The route a new chat uses: what the core really falls back to, else the saved default.</summary>
    public (string Provider, string Model) ChatRoute() =>
        Current.EffectiveDefaultProvider.Length > 0
            ? (AiValues.ProviderId(Current.EffectiveDefaultProvider), Current.EffectiveDefaultModel)
            : (AiValues.ProviderId(Current.DefaultProvider), Current.DefaultModel);

    /// <summary>Reads the whole state again; true when more than the stream changed.</summary>
    public bool Refresh()
    {
        AiState state;
        try
        {
            state = AiJson.State(_core.State());
        }
        catch (FlashException e)
        {
            AppLog.Warn($"ai state not read kind={e.Kind}");
            return false;
        }
        Current = state;
        var fingerprint = state.ConfigFingerprint();
        var changed = fingerprint != _fingerprint;
        _fingerprint = fingerprint;
        foreach (var active in state.ActiveStreams.Where(s => _streams.ContainsKey(s.StreamId)))
        {
            SetStream(active);
        }
        SetStream(state.Stream);
        if (changed)
        {
            Changed?.Invoke();
        }
        return changed;
    }

    /// <summary>
    /// The core's AiChanged event. While answers stream it comes many times a second, so only the running streams
    /// are read then, each by its id; the whole state is read once one ends and for every other change. True when
    /// more than the streams changed.
    /// </summary>
    public bool OnCoreChanged()
    {
        var active = ActiveStreamIds();
        if (active.Count == 0)
        {
            return Refresh();
        }
        var ended = false;
        foreach (var id in active)
        {
            if (Send(AiJson.StreamSnapshot(id), quiet: true) is not { } json)
            {
                // The core no longer keeps it: show it stopped rather than streaming forever.
                SetStream(StreamOf(id) with { Status = AiValues.StatusCancelled, PendingToolCalls = [] });
                ended = true;
                continue;
            }
            var stream = AiJson.Stream(json);
            SetStream(stream);
            ended |= stream.IsFinished;
        }
        return ended && Refresh();
    }

    /// <summary>Asks a free prompt or runs an AI Command; a waiting screenshot goes with it. Null when refused.</summary>
    public AiStream? Ask(AiAsk ask)
    {
        ArgumentNullException.ThrowIfNull(ask);
        if (!Current.Enabled)
        {
            _status("Flash AI is off. Turn it on in Settings › AI.");
            return null;
        }
        if (ask.CommandId.Length == 0 && ask.Prompt.Trim().Length == 0)
        {
            _status("Type a question first");
            return null;
        }
        return Started(Send(AiJson.Ask(WithPendingImage(ask))));
    }

    /// <summary>Runs an AI Command over the selection in the app in front; <paramref name="started"/> gets the stream.</summary>
    public void RunCommand(string commandId, Action<AiStream?> started, string argument = "")
    {
        _host.ReadSelection(selection => started(Ask(new AiAsk
        {
            CommandId = commandId,
            Selection = selection ?? "",
            Argument = argument,
        })));
    }

    /// <summary>Quick Fix: reads the selection, fixes spelling and grammar, and pastes the answer over it when it is
    /// complete. No window opens, so the app in front keeps the focus the paste needs.</summary>
    public void QuickFix()
    {
        _host.ReadSelection(selection =>
        {
            if (string.IsNullOrWhiteSpace(selection))
            {
                _status("Select some text to fix first");
                return;
            }
            var commandId = AiValues.BuiltinCommandFor("ai_quick_fix")!;
            if (Ask(new AiAsk { CommandId = commandId, Selection = selection }) is { } stream)
            {
                _pendingFix = stream.StreamId;
                _status("Fixing the selection…");
            }
        });
    }

    /// <summary>Stops one answer, or the latest when <paramref name="streamId"/> is 0.</summary>
    public void Cancel(ulong streamId = 0)
    {
        if (streamId == 0 || streamId == _pendingFix)
        {
            _pendingFix = 0;
        }
        if (Send(AiJson.Cancel(streamId)) is { } json)
        {
            SetStream(AiJson.Stream(json));
        }
    }

    /// <summary>Approves or denies a pending MCP tool call waiting on <see cref="AiStream.IsAwaitingToolApproval"/>.</summary>
    public bool ApproveToolCall(ulong streamId, string callId, bool allow) =>
        DecideToolCall(streamId, callId, allow ? AiToolDecision.Allow : AiToolDecision.Deny);

    /// <summary>Records a decision on a pending MCP tool call; allowing read-only tools for the chat is refused for a
    /// mutating tool, which always needs its own approval.</summary>
    public bool DecideToolCall(ulong streamId, string callId, AiToolDecision decision)
    {
        if (streamId == 0 || string.IsNullOrWhiteSpace(callId))
        {
            return false;
        }
        if (decision == AiToolDecision.AllowReadOnlySession
            && StreamOf(streamId).PendingToolCalls.FirstOrDefault(c => c.CallId == callId.Trim()) is { IsMutating: true })
        {
            _status("A tool that changes data needs its own approval");
            return false;
        }
        if (Send(AiJson.ToolDecision(streamId, callId.Trim(), decision)) is null)
        {
            return false;
        }
        if (Send(AiJson.StreamSnapshot(streamId), quiet: true) is { } snap)
        {
            SetStream(AiJson.Stream(snap));
        }
        return true;
    }

    /// <summary>Takes the last Quick AI exchange into a new chat; null when there is none.</summary>
    public AiChat? PromoteQuickToChat() => Send(AiJson.Op("promote_quick_to_chat")) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Captures the screen for the next request; <paramref name="done"/> says whether one is attached.</summary>
    public void CaptureScreen(Action<bool> done)
    {
        _host.CaptureScreen(image =>
        {
            PendingImage = image;
            _status(image is null ? "The screen could not be captured" : "Screen attached");
            done(image is not null);
        });
    }

    /// <summary>Whether a request needs a screenshot taken first: <c>@screen</c> is chosen or typed and none waits.</summary>
    public bool NeedsScreen(string prompt, IReadOnlyList<string> tags) =>
        PendingImage is null && (tags.Contains("@screen") || AiValues.Mentions(prompt, "@screen"));

    /// <summary>Drops a waiting screenshot.</summary>
    public void ClearScreen() => PendingImage = null;

    /// <summary>A dictation for the AI (Dictate to AI): handed to the open window, else asked directly.</summary>
    public void DictationArrived(string text)
    {
        if (string.IsNullOrWhiteSpace(text))
        {
            return;
        }
        if (Dictated is { } listener)
        {
            listener(text.Trim());
            return;
        }
        _ = Ask(new AiAsk { Prompt = text.Trim() });
    }

    /// <summary>Copies an answer.</summary>
    public void Copy(string text) => _host.Copy(text, line => _status(line ?? "Copied"));

    /// <summary>Pastes an answer into the app in front.</summary>
    public void Paste(string text) => _host.Paste(text, line => _status(line ?? "Pasted"));

    /// <summary>The <c>@context</c> tags a prompt names, with the chips chosen.</summary>
    public AiResolvedContext ResolveContext(string prompt, IReadOnlyList<string> tags) =>
        Send(AiJson.ResolveContext(prompt, tags), quiet: true) is { } json ? AiJson.Context(json) : new AiResolvedContext();

    /// <summary>An answer made fit to replace a selection: surrounding fences and quotes the model added are
    /// stripped by the core, the same rule on every platform. The text itself when the core is not there.</summary>
    public string CleanReplacement(string text) =>
        Send(AiJson.CleanReplacement(text), quiet: true) is { } json && AiJson.CleanedText(json) is { } cleaned
            ? cleaned
            : text.Trim();

    private AiAsk WithPendingImage(AiAsk ask)
    {
        var withImage = ask.Image is null && PendingImage is { } image ? ask with { Image = image } : ask;
        return withImage.FrontApp.Length == 0 && FrontWindow.App.Length > 0
            ? withImage with { FrontApp = FrontWindow.App, WindowTitle = FrontWindow.Title }
            : withImage;
    }

    // A started stream is tracked by its id; the waiting screenshot went with it.
    private AiStream? Started(string? json)
    {
        if (json is null)
        {
            return null;
        }
        PendingImage = null;
        var stream = AiJson.Stream(json);
        SetStream(stream);
        return stream;
    }

    private List<ulong> ActiveStreamIds()
    {
        var ids = _streams.Values.Where(s => s.IsActive).Select(s => s.StreamId).ToList();
        if (Stream.IsActive && !ids.Contains(Stream.StreamId))
        {
            ids.Add(Stream.StreamId);
        }
        return ids;
    }

    private void SetStream(AiStream stream)
    {
        var id = stream.StreamId;
        var before = id == 0 ? Stream : StreamOf(id);
        var same = before.StreamId == id
            && stream.Status == before.Status
            && stream.Text.Length == before.Text.Length
            && stream.Error == before.Error
            && stream.PendingToolCalls.Count == before.PendingToolCalls.Count
            && stream.ToolEvents.Count == before.ToolEvents.Count
            && SamePendingIds(stream.PendingToolCalls, before.PendingToolCalls);
        if (id != 0)
        {
            _streams[id] = stream;
            Trim();
        }
        if (id >= Stream.StreamId)
        {
            Stream = stream;
        }
        if (_pendingFix != 0 && id == _pendingFix && stream.IsFinished)
        {
            FinishFix(stream);
        }
        if (!same)
        {
            StreamChanged?.Invoke();
        }
    }

    private void Trim()
    {
        while (_streams.Count > TrackedStreams)
        {
            var oldest = _streams.Values.Where(s => !s.IsActive).Select(s => s.StreamId).DefaultIfEmpty(_streams.Keys.Min()).Min();
            _ = _streams.Remove(oldest);
        }
    }

    private static bool SamePendingIds(IReadOnlyList<AiPendingToolCall> a, IReadOnlyList<AiPendingToolCall> b)
    {
        if (a.Count != b.Count)
        {
            return false;
        }
        for (var i = 0; i < a.Count; i++)
        {
            if (a[i].CallId != b[i].CallId)
            {
                return false;
            }
        }
        return true;
    }

    // Only a complete answer replaces the selection; a failed or stopped one leaves the user's text alone.
    private void FinishFix(AiStream stream)
    {
        _pendingFix = 0;
        if (stream.Status == AiValues.StatusDone && stream.Text.Trim().Length > 0)
        {
            var text = CleanReplacement(stream.Text);
            if (text.Length > 0)
            {
                _host.Paste(text, line => _status(line ?? "Fixed text pasted"));
                return;
            }
        }
        _status(AiValues.StatusLine(stream));
    }

    private string? Send(string command, bool quiet = false)
    {
        try
        {
            return _core.Command(command);
        }
        catch (FlashException e)
        {
            // The core's line says why (no key, a bad value); it is shown, and only its kind is logged.
            if (!quiet)
            {
                _status(e.Message);
            }
            AppLog.Warn($"ai command refused kind={e.Kind}");
            return null;
        }
    }

    // A core call that may wait on the network or a file runs off the caller's thread.
    private async Task<(string? Json, FlashException? Error)> SendOffThread(string command) =>
        await Task.Run(() =>
        {
            try
            {
                return (_core.Command(command), (FlashException?)null);
            }
            catch (FlashException e)
            {
                return ((string?)null, e);
            }
        }).ConfigureAwait(true);
}
