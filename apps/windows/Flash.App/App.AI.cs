using System.Runtime.InteropServices;
using Flash.App.AI;
using Flash.App.Platform;
using Flash.App.QuickCapture;
using Flash.Kit.Actions;
using Flash.Kit.AI;
using Flash.Kit.Dictation;
using Flash.Kit.Paste;
using Flash.Kit.QuickCapture;
using Flash.Kit.Settings;
using Flash.Kit.Support;
using Windows.Graphics.Imaging;
using Windows.Storage.Streams;
using Windows.Win32;

namespace Flash.App;

/// <summary>
/// Flash AI: the controller over the core, its change events, the ten AI commands, Quick AI (also from Tab on a
/// typed root query when opted in), AI Chat, Quick Fix over the selection, Dictate to AI and the <c>@screen</c>
/// capture. The windows exist only once first opened. Prompts, answers and keys are never logged.
/// </summary>
public partial class App
{
    private const string AiPageId = "ai";

    // How long a hidden window takes to leave the screen before the capture, as DWM composes it away.
    private static readonly TimeSpan _captureSettle = TimeSpan.FromMilliseconds(120);

    private AiController? _ai;
    private QuickAiWindow? _quickAi;
    private AiChatWindow? _aiChat;
    private AiSelectionPaletteWindow? _selectionPalette;
    private IReadOnlyList<string> _recentLanguages = AiSelectionPalette.DefaultLanguages;
    private bool _dictationForChat;

    private void StartAi()
    {
        if (_core is null)
        {
            return;
        }
        _ai = new AiController(new CoreAi(new CoreClient(_core)), new AiDesktop(this), line => ((IActionHost)this).SetActionStatus(line));
        _ai.Dictated += OnAiDictated;
        _ = _ai.Refresh();
    }

    /// <summary>An AiChanged event from the core (a streamed delta, a chat, a key, a model search).</summary>
    private void OnAiChangedEvent()
    {
        // Only a change beyond the stream reloads the settings page, so a streaming answer never redraws it.
        if (_ai?.OnCoreChanged() == true)
        {
            _settings?.OnSettingsChanged(AiPageId);
        }
    }

    /// <summary>An <c>[ai]</c> settings change.</summary>
    private void OnAiSettingsChanged() => _ = _ai?.Refresh();

    /// <summary>Whether Tab on a typed root query opens Quick AI (<c>ai.quick_ai_tab</c>, with AI on).</summary>
    private bool QuickAiTabEnabled() => _ai?.Current is { Enabled: true, QuickAiTab: true };

    /// <summary>Tab on a typed root query, opted in: the launcher hides and Quick AI asks what was typed.</summary>
    private void OpenQuickAiFromLauncher(string text)
    {
        ((IActionHost)this).HideForAction();
        if (QuickAiWindow() is { } window)
        {
            window.Ask(text);
        }
    }

    private void RunAiCommand(string name)
    {
        CaptureFrontForAi();
        if (_ai is null)
        {
            ((IActionHost)this).SetActionStatus("Flash AI needs the core, which did not start");
            return;
        }
        if (!_ai.Current.Enabled && name != "ai_models")
        {
            ((IActionHost)this).SetActionStatus("Flash AI is off. Turn it on in Settings › AI.");
            return;
        }
        switch (name)
        {
            case "ai_quick":
                QuickAiWindow()?.ShowWith(null);
                break;
            case "ai_chat":
                ShowAiChat(null);
                break;
            case "ai_commands":
                QuickAiWindow()?.ShowCommands();
                break;
            case "ai_models":
                OpenSettingsWindow(new SettingsTarget(AiPageId, "", SettingsFocus.Plugin));
                break;
            case "ai_dictate":
                _dictationForChat = false;
                QuickAiWindow()?.ShowWith("");
                TriggerDictation(DictationTarget.Ai);
                break;
            case "ai_quick_fix":
                _ai.QuickFix();
                break;
            case "ai_selection_palette" or "ai_translate":
                // Translate needs a language, which the palette asks for with the recent ones.
                ShowSelectionPalette();
                break;
            default:
                // Improve Writing, Summarize, Explain and Find Bugs read the selection first, then show the answer.
                if (AiValues.BuiltinCommandFor(name) is { } commandId)
                {
                    _ai.RunCommand(commandId, stream =>
                    {
                        if (stream is not null)
                        {
                            QuickAiWindow()?.ShowStream(stream.StreamId);
                        }
                    });
                }
                break;
        }
    }

