using Flash.Design;
using A = Flash.Design.FlashTokens.Actions;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Launcher;

/// <summary>The actions panel's offsets, each a token expression.</summary>
public static class ActionsPanelLayout
{
    /// <summary>The panel's width.</summary>
    public const double Width = A.Width;

    /// <summary>Its distance from the launcher's right edge and from the top of the launcher's footer.</summary>
    public const double Offset = A.Offset;

    /// <summary>Space above the header.</summary>
    public const double TopPadding = FlashTokens.Space.S;

    /// <summary>The header's height.</summary>
    public const double HeaderHeight = L.SectionHeaderHeight;

    /// <summary>The header's left edge.</summary>
    public const double HeaderLeft = L.ContentInset;

    /// <summary>The items' inset from the panel's sides and the space below the last item.</summary>
    public const double ItemInset = L.RowInset;

    /// <summary>One item's height.</summary>
    public const double ItemHeight = A.ItemHeight;

    /// <summary>An item's title from the item's left edge.</summary>
    public const double ItemTitleLeft = L.ContentInset - L.RowInset;

    /// <summary>The filter field's height, at the bottom under a divider.</summary>
    public const double FilterHeight = A.FilterHeight;

    /// <summary>The divider and border width.</summary>
    public const double Divider = L.DividerWidth;

    /// <summary>The filter text's left edge.</summary>
    public const double FilterLeft = L.ContentInset;

    /// <summary>The panel's height for <paramref name="items"/> items.</summary>
    public static double Height(int items) =>
        Divider + TopPadding + HeaderHeight + (items * ItemHeight) + ItemInset + Divider + FilterHeight + Divider;
}
