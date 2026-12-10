using System.Globalization;
using System.Text;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Lifecycle state of the Local Voice Note and On-Device Dictation HUD.</summary>
public enum VoiceNoteState
{
    /// <summary>Idle (0 active microphone sessions, 0 timers, 0 CPU).</summary>
    Idle,

    /// <summary>Actively listening via on-device continuous speech recognition.</summary>
    Listening,

    /// <summary>Windows Speech or Microphone privacy permission is disabled.</summary>
    PermissionRequired,

    /// <summary>No speech recognizer or microphone is available on this device.</summary>
    Unavailable,

    /// <summary>Speech recognition encountered a transient error.</summary>
    Error,
}

/// <summary>Result of attempting to start continuous on-device dictation.</summary>
public enum VoiceNoteStartResult
{
    /// <summary>Speech recognition started cleanly.</summary>
    Started,

    /// <summary>Speech privacy policy or microphone permission was denied.</summary>
    PermissionDenied,

    /// <summary>Speech recognition engine or microphone is unavailable.</summary>
    Unavailable,

    /// <summary>Unexpected error while starting recognition.</summary>
    Error,
}

/// <summary>Actions exposed in the launcher Actions panel for Voice Note.</summary>
public enum VoiceNoteActionKind
{
    /// <summary>Toggle the Local Voice Note HUD window.</summary>
    ToggleHud,

    /// <summary>Open the HUD and start or stop dictation.</summary>
    ToggleDictation,
}

/// <summary>Sizing and history retention constants for the Local Voice Note HUD.</summary>
public static class VoiceNoteMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 480;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 540;

    /// <summary>Maximum number of locally saved voice notes retained.</summary>
    public const int MaxSavedNotes = 50;
}

/// <summary>Platform on-device speech recognition, clipboard, and Markdown export driver.</summary>
public interface IVoiceNoteDriver
{
    /// <summary>Starts continuous Windows Speech Recognition dictation, reporting live hypotheses, finalized phrases, and session completion.</summary>
    Task<VoiceNoteStartResult> StartListeningAsync(
        Action<string> onHypothesis,
        Action<string> onFinalized,
        Action<bool>? onCompleted = null,
        CancellationToken ct = default);

    /// <summary>Immediately stops and disposes the speech recognizer so the microphone is released right away.</summary>
    Task StopListeningAsync();

    /// <summary>Copies plain text to the system clipboard.</summary>
    bool CopyTextToClipboard(string text);

    /// <summary>Writes Markdown content to <paramref name="outputPath"/> without overwriting existing files.</summary>
    Task<bool> WriteMarkdownFileAsync(string outputPath, string markdown, CancellationToken ct = default);

    /// <summary>Opens Windows Speech Privacy settings (<c>ms-settings:privacy-speech</c>).</summary>
    bool OpenPrivacySettings();
}

/// <summary>Host callback for rendering updates to the Local Voice Note HUD window.</summary>
public interface IVoiceNoteHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for Local Voice Note.</summary>
public static class VoiceNoteAction
{
    /// <summary>Icon key for toggling the Local Voice Note HUD.</summary>
    public const string ToggleIcon = "voice-note-toggle";

    /// <summary>Icon key for toggling dictation on or off.</summary>
    public const string DictateIcon = "voice-note-dictate";

    /// <summary>Global shortcut to toggle the Local Voice Note HUD (Ctrl+Alt+Shift+V, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('V', Primary: true, Shift: true, Alt: true);

    /// <summary>Creates the Actions-panel entries for Local Voice Note.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Voice Note (Windows Speech Recognition)",
            Footer: "Voice Note",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Voice Note: Start / Stop Dictation",
            Footer: "Dictate",
            NamesFrontApp: false,
            Icon: DictateIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="VoiceNoteActionKind"/>.</summary>
    public static VoiceNoteActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => VoiceNoteActionKind.ToggleHud,
        DictateIcon => VoiceNoteActionKind.ToggleDictation,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Local Voice Note and Offline On-Device Dictation HUD.
/// Manages live hypothesis + committed text, up to 50 locally saved notes, collision-free Markdown export,
/// guaranteed immediate microphone teardown on stop/hide/shutdown, and strictly privacy-safe count-only logging.
/// </summary>
public sealed class VoiceNoteModel
{
    private readonly IVoiceNoteStore _store;
    private readonly List<VoiceNoteEntry> _notes;

