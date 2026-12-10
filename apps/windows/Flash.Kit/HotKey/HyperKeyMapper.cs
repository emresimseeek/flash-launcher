namespace Flash.Kit.HotKey;

/// <summary>Outcome of feeding one low-level key event into <see cref="HyperKeyMapper"/>.</summary>
public enum HyperKeyOutcome
{
    /// <summary>Pass the key event through to Windows unchanged.</summary>
    PassThrough = 0,

    /// <summary>Swallow the key event (Caps Lock hold in progress or consumed chord release).</summary>
    Suppress = 1,

    /// <summary>Swallow the key and dispatch the matched Hyper+Key chord.</summary>
    TriggerChord = 2,

    /// <summary>Caps Lock was tapped quickly without a chord; emit a normal Caps Lock toggle.</summary>
    EmitCapsLockTap = 3,
}

/// <summary>Decision returned by <see cref="HyperKeyMapper.ProcessKey"/>.</summary>
/// <param name="Outcome">How the caller should handle the incoming key event.</param>
/// <param name="ChordKey">Normalized uppercase ASCII alphanumeric key when <see cref="Outcome"/> is
/// <see cref="HyperKeyOutcome.TriggerChord"/>, otherwise <see langword="null"/>.</param>
public readonly record struct HyperKeyDecision(HyperKeyOutcome Outcome, char? ChordKey = null);

/// <summary>
/// Deterministic, opt-in state machine that maps Caps Lock hold + alphanumeric key to a Hyper+Key chord
/// while preserving a quick Caps Lock tap as a standard Caps Lock toggle.
/// </summary>
public sealed class HyperKeyMapper
{
    /// <summary>Windows virtual-key code for Caps Lock (<c>VK_CAPITAL</c>).</summary>
    public const int VkCapital = 0x14;

    /// <summary>Default maximum hold duration in milliseconds that counts as a Caps Lock tap.</summary>
    public const long DefaultTapThresholdMs = 250;

    private readonly long _tapThresholdMs;
    private bool _enabled;
    private bool _capsHeld;
    private bool _chordUsed;
    private long _capsDownMs;

    /// <summary>Creates a mapper that starts disabled (opt-in).</summary>
    public HyperKeyMapper(long tapThresholdMs = DefaultTapThresholdMs)
    {
        _tapThresholdMs = tapThresholdMs > 0 ? tapThresholdMs : DefaultTapThresholdMs;
    }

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

    /// <summary>Clears any in-flight hold state (e.g. on focus loss or session lock).</summary>
    public void Reset()
    {
        _capsHeld = false;
        _chordUsed = false;
        _capsDownMs = 0;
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
            if (isKeyDown)
            {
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
            Reset();
            if (!used && heldMs >= 0 && heldMs <= _tapThresholdMs)
            {
                return new HyperKeyDecision(HyperKeyOutcome.EmitCapsLockTap);
            }
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }

        if (!_capsHeld)
        {
            return new HyperKeyDecision(HyperKeyOutcome.PassThrough);
        }

        if (TryMapVirtualKeyToChordChar(virtualKey, out var chordChar))
        {
            if (isKeyDown)
            {
                _chordUsed = true;
                return new HyperKeyDecision(HyperKeyOutcome.TriggerChord, chordChar);
            }
            return new HyperKeyDecision(HyperKeyOutcome.Suppress);
        }

        return new HyperKeyDecision(HyperKeyOutcome.PassThrough);
    }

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
}
