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
/// Flash AI on Windows: the state, Quick AI and its stream, the AI Commands (Quick Fix pastes its answer back over
/// the selection), chats, custom commands, memories, the Quick AI history, local model discovery and the BYOK keys.
/// The core owns every rule and every byte kept; a key passes through one command and is never held here.
/// Prompts, answers and context are the user's and are never logged.
/// </summary>
public sealed class AiController
{
    private readonly IAiCore _core;
    private readonly IAiHost _host;
    private readonly Action<string> _status;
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

    /// <summary>The current or last stream.</summary>
    public AiStream Stream { get; private set; } = AiStream.Idle;

    /// <summary>A screenshot waiting for the next request (<c>@screen</c>).</summary>
    public AiImage? PendingImage { get; private set; }

    /// <summary>The last status line.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Whether a Quick Fix waits for its answer to paste.</summary>
    public bool IsFixing => _pendingFix != 0;

    /// <summary>Raised when anything but the stream changed: settings, keys, models, counts.</summary>
    public event Action? Changed;

    /// <summary>Raised when the stream changed (a new answer, more text, the end).</summary>
    public event Action? StreamChanged;

    /// <summary>Raised with a dictation meant for the AI; with no listener it is asked as a Quick AI prompt.</summary>
    public event Action<string>? Dictated;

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
        SetStream(state.Stream);
        if (changed)
        {
            Changed?.Invoke();
        }
        return changed;
    }

    /// <summary>
    /// The core's AiChanged event. While an answer streams it comes many times a second, so only the stream is
    /// read then; the whole state is read once it ends and for every other change. True when more than the
    /// stream changed.
    /// </summary>
    public bool OnCoreChanged()
    {
        if (!Stream.IsActive)
        {
            return Refresh();
        }
        if (Send(AiJson.Op("stream_snapshot"), quiet: true) is not { } json)
        {
            return false;
        }
        var stream = AiJson.Stream(json);
        SetStream(stream);
        return stream.IsFinished && Refresh();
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
        var request = WithPendingImage(ask);
        if (Send(AiJson.Ask(request)) is not { } json)
        {
            return null;
        }
        PendingImage = null;
        var stream = AiJson.Stream(json);
        SetStream(stream);
        return stream;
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

    /// <summary>Stops the current answer.</summary>
    public void Cancel()
    {
        _pendingFix = 0;
        if (Send(AiJson.Op("cancel")) is { } json)
        {
            SetStream(AiJson.Stream(json));
        }
    }

    /// <summary>Approves or denies a pending MCP tool call waiting on <see cref="AiStream.IsAwaitingToolApproval"/>.</summary>
    public bool ApproveToolCall(ulong streamId, string callId, bool allow)
    {
        if (streamId == 0 || string.IsNullOrWhiteSpace(callId))
        {
            return false;
        }
        if (Send(AiJson.ToolApprove(streamId, callId.Trim(), allow)) is null)
        {
            return false;
        }
        if (Send(AiJson.Op("stream_snapshot"), quiet: true) is { } snap)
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

    // Chats.

    /// <summary>The chats, pinned first then newest, optionally with the archived ones and matching a search.</summary>
    public IReadOnlyList<AiChat> Chats(bool includeArchived = false, string query = "") =>
        Send(AiJson.ChatList(includeArchived, query)) is { } json ? AiJson.Chats(json) : [];

    /// <summary>A chat with its messages, or null.</summary>
    public AiChatDetail? Chat(string id) => Send(AiJson.WithId("chat_get", id)) is { } json ? AiJson.ChatDetail(json) : null;

    /// <summary>Starts an empty chat.</summary>
    public AiChat? CreateChat(string title = "", string provider = "", string model = "") =>
        Send(AiJson.ChatCreate(title, provider, model)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Sends a turn; an empty <paramref name="chatId"/> starts a new chat. Null when refused.</summary>
    public AiStream? SendChat(string chatId, AiAsk ask)
    {
        ArgumentNullException.ThrowIfNull(ask);
        if (!Current.Enabled)
        {
            _status("Flash AI is off. Turn it on in Settings › AI.");
            return null;
        }
        if (ask.Prompt.Trim().Length == 0)
        {
            return null;
        }
        if (Send(AiJson.ChatSend(chatId, WithPendingImage(ask))) is not { } json)
        {
            return null;
        }
        PendingImage = null;
        var stream = AiJson.Stream(json);
        SetStream(stream);
        return stream;
    }

    /// <summary>Renames a chat.</summary>
    public AiChat? RenameChat(string id, string title) =>
        title.Trim().Length == 0 ? null : Send(AiJson.ChatRename(id, title)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Pins or unpins a chat.</summary>
    public AiChat? PinChat(string id, bool pinned) => Send(AiJson.ChatPin(id, pinned)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Archives or restores a chat.</summary>
    public AiChat? ArchiveChat(string id, bool archived) => Send(AiJson.ChatArchive(id, archived)) is { } json ? AiJson.Chat(json) : null;

    /// <summary>Deletes a chat and its messages.</summary>
    public bool DeleteChat(string id) => Send(AiJson.WithId("chat_delete", id)) is not null;

    // AI Commands.

    /// <summary>The built-in commands, then the user's own.</summary>
    public IReadOnlyList<AiCommand> Commands() => Send(AiJson.Op("command_list")) is { } json ? AiJson.Commands(json) : [];

    /// <summary>Saves a command (new when its id is empty); null when refused.</summary>
    public AiCommand? SaveCommand(AiCommand command)
    {
        ArgumentNullException.ThrowIfNull(command);
        if (command.Title.Trim().Length == 0 || command.Prompt.Trim().Length == 0)
        {
            _status("A command needs a title and a prompt");
            return null;
        }
        return Send(AiJson.CommandSave(command)) is { } json ? AiJson.SavedCommand(json) : null;
    }

    /// <summary>Deletes one of the user's commands; a built-in one is refused.</summary>
    public bool DeleteCommand(string id) => Send(AiJson.WithId("command_delete", id)) is not null;

    /// <summary>The user's commands as a JSON document, or null.</summary>
    public string? ExportCommands() => Send(AiJson.Op("command_export"));

    /// <summary>Imports an exported document; the number taken, or null when it was refused.</summary>
    public int? ImportCommands(string json) => Send(AiJson.CommandImport(json)) is { } answer ? AiJson.Imported(answer) : null;

    // Memories and history.

    /// <summary>The saved memories, newest first.</summary>
    public IReadOnlyList<AiMemory> Memories() => Send(AiJson.Op("memory_list")) is { } json ? AiJson.Memories(json) : [];

    /// <summary>Saves a memory.</summary>
    public AiMemory? AddMemory(string content) =>
        content.Trim().Length == 0 ? null : Send(AiJson.MemoryAdd(content)) is { } json ? AiJson.Memory(json) : null;

    /// <summary>Deletes a memory.</summary>
    public bool DeleteMemory(string id) => Send(AiJson.WithId("memory_delete", id)) is not null;

    /// <summary>Deletes every memory.</summary>
    public bool ClearMemories() => Send(AiJson.Op("memory_clear")) is not null;

    /// <summary>The Quick AI history, newest first.</summary>
    public IReadOnlyList<AiQuickHistoryItem> QuickHistory() => Send(AiJson.Op("quick_history_list")) is { } json ? AiJson.History(json) : [];

    /// <summary>Deletes the Quick AI history.</summary>
    public bool ClearQuickHistory() => Send(AiJson.Op("quick_history_clear")) is not null;

    // Models and keys.

    /// <summary>
    /// Asks the local servers (one provider, or all when empty) for their models. The core probes them in the
    /// call, so it runs off the caller's thread; the state is read again on it afterwards.
    /// </summary>
    public async Task<AiDiscovery?> DiscoverLocalModelsAsync(string provider = "")
    {
        var command = AiJson.Discover(provider);
        var (json, error) = await Task.Run(() =>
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
        if (error is not null || json is null)
        {
            _status(error?.Message ?? "Local models could not be read");
            AppLog.Warn($"ai discovery refused kind={error?.Kind}");
            return null;
        }
        var found = AiJson.Discovery(json);
        _ = Refresh();
        _status(found.Reachable.Count == 0
            ? "No local model server answered"
            : $"Found {found.LocalCount} local model{(found.LocalCount == 1 ? "" : "s")}");
        return found;
    }

    /// <summary>Saves a provider's API key in Windows Credential Manager through the core; the key is not kept.</summary>
    public bool SetApiKey(string provider, string key)
    {
        if (string.IsNullOrWhiteSpace(key))
        {
            _status("Paste a key first");
            return false;
        }
        var saved = Send(AiJson.SetApiKey(provider, key)) is { } json && AiJson.HasKey(json);
        if (saved)
        {
            _ = Refresh();
            _status("Key saved in Credential Manager");
        }
        return saved;
    }

    /// <summary>Deletes a provider's API key.</summary>
    public bool DeleteApiKey(string provider)
    {
        if (Send(AiJson.DeleteApiKey(provider)) is null)
        {
            return false;
        }
        _ = Refresh();
        _status("Key deleted");
        return true;
    }

    private AiAsk WithPendingImage(AiAsk ask) => ask.Image is null && PendingImage is { } image ? ask with { Image = image } : ask;

    private void SetStream(AiStream stream)
    {
        var same = stream.StreamId == Stream.StreamId
            && stream.Status == Stream.Status
            && stream.Text.Length == Stream.Text.Length
            && stream.Error == Stream.Error
            && stream.PendingToolCalls.Count == Stream.PendingToolCalls.Count
            && stream.ToolEvents.Count == Stream.ToolEvents.Count
            && SamePendingIds(stream.PendingToolCalls, Stream.PendingToolCalls);
        Stream = stream;
        if (_pendingFix != 0 && stream.StreamId == _pendingFix && stream.IsFinished)
        {
            FinishFix(stream);
        }
        if (!same)
        {
            StreamChanged?.Invoke();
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
        var text = stream.Text.Trim();
        if (stream.Status == AiValues.StatusDone && text.Length > 0)
        {
            _host.Paste(text, line => _status(line ?? "Fixed text pasted"));
            return;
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
}
