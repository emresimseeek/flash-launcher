using Flash.Kit.Paste;

namespace Flash.Kit.HotKey;

/// <summary>Outcome of feeding one low-level key event into <see cref="HyperKeyMapper"/>.</summary>
public enum HyperKeyOutcome
{
    /// <summary>Pass the key event through to Windows unchanged.</summary>
    PassThrough = 0,

    /// <summary>Swallow the key event (Caps Lock hold in progress or consumed chord release).</summary>
    Suppress = 1,

    /// <summary>Swallow the key and send the Hyper chord for it (<see cref="HyperKeyMapper.ChordStrokes"/>).</summary>
    TriggerChord = 2,

    /// <summary>Caps Lock was tapped quickly without a chord; emit a normal Caps Lock toggle.</summary>
    EmitCapsLockTap = 3,

    /// <summary>Caps Lock was tapped quickly without a chord; emit an Escape press.</summary>
    EmitEscapeTap = 4,
}

/// <summary>What a quick tap of the Hyper key does (<c>hyperkey.tap_action</c>).</summary>
public enum HyperTapAction
{
    /// <summary>Sends Escape (the core's default).</summary>
    Escape,
    /// <summary>Toggles Caps Lock as the key normally would.</summary>
    CapsLock,
    /// <summary>Nothing.</summary>
    None,
}

/// <summary>Decision returned by <see cref="HyperKeyMapper.ProcessKey"/>.</summary>
/// <param name="Outcome">How the caller should handle the incoming key event.</param>
/// <param name="ChordKey">Normalized uppercase ASCII alphanumeric key when <see cref="Outcome"/> is
/// <see cref="HyperKeyOutcome.TriggerChord"/> on a letter or digit, otherwise <see langword="null"/>.</param>
/// <param name="VirtualKey">The chord's virtual key when <see cref="Outcome"/> is <see cref="HyperKeyOutcome.TriggerChord"/>, else 0.</param>
public readonly record struct HyperKeyDecision(HyperKeyOutcome Outcome, char? ChordKey = null, int VirtualKey = 0);

/// <summary>The <c>[hyperkey]</c> settings as the mapper uses them.</summary>
/// <param name="IsEnabled">Whether Caps Lock acts as the Hyper key.</param>
/// <param name="TapAction">What a quick tap sends.</param>
/// <param name="IncludeShift">Whether Shift is part of the Hyper modifiers.</param>
public readonly record struct HyperKeySettings(bool IsEnabled = false, HyperTapAction TapAction = HyperTapAction.Escape, bool IncludeShift = true)
{
    /// <summary>The tap action a setting value names; anything unknown is the core's default, Escape.</summary>
    public static HyperTapAction ParseTapAction(string? value) => value switch
    {
        "caps_lock" => HyperTapAction.CapsLock,
        "none" => HyperTapAction.None,
        _ => HyperTapAction.Escape,
    };

    /// <summary>The setting value of a tap action.</summary>
    public static string TapActionValue(HyperTapAction action) => action switch
    {
        HyperTapAction.CapsLock => "caps_lock",
        HyperTapAction.None => "none",
        _ => "escape",
    };
}

/// <summary>
/// Deterministic, opt-in state machine for the Hyper key: Caps Lock held plus any other key sends that key
/// with Ctrl+Alt+Shift+Win (or Ctrl+Alt+Win), and Caps Lock pressed and released alone within the tap window
/// runs the tap action. A low-level hook cannot add modifiers to an event, so a chord is a swallowed key plus
/// one injected stroke array that presses and releases everything at once: no injected modifier can stay down
/// when a release is lost.
/// </summary>
public sealed class HyperKeyMapper
{
    /// <summary>Windows virtual-key code for Caps Lock (<c>VK_CAPITAL</c>).</summary>
    public const int VkCapital = 0x14;

    /// <summary>Windows virtual-key code for Escape (<c>VK_ESCAPE</c>).</summary>
    public const int VkEscape = 0x1B;

