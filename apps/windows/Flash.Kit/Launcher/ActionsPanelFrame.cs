using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Launcher;

/// <summary>Where the actions panel goes, in the launcher's own units, from the launcher's top left.</summary>
/// <param name="X">The left edge.</param>
/// <param name="Y">The top edge; negative when the panel extends above the launcher.</param>
/// <param name="Width">The width.</param>
/// <param name="Height">The height.</param>
public readonly record struct PanelPlace(double X, double Y, double Width, double Height);

/// <summary>Places the actions panel from the launcher's size.</summary>
public static class ActionsPanelFrame
{
    /// <summary>The panel's place: its right edge <see cref="ActionsPanelLayout.Offset"/> inside the launcher's
    /// right edge, its bottom the same distance above the footer; it may extend above the launcher.</summary>
    public static PanelPlace Place(double launcherWidth, double launcherHeight, int items)
    {
        var height = ActionsPanelLayout.Height(items);
        return new PanelPlace(
            launcherWidth - ActionsPanelLayout.Offset - ActionsPanelLayout.Width,
            launcherHeight - L.FooterHeight - ActionsPanelLayout.Offset - height,
            ActionsPanelLayout.Width,
            height);
    }
}
