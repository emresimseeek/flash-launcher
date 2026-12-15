using Flash.Design;
using S = Flash.Design.FlashTokens.Space;

namespace Flash.Kit.Settings;

/// <summary>
/// The settings, What's New and welcome windows' offsets, each a token expression: XAML cannot set a
/// Thickness from a token, so these are applied in code, and nowhere else is a number written.
/// </summary>
public static class SettingsLayout
{
    /// <summary>The window's opening width in epx (times the monitor scale when sized).</summary>
    public const double Width = FlashTokens.Settings.OpenWidth;

    /// <summary>The window's opening height in epx.</summary>
    public const double Height = FlashTokens.Settings.OpenHeight;

    /// <summary>The minimum size.</summary>
    public const double MinWidth = FlashTokens.Settings.Width;

    /// <summary>The page list's width inside the floating sidebar: the pane less its padding and border.</summary>
    public const double SidebarListWidth = SidebarWidth - SidebarPanePadding - SidebarPanePadding - Border - Border;

    /// <summary>The minimum height.</summary>
    public const double MinHeight = FlashTokens.Settings.Height;

    /// <summary>The sidebar's width.</summary>
    public const double SidebarWidth = FlashTokens.Settings.SidebarWidth;

    /// <summary>Space around the sidebar list and between its tile and title.</summary>
    public const double SidebarPadding = S.S;

    /// <summary>The page title's top edge.</summary>
    public const double TitleTop = S.L;

    /// <summary>The page content's inset from the content area's edges.</summary>
    public const double PageInset = S.Xl;

    /// <summary>Space between groups: the generous section gap of Windows 11 Settings.</summary>
    public const double GroupGap = S.Xl;

    /// <summary>Space between a heading and its group.</summary>
    public const double HeadingGap = S.S;

    /// <summary>Space between the detail header and the page's first card, so the title breathes as the Windows 11
    /// Settings title does above its first group.</summary>
    public const double PageTop = S.L;

    /// <summary>A row's inner padding.</summary>
    public const double RowPadding = S.L;

    /// <summary>A card row's top and bottom padding, around its title and description.</summary>
    public const double RowPaddingVertical = S.M;

    /// <summary>The gap between a segmented control's frame and its pills.</summary>
    public const double SegmentInset = FlashTokens.Settings.SegmentInset;

    /// <summary>Space between a filter pill's label and its count.</summary>
    public const double PillGap = S.Xs;

    /// <summary>Space between the Commands page's columns: icon, text, alias, hotkey and switch.</summary>
    public const double ColumnGap = S.M;

    /// <summary>The inset of a list's rows inside its card, so a row's hover fill keeps clear of the card's corners.</summary>
    public const double ListInset = S.Xs;

    /// <summary>Space between controls in a row.</summary>
    public const double ControlGap = S.S;

    /// <summary>A button's horizontal padding.</summary>
    public const double ButtonPadding = S.M;

    /// <summary>A text field's padding.</summary>
    public const double FieldPadding = S.S;

    /// <summary>A sheet's padding.</summary>
    public const double SheetPadding = S.Xl;

    /// <summary>Space between a sheet's fields.</summary>
    public const double SheetSpacing = S.M;

    /// <summary>The border width of cards, controls and sheets.</summary>
    public const double Border = FlashTokens.Launcher.DividerWidth;

    /// <summary>The switch knob's inset from its track's outer edge, inside the track's border.</summary>
    public const double SwitchInset = S.Xs - Border;

    /// <summary>The keycap's horizontal padding.</summary>
    public const double KeycapPadding = S.Xs;

    /// <summary>Label to keycap and keycap to keycap.</summary>
    public const double KeycapGap = S.Xs;

    /// <summary>The release notes' line spacing.</summary>
    public const double NotesLineGap = S.S;

    /// <summary>The bullet to text gap and a blank line's height in the notes.</summary>
    public const double NotesBullet = S.Xs;

    /// <summary>The Plugins page's list column.</summary>
    public const double PluginsListWidth = FlashTokens.Settings.PluginsListWidth;

    /// <summary>A plugin's icon in the list: the sidebar tile's size, so both lists line up.</summary>
    public const double PluginIconSize = FlashTokens.Settings.SidebarIconSize;

    /// <summary>Between the list column and the detail column.</summary>
    public const double PaneGap = S.L;

    /// <summary>Inside a pane: around its sections and the list's header and footer.</summary>
    public const double PanePadding = S.L;

    /// <summary>Between the parts of a pane's section.</summary>
    public const double SectionGap = S.S;

    /// <summary>The floating sidebar's distance from the window's top, left and bottom edges.</summary>
    public const double SidebarInset = FlashTokens.Settings.SidebarInset;

    /// <summary>Inside the sidebar pane: around its brand line, account card and page list.</summary>
    public const double SidebarPanePadding = S.S;

    /// <summary>The brand line's height: the detail header's, so the mark sits level with the back and
    /// forward capsule, less the sidebar's inset above it.</summary>
    public const double BrandHeight = FlashTokens.Settings.DetailHeaderHeight - SidebarInset;

    /// <summary>The mark to title gap in the brand line, and the avatar to name gap in the account card.</summary>
    public const double BrandGap = S.S;

    /// <summary>Below the account card, before the first group label.</summary>
    public const double AccountGap = S.S;

    /// <summary>The capsule's distance from the sidebar, and the capsule to title gap.</summary>
    public const double HeaderGap = S.M;

    /// <summary>The widest a page's cards run; a wider pane centres them.</summary>
    public const double ContentMaxWidth = FlashTokens.Settings.ContentMaxWidth;

    /// <summary>The What's New and welcome windows' size (the welcome has no tokens of its own yet).</summary>
    public const double SmallWidth = FlashTokens.WhatsNew.Width;

    /// <summary>The widest a release-notes line runs: the small window less its two page insets.</summary>
    public const double NotesTextMaxWidth = SmallWidth - PageInset - PageInset;

    /// <summary>Their height.</summary>
    public const double SmallHeight = FlashTokens.WhatsNew.Height;
}
