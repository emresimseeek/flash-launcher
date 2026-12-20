using Flash.Core;
using Flash.Kit.NowPlaying;
using Flash.Kit.Support;

namespace Flash.Kit.Dictation;

/// <summary>The system output's state before a recording, to put back exactly.</summary>
/// <param name="Volume">The master volume, or null when it could not be read (then it is never written).</param>
/// <param name="IsMuted">Whether the output was muted.</param>
/// <param name="CanMute">Whether the mute state could be read.</param>
public sealed record AudioSnapshot(float? Volume, bool IsMuted, bool CanMute);

/// <summary>Lowers or mutes system audio while recording and puts it back; the app uses Core Audio, the tests fake it.</summary>
public interface IAudioDucker
{
    /// <summary>Reads the output now.</summary>
    AudioSnapshot Capture();

    /// <summary>Applies <paramref name="mode"/> on top of <paramref name="before"/>.</summary>
    void Apply(DuckMode mode, AudioSnapshot before);

    /// <summary>Puts <paramref name="before"/> back.</summary>
    void Restore(AudioSnapshot before);
}

/// <summary><see cref="IAudioDucker"/> over the default output device the media controls already drive.</summary>
public sealed class MediaOutputDucker(IMediaOutput output) : IAudioDucker
{
    /// <summary>The share of the volume kept while ducked.</summary>
    public const float DuckFactor = 0.2f;

    /// <inheritdoc />
    public AudioSnapshot Capture()
    {
        var read = output.Read();
        return new AudioSnapshot(read.Volume, read.IsMuted, read.CanMute);
    }

    /// <inheritdoc />
    public void Apply(DuckMode mode, AudioSnapshot before)
    {
        switch (mode)
        {
            case DuckMode.Duck when before.Volume is { } volume && !before.IsMuted:
                _ = output.SetVolume(volume * DuckFactor);
                break;
            case DuckMode.Mute when before.CanMute && !before.IsMuted:
                _ = output.SetMuted(true);
                break;
            default:
                break;
        }
    }

    /// <inheritdoc />
    public void Restore(AudioSnapshot before)
    {
        if (before.Volume is { } volume)
        {
            _ = output.SetVolume(volume);
        }
        if (before.CanMute)
        {
            _ = output.SetMuted(before.IsMuted);
        }
    }
}

/// <summary>A speech engine: it records and transcribes, and reports a live level while it listens.</summary>
public interface IDictationEngine
{
    /// <summary>Starts listening; false when the microphone or the engine is unavailable.</summary>
    Task<bool> StartAsync(Action<double> level, CancellationToken ct = default);

    /// <summary>Stops listening and returns the whole transcript (may be empty).</summary>
    Task<string> StopAsync();

    /// <summary>Stops listening and drops what was heard.</summary>
    Task CancelAsync();
}

/// <summary>Where the text goes, and the pill; the app pastes and draws, the tests record.</summary>
public interface IDictationSurface
{
    /// <summary>Inserts text at the cursor of the app in front (per-app paste mode, clipboard given back).</summary>
    void Insert(string text, Action<string?> done);

    /// <summary>Copies text to the clipboard as the user's own item; null on success, else the reason.</summary>
    void Copy(string text, Action<string?> done);

    /// <summary>Shows the pill without taking focus.</summary>
    void ShowPill(string style);

    /// <summary>Updates the pill's level (0 to 1).</summary>
    void PillLevel(double level);

    /// <summary>Hides the pill.</summary>
    void HidePill();
}

/// <summary>Where a dictation ends up.</summary>
public enum DictationTarget
{
    /// <summary>At the cursor of the app in front.</summary>
    Cursor,
    /// <summary>In a new note.</summary>
    Note,
    /// <summary>As a prompt for Flash AI (Dictate to AI).</summary>
    Ai,
}

/// <summary>The recorder's phase.</summary>
public enum DictationPhase
{
    /// <summary>Nothing runs.</summary>
    Idle,
    /// <summary>Listening.</summary>
    Recording,
    /// <summary>Transcribing and inserting.</summary>
    Finishing,
}

