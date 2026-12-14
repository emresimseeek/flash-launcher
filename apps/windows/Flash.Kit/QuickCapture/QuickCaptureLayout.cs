using Flash.Design;
using Flash.Kit.Launcher;

namespace Flash.Kit.QuickCapture;

/// <summary>A width and height in effective pixels.</summary>
public readonly record struct CaptureSize(double Width, double Height);

/// <summary>The measured bars: the tools strip, the actions strip, and the swatches when open with the colour button's centre down the tools strip.</summary>
public sealed record QuickCaptureBars(CaptureSize Tools, CaptureSize Actions, CaptureSize? Swatches, double ColorButtonCenterY);

/// <summary>Where each bar's top-left goes on the canvas.</summary>
public sealed record QuickCaptureBarPlacement(CapturePoint Tools, CapturePoint Actions, CapturePoint? Swatches);

/// <summary>
/// Where the floating bars and labels sit around the selection: they prefer the Mac's places (tools to the
/// right, actions below, swatches left of the tools) and flip or tuck inside so none leaves the screen.
/// </summary>
public static class QuickCaptureLayout
{
    /// <summary>Space between the selection and a bar.</summary>
    public const double Gap = FlashTokens.QuickCapture.ToolbarGap;

    /// <summary>Space every bar keeps from the screen edge.</summary>
    public const double ScreenMargin = FlashTokens.QuickCapture.ToolbarScreenMargin;

    /// <summary>The hint's distance from the top of the screen.</summary>
    public const double HintTop = FlashTokens.QuickCapture.HintTopInset;

    /// <summary>Places the bars for <paramref name="selection"/> on a canvas of <paramref name="canvas"/>.</summary>
    public static QuickCaptureBarPlacement Place(CaptureRect selection, CaptureSize canvas, QuickCaptureBars bars)
    {
        var tools = bars.Tools;
        double toolsX;
        if (selection.Right + Gap + tools.Width <= canvas.Width - ScreenMargin)
        {
            toolsX = selection.Right + Gap;
        }
        else if (selection.X - Gap - tools.Width >= ScreenMargin)
        {
            toolsX = selection.X - Gap - tools.Width;
        }
        else
        {
            toolsX = Fit(selection.Right - tools.Width - Gap, tools.Width, canvas.Width);
        }
        // The tools strip ends level with the selection's bottom, beside the actions strip below it.
        var toolsY = Fit(selection.Bottom - tools.Height, tools.Height, canvas.Height);

        var actions = bars.Actions;
        double actionsY;
        if (selection.Bottom + Gap + actions.Height <= canvas.Height - ScreenMargin)
        {
            actionsY = selection.Bottom + Gap;
        }
        else if (selection.Y - Gap - actions.Height >= ScreenMargin)
        {
            actionsY = selection.Y - Gap - actions.Height;
        }
        else
        {
            actionsY = Fit(selection.Bottom - Gap - actions.Height, actions.Height, canvas.Height);
        }
        var actionsX = Fit(selection.Right - actions.Width, actions.Width, canvas.Width);

        CapturePoint? swatches = null;
        if (bars.Swatches is { } pop)
        {
            var leftOfTools = toolsX - Gap - pop.Width;
            var popX = leftOfTools >= ScreenMargin ? leftOfTools : Math.Min(canvas.Width - ScreenMargin - pop.Width, toolsX + tools.Width + Gap);
            var popY = Fit(toolsY + bars.ColorButtonCenterY - (pop.Height / 2), pop.Height, canvas.Height);
            swatches = new CapturePoint(Math.Round(popX), Math.Round(popY));
        }
        return new QuickCaptureBarPlacement(
            new CapturePoint(Math.Round(toolsX), Math.Round(toolsY)),
            new CapturePoint(Math.Round(actionsX), Math.Round(actionsY)),
            swatches);
    }

    /// <summary>The size badge's top-left: above the selection's top-left corner, or just inside it near the top of the screen.</summary>
    public static CapturePoint PlaceBadge(CaptureRect selection, CaptureSize canvas, CaptureSize badge)
    {
        var above = selection.Y - Gap - badge.Height;
        var y = above >= ScreenMargin ? above : Math.Max(ScreenMargin, selection.Y + Gap);
        return new CapturePoint(Math.Round(Fit(selection.X, badge.Width, canvas.Width)), Math.Round(y));
    }

    /// <summary>The hint's top-left: centred near the top of the screen.</summary>
    public static CapturePoint PlaceHint(CaptureSize canvas, CaptureSize hint) =>
        new(Math.Round((canvas.Width - hint.Width) / 2), HintTop);

    /// <summary>The size badge's words: pixel size, then what the release, double-click or tool does.</summary>
    public static string BadgeText(QuickCaptureSnapshot snapshot, PixelRect pixels, bool isSelecting)
    {
        var size = $"{pixels.Width} × {pixels.Height} px";
        if (isSelecting)
        {
            return snapshot.Flags.IsInstantText ? $"{size}  ·  Release to Copy Text"
                : snapshot.Flags.IsInstantCopy ? $"{size}  ·  Release to Copy"
                : size;
        }
        return snapshot.Tool == QuickCaptureTool.Select
            ? $"{size}  ·  Double-click or Enter Copy"
            : $"{size}  ·  {QuickCaptureTitles.Of(snapshot.Tool)}  ·  {(int)Math.Round(snapshot.Style.Thickness)} pt";
    }

    /// <summary>The hint shown before a selection exists.</summary>
    public static string HintText(bool isInstantCopy) => isInstantCopy
        ? "Drag to select area to copy  ·  A Full Screen  ·  Esc Cancel"
        : "Drag to select area  ·  A Full Screen  ·  Esc Cancel";

    /// <summary>The hint for <paramref name="flags"/>: Screen OCR asks for the text, not the area.</summary>
    public static string HintText(QuickCaptureFlags flags) => flags.IsInstantText
        ? "Drag over the text to copy  ·  A Full Screen  ·  Esc Cancel"
        : HintText(flags.IsInstantCopy);

    private static double Fit(double position, double length, double extent) =>
        Math.Max(ScreenMargin, Math.Min(extent - ScreenMargin - length, position));
}
