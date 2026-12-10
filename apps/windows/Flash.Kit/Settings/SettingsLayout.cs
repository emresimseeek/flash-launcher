using Flash.Design;
using S = Flash.Design.FlashTokens.Space;

namespace Flash.Kit.Settings;

/// <summary>
/// The settings, What's New and welcome windows' offsets, each a token expression: XAML cannot set a
/// Thickness from a token, so these are applied in code, and nowhere else is a number written.
/// </summary>
public static class SettingsLayout
{
    /// <summary>The window width in epx (times the monitor scale when sized).</summary>
    public const double Width = FlashTokens.Settings.Width;

    /// <summary>The window height in epx.</summary>
    public const double Height = FlashTokens.Settings.Height;

    /// <summary>The minimum size: the initial size while no minimum token exists.</summary>
    public const double MinWidth = FlashTokens.Settings.Width;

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

    /// <summary>Space between groups.</summary>
    public const double GroupGap = S.L;

    /// <summary>Space between a heading and its group.</summary>
    public const double HeadingGap = S.S;

    /// <summary>A row's inner padding.</summary>
    public const double RowPadding = S.L;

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

    /// <summary>The switch knob's inset in its track: the focus ring's width, which centres the footer-mark
    /// knob in a keycap-high track.</summary>
    public const double SwitchInset = FlashTokens.Launcher.FocusRingWidth;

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

    /// <summary>The What's New and welcome windows' size (the welcome has no tokens of its own yet).</summary>
    public const double SmallWidth = FlashTokens.WhatsNew.Width;

    /// <summary>The widest a release-notes line runs: the small window less its two page insets.</summary>
    public const double NotesTextMaxWidth = SmallWidth - PageInset - PageInset;

    /// <summary>Their height.</summary>
    public const double SmallHeight = FlashTokens.WhatsNew.Height;
}