    // An unassigned virtual key: tapped before the Windows key comes up, so its release never opens Start.
    private const ushort VkMask = 0xE8;

    /// <summary>Default maximum hold duration in milliseconds that counts as a tap; longer holds without a
    /// chord count as an aborted chord, as on the Mac.</summary>
    public const long DefaultTapThresholdMs = 400;

    private readonly long _tapThresholdMs;
    private bool _enabled;
    private bool _capsHeld;
    private bool _chordUsed;
    private long _capsDownMs;
    private readonly HashSet<int> _chordKeysDown = [];

    /// <summary>Creates a mapper that starts disabled (opt-in).</summary>
    public HyperKeyMapper(long tapThresholdMs = DefaultTapThresholdMs)
    {
        _tapThresholdMs = tapThresholdMs > 0 ? tapThresholdMs : DefaultTapThresholdMs;
    }

    /// <summary>What a quick tap sends.</summary>
    public HyperTapAction TapAction { get; set; } = HyperTapAction.Escape;

    /// <summary>Whether Shift is part of the Hyper modifiers.</summary>
    public bool IncludeShift { get; set; } = true;

    /// <summary>Whether Caps Lock remapping is currently active.</summary>
    public bool IsEnabled
    {
        get => _enabled;
        set
        {
            if (_enabled == value)
            {
                return;
            }
            _enabled = value;
            if (!_enabled)
            {
                Reset();
            }
        }
    }

    /// <summary>Whether Caps Lock is currently being held as the Hyper modifier.</summary>
    public bool IsCapsHeld => _capsHeld;

    /// <summary>Applies <paramref name="settings"/>; turning off clears any hold.</summary>
    public void Apply(HyperKeySettings settings)
    {
        TapAction = settings.TapAction;
        IncludeShift = settings.IncludeShift;
        IsEnabled = settings.IsEnabled;
    }

    /// <summary>Clears any in-flight hold state (e.g. on focus loss or session lock).</summary>
    public void Reset()
    {
        _capsHeld = false;
        _chordUsed = false;
        _capsDownMs = 0;
        _chordKeysDown.Clear();
    }

    /// <summary>
    /// Feeds one key-down or key-up event into the mapper.
    /// </summary>
    /// <param name="virtualKey">Windows virtual-key code.</param>
    /// <param name="isKeyDown">True for key-down, false for key-up.</param>
    /// <param name="timestampMs">Monotonic timestamp in milliseconds.</param>
    public HyperKeyDecision ProcessKey(int virtualKey, bool isKeyDown, long timestampMs)
    {
        if (!_enabled)
        {
            return new HyperKeyDecision(HyperKeyOutcome.PassThrough);
        }

        if (virtualKey == VkCapital)
        {
            return CapsLock(isKeyDown, timestampMs);
        }

        if (!isKeyDown && _chordKeysDown.Remove(virtualKey))
        {
            // The chord already pressed and released this key; its own release goes nowhere.
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }

        if (!_capsHeld || IsModifier(virtualKey))
        {
            return new HyperKeyDecision(HyperKeyOutcome.PassThrough);
        }

        if (!isKeyDown)
        {
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }

        // Auto-repeat of a held chord key: the chord already went once, and a hotkey must not fire per repeat.
        if (!_chordKeysDown.Add(virtualKey))
        {
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }
        _chordUsed = true;
        char? chord = TryMapVirtualKeyToChordChar(virtualKey, out var c) ? c : null;
        return new HyperKeyDecision(HyperKeyOutcome.TriggerChord, chord, virtualKey);
    }