/// <summary>
/// System-wide dictation. The target app is read before anything shows, so the text goes where the cursor was;
/// system audio is lowered or muted while listening and always put back exactly, on stop, cancel and failure;
/// the transcript passes the core's vocabulary and per-app styling, then is pasted or saved as a note and kept
/// in the local history. Spoken text is never logged.
/// </summary>
public sealed class DictationController(
    IDictationEngine engine,
    IAudioDucker ducker,
    IDictationSurface surface,
    Func<string, string> dictationCommand,
    Func<string, string, string> saveNote,
    Func<string?> frontAppId,
    Func<DictationSettings> settings,
    Action<string> status,
    Func<long>? clockMs = null,
    bool localRuntimeAvailable = false,
    Action<string>? aiSink = null,
    Func<string?>? engineCheck = null,
    Func<bool>? gameModeActive = null)
{
    /// <summary>The line when a fullscreen game is in front.</summary>
    public const string GameModeText = "Dictation is paused while a game is in front";

    /// <summary>The line when the paste failed and the transcript was left on the clipboard instead.</summary>
    public const string CopiedFallbackText = "Copied dictation to clipboard \u2014 press Ctrl+V to paste";

    /// <summary>The line after a successful paste.</summary>
    public const string InsertedText = "Dictation inserted";

    private readonly Func<long> _clock = clockMs ?? (() => Environment.TickCount64);
    private AudioSnapshot? _audio;
    private string _targetApp = "";
    private DictationTarget _target;
    private long _startedAt;
    private long _sessionId;

    /// <summary>The phase.</summary>
    public DictationPhase Phase { get; private set; }

    /// <summary>The app the text will go to, read before recording started.</summary>
    public string TargetApp => _targetApp;

    /// <summary>The style the core picked for the target app.</summary>
    public string Style { get; private set; } = "raw";

    /// <summary>Raised when the phase changed.</summary>
    public event Action? Changed;

    /// <summary>Starts recording for <paramref name="target"/>; false when it did not start.</summary>
    public async Task<bool> StartAsync(DictationTarget target)
    {
        if (Phase != DictationPhase.Idle)
        {
            return false;
        }
        var now = settings();
        if (!now.Enabled)
        {
            status("Dictation is turned off in Settings");
            return false;
        }
        if (gameModeActive?.Invoke() == true)
        {
            status(GameModeText);
            return false;
        }
        if ((DictationValues.EngineRefusal(now, localRuntimeAvailable) ?? engineCheck?.Invoke()) is { } refusal)
        {
            status(refusal);
            return false;
        }
        _target = target;
        _targetApp = frontAppId() ?? "";
        Style = StyleFor(_targetApp);
        _sessionId++;
        var session = _sessionId;
        Phase = DictationPhase.Recording;
        _startedAt = _clock();
        Changed?.Invoke();
        bool started;
        try
        {
            _audio = ducker.Capture();
            ducker.Apply(now.Duck, _audio);
            surface.ShowPill(Style);
            started = await engine.StartAsync(surface.PillLevel).ConfigureAwait(true);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"dictation start failed type={e.GetType().Name}");
            started = false;
        }
        if (_sessionId != session)
        {
            if (started)
            {
                _ = engine.CancelAsync();
            }
            return false;
        }
        if (!started)
        {
            End();
            status("Dictation could not start: no microphone or speech engine");
            return false;
        }
        status(target switch
        {
            DictationTarget.Note => "Dictating to a note…",
            DictationTarget.Ai => "Dictating to AI…",
            _ => "Dictating…",
        });
        return true;
    }

    /// <summary>Stops recording, formats the transcript and delivers it.</summary>
    public async Task StopAsync()
    {
        if (Phase != DictationPhase.Recording)
        {
            return;
        }
        var session = _sessionId;
        Phase = DictationPhase.Finishing;
        Changed?.Invoke();
        string transcript;
        try
        {
            transcript = await engine.StopAsync().ConfigureAwait(true);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"dictation stop failed type={e.GetType().Name}");
            transcript = "";
        }
        finally
        {
            if (_sessionId == session)
            {
                // The audio comes back before anything is pasted, so the target app is heard as it was.
                RestoreAudio();
                surface.HidePill();
            }
        }
        if (_sessionId != session)
        {
            return;
        }
        var duration = Math.Max(0, _clock() - _startedAt);
        try
        {
            await DeliverAsync(transcript, duration, settings(), session).ConfigureAwait(true);
        }
        finally
        {
            if (_sessionId == session)
            {
                Phase = DictationPhase.Idle;
                Changed?.Invoke();
            }
        }
    }

    /// <summary>Stops recording and drops it.</summary>
    public async Task CancelAsync()
    {
        if (Phase == DictationPhase.Idle)
        {
            return;
        }
        _sessionId++;
        try
        {
            await engine.CancelAsync().ConfigureAwait(true);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"dictation cancel failed type={e.GetType().Name}");
        }
        finally
        {
            End();
            status("Dictation cancelled");
        }
    }

    /// <summary>Puts the audio back if the app quits mid-recording.</summary>
    public void Shutdown()
    {
        if (Phase != DictationPhase.Idle)
        {
            _sessionId++;
            _ = engine.CancelAsync();
            End();
        }
    }

    private async Task DeliverAsync(string transcript, long durationMs, DictationSettings now, long session)
    {
        if (string.IsNullOrWhiteSpace(transcript))
        {
            status("Nothing was heard");
            return;
        }
        var contextTerms = now.AutoContext ? HarvestAppTerms(_targetApp) : [];
        FormattedDictation formatted;
        try
        {
            formatted = DictationJson.Formatted(dictationCommand(DictationJson.Format(transcript, _targetApp, language: now.Language, contextTerms: contextTerms)));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"dictation format failed kind={e.Kind}");
            formatted = new FormattedDictation(transcript.Trim(), "raw");
        }
        if (now.AiCleanup != "off" && !string.IsNullOrWhiteSpace(formatted.Text))
        {
            try
            {
                var localOnly = now.AiCleanup != "flash_ai";
                var cmd = DictationJson.AiCleanupRun(formatted.Text, _targetApp, now.Language, formatted.Style, contextTerms, localOnly);
                var reply = await Task.Run(() => dictationCommand(cmd)).ConfigureAwait(true);
                if (_sessionId != session)
                {
                    return;
                }
                var cleanup = DictationJson.AiCleanup(reply);
                if (cleanup.UsedAi && !string.IsNullOrWhiteSpace(cleanup.Text))
                {
                    formatted = new FormattedDictation(cleanup.Text, cleanup.Style);
                }
            }
            catch (FlashException e)
            {
                if (_sessionId != session)
                {
                    return;
                }
                AppLog.Warn($"dictation cleanup skipped kind={e.Kind}");
            }
        }
        if (_sessionId != session)
        {
            return;
        }
        Style = formatted.Style;
        if (_target == DictationTarget.Ai)
        {
            if (aiSink is null)
            {
                status("Flash AI is not available");
            }
            else
            {
                aiSink(formatted.Text);
                status("Dictation sent to AI");
            }
        }
        else if (_target == DictationTarget.Note)
        {
            try
            {
                _ = saveNote(NoteTitle(formatted.Text), formatted.Text);
                status("Dictation saved to Notes");
            }
            catch (FlashException e)
            {
                AppLog.Warn($"dictation note not saved kind={e.Kind}");
                status("Dictation could not be saved to Notes");
            }
        }
        else
        {
            InsertOrCopy(formatted.Text);
        }
        try
        {
            _ = dictationCommand(DictationJson.HistoryAdd(formatted.Text, _targetApp, formatted.Style, durationMs));
        }
        catch (FlashException e)
        {
            AppLog.Warn($"dictation history not saved kind={e.Kind}");
        }
    }

    // The paste goes to whatever app is in front when it runs: nothing here or in the paste brings an older
    // window back, so a window the user switched to while dictating keeps its focus. A refused or blocked
    // paste must not lose the words, so they are copied for the user to paste by hand.
    private void InsertOrCopy(string text) => surface.Insert(text, line =>
    {
        if (line is null)
        {
            status(InsertedText);
            return;
        }
        surface.Copy(text, copied => status(copied is null ? CopiedFallbackText : line));
    });

    /// <summary>A note's title: its first words, cut at a word boundary.</summary>
    public static string NoteTitle(string text)
    {
        var line = text.Trim().Split('\n', 2)[0].Trim();
        const int Max = 48;
        if (line.Length <= Max)
        {
            return line.Length == 0 ? "Dictation" : line;
        }
        var cut = line.LastIndexOf(' ', Max);
        return (cut > 0 ? line[..cut] : line[..Max]).TrimEnd(',', '.', ';', ':') + "…";
    }

    private static IReadOnlyList<string> HarvestAppTerms(string appId)
    {
        if (string.IsNullOrWhiteSpace(appId))
        {
            return [];
        }
        var stem = Path.GetFileNameWithoutExtension(appId).Trim();
        return stem.Length is >= 3 and <= 40 ? [stem] : [];
    }

    private string StyleFor(string appId)
    {
        try
        {
            return DictationJson.Formatted(dictationCommand(DictationJson.Format("", appId))).Style;
        }
        catch (FlashException)
        {
            return "raw";
        }
    }

    private void End()
    {
        RestoreAudio();
        surface.HidePill();
        Phase = DictationPhase.Idle;
        Changed?.Invoke();
    }

    private void RestoreAudio()
    {
        if (_audio is not { } before)
        {
            return;
        }
        _audio = null;
        try
        {
            ducker.Restore(before);
        }
        catch (Exception e) when (e is not OutOfMemoryException)
        {
            AppLog.Warn($"dictation audio not restored type={e.GetType().Name}");
        }
    }
}
