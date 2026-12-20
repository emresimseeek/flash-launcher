using Flash.App.Dictation;
using Flash.App.Platform;
using Flash.Kit.Actions;
using Flash.Kit.Dictation;
using Flash.Kit.NowPlaying;
using Flash.Kit.Settings;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// System-wide dictation: the Dictate and Dictate to Note commands, the hotkey rules per mode, the pill and the
/// local model folder. The recorder, the pill and the audio ducker exist only once Dictate is first used, so an
/// unused feature costs nothing. Spoken text is never logged.
/// </summary>
public partial class App
{
    private const string DictationPageId = "dictation";

    private DictationController? _dictation;
    private DictationStateMachine? _dictationKeys;
    private SystemSpeechDictationEngine? _speech;
    private DictationHudWindow? _dictationPill;
    private WhisperModelManager? _whisperModels;
    private HttpClient? _modelHttp;

    /// <summary>The local model folder (created lazily; downloads only on the user's press).</summary>
    private WhisperModelManager WhisperModels()
    {
        if (_whisperModels is null)
        {
            _modelHttp = new HttpClient();
            _whisperModels = new WhisperModelManager(WhisperModelManager.DefaultFolder(), _modelHttp);
        }
        return _whisperModels;
    }

    private DictationSettings CurrentDictationSettings() => DictationSettings.Read(ReadSetting);

    private void RunDictationCommand(string name)
    {
        switch (name)
        {
            case "dictate":
                TriggerDictation(DictationTarget.Cursor);
                break;
            case "dictate_to_note":
                TriggerDictation(DictationTarget.Note);
                break;
            default:
                // History and Vocabulary open the Dictation page, where both are edited.
                OpenSettingsWindow(new SettingsTarget(DictationPageId, "", SettingsFocus.Plugin));
                break;
        }
    }

    /// <summary>A <c>[dictation]</c> settings change: the hotkey rules follow the mode at once.</summary>
    private void OnDictationSettingsChanged() => _dictationKeys?.SetMode(CurrentDictationSettings().HotkeyMode);

    // The command path has no key-up, so the rules see a press; in hold mode that acts as a toggle.
    private void TriggerDictation(DictationTarget target)
    {
        if (_core is null)
        {
            ((IActionHost)this).SetActionStatus("Dictation needs the core, which did not start");
            return;
        }
        var settings = CurrentDictationSettings();
        _dictationKeys ??= new DictationStateMachine(settings.HotkeyMode);
        var controller = EnsureDictation();
        if (controller.Phase == DictationPhase.Recording)
        {
            _dictationKeys.Reset();
            _ = controller.StopAsync();
            return;
        }
        switch (_dictationKeys.Command(Environment.TickCount64))
        {
            case DictationTrigger.Start:
                _ = StartDictation(controller, target);
                break;
            case DictationTrigger.Stop:
                _ = controller.StopAsync();
                break;
            default:
                ((IActionHost)this).SetActionStatus("Press Dictate again to start");
                break;
        }
    }

    private async Task StartDictation(DictationController controller, DictationTarget target)
    {
        if (!await controller.StartAsync(target).ConfigureAwait(true))
        {
            _dictationKeys?.Reset();
        }
    }

    private DictationController EnsureDictation()
    {
        if (_dictation is not null)
        {
            return _dictation;
        }
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _speech = new SystemSpeechDictationEngine(queue);
        _speech.PartialTranscriptChanged += text => _dictationPill?.SetPartialTranscript(text);
        var local = new LocalWhisperEngine(
            new Win32WaveInRecorder(queue),
            new SystemProcessRunner(),
            LocalWhisperSetup,
            () => Path.Combine(Path.GetTempPath(), "Flash"));
        var hybrid = new HybridDictationEngine(_speech, local, IsHybridWhisperReady, TriggerTurboAutoDownload);
        IMediaOutput output = Program.Switches.IsTestLaunch ? new SilentOutput() : new Win32MediaOutput();
        ICoreClient client = (ICoreClient?)_coreClient ?? new NoCoreClient();
        _dictation = new DictationController(
            new DictationEngineRouter(_speech, () => local, () => CurrentDictationSettings().Engine, () => hybrid),
            new MediaOutputDucker(output),
            new PillSurface(this),
            client.DictationCommandJson,
            client.NotesSave,
            DictationTargetApp,
            CurrentDictationSettings,
            line => ((IActionHost)this).SetActionStatus(line),
            localRuntimeAvailable: true,
            aiSink: text => _ai?.DictationArrived(text),
            engineCheck: LocalWhisperRefusal,
            gameModeActive: () => IsGameModeActive);
        _dictation.Changed += () =>
        {
            OnShellDictation(_dictation.Phase);
            if (_dictation.Phase == DictationPhase.Finishing)
            {
                _dictationPill?.SetFinishing();
            }
            else if (_dictation.Phase == DictationPhase.Idle)
            {
                _dictationKeys?.Reset();
                // A local run that failed says why (never what was heard).
                if (local.LastError is { } why)
                {
                    ((IActionHost)this).SetActionStatus(why);
                }
            }
        };
        return _dictation;
    }

    // Read before the pill shows: while the launcher is still in front, the text is for the app it was shown over.
    private string? DictationTargetApp()
    {
        if (_runningApps is not { } apps)
        {
            return null;
        }
        var front = apps.FrontmostAppId();
        var own = apps.AppIdOf((uint)Environment.ProcessId);
        if (front is null || string.Equals(front, own, StringComparison.OrdinalIgnoreCase))
        {
            front = _window is { ShownOverProcess: not 0 and var process } ? apps.AppIdOf(process) : null;
        }
        return front;
    }

    private void ApplyDictationAppearance(string? appearance) => _dictationPill?.ApplyAppearance(appearance);

    private void DisposeDictation()
    {
        _dictation?.Shutdown();
        _dictation = null;
        _speech?.Dispose();
        _speech = null;
        _dictationPill?.ForceClose();
        _dictationPill = null;
        _modelHttp?.Dispose();
        _modelHttp = null;
    }

    /// <summary>The pill and the paste, over the app's window and paste service.</summary>
    private sealed class PillSurface(App app) : IDictationSurface
    {
        public void Insert(string text, Action<string?> done) => ((IActionPerformers)app).PasteText(text, done);

        public void Copy(string text, Action<string?> done) => ((IActionPerformers)app).CopyText(text, done);

        public void ShowPill(string style)
        {
            if (app._dictationPill is null)
            {
                app._dictationPill = new DictationHudWindow(app.Appearance());
                app._dictationPill.StopRequested += () => _ = app._dictation?.StopAsync();
                app._dictationPill.CancelRequested += () => _ = app._dictation?.CancelAsync();
                app._dictationPill.TopInset = app.ShellTopInset;
            }
            app._dictationPill.ShowFor(style, app.CurrentDictationSettings().Language);
        }

        public void PillLevel(double level)
        {
            app._dictationPill?.SetLevel(level);
            app.OnShellDictationLevel(level);
        }

        public void HidePill() => app._dictationPill?.HidePill();
    }

    /// <summary>No output device in a test launch: ducking reads nothing and writes nothing.</summary>
    private sealed class SilentOutput : IMediaOutput
    {
        public event Action<MediaOutputLevel?>? Changed
        {
            add { }
            remove { }
        }

        public MediaOutputRead Read() => MediaOutputRead.None;

        public bool SetVolume(float level) => false;

        public bool SetMuted(bool muted) => false;

        public void StartWatching()
        {
        }

        public void StopWatching()
        {
        }
    }
}
