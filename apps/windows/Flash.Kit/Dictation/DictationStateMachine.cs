namespace Flash.Kit.Dictation;

/// <summary>What a key event asks of the recorder.</summary>
public enum DictationTrigger
{
    /// <summary>Nothing.</summary>
    None,
    /// <summary>Start recording.</summary>
    Start,
    /// <summary>Stop recording and insert.</summary>
    Stop,
}

/// <summary>
/// The Dictate hotkey's rules per mode, with no timers or OS calls: toggle starts and stops on presses; hold
/// records from key-down to key-up (auto-repeat ignored); double-tap starts on a second press inside
/// <see cref="DoubleTapWindow"/> and stops on any press. A command run (from the launcher or a hotkey that
/// gives no key-up) acts as a press, and in hold mode as a toggle, since no release will follow.
/// </summary>
public sealed class DictationStateMachine(DictationHotkeyMode mode)
{
    /// <summary>The longest gap between the two presses of a double tap.</summary>
    public static readonly TimeSpan DoubleTapWindow = TimeSpan.FromMilliseconds(400);

    private long? _firstTap;
    private bool _keyDown;

    /// <summary>The mode in force.</summary>
    public DictationHotkeyMode Mode { get; private set; } = mode;

    /// <summary>Whether a recording runs, as far as these rules know.</summary>
    public bool IsRecording { get; private set; }

    /// <summary>Changes the mode; a running recording keeps going until its next stop.</summary>
    public void SetMode(DictationHotkeyMode next)
    {
        Mode = next;
        _firstTap = null;
        _keyDown = false;
    }

    /// <summary>The hotkey went down at <paramref name="nowMs"/>.</summary>
    public DictationTrigger KeyDown(long nowMs)
    {
        if (_keyDown)
        {
            // Auto-repeat while held changes nothing in any mode.
            return DictationTrigger.None;
        }
        _keyDown = true;
        return Press(nowMs, holdMeansToggle: false);
    }

    /// <summary>The hotkey came up at <paramref name="nowMs"/>.</summary>
    public DictationTrigger KeyUp(long nowMs)
    {
        _ = nowMs;
        _keyDown = false;
        if (Mode == DictationHotkeyMode.Hold && IsRecording)
        {
            IsRecording = false;
            return DictationTrigger.Stop;
        }
        return DictationTrigger.None;
    }

    /// <summary>A press with no release to follow (a command run).</summary>
    public DictationTrigger Command(long nowMs) => Press(nowMs, holdMeansToggle: true);

    /// <summary>The recorder stopped by itself (cancel, an error, the pill's Stop): the rules start over.</summary>
    public void Reset()
    {
        IsRecording = false;
        _firstTap = null;
        _keyDown = false;
    }

    private DictationTrigger Press(long nowMs, bool holdMeansToggle)
    {
        switch (Mode)
        {
            case DictationHotkeyMode.Hold when !holdMeansToggle:
                if (IsRecording)
                {
                    return DictationTrigger.None;
                }
                IsRecording = true;
                return DictationTrigger.Start;
            case DictationHotkeyMode.DoubleTap:
                if (IsRecording)
                {
                    IsRecording = false;
                    _firstTap = null;
                    return DictationTrigger.Stop;
                }
                if (_firstTap is { } first && nowMs - first <= (long)DoubleTapWindow.TotalMilliseconds)
                {
                    _firstTap = null;
                    IsRecording = true;
                    return DictationTrigger.Start;
                }
                _firstTap = nowMs;
                return DictationTrigger.None;
            default:
                IsRecording = !IsRecording;
                return IsRecording ? DictationTrigger.Start : DictationTrigger.Stop;
        }
    }
}
