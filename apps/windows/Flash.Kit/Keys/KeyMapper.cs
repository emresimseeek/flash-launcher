using System.Text;
using Flash.Core;

namespace Flash.Kit.Keys;

/// <summary>Keys to text for one layout; the app calls the system's translation, the tests fake it.</summary>
public interface IKeyText
{
    /// <summary>The translation of a make event with <paramref name="state"/> (256 bytes, high bit = down,
    /// the Caps Lock low bit = on): below 0 a dead key, 0 nothing, above 0 the UTF-16 units written. It must
    /// never change the keyboard state the front app relies on.</summary>
    int Translate(ushort virtualKey, ushort scanCode, ReadOnlySpan<byte> state, Span<char> buffer, nint layout);

    /// <summary>Whether the layout belongs to an input method, which may be composing.</summary>
    bool IsImeLayout(nint layout);
}

/// <summary>
/// Maps one key thread's events to the core's key events. Pure and stateful: it tracks the modifiers
/// from the events themselves, because the key thread reads no key messages, so the system's per-thread
/// key state would be stale there. Breaks send nothing; everything that is not plain typing sends one
/// "other", so a keyword only ever matches keys typed directly, one after another.
/// </summary>
public sealed class KeyMapper(IKeyText text)
{
    private readonly byte[] _state = new byte[256];
    private bool _leftShift;
    private bool _rightShift;
    private bool _leftControl;
    private bool _rightControl;
    private bool _leftAlt;
    private bool _rightAlt;
    private bool _leftWin;
    private bool _rightWin;
    private bool _capsDown;
    private char _highSurrogate;
    private readonly HashSet<nint> _deadLayouts = [];

    /// <summary>Caps Lock's state, toggled on each Caps Lock make; the watcher seeds it at start.</summary>
    public bool CapsLock { get; set; }

    /// <summary>When on, a layout that once produced a dead key maps every later key to "other": a
    /// fallback for a translation that would disturb the front app's pending accent.</summary>
    public bool DeadKeyLayoutRule { get; set; }

    /// <summary>How many translations ran (the tests check the Alt and keypad rows skip it).</summary>
    public int Translations { get; private set; }

    private bool AnyShift => _leftShift || _rightShift;
    private bool AnyControl => _leftControl || _rightControl;
    private bool AnyAlt => _leftAlt || _rightAlt;
    private bool AnyWin => _leftWin || _rightWin;

    /// <summary>Maps <paramref name="key"/> on <paramref name="layout"/>; returns how many events were written.</summary>
    public int Map(in RawKey key, nint layout, Span<KeyEvent> output)
    {
        if (Track(key))
        {
            return 0;
        }
        if (key.Up)
        {
            return 0;
        }
        var count = 0;
        var vk = key.VirtualKey;
        if (vk == Vk.Packet)
        {
            return Packet(key.PacketUnit, output);
        }
        if (_highSurrogate != 0)
        {
            // A high surrogate never followed by its low half.
            _highSurrogate = '\0';
            output[count++] = KeyEvent.Other;
        }
        output[count++] = Single(key, vk, layout, out var chars, out var length);
        if (length == 0)
        {
            return count;
        }
        // A translation may give several scalars (a ligature); each is one character.
        count--;
        var span = chars[..length];
        var at = 0;
        while (at < span.Length && count < output.Length)
        {
            if (Rune.DecodeFromUtf16(span[at..], out var rune, out var used) != System.Buffers.OperationStatus.Done)
            {
                output[count++] = KeyEvent.Other;
                return count;
            }
            output[count++] = KeyEvent.Character(rune);
            at += used;
        }
        return count;
    }

    private readonly char[] _buffer = new char[8];

    // One key that is not a packet: either one event, or (length > 0) the translated units in chars.
    private KeyEvent Single(in RawKey key, ushort vk, nint layout, out char[] chars, out int length)
    {
        chars = _buffer;
        length = 0;
        var altGr = _rightAlt && AnyControl;
        if (AnyWin || (AnyControl && !altGr) || (AnyAlt && !AnyControl))
        {
            return KeyEvent.Other;
        }
        if (IsNumpad(key) && AnyAlt)
        {
            // Never translated: the translation disturbs an Alt+keypad sequence even without a state change.
            return KeyEvent.Other;
        }
        if (text.IsImeLayout(layout))
        {
            // An input method may be composing: no key on its layout counts, Backspace and Enter included.
            return KeyEvent.Other;
        }
        if (vk == Vk.Back)
        {
            return KeyEvent.Backspace;
        }
        if (vk == Vk.Return)
        {
            return KeyEvent.Enter;
        }
        if (IsOtherKey(vk) || (DeadKeyLayoutRule && _deadLayouts.Contains(layout)))
        {
            return KeyEvent.Other;
        }
        var result = Translate(key, vk, layout, altGr);
        if (result < 0)
        {
            if (DeadKeyLayoutRule)
            {
                _ = _deadLayouts.Add(layout);
            }
            return KeyEvent.Other;
        }
        if (result == 0 || result > _buffer.Length)
        {
            return KeyEvent.Other;
        }
        for (var i = 0; i < result; i++)
        {
            var c = _buffer[i];
            if (c < 0x20 || c == 0x7F)
            {
                return KeyEvent.Other;
            }
        }
        length = result;
        return KeyEvent.Other;
    }

