using Flash.Kit.HotKey;
using Flash.Kit.Launcher;

namespace Flash.Kit.Settings;

/// <summary>What one key gave the recorder.</summary>
public enum RecorderStep
{
    /// <summary>Not recording, or a modifier alone: keep waiting.</summary>
    Waiting,
    /// <summary>A combo was taken: <see cref="ShortcutRecorder.Taken"/>.</summary>
    Taken,
    /// <summary>Esc: nothing changes.</summary>
    Cancelled,
    /// <summary>Backspace or Delete: the shortcut is cleared.</summary>
    Cleared,
    /// <summary>A key the table does not have: <see cref="ShortcutRecorder.Line"/> says so.</summary>
    Refused,
}

/// <summary>
/// The shortcut recorder's logic (UI thread). While it records, every Flash hotkey is unregistered, so a
/// pressed combo arrives as a key event instead of firing. A taken or cleared combo keeps them unregistered
/// until the page has run its checks and its write (<see cref="Finish"/>), so the trial registration never
/// meets one of Flash's own combos; every end resumes them exactly once. It never announces the combo.
/// </summary>
public sealed class ShortcutRecorder(Action pauseAll, Action resumeAll, IAnnouncer announcer)
{
    /// <summary>The label while recording.</summary>
    public const string PromptText = "Press a shortcut…";

    private static readonly uint[] _modifierKeys = [0x10, 0x11, 0x12, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5, 0x5B, 0x5C];

    /// <summary>Whether it is recording now.</summary>
    public bool Recording { get; private set; }

    private bool _paused;

    /// <summary>The combo of the last <see cref="RecorderStep.Taken"/>.</summary>
    public Combo? Taken { get; private set; }

    /// <summary>The refusal line of the last key, or null.</summary>
    public string? Line { get; private set; }

    /// <summary>Starts recording.</summary>
    public void Start()
    {
        if (Recording)
        {
            return;
        }
        Recording = true;
        Taken = null;
        Line = null;
        _paused = true;
        pauseAll();
        announcer.Announce("Recording shortcut");
    }

    /// <summary>One key down with the modifiers held, by virtual key and scan code.</summary>
    public RecorderStep Key(uint virtualKey, uint scanCode, HotKeyModifiers modifiers)
    {
        if (!Recording || _modifierKeys.Contains(virtualKey))
        {
            return RecorderStep.Waiting;
        }
        if (modifiers == HotKeyModifiers.None && virtualKey == KeyCodes.Vk.Escape)
        {
            End("Recording cancelled");
            return RecorderStep.Cancelled;
        }
        if (modifiers == HotKeyModifiers.None && virtualKey is KeyCodes.Vk.Back or KeyCodes.Vk.Delete)
        {
            Recording = false;
            return RecorderStep.Cleared;
        }
        if (KeyCodes.CodeFor(virtualKey, scanCode) is not { } code)
        {
            Line = ComboRules.UnsupportedText;
            return RecorderStep.Refused;
        }
        Taken = new Combo(modifiers, code);
        Recording = false;
        return RecorderStep.Taken;
    }

    /// <summary>The page ran its checks and its write for a taken or cleared combo: the hotkeys come back,
    /// and a combo that was set is announced.</summary>
    public void Finish(bool set)
    {
        if (_paused)
        {
            End(set ? "Shortcut set" : null);
        }
    }

    /// <summary>The window closed or lost focus, or the page changed: a recording is cancelled.</summary>
    public void Cancel()
    {
        if (_paused)
        {
            End("Recording cancelled");
        }
    }

    /// <summary>
    /// Quit with a recording open: the recording ends without registering any hotkey again, since quit
    /// releases them all next.
    /// </summary>
    public void CancelForQuit()
    {
        Recording = false;
        _paused = false;
    }

    private void End(string? announcement)
    {
        Recording = false;
        _paused = false;
        resumeAll();
        if (announcement is not null)
        {
            announcer.Announce(announcement);
        }
    }
}