    private HyperKeyDecision CapsLock(bool isKeyDown, long timestampMs)
    {
        if (isKeyDown)
        {
            // Auto-repeat while held keeps the first press time.
            if (!_capsHeld)
            {
                _capsHeld = true;
                _chordUsed = false;
                _capsDownMs = timestampMs;
            }
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }

        if (!_capsHeld)
        {
            return new HyperKeyDecision(HyperKeyOutcome.PassThrough);
        }

        var heldMs = timestampMs - _capsDownMs;
        var used = _chordUsed;
        _capsHeld = false;
        _chordUsed = false;
        _capsDownMs = 0;
        if (used || heldMs < 0 || heldMs > _tapThresholdMs)
        {
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }
        return TapAction switch
        {
            HyperTapAction.CapsLock => new HyperKeyDecision(HyperKeyOutcome.EmitCapsLockTap),
            HyperTapAction.Escape => new HyperKeyDecision(HyperKeyOutcome.EmitEscapeTap),
            _ => new HyperKeyDecision(HyperKeyOutcome.Suppress),
        };
    }

    /// <summary>The Hyper modifiers' virtual keys, in press order.</summary>
    public static IReadOnlyList<ushort> ModifierKeys(bool includeShift) => includeShift
        ? [VirtualKeys.LeftControl, VirtualKeys.LeftAlt, VirtualKeys.LeftShift, VirtualKeys.LeftWin]
        : [VirtualKeys.LeftControl, VirtualKeys.LeftAlt, VirtualKeys.LeftWin];

    /// <summary>The Hyper modifiers as hotkey flags, for matching a recorded combo and its keycap.</summary>
    public static HotKeyModifiers Mask(bool includeShift) =>
        HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Win | (includeShift ? HotKeyModifiers.Shift : HotKeyModifiers.None);

    /// <summary>
    /// The one stroke array a chord sends: every Hyper modifier down, the key down and up, a masking key so
    /// the Windows key's release does not open Start, then every modifier up in reverse order. Nothing is
    /// left pressed once it is sent.
    /// </summary>
    public static IReadOnlyList<KeyStroke> ChordStrokes(int virtualKey, bool includeShift)
    {
        var mods = ModifierKeys(includeShift);
        var strokes = new List<KeyStroke>(mods.Count * 2 + 4);
        strokes.AddRange(mods.Select(m => new KeyStroke(m, Up: false)));
        strokes.Add(new((ushort)virtualKey, Up: false));
        strokes.Add(new((ushort)virtualKey, Up: true));
        strokes.Add(new(VkMask, Up: false));
        strokes.Add(new(VkMask, Up: true));
        for (var i = mods.Count - 1; i >= 0; i--)
        {
            strokes.Add(new(mods[i], Up: true));
        }
        return strokes;
    }

    /// <summary>The strokes of a tap action: a key press and release, or nothing for <see cref="HyperKeyOutcome.Suppress"/>.</summary>
    public static IReadOnlyList<KeyStroke> TapStrokes(HyperKeyOutcome outcome) => outcome switch
    {
        HyperKeyOutcome.EmitEscapeTap => [new(VkEscape, Up: false), new(VkEscape, Up: true)],
        HyperKeyOutcome.EmitCapsLockTap => [new(VkCapital, Up: false), new(VkCapital, Up: true)],
        _ => [],
    };

    /// <summary>Maps Windows virtual-key codes for ASCII digits (<c>0-9</c>) and letters (<c>A-Z</c>).</summary>
    public static bool TryMapVirtualKeyToChordChar(int virtualKey, out char key)
    {
        if ((virtualKey >= '0' && virtualKey <= '9') || (virtualKey >= 'A' && virtualKey <= 'Z'))
        {
            key = (char)virtualKey;
            return true;
        }
        key = '\0';
        return false;
    }

    // Modifiers the user holds along with Hyper go through as they are; only a non-modifier key is a chord.
    private static bool IsModifier(int vk) =>
        vk is VirtualKeys.Shift or VirtualKeys.Control or VirtualKeys.Alt
            or VirtualKeys.LeftShift or VirtualKeys.RightShift or VirtualKeys.LeftControl or VirtualKeys.RightControl
            or VirtualKeys.LeftAlt or VirtualKeys.RightAlt or VirtualKeys.LeftWin or VirtualKeys.RightWin;
}
