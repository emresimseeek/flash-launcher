using Flash.App.Launcher;
using Flash.App.Settings;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App;

/// <summary>
/// A plugin row's semantic icon: left of a card's title or a chip's label, or on its own. A plugin names
/// icons the Symbol enum lacks (a thermometer, a drop), so this is the one place an icon is drawn from the
/// system icon font: the glyph always comes from the Kit's table, never from a literal, and the colours from
/// the token styles or a token colour the Kit picked.
/// </summary>
internal sealed class RowIconView
{
    private static readonly Style _secondary = SettingsUi.StyleOf("PluginRowIconStyle");
    private static readonly Style _primary = SettingsUi.StyleOf("PluginRowIconPrimaryStyle");
    private static readonly Style _selected = SettingsUi.StyleOf("PluginRowIconSelectedStyle");
    private static readonly Style[] _tones = [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"PluginRowIcon{tone}Style"))];

    private readonly FontIcon _icon;
    private readonly bool _shouldCollapseRoot;
    private RowIcon? _row;

    /// <summary>
    /// Places the icon <paramref name="gap"/> before <paramref name="title"/>; the title keeps the rest of the
    /// width. The gap is a margin on the icon, so a hidden icon leaves the title flush. A
    /// <paramref name="size"/> sets the icon's size over its style's, for a title of another size.
    /// </summary>
    public RowIconView(TextBlock title, double gap, double? size = null)
        : this(new Thickness(0, 0, gap, 0))
    {
        if (size is { } fontSize)
        {
            _icon.FontSize = fontSize;
        }
        // A grid, not a horizontal stack: a stack measures the title at infinite width, so it would never trim.
        Root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(title, 1);
        Root.Children.Add(title);
    }

    /// <summary>
    /// An icon on its own at <paramref name="size"/>. With <paramref name="shouldKeepSlot"/> it holds its
    /// width with no icon, so rows with and without one keep their columns in line; otherwise it collapses,
    /// so a stack leaves no gap for it.
    /// </summary>
    public RowIconView(double size, bool shouldKeepSlot = false)
        : this(new Thickness(0))
    {
        _icon.FontSize = size;
        _icon.HorizontalAlignment = HorizontalAlignment.Center;
        _shouldCollapseRoot = !shouldKeepSlot;
        if (shouldKeepSlot)
        {
            Root.Width = size;
        }
        else
        {
            Root.Visibility = Visibility.Collapsed;
        }
    }

    private RowIconView(Thickness margin)
    {
        _icon = new FontIcon
        {
            Margin = margin,
            Visibility = Visibility.Collapsed,
        };
        // What the icon stands beside says what the row is; the icon only decorates it.
        AutomationProperties.SetAccessibilityView(_icon, AccessibilityView.Raw);
        Root = new Grid();
        Root.Children.Add(_icon);
    }

    /// <summary>The icon, with the title when it has one, in the place the title had.</summary>
    public Grid Root { get; }

    /// <summary>Whether an icon is shown.</summary>
    public bool Shown => _row is not null;

    public void Bind(RowIcon? icon, bool selected)
    {
        _row = icon;
        _icon.Visibility = icon is null ? Visibility.Collapsed : Visibility.Visible;
        if (_shouldCollapseRoot)
        {
            Root.Visibility = _icon.Visibility;
        }
        _icon.Glyph = icon?.Glyph ?? "";
        SetSelected(selected);
    }

    public void SetSelected(bool selected)
    {
        if (_row is not { } icon)
        {
            return;
        }
        var ink = icon.Ink(selected);
        _icon.Style = ink switch
        {
            RowIconInk.Selected => _selected,
            RowIconInk.Tone when icon.Tone is { } tone => _tones[(int)tone],
            RowIconInk.Primary => _primary,
            _ => _secondary,
        };
        // A painted colour is the icon's own brush, over its style's; any other ink clears it so the style's
        // theme brush shows again.
        VisualPaint.Paint(_icon, IconElement.ForegroundProperty, ink == RowIconInk.Painted ? icon.Rgb : null);
    }
}
