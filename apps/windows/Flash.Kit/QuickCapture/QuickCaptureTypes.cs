using Flash.Design;

namespace Flash.Kit.QuickCapture;

/// <summary>The tool the pointer draws with; <see cref="Select"/> moves and resizes the selection.</summary>
public enum QuickCaptureTool
{
    /// <summary>Move or resize the selection.</summary>
    Select,
    /// <summary>Freehand stroke.</summary>
    Pen,
    /// <summary>Straight line.</summary>
    Line,
    /// <summary>Line with an arrow head at its end.</summary>
    Arrow,
    /// <summary>Outlined rectangle.</summary>
    Rectangle,
    /// <summary>Highlighter stroke.</summary>
    Marker,
    /// <summary>A typed note.</summary>
    Text,
    /// <summary>Pixelated redaction box.</summary>
    Blur,
}

/// <summary>An ink choice for annotations; <see cref="QuickCaptureInks"/> gives each its colour.</summary>
public enum QuickCaptureInk
{
    /// <summary>Red.</summary>
    Crimson,
    /// <summary>Amber.</summary>
    Amber,
    /// <summary>Green.</summary>
    Emerald,
    /// <summary>Blue.</summary>
    Sky,
    /// <summary>White.</summary>
    Champagne,
    /// <summary>Black.</summary>
    Black,
}

/// <summary>An export or close button on the actions bar, in its left-to-right order.</summary>
public enum QuickCaptureAction
{
    /// <summary>Copy the image to the clipboard.</summary>
    Copy,
    /// <summary>Save the image as a PNG file.</summary>
    Save,
    /// <summary>Pin the image on screen.</summary>
    Pin,
    /// <summary>Copy the selection's text.</summary>
    Ocr,
    /// <summary>Cancel the capture.</summary>
    Close,
}

/// <summary>One of the eight resize handles around the selection.</summary>
public enum QuickCaptureHandle
{
    /// <summary>Top-left corner.</summary>
    TopLeft,
    /// <summary>Top edge middle.</summary>
    Top,
    /// <summary>Top-right corner.</summary>
    TopRight,
    /// <summary>Right edge middle.</summary>
    Right,
    /// <summary>Bottom-right corner.</summary>
    BottomRight,
    /// <summary>Bottom edge middle.</summary>
    Bottom,
    /// <summary>Bottom-left corner.</summary>
    BottomLeft,
    /// <summary>Left edge middle.</summary>
    Left,
}

/// <summary>What an annotation draws.</summary>
public enum QuickCaptureMark
{
    /// <summary>Freehand stroke through its points.</summary>
    Pen,
    /// <summary>Highlighter stroke through its points.</summary>
    Marker,
    /// <summary>Line from its first point to its second.</summary>
    Line,
    /// <summary>Arrow from its first point to its second.</summary>
    Arrow,
    /// <summary>Rectangle spanned by its two points.</summary>
    Rectangle,
    /// <summary>Pixelated box spanned by its two points.</summary>
    Blur,
    /// <summary>Text whose top-left is its one point.</summary>
    Text,
}

/// <summary>The ink and stroke thickness (effective pixels) an annotation was drawn with.</summary>
public readonly record struct QuickCaptureStyle(QuickCaptureInk Ink, double Thickness);

/// <summary>One committed or in-progress annotation in canvas coordinates; <see cref="Text"/> is empty but for text.</summary>
public sealed record QuickCaptureAnnotation(QuickCaptureMark Mark, IReadOnlyList<CapturePoint> Points, QuickCaptureStyle Style, string Text = "")
{
    /// <summary>The box two-point marks span (rectangle, blur); the first point alone for the others.</summary>
    public CaptureRect Box => Points.Count >= 2 ? CaptureRect.Between(Points[0], Points[^1]) : new CaptureRect(Points[0].X, Points[0].Y, 0, 0);

    /// <summary>Whether the mark is drawn into the image pixels (and so previewed there) rather than as a vector shape.</summary>
    public bool IsRaster => Mark is QuickCaptureMark.Blur or QuickCaptureMark.Marker;

    /// <summary>The font size of a text mark, which follows the thickness it was typed at.</summary>
    public double FontSize => QuickCaptureLimits.TextFontSize(Style.Thickness);
}

