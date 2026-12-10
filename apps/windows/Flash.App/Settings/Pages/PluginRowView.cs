using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Flash.App.Settings.Pages;

/// <summary>
/// One recycled row of the Plugins list, built once into the empty grid its container's template holds and
/// rebound to another plugin as the list scrolls: the icon (the plugin's own picture, else the plugins
/// glyph), the name, the status with its mark, and the enable switch.
/// </summary>
internal sealed class PluginRowView
{
    private readonly Image _image = new() { Width = SettingsLayout.PluginIconSize, Height = SettingsLayout.PluginIconSize };
    private readonly Border _tile;
    private readonly TextBlock _name = new()
    {
        Style = SettingsUi.StyleOf("SettingsRowText"),
        TextTrimming = TextTrimming.CharacterEllipsis,
        TextWrapping = TextWrapping.NoWrap,
    };
    private readonly TextBlock _status = new();
    private readonly RowIconView _mark;
    private readonly ToggleButton _switch;
    private readonly SelectorItem _container;

    /// <summary>Builds the row's parts into <paramref name="grid"/>, the root of <paramref name="container"/>'s
    /// template; <paramref name="toggled"/> gets the row index and the switch's new state.</summary>
    public PluginRowView(SelectorItem container, Grid grid, Action<int, bool> toggled)
    {
        _container = container;
        _tile = new Border
        {
            Style = SettingsUi.StyleOf("SettingsTile"),
            Child = new Viewbox
            {
                Width = Flash.Design.FlashTokens.Font.Size.Keycap,
                Height = Flash.Design.FlashTokens.Font.Size.Keycap,
                Child = new SymbolIcon { Symbol = Symbol.AllApps, Style = SettingsUi.StyleOf("SettingsTileGlyph") },
            },
        };
        // The picture fails over to the glyph: a missing or broken file still leaves the row its icon.
        _image.ImageFailed += (_, _) => ShowTile(isShown: true);
        var icon = new Grid { VerticalAlignment = VerticalAlignment.Center };
        icon.Children.Add(_tile);
        icon.Children.Add(_image);
        AutomationProperties.SetAccessibilityView(icon, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);

        _mark = new RowIconView(_status, SettingsLayout.KeycapGap);
        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Margin = new Thickness(SettingsLayout.SectionGap, 0, SettingsLayout.SectionGap, 0) };
        text.Children.Add(_name);
        text.Children.Add(_mark.Root);

        _switch = SettingsUi.Switch(false, "Enabled", on => toggled(Index, on), "flash.plugins.row.enabled");

        grid.Margin = new Thickness(SettingsLayout.SectionGap, 0, SettingsLayout.SectionGap, 0);
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(icon);
        Grid.SetColumn(text, 1);
        grid.Children.Add(text);
        _switch.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(_switch, 2);
        grid.Children.Add(_switch);
    }

    /// <summary>The index into the list's rows this view shows now.</summary>
    public int Index { get; private set; } = -1;

    /// <summary>Shows <paramref name="row"/>; <paramref name="picture"/> gives its icon's decoded picture.</summary>
    public void Bind(int index, PluginRow row, bool isSelected, Func<string, BitmapImage?> picture)
    {
        Index = index;
        _name.Text = row.Title;
        _status.Text = row.Status;
        _switch.Visibility = row.HasSwitch ? Visibility.Visible : Visibility.Collapsed;
        _switch.IsChecked = row.IsOn;
        AutomationProperties.SetName(_switch, $"Enable {row.Title}");
        // The container is what a screen reader lands on; a rebind in place must rename it too.
        AutomationProperties.SetName(_container, $"{row.Title}, {row.Status}");
        var source = row.IconPath.Length > 0 ? picture(row.IconPath) : null;
        _image.Source = source;
        ShowTile(isShown: source is null);
        _mark.Bind(PluginListModel.IconOf(row.Tone), isSelected);
        SetSelected(isSelected);
    }

    /// <summary>Recolours the secondary parts for the selection fill.</summary>
    public void SetSelected(bool isSelected)
    {
        _status.Style = SettingsUi.StyleOf(isSelected ? "PluginGridSubtitleSelectedStyle" : "PluginGridSubtitleStyle");
        _mark.SetSelected(isSelected);
    }

    private void ShowTile(bool isShown)
    {
        _tile.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
        _image.Visibility = isShown ? Visibility.Collapsed : Visibility.Visible;
    }
}