    private QuickAiWindow? QuickAiWindow()
    {
        if (_quitting || _ai is null)
        {
            return null;
        }
        if (_quickAi is null)
        {
            _quickAi = new QuickAiWindow(_ai, Appearance());
            _quickAi.ContinueInChat += chatId => ShowAiChat(chatId);
            _quickAi.CaptureRequested += then => _ = CaptureForAi(then);
        }
        return _quickAi;
    }

    private void ShowAiChat(string? chatId)
    {
        if (_quitting || _ai is null)
        {
            return;
        }
        if (_aiChat is null)
        {
            _aiChat = new AiChatWindow(_ai, Appearance());
            _aiChat.DictateRequested += () =>
            {
                _dictationForChat = true;
                TriggerDictation(DictationTarget.Ai);
            };
            _aiChat.CaptureRequested += then => _ = CaptureForAi(then);
            _aiChat.McpServers = () => _mcp?.ListServers().Where(s => s.Enabled).Select(s => s.Name).ToList() ?? [];
        }
        _aiChat.ShowChat(chatId);
    }

    // A dictation for the AI goes to the window that asked for it.
    private void OnAiDictated(string text)
    {
        if (_dictationForChat && _aiChat is not null)
        {
            _aiChat.SendDictation(text);
        }
        else
        {
            QuickAiWindow()?.Ask(text);
        }
        _dictationForChat = false;
    }

    // The AI windows step aside so the capture shows what is behind them, then come back.
    private async Task CaptureForAi(Action? then)
    {
        if (_ai is null)
        {
            return;
        }
        var quick = _quickAi is { IsShown: true };
        var chat = _aiChat is { IsShown: true };
        _quickAi?.HideForCapture();
        _aiChat?.HideForCapture();
        try
        {
            await Task.Delay(_captureSettle).ConfigureAwait(true);
            _ = PInvoke.DwmFlush();
            var tcs = new TaskCompletionSource();
            _ai.CaptureScreen(_ => tcs.TrySetResult());
            await tcs.Task.ConfigureAwait(true);
        }
        finally
        {
            if (quick)
            {
                _quickAi?.ShowAfterCapture();
            }
            if (chat)
            {
                _aiChat?.ShowAfterCapture();
            }
        }
        then?.Invoke();
    }

    /// <summary>The Selection AI palette over the text selected in the app in front, which keeps its selection for
    /// Replace and Insert Below.</summary>
    private void ShowSelectionPalette()
    {
        if (_ai is not { } ai || _quitting)
        {
            return;
        }
        var front = _runningApps?.FrontmostProcess() is { } pid && pid != 0 && pid != (uint)Environment.ProcessId
            ? FrontAppNameOf(pid) ?? ""
            : "";
        ReadSelectionForAi(selection =>
        {
            if (string.IsNullOrWhiteSpace(selection))
            {
                ((IActionHost)this).SetActionStatus("Select some text first");
                return;
            }
            ShowPaletteFor(ai, selection, front);
        });
    }

    private void ShowPaletteFor(AiController ai, string selection, string front)
    {
        if (_selectionPalette is null)
        {
            _selectionPalette = new AiSelectionPaletteWindow(ai, Appearance());
            _selectionPalette.ReplaceRequested += text => ((IActionPerformers)this).PasteText(text,
                line => ((IActionHost)this).SetActionStatus(line ?? "Replaced"));
            _selectionPalette.ChatRequested += chatId => ShowAiChat(chatId);
        }
        _recentLanguages = _selectionPalette.RecentLanguages;
        _selectionPalette.ShowFor(selection, front, _recentLanguages);
    }