    // With the flag that leaves the keyboard state alone, the translation follows from the layout, the key
    // and the modifier state passed in, and it is the dearest part of the key path: about 46 us a key in
    // the real-app typing check, against 1 us for the core's match. Each answer is kept, so a key costs
    // one lookup after its first press on a layout. A dead key stored in the layout can still change the
    // key after it, and that key follows the dead key's "other" anyway, so no keyword spans the two.
    private int Translate(in RawKey key, ushort vk, nint layout, bool altGr)
    {
        var mods = (_leftShift ? 1 : 0) | (_rightShift ? 2 : 0) | (_leftControl ? 4 : 0) | (_rightControl ? 8 : 0)
            | (_leftAlt ? 16 : 0) | (_rightAlt ? 32 : 0) | (CapsLock ? 64 : 0) | (altGr ? 128 : 0);
        var id = (layout, vk | ((int)key.ScanCode << 8) | (mods << 24));
        if (_translated.TryGetValue(id, out var known))
        {
            known.Text?.CopyTo(_buffer);
            return known.Result;
        }
        FillState(altGr);
        Translations++;
        var result = text.Translate(vk, key.ScanCode, _state, _buffer, layout);
        if (_translated.Count >= TranslatedLimit)
        {
            _translated.Clear();
        }
        _translated[id] = new Translated(result, result > 0 && result <= _buffer.Length ? new string(_buffer, 0, result) : null);
        return result;
    }

    // Far more than one layout's keys in every modifier state anyone types; a full cache starts over.
    private const int TranslatedLimit = 1024;

    private readonly Dictionary<(nint Layout, int Key), Translated> _translated = [];

    private readonly record struct Translated(int Result, string? Text);

    private int Packet(ushort unit, Span<KeyEvent> output)
    {
        var c = (char)unit;
        var count = 0;
        if (char.IsHighSurrogate(c))
        {
            if (_highSurrogate != 0)
            {
                output[count++] = KeyEvent.Other;
            }
            _highSurrogate = c;
            return count;
        }
        if (char.IsLowSurrogate(c))
        {
            if (_highSurrogate == 0)
            {
                output[count++] = KeyEvent.Other;
                return count;
            }
            var rune = new Rune(_highSurrogate, c);
            _highSurrogate = '\0';
            output[count++] = KeyEvent.Character(rune);
            return count;
        }
        if (_highSurrogate != 0)
        {
            _highSurrogate = '\0';
            output[count++] = KeyEvent.Other;
        }
        output[count++] = c < 0x20 || c == 0x7F ? KeyEvent.Other : KeyEvent.Character(new Rune(c));
        return count;
    }

    // A modifier only changes how the next key maps, so it reaches the core as nothing.
    private bool Track(in RawKey key)
    {
        var down = !key.Up;
        switch (key.VirtualKey)
        {
            case Vk.Shift:
                if (key.ScanCode == Vk.RightShiftScan)
                {
                    _rightShift = down;
                }
                else
                {
                    _leftShift = down;
                }
                return true;
            case Vk.LeftShift:
                _leftShift = down;
                return true;
            case Vk.RightShift:
                _rightShift = down;
                return true;
            case Vk.Control:
                if (key.Extended)
                {
                    _rightControl = down;
                }
                else
                {
                    _leftControl = down;
                }
                return true;
            case Vk.LeftControl:
                _leftControl = down;
                return true;
            case Vk.RightControl:
                _rightControl = down;
                return true;
            case Vk.Menu:
                if (key.Extended)
                {
                    _rightAlt = down;
                }
                else
                {
                    _leftAlt = down;
                }
                return true;
            case Vk.LeftMenu:
                _leftAlt = down;
                return true;
            case Vk.RightMenu:
                _rightAlt = down;
                return true;
            case Vk.LeftWin:
                _leftWin = down;
                return true;
            case Vk.RightWin:
                _rightWin = down;
                return true;
            case Vk.Capital:
                // Toggled by a press only, not by the repeats of a held key.
                if (down && !_capsDown)
                {
                    CapsLock = !CapsLock;
                }
                _capsDown = down;
                return true;
            default:
                return false;
        }
    }

    private void FillState(bool altGr)
    {
        Array.Clear(_state);
        static byte Down(bool on) => on ? (byte)0x80 : (byte)0;
        _state[Vk.Shift] = Down(AnyShift);
        _state[Vk.LeftShift] = Down(_leftShift);
        _state[Vk.RightShift] = Down(_rightShift);
        // AltGr reaches the layout as Ctrl+Alt, which is how layouts define their AltGr characters.
        _state[Vk.Control] = Down(altGr || AnyControl);
        _state[Vk.LeftControl] = Down(_leftControl);
        _state[Vk.RightControl] = Down(_rightControl);
        _state[Vk.Menu] = Down(AnyAlt);
        _state[Vk.LeftMenu] = Down(_leftAlt);
        _state[Vk.RightMenu] = Down(_rightAlt);
        _state[Vk.Capital] = CapsLock ? (byte)1 : (byte)0;
    }

    private static bool IsOtherKey(ushort vk) =>
        vk is Vk.Tab or Vk.Escape or Vk.Insert or Vk.Delete or Vk.ProcessKey
        || (vk >= Vk.Prior && vk <= Vk.Down)
        || (vk >= Vk.F1 && vk <= Vk.F24);

    // The keypad digits by code, or (Num Lock off) by their scan codes without the E0 prefix, which
    // the cursor block's twins carry.
    private static bool IsNumpad(in RawKey key) =>
        (key.VirtualKey >= Vk.Numpad0 && key.VirtualKey <= Vk.Numpad9)
        || (!key.Extended && key.ScanCode is 0x47 or 0x48 or 0x49 or 0x4B or 0x4C or 0x4D or 0x4F or 0x50 or 0x51 or 0x52 or 0x53);
}
