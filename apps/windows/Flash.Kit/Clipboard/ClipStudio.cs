using Flash.Kit.Launcher;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Clipboard;

/// <summary>
/// The clipboard history's studio layout: the list beside the inspector, both as tall as the panel leaves them.
/// The studio panel is taller than the rows other scopes count, so the list fills it to the footer instead of
/// stopping at the standard row count.
/// </summary>
public static class ClipStudio
{
    // The list's share of a studio-wide panel and its bounds, as the Mac app's studio splits it; no design token
    // names them yet.
    private const double ListRatio = 0.37;
    private const double ListMinWidth = 270;
    private const double ListMaxWidth = 350;

    /// <summary>The height the list and the inspector share in a panel <paramref name="panelHeight"/> tall, at
    /// least one row; the standard rows until the panel has been laid out.</summary>
    public static double BodyHeight(double panelHeight) =>
        panelHeight > 0 ? Math.Max(panelHeight - PanelFrame.ListChrome, L.RowHeight) : L.MaxVisibleRows * L.RowHeight;

    /// <summary>The list's width beside the inspector in a panel <paramref name="panelWidth"/> wide: a share of a
    /// panel wider than the launcher, within its bounds; at most the narrowest list in one that is not; that
    /// narrowest list until the panel has been laid out.</summary>
    public static double ListWidth(double panelWidth)
    {
        if (panelWidth <= 0)
        {
            return ListMinWidth;
        }
        return panelWidth > L.Width
            ? Math.Clamp(Math.Floor(panelWidth * ListRatio), ListMinWidth, ListMaxWidth)
            : Math.Min(ListMinWidth, panelWidth);
    }
}