    // Captured as a Flash surface comes up, while the app the user came from is still in front: @window names
    // it. Flash's own windows are never captured; the title stays on this PC and is never logged.
    private unsafe void CaptureFrontForAi()
    {
        if (_ai is null)
        {
            return;
        }
        var window = PInvoke.GetForegroundWindow();
        if (window.IsNull)
        {
            return;
        }
        uint process;
        _ = PInvoke.GetWindowThreadProcessId(window, &process);
        if (process == 0 || process == (uint)Environment.ProcessId)
        {
            return;
        }
        Span<char> buffer = stackalloc char[256];
        var length = PInvoke.GetWindowText(window, buffer);
        _ai.FrontWindow = (FrontAppNameOf(process) ?? "", length > 0 ? new string(buffer[..length]) : "");
    }

    // The launcher command of a custom preset ("ai_command:<id>", from its row or its hotkey).
    private const string CustomAiCommandPrefix = "ai_command:";

    // A custom preset runs over the selection where its output mode says: the Selection AI palette (Replace), a new
    // chat (Chat), or Quick AI (Inline).
    private void RunCustomAiCommand(string commandId)
    {
        if (_ai is not { } ai || !ai.Current.Enabled)
        {
            ((IActionHost)this).SetActionStatus("Flash AI is off. Turn it on in Settings › AI.");
            return;
        }
        CaptureFrontForAi();
        var front = ai.FrontWindow.App;
        ReadSelectionForAi(selection =>
        {
            if (ai.Commands().FirstOrDefault(c => c.Id == commandId) is not { } command)
            {
                ((IActionHost)this).SetActionStatus("That AI Command is gone");
                return;
            }
            var input = selection ?? "";
            switch (AiValues.OutputMode(command.OutputMode))
            {
                case AiValues.OutputReplace when input.Trim().Length > 0:
                    ShowPaletteFor(ai, input, front);
                    _ = _selectionPalette?.RunPreset(command);
                    break;
                case AiValues.OutputChat:
                    ShowAiChat("");
                    _aiChat?.StartWith(command.Prompt.Replace("{selection}", input, StringComparison.Ordinal));
                    break;
                default:
                    if (ai.Ask(new AiAsk { CommandId = command.Id, Selection = input }) is { } stream)
                    {
                        QuickAiWindow()?.ShowStream(stream.StreamId);
                    }
                    break;
            }
        });
    }

    // An inline answer goes to the app behind the launcher, which comes back to the front as the launcher hides.
    private void PasteInlineAnswer(string text)
    {
        ((IActionHost)this).HideForAction();
        _ai?.Paste(text);
    }

    /// <summary>Whether a selection an app does not share is copied with Ctrl+C instead (<c>text.copy_fallback</c>).</summary>
    private bool CopyFallbackOn()
    {
        if (_core is null)
        {
            return false;
        }
        try
        {
            return new CoreClient(_core).GetSetting("text.copy_fallback")?.Trim() == "true";
        }
        catch (Flash.Core.FlashException e)
        {
            AppLog.Warn($"copy fallback not read kind={e.Kind}");
            return false;
        }
    }