    /// <summary>Creates a new model backed by <paramref name="store"/>.</summary>
    public VoiceNoteModel(IVoiceNoteStore store)
    {
        _store = store;
        _notes = _store.Load().Take(VoiceNoteMetrics.MaxSavedNotes).ToList();
    }

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Current dictation lifecycle state.</summary>
    public VoiceNoteState State { get; private set; } = VoiceNoteState.Idle;

    /// <summary>Confirmed dictated text accumulated during the current session.</summary>
    public string CommittedText { get; private set; } = string.Empty;

    /// <summary>Live unconfirmed hypothesis text from the speech recognizer.</summary>
    public string PartialText { get; private set; } = string.Empty;

    /// <summary>Combined draft text (<see cref="CommittedText"/> + <see cref="PartialText"/>).</summary>
    public string CombinedDraftText
    {
        get
        {
            if (string.IsNullOrWhiteSpace(CommittedText))
            {
                return PartialText.Trim();
            }
            if (string.IsNullOrWhiteSpace(PartialText))
            {
                return CommittedText.Trim();
            }
            return string.Concat(CommittedText.Trim(), " ", PartialText.Trim());
        }
    }

    /// <summary>Locally persisted voice notes (newest first, capped at 50).</summary>
    public IReadOnlyList<VoiceNoteEntry> Notes => _notes;

    /// <summary>Non-PII status banner message for HUD display.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Builds a collision-free Markdown export path (<c>flash-voice-note-YYYYMMDD-HHmmss.md</c>).</summary>
    public static string BuildNonOverwritingMarkdownPath(
        string directory,
        DateTimeOffset now,
        Func<string, bool>? fileExists = null)
    {
        var exists = fileExists ?? File.Exists;
        var stem = string.Format(CultureInfo.InvariantCulture, "flash-voice-note-{0:yyyyMMdd-HHmmss}", now);
        var candidate = Path.Combine(directory, stem + ".md");
        if (!exists(candidate))
        {
            return candidate;
        }

        for (var n = 2; n <= 10_000; n++)
        {
            candidate = Path.Combine(
                directory,
                string.Format(CultureInfo.InvariantCulture, "{0}-{1}.md", stem, n));
            if (!exists(candidate))
            {
                return candidate;
            }
        }

        return Path.Combine(directory, string.Concat(stem, "-", Guid.NewGuid().ToString("N")[..8], ".md"));
    }

    /// <summary>Marks the HUD visible.</summary>
    public void Show(IVoiceNoteHost? host = null)
    {
        IsVisible = true;
        LastAction = "show";
        host?.RenderHud();
    }

