using Flash.App.Settings;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App;

/// <summary>
/// A plugin row's semantic icon left of a card's title. A plugin names icons the Symbol enum lacks (a
/// thermometer, a drop), so this is the one place an icon is drawn from the system icon font: the glyph
/// always comes from the Kit's table, never from a literal, and the colours from the token styles.
/// </summary>
internal sealed class RowIconView
{
    private static readonly Style _secondary = SettingsUi.StyleOf("PluginRowIconStyle");
    private static readonly Style _selected = SettingsUi.StyleOf("PluginRowIconSelectedStyle");
    private static readonly Style[] _tones = [.. Enum.GetNames<MetricTone>().Select(tone => SettingsUi.StyleOf($"PluginRowIcon{tone}Style"))];

    private readonly FontIcon _icon;
    private RowIcon? _row;

    /// <summary>
    /// Places the icon <paramref name="gap"/> before <paramref name="title"/>; the title keeps the rest of the
    /// width. The gap is a margin on the icon, so a hidden icon leaves the title flush.
    /// </summary>
    public RowIconView(TextBlock title, double gap)
    {
        _icon = new FontIcon
        {
            Margin = new Thickness(0, 0, gap, 0),
            Visibility = Visibility.Collapsed,
        };
        // The title says what the card is; the icon only decorates it.
        AutomationProperties.SetAccessibilityView(_icon, AccessibilityView.Raw);
        // A grid, not a horizontal stack: a stack measures the title at infinite width, so it would never trim.
        Root = new Grid();
        Root.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Root.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        Grid.SetColumn(title, 1);
        Root.Children.Add(_icon);
        Root.Children.Add(title);
    }

    /// <summary>The icon and the title, in the place the title had.</summary>
    public Grid Root { get; }

    /// <summary>Whether an icon is shown.</summary>
    public bool Shown => _row is not null;

    public void Bind(RowIcon? icon, bool selected)
    {
        _row = icon;
        _icon.Visibility = icon is null ? Visibility.Collapsed : Visibility.Visible;
        _icon.Glyph = icon?.Glyph ?? "";
        SetSelected(selected);
    }

    public void SetSelected(bool selected)
    {
        if (_row is { } icon)
        {
            _icon.Style = icon.Ink(selected) switch
            {
                RowIconInk.Selected => _selected,
                RowIconInk.Tone when icon.Tone is { } tone => _tones[(int)tone],
                _ => _secondary,
            };
        }
    }
}