/// <summary>The colour of each ink as 0xRRGGBB, the same on light and dark screens because it marks the image, not the chrome.</summary>
public static class QuickCaptureInks
{
    /// <summary>The ink's colour.</summary>
    public static uint Rgb(QuickCaptureInk ink) => ink switch
    {
        QuickCaptureInk.Crimson => FlashTokens.Color.QuickCapture.InkCrimson.Light,
        QuickCaptureInk.Amber => FlashTokens.Color.QuickCapture.InkAmber.Light,
        QuickCaptureInk.Emerald => FlashTokens.Color.QuickCapture.InkEmerald.Light,
        QuickCaptureInk.Sky => FlashTokens.Color.QuickCapture.InkSky.Light,
        QuickCaptureInk.Champagne => FlashTokens.Color.QuickCapture.InkChampagne.Light,
        _ => FlashTokens.Color.QuickCapture.InkBlack.Light,
    };

    /// <summary>The ink after <paramref name="ink"/>, wrapping from the last to the first.</summary>
    public static QuickCaptureInk Next(QuickCaptureInk ink) =>
        (QuickCaptureInk)(((int)ink + 1) % Enum.GetValues<QuickCaptureInk>().Length);

    /// <summary>The name a tooltip shows.</summary>
    public static string Title(QuickCaptureInk ink) => ink switch
    {
        QuickCaptureInk.Crimson => "Red",
        QuickCaptureInk.Amber => "Amber",
        QuickCaptureInk.Emerald => "Green",
        QuickCaptureInk.Sky => "Blue",
        QuickCaptureInk.Champagne => "White",
        _ => "Black",
    };
}

/// <summary>The words each tool and action shows, the Mac's words with Ctrl for Command.</summary>
public static class QuickCaptureTitles
{
    /// <summary>The seven drawing tools in toolbar order, keys 1 to 7.</summary>
    public static IReadOnlyList<QuickCaptureTool> DrawingTools { get; } = new[]
    {
        QuickCaptureTool.Pen, QuickCaptureTool.Line, QuickCaptureTool.Arrow, QuickCaptureTool.Rectangle,
        QuickCaptureTool.Marker, QuickCaptureTool.Text, QuickCaptureTool.Blur,
    };

    /// <summary>The tool's tooltip and badge name.</summary>
    public static string Of(QuickCaptureTool tool) => tool switch
    {
        QuickCaptureTool.Pen => "Pen (1)",
        QuickCaptureTool.Line => "Line (2)",
        QuickCaptureTool.Arrow => "Arrow (3)",
        QuickCaptureTool.Rectangle => "Rectangle (4)",
        QuickCaptureTool.Marker => "Highlighter (5)",
        QuickCaptureTool.Text => "Text (6)",
        QuickCaptureTool.Blur => "Blur / Pixelate (7)",
        _ => "Move / Resize",
    };

    /// <summary>The button label; Close shows only its symbol.</summary>
    public static string Of(QuickCaptureAction action) => action switch
    {
        QuickCaptureAction.Copy => nameof(QuickCaptureAction.Copy),
        QuickCaptureAction.Save => "Save",
        QuickCaptureAction.Pin => nameof(QuickCaptureAction.Pin),
        QuickCaptureAction.Ocr => "OCR",
        _ => "",
    };

    /// <summary>The button tooltip with its shortcut.</summary>
    public static string Tooltip(QuickCaptureAction action) => action switch
    {
        QuickCaptureAction.Copy => "Copy to Clipboard (Ctrl+C / Enter)",
        QuickCaptureAction.Save => "Save PNG… (Ctrl+S)",
        QuickCaptureAction.Pin => "Pin to Screen (Ctrl+P)",
        QuickCaptureAction.Ocr => "Copy Text via OCR (Ctrl+O)",
        _ => "Cancel (Esc)",
    };

    /// <summary>The colour button's tooltip.</summary>
    public static string InkTooltip(QuickCaptureInk ink, double thickness) =>
        $"Color: {QuickCaptureInks.Title(ink)} · {(int)Math.Round(thickness)} pt (C / Scroll)";

    /// <summary>The undo button's tooltip.</summary>
    public const string Undo = "Undo (Ctrl+Z)";

    /// <summary>The redo button's tooltip.</summary>
    public const string Redo = "Redo (Ctrl+Shift+Z)";
}
