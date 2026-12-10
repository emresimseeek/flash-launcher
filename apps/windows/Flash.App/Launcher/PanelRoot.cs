using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher;

/// <summary>
/// The panel's root grid. A plain Grid has no automation peer, so its automation id never reaches the
/// UI Automation tree; this one returns the framework element peer, with no look of its own.
/// </summary>
public sealed partial class PanelRoot : Grid
{
    /// <inheritdoc />
    protected override AutomationPeer OnCreateAutomationPeer() => new FrameworkElementAutomationPeer(this);
}

/// <summary>A grid that is one named part of the panel (the search row, a divider, the header slot,
/// the footer, the keycap): like the root, it only adds a peer, so the part's automation id and bounds
/// reach UI Automation. Border is sealed, so parts that draw a fill or an edge are grids too.</summary>
public sealed partial class PartGrid : Grid
{
    /// <inheritdoc />
    protected override AutomationPeer OnCreateAutomationPeer() => new FrameworkElementAutomationPeer(this);
}