    /// <summary>Hides the HUD and immediately stops any active dictation session.</summary>
    public async Task HideAsync(IVoiceNoteDriver driver, IVoiceNoteHost? host = null)
    {
        IsVisible = false;
        await StopListeningAsync(driver, host).ConfigureAwait(false);
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Starts continuous on-device dictation via <paramref name="driver"/>.</summary>
    public async Task<bool> StartListeningAsync(
        IVoiceNoteDriver driver,
        IVoiceNoteHost? host = null,
        CancellationToken ct = default)
    {
        if (State == VoiceNoteState.Listening)
        {
            return true;
        }

        StatusMessage = null;
        try
        {
            var result = await driver.StartListeningAsync(
                onHypothesis: text => OnHypothesis(text, host),
                onFinalized: text => OnFinalized(text, host),
                onCompleted: hadError => OnSessionCompleted(hadError, host),
                ct: ct).ConfigureAwait(false);

            if (!IsVisible || ct.IsCancellationRequested)
            {
                await driver.StopListeningAsync().ConfigureAwait(false);
                State = VoiceNoteState.Idle;
                return false;
            }

            switch (result)
            {
                case VoiceNoteStartResult.Started:
                    State = VoiceNoteState.Listening;
                    LastAction = "listening";
                    return true;
                case VoiceNoteStartResult.PermissionDenied:
                    State = VoiceNoteState.PermissionRequired;
                    StatusMessage = "Enable Online Speech Recognition and Microphone privacy in Windows Settings";
                    LastAction = "permission_denied";
                    return false;
                case VoiceNoteStartResult.Unavailable:
                    State = VoiceNoteState.Unavailable;
                    StatusMessage = "Speech recognition is unavailable on this device";
                    LastAction = "unavailable";
                    return false;
                default:
                    State = VoiceNoteState.Error;
                    StatusMessage = "Unable to start speech recognition";
                    LastAction = "error";
                    return false;
            }
        }
        catch (OperationCanceledException)
        {
            await driver.StopListeningAsync().ConfigureAwait(false);
            State = VoiceNoteState.Idle;
            LastAction = "cancelled";
            return false;
        }
        catch
        {
            await driver.StopListeningAsync().ConfigureAwait(false);
            State = VoiceNoteState.Error;
            StatusMessage = "Unable to start speech recognition";
            LastAction = "error";
            return false;
        }
        finally
        {
            host?.RenderHud();
        }
    }

    /// <summary>Immediately stops dictation, flushes any partial hypothesis into committed text, and releases the mic.</summary>
    public async Task StopListeningAsync(IVoiceNoteDriver driver, IVoiceNoteHost? host = null)
    {
        if (!string.IsNullOrWhiteSpace(PartialText))
        {
            CommittedText = CombinedDraftText;
            PartialText = string.Empty;
        }
        State = VoiceNoteState.Idle;
        LastAction = "stop";
        try
        {
            await driver.StopListeningAsync().ConfigureAwait(false);
        }
        catch
        {
            // Ignore stop races.
        }
        host?.RenderHud();
    }

    /// <summary>Receives a live unconfirmed hypothesis string from the speech recognizer.</summary>
    public void OnHypothesis(string? text, IVoiceNoteHost? host = null)
    {
        if (State != VoiceNoteState.Listening)
        {
            return;
        }
        PartialText = text?.Trim() ?? string.Empty;
        host?.RenderHud();
    }

    /// <summary>Appends a finalized phrase from the speech recognizer and clears <see cref="PartialText"/>.</summary>
    public void OnFinalized(string? text, IVoiceNoteHost? host = null)
    {
        var trimmed = text?.Trim() ?? string.Empty;
        PartialText = string.Empty;
        if (!string.IsNullOrEmpty(trimmed))
        {
            CommittedText = string.IsNullOrWhiteSpace(CommittedText)
                ? trimmed
                : string.Concat(CommittedText.Trim(), " ", trimmed);
            LastAction = "finalized";
        }
        host?.RenderHud();
    }

    /// <summary>Handles unexpected completion of the continuous recognition session (timeout or engine error).</summary>
    public void OnSessionCompleted(bool hadError, IVoiceNoteHost? host = null)
    {
        if (State != VoiceNoteState.Listening)
        {
            return;
        }
        if (!string.IsNullOrWhiteSpace(PartialText))
        {
            CommittedText = CombinedDraftText;
            PartialText = string.Empty;
        }
        State = hadError ? VoiceNoteState.Error : VoiceNoteState.Idle;
        StatusMessage = hadError ? "Dictation session ended unexpectedly" : null;
        LastAction = hadError ? "session_error" : "session_completed";
        host?.RenderHud();
    }

    /// <summary>Saves the current draft into local persistent history (capped at 50 notes) and clears the draft.</summary>
    public VoiceNoteEntry? SaveCurrentNote(DateTimeOffset nowUtc, IVoiceNoteHost? host = null)
    {
        var text = CombinedDraftText;
        if (string.IsNullOrWhiteSpace(text))
        {
            StatusMessage = "Nothing to save yet";
            host?.RenderHud();
            return null;
        }

        var entry = new VoiceNoteEntry(Guid.NewGuid().ToString("N")[..12], nowUtc.ToUniversalTime(), text);
        _notes.Insert(0, entry);
        while (_notes.Count > VoiceNoteMetrics.MaxSavedNotes)
        {
            _notes.RemoveAt(_notes.Count - 1);
        }
        _store.Save(_notes);
        CommittedText = string.Empty;
        PartialText = string.Empty;
        StatusMessage = "Voice note saved locally";
        LastAction = "save_note";
        host?.RenderHud();
        return entry;
    }

    /// <summary>Deletes a single saved note by <paramref name="id"/>.</summary>
    public bool DeleteNote(string id, IVoiceNoteHost? host = null)
    {
        var idx = _notes.FindIndex(n => string.Equals(n.Id, id, StringComparison.Ordinal));
        if (idx < 0)
        {
            return false;
        }
        _notes.RemoveAt(idx);
        _store.Save(_notes);
        LastAction = "delete_note";
        host?.RenderHud();
        return true;
    }

    /// <summary>Clears all saved voice notes.</summary>
    public void ClearNotes(IVoiceNoteHost? host = null)
    {
        _notes.Clear();
        _store.Save(_notes);
        LastAction = "clear_notes";
        host?.RenderHud();
    }

    /// <summary>Copies the active draft text to the clipboard.</summary>
    public bool CopyDraft(IVoiceNoteDriver driver, IVoiceNoteHost? host = null)
    {
        var text = CombinedDraftText;
        if (string.IsNullOrWhiteSpace(text))
        {
            return false;
        }
        var ok = driver.CopyTextToClipboard(text);
        StatusMessage = ok ? "Copied transcript to clipboard" : "Clipboard copy failed";
        LastAction = "copy_draft";
        host?.RenderHud();
        return ok;
    }

    /// <summary>Copies a saved note's text to the clipboard.</summary>
    public bool CopyNote(string id, IVoiceNoteDriver driver, IVoiceNoteHost? host = null)
    {
        var entry = _notes.FirstOrDefault(n => string.Equals(n.Id, id, StringComparison.Ordinal));
        if (entry is null)
        {
            return false;
        }
        var ok = driver.CopyTextToClipboard(entry.Text);
        StatusMessage = ok ? "Copied note to clipboard" : "Clipboard copy failed";
        LastAction = "copy_note";
        host?.RenderHud();
        return ok;
    }

    /// <summary>Exports the current draft (or all saved notes if draft is empty) to a non-overwriting Markdown file.</summary>
    public async Task<string?> ExportMarkdownAsync(
        string directory,
        IVoiceNoteDriver driver,
        DateTimeOffset now,
        IVoiceNoteHost? host = null,
        Func<string, bool>? fileExists = null,
        CancellationToken ct = default)
    {
        var draft = CombinedDraftText;
        if (string.IsNullOrWhiteSpace(draft) && _notes.Count == 0)
        {
            StatusMessage = "No transcript or saved notes to export";
            host?.RenderHud();
            return null;
        }

        var sb = new StringBuilder();
        sb.AppendLine("# Voice Notes");
        sb.AppendLine();
        if (!string.IsNullOrWhiteSpace(draft))
        {
            sb.AppendLine("## Current Draft");
            sb.AppendLine();
            sb.AppendLine(draft);
            sb.AppendLine();
        }
        for (var i = 0; i < _notes.Count; i++)
        {
            var n = _notes[i];
            sb.AppendFormat(CultureInfo.InvariantCulture, "## {0:yyyy-MM-dd HH:mm} UTC", n.CreatedAtUtc);
            sb.AppendLine();
            sb.AppendLine();
            sb.AppendLine(n.Text);
            sb.AppendLine();
        }

        var path = BuildNonOverwritingMarkdownPath(directory, now, fileExists);
        var ok = await driver.WriteMarkdownFileAsync(path, sb.ToString(), ct).ConfigureAwait(false);
        StatusMessage = ok ? "Exported Markdown voice note" : "Markdown export failed";
        LastAction = ok ? "export_md" : "export_failed";
        host?.RenderHud();
        return ok ? path : null;
    }

    /// <summary>Shuts down the voice note HUD cleanly, guaranteeing immediate microphone release.</summary>
    public async Task ShutdownAsync(IVoiceNoteDriver driver)
    {
        IsVisible = false;
        PartialText = string.Empty;
        State = VoiceNoteState.Idle;
        LastAction = "shutdown";
        try
        {
            await driver.StopListeningAsync().ConfigureAwait(false);
        }
        catch
        {
            // Ignore shutdown races.
        }
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts/state only; zero speech text or paths).</summary>
    public string FormatSummary() => State switch
    {
        VoiceNoteState.Listening => "Voice Note: Listening",
        VoiceNoteState.PermissionRequired => "Voice Note: Permission Required",
        VoiceNoteState.Unavailable => "Voice Note: Unavailable",
        VoiceNoteState.Error => "Voice Note: Error",
        _ => string.Format(CultureInfo.InvariantCulture, "Voice Note: {0} saved", _notes.Count),
    };

    /// <summary>Formats a strictly privacy-safe log line (counts/enums only; never speech text, notes, paths, or mic names).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "voice_note state={0} notes={1} chars={2} action={3}",
        State,
        _notes.Count,
        CombinedDraftText.Length,
        LastAction);
}
