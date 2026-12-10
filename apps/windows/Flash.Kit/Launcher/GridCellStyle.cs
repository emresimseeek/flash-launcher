namespace Flash.Kit.Launcher;

/// <summary>Reads a swatch cell's colour.</summary>
public static class SwatchColor
{
    private const int HexDigits = 6;
    private const int HexRadix = 16;

    /// <summary>
    /// The 0xRRGGBB of a <c>#RRGGBB</c> colour (either case), or null for anything else. The core sends the
    /// canonical form; a value that is not it is drawn as a plain cell, never guessed at.
    /// </summary>
    public static uint? Parse(string hex)
    {
        if (hex.Length != HexDigits + 1 || hex[0] != '#')
        {
            return null;
        }
        uint rgb = 0;
        foreach (var c in hex.AsSpan(1))
        {
            var digit = HexDigit(c);
            if (digit < 0)
            {
                return null;
            }
            rgb = (rgb * HexRadix) + (uint)digit;
        }
        return rgb;
    }

    private static int HexDigit(char c) => c switch
    {
        >= '0' and <= '9' => c - '0',
        >= 'a' and <= 'f' => c - 'a' + 10,
        >= 'A' and <= 'F' => c - 'A' + 10,
        _ => -1,
    };
}

/// <summary>Which part of a swatch cell the colour fills.</summary>
public enum SwatchPaint
{
    /// <summary>Not a swatch: the cell's own style paints it.</summary>
    None,
    /// <summary>The whole card.</summary>
    Card,
    /// <summary>Only the well, so the card and its text keep the contrast theme's system colours.</summary>
    Well,
}

/// <summary>The title's colour on a swatch.</summary>
public enum SwatchInk
{
    /// <summary>The theme's own title colour.</summary>
    Theme,
    /// <summary>White, which the core found to read better on this colour.</summary>
    Light,
    /// <summary>Black.</summary>
    Dark,
}

/// <summary>How a cell shows its swatch.</summary>
public static class SwatchLook
{
    /// <summary>
    /// A swatch fills the card and its title takes the ink the core chose against white and black. A
    /// contrast theme puts any plugin colour next to the user's system colours with no contrast promise,
    /// so there the colour fills only the well and the text stays in the theme's colours.
    /// </summary>
    public static (SwatchPaint Paint, SwatchInk Ink) For(GridCell cell, bool highContrast) => cell.Swatch switch
    {
        null => (SwatchPaint.None, SwatchInk.Theme),
        _ when highContrast => (SwatchPaint.Well, SwatchInk.Theme),
        _ => (SwatchPaint.Card, cell.LightInk ? SwatchInk.Light : SwatchInk.Dark),
    };
}