    /// <summary>The selected text of the app in front, read as Quicklinks read it: through UI Automation once that
    /// app is in front again. Only when that finds nothing and the copy fallback is on, the selection is copied
    /// with Ctrl+C and the user's clipboard is put back.</summary>
    private void ReadSelectionForAi(Action<string?> answer)
    {
        if (_timers is null || _runningApps is null)
        {
            answer(null);
            return;
        }
        var uia = _uia ??= new UiaThread();
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        var started = Environment.TickCount64;
        void Fallback(string? text)
        {
            if (!string.IsNullOrWhiteSpace(text) || !CopyFallbackOn())
            {
                answer(text);
                return;
            }
            // A busy clipboard answers with its line, which is never the selection.
            OnClipboard((paste, back) => paste.CopySelection(back), copied => answer(copied == PasteService.BusyText ? null : copied));
        }
        void Poll()
        {
            if (_runningApps?.FrontmostProcess() is { } front && front != 0 && front != (uint)Environment.ProcessId)
            {
                if (!uia.AskLongSelection(text => queue.TryEnqueue(() => Fallback(text))))
                {
                    Fallback(null);
                }
                return;
            }
            if (Environment.TickCount64 - started >= (long)PasteService.FrontLimit.TotalMilliseconds || _timers is null)
            {
                answer(null);
                return;
            }
            _ = _timers.Once(PasteService.FrontPoll, Poll);
        }
        Poll();
    }

    private void ApplyAiAppearance(string? appearance)
    {
        _selectionPalette?.ApplyAppearance(appearance);
        _quickAi?.ApplyAppearance(appearance);
        _aiChat?.ApplyAppearance(appearance);
    }

    private void DisposeAi()
    {
        if (_ai is not null)
        {
            _ai.Dictated -= OnAiDictated;
        }
        _quickAi?.ForceClose();
        _quickAi = null;
        _aiChat?.ForceClose();
        _aiChat = null;
        _selectionPalette?.ForceClose();
        _selectionPalette = null;
        _ai = null;
    }

    /// <summary>A screenshot of the monitor under the pointer, scaled to what vision models use and encoded as PNG.</summary>
    private static async Task<AiImage?> CaptureScreenPng()
    {
        try
        {
            var screen = Win32ScreenFreezer.CursorScreen();
            if (await Task.Run(() => Win32ScreenFreezer.Freeze(screen)).ConfigureAwait(true) is not { } frame)
            {
                return null;
            }
            var image = frame.Image;
            var (width, height) = AiValues.FitScreen(image.Width, image.Height);
            if (width != image.Width || height != image.Height)
            {
                image = QuickCapturePixels.ResizeNearest(image, width, height);
            }
            using var stream = new InMemoryRandomAccessStream();
            var encoder = await BitmapEncoder.CreateAsync(BitmapEncoder.PngEncoderId, stream);
            encoder.SetPixelData(BitmapPixelFormat.Bgra8, BitmapAlphaMode.Straight, (uint)image.Width, (uint)image.Height,
                screen.Scale * PInvoke.USER_DEFAULT_SCREEN_DPI, screen.Scale * PInvoke.USER_DEFAULT_SCREEN_DPI, image.Pixels);
            await encoder.FlushAsync();
            var bytes = new byte[stream.Size];
            using var reader = new DataReader(stream.GetInputStreamAt(0));
            _ = await reader.LoadAsync((uint)stream.Size);
            reader.ReadBytes(bytes);
            return new AiImage(Convert.ToBase64String(bytes));
        }
        catch (Exception e) when (e is COMException or InvalidOperationException or OutOfMemoryException)
        {
            AppLog.Warn($"ai screen capture failed hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <summary>The desktop the AI reads from and writes to: the selection, the paste service, the clipboard and
    /// the screen.</summary>
    private sealed class AiDesktop(App app) : IAiHost
    {
        public void ReadSelection(Action<string?> answer) => app.ReadSelectionForAi(answer);

        public void Paste(string text, Action<string?> done) => ((IActionPerformers)app).PasteText(text, done);

        public void Copy(string text, Action<string?> done) => ((IActionPerformers)app).CopyText(text, done);

        public void CaptureScreen(Action<AiImage?> done) => _ = Capture(done);

        private static async Task Capture(Action<AiImage?> done) => done(await CaptureScreenPng().ConfigureAwait(true));
    }
}
