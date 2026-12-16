namespace Flash.Kit.Launcher;

/// <summary>A number-row key pressed in the launcher, with exactly the modifiers held.</summary>
/// <param name="VirtualKey">The Windows virtual-key code.</param>
/// <param name="ScanCode">The key's scan 1 make code; 0 when the key was injected without one.</param>
/// <param name="IsExtended">The key carries the extended flag.</param>
/// <param name="Control">Ctrl is held (AltGr holds it too).</param>
/// <param name="Shift">Shift is held.</param>
/// <param name="Alt">Alt is held (AltGr holds it too).</param>
/// <param name="RightAlt">The right Alt key is held.</param>
/// <param name="Composing">An input method is composing.</param>
/// <param name="Multiline">The key came from the multiline surface's editor.</param>
public readonly record struct DigitKeyPress(
    int VirtualKey,
    uint ScanCode,
    bool IsExtended,
    bool Control,
    bool Shift,
    bool Alt,
    bool RightAlt,
    bool Composing,
    bool Multiline);

/// <summary>What the list shows when a row digit is pressed.</summary>
/// <param name="RowCount">Rows in the block on screen.</param>
/// <param name="IsLatest">The block on screen answers the latest query (or is the home).</param>
/// <param name="IsUnselected">The list holds no selection yet (a search link's armed text).</param>
/// <param name="ShowsDigits">The scope draws digit keycaps at all.</param>
public readonly record struct DigitListState(int RowCount, bool IsLatest, bool IsUnselected, bool ShowsDigits);

/// <summary>
/// Ctrl+1 to Ctrl+9 open the first nine rows of the list, as the Mac's Command digits do. The digits count block
/// rows, so a section header never takes one, and only the first nine rows carry a keycap.
/// </summary>
public static class RowDigits
{
    /// <summary>Rows that carry a digit keycap.</summary>
    public const int Count = 9;

    // Scan 1 make codes of the number row's 1 to 9 (the keyboard input overview's scan-code table); the
    // position decides the digit, so AZERTY's and Turkish F's number rows give the same one.
    private const uint ScanDigit1 = 0x02;
    private const uint ScanDigit9 = 0x0A;
    private const int VkDigit1 = '1';
    private const int VkDigit9 = '9';

    /// <summary>
    /// The digit 1-9 the key opens, or null. Only Ctrl alone counts: Shift, Alt and AltGr (which arrives as
    /// Ctrl+Alt) leave the key to the field, as do a composition and the multiline editor, whose text the digit
    /// belongs to. The numpad never opens a row: the Mac takes the number row only.
    /// </summary>
    public static int? DigitOf(DigitKeyPress key)
    {
        if (!key.Control || key.Shift || key.Alt || key.RightAlt || key.Composing || key.Multiline || key.IsExtended)
        {
            return null;
        }
        if (key.ScanCode != 0)
        {
            return key.ScanCode is >= ScanDigit1 and <= ScanDigit9 ? (int)(key.ScanCode - ScanDigit1) + 1 : null;
        }
        // An injected key may come without a scan code; its virtual key is then the only trace of the position.
        return key.VirtualKey is >= VkDigit1 and <= VkDigit9 ? key.VirtualKey - VkDigit1 + 1 : null;
    }

    /// <summary>The block row digit <paramref name="digit"/> opens, or -1 when the list has no such row to open.</summary>
    public static int RowFor(int digit, DigitListState list)
    {
        if (digit < 1 || digit > Count || !list.ShowsDigits || !list.IsLatest || list.IsUnselected)
        {
            return -1;
        }
        var row = digit - 1;
        return row < list.RowCount ? row : -1;
    }

    /// <summary>The keycap a block row carries, or null past the ninth row or in a scope without digits.</summary>
    public static string? CapOf(int row, bool showsDigits) =>
        showsDigits && row is >= 0 and < Count ? _caps[row] : null;

    /// <summary>The compact digit badge (<c>1</c>–<c>9</c>) revealed while holding Ctrl.</summary>
    public static string? ShortCapOf(int row, bool showsDigits) =>
        showsDigits && row is >= 0 and < Count ? _shortCaps[row] : null;

    /// <summary>The digit a screen reader reads after the row's title, or null.</summary>
    public static string? SpokenOf(int row, bool showsDigits) =>
        showsDigits && row is >= 0 and < Count ? $"Control {row + 1}" : null;

    private static readonly string[] _caps = ["Ctrl+1", "Ctrl+2", "Ctrl+3", "Ctrl+4", "Ctrl+5", "Ctrl+6", "Ctrl+7", "Ctrl+8", "Ctrl+9"];
    private static readonly string[] _shortCaps = ["1", "2", "3", "4", "5", "6", "7", "8", "9"];

    /// <summary>
    /// Whether the session's list draws digits: the rows view of the home or a search, outside the clipboard studio
    /// (its clip rows are the Mac's compact stacked layout, which has none) and the emoji or plugin grids.
    /// </summary>
    public static bool ShowsDigits(SearchSession session)
    {
        ArgumentNullException.ThrowIfNull(session);
        return session.View is SessionView.Rows or SessionView.Home
            && !session.InClipboardScope && !session.InEmojiScope && session.Grid is null;
    }

    /// <summary>The list state the session is in now.</summary>
    public static DigitListState StateOf(SearchSession session)
    {
        ArgumentNullException.ThrowIfNull(session);
        var block = session.Block;
        return new DigitListState(
            block?.Count ?? 0,
            session.IsHome || (block is not null && session.IsLatestBlock),
            session.IsUnselected,
            ShowsDigits(session));
    }
}
