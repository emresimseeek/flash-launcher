using Flash.Design;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Launcher;

/// <summary>
/// Offsets the launcher needs that no token holds directly. The anatomy measures x from the window's
/// left edge, but a row's content sits inside a frame inset by the row inset, and XAML cannot subtract
/// resources, so each offset is computed here from the tokens and nowhere else.
/// </summary>
public static class LauncherLayout
{
    /// <summary>A row icon's left edge inside the row frame.</summary>
    public const double RowIconLeft = L.ContentInset - L.RowInset;

    /// <summary>A row title's left edge inside the row frame.</summary>
    public const double RowTitleLeft = L.TitleInset - L.RowInset;

    /// <summary>The gap between a row icon's right edge and the title.</summary>
    public const double RowIconToTitle = L.TitleInset - L.ContentInset - L.RowIconSize;

    /// <summary>The kind label's right gap inside the row frame.</summary>
    public const double RowKindRight = L.ContentInset - L.RowInset;

    /// <summary>From the kind label to the Ctrl+digit keycap column, as the Mac's number gap.</summary>
    public const double RowNumberGap = FlashTokens.Space.S;

    /// <summary>The kind label's right gap inside the row frame while the row keeps a Ctrl+digit column.</summary>
    public const double RowKindRightWithDigits = RowKindRight + RowNumberGap + FlashTokens.Launcher.RowKeycapWidth;

    /// <summary>The search text's left edge from the window edge.</summary>
    public const double SearchFieldLeft = L.TitleInset;

    /// <summary>The gap between the search mark's right edge and the field.</summary>
    public const double SearchMarkToField = L.TitleInset - L.ContentInset - L.SearchIconSize;

    /// <summary>Space between the last row and the footer divider; until it is measured it is the small space.</summary>
    public const double ListBottomPadding = FlashTokens.Space.S;

    /// <summary>Label to keycap and keycap to keycap in the footer.</summary>
    public const double KeycapGap = FlashTokens.Space.Xs;

    /// <summary>The footer button's horizontal padding.</summary>
    public const double FooterButtonPadding = FlashTokens.Space.S;

    /// <summary>The space on each side of the footer's separator.</summary>
    public const double FooterSeparatorGap = FlashTokens.Space.S;

    /// <summary>The space between the Enter action's keycap and the Ctrl+Enter words; the anatomy has no
    /// row for those words yet, so it is the medium space the Mac's footer leaves there.</summary>
    public const double FooterAlternateGap = FlashTokens.Space.M;

    /// <summary>The keycap's horizontal padding.</summary>
    public const double KeycapPadding = FlashTokens.Space.Xs;
}
