using System.Collections.ObjectModel;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.System;

namespace Flash.App.Settings.Pages;

/// <summary>The list column: the header with the install buttons, the search, the virtualized list of
/// installed plugins and the Media Controller switches under it, as the Mac app places them.</summary>
internal sealed partial class PluginsPage
{
    private readonly StackPanel _header = new() { Spacing = SettingsLayout.SectionGap };
    private readonly TextBox _search = SettingsUi.Field("", "Search plugins", "flash.plugins.search");
    private readonly ListView _list = new();
    private readonly TextBlock _empty = SettingsUi.Note(null);
    private readonly Dictionary<Grid, PluginRowView> _rows = [];
    private readonly Dictionary<string, BitmapImage> _pictures = new(StringComparer.Ordinal);
    private readonly HashSet<string> _brokenPictures = new(StringComparer.Ordinal);
    private (int Index, string Id)[] _shown = [];
    private bool? _wasDeveloperMode;
    private bool _isSyncingSelection;
    private string? _scrolledToId;

    private Border BuildRail()
    {
        var rail = new Grid { Padding = new Thickness(SettingsLayout.PanePadding), RowSpacing = SettingsLayout.SectionGap };
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        // The list takes the height the rest leaves, so it scrolls and virtualizes inside the column.
        rail.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });

        rail.Children.Add(_header);

        _search.TextChanged += (_, _) => OnSearchChanged();
        _search.KeyDown += OnSearchKey;
        _search.MinWidth = 0;
        Grid.SetRow(_search, 1);
        rail.Children.Add(_search);

        _list.ItemTemplate = SettingsUi.TemplateOf("PluginGridLineTemplate");
        _list.ItemContainerStyle = SettingsUi.StyleOf("SettingsListItem");
        _list.SelectionMode = ListViewSelectionMode.Single;
        AutomationProperties.SetAutomationId(_list, "flash.plugins.list");
        AutomationProperties.SetName(_list, "Installed plugins");
        _list.ContainerContentChanging += OnRowShown;
        _list.SelectionChanged += (_, _) => OnRowPicked();
        var listArea = new Grid();
        listArea.Children.Add(_list);
        listArea.Children.Add(_empty);
        Grid.SetRow(listArea, 2);
        rail.Children.Add(listArea);

        if (_media is { } media)
        {
            rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            rail.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var divider = new Border { Style = SettingsUi.StyleOf("SettingsDivider") };
            Grid.SetRow(divider, 3);
            rail.Children.Add(divider);
            var footer = new StackPanel { Spacing = SettingsLayout.SectionGap };
            footer.Children.Add(Subheading("Media Controller"));
            _traySwitch = SettingsUi.Switch(media.IsTrayEnabled, "Tray Player", on => media.IsTrayEnabled = on, "flash.plugins.mediaTray");
            _lyricsSwitch = SettingsUi.Switch(media.ShowsLyrics, "Synced Lyrics", on => media.ShowsLyrics = on, "flash.plugins.mediaLyrics");
            footer.Children.Add(SwitchLine("Tray Player", _traySwitch));
            footer.Children.Add(SwitchLine("Synced Lyrics", _lyricsSwitch));
            Grid.SetRow(footer, 4);
            rail.Children.Add(footer);
        }

        return new Border
        {
            Style = SettingsUi.StyleOf("SettingsCard"),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = rail,
        };
    }

    // The list column's headings sit at the level of the plugin name in the detail column, so a screen
    // reader's heading list shows the two columns side by side.
    private static TextBlock Subheading(string text)
    {
        var heading = SettingsUi.Text(text, "SettingsSubheading");
        AutomationProperties.SetHeadingLevel(heading, AutomationHeadingLevel.Level2);
        return heading;
    }

    // A label with its switch at the far end, for a column too narrow for a settings row's padding.
    private static Grid SwitchLine(string label, UIElement toggle)
    {
        var line = new Grid();
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        line.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var text = SettingsUi.Text(label);
        text.VerticalAlignment = VerticalAlignment.Center;
        line.Children.Add(text);
        if (toggle is FrameworkElement element)
        {
            element.HorizontalAlignment = HorizontalAlignment.Right;
            element.VerticalAlignment = VerticalAlignment.Center;
            Grid.SetColumn(element, 1);
            line.Children.Add(element);
        }
        return line;
    }

    // The header changes only with Developer Mode; the rows on screen are rebound in place unless the
    // shown plugins themselves changed, so a reload keeps the list's scroll position.
    private void RefreshRail()
    {
        if (_wasDeveloperMode != _model.IsDeveloperMode)
        {
            _wasDeveloperMode = _model.IsDeveloperMode;
            BuildHeader();
        }
        if (SameShown())
        {
            foreach (var view in _rows.Values)
            {
                if (view.Index >= 0 && view.Index < _model.List.Rows.Count)
                {
                    view.Bind(view.Index, _model.List.Rows[view.Index], view.Index == SelectedRowIndex(), Picture);
                }
            }
            SyncSelection();
        }
        else
        {
            ShowRows();
        }
        ShowEmptyText();
    }

    private void ShowEmptyText()
    {
        _empty.Text = _model.List.EmptyText(_model.IsDeveloperMode) ?? "";
        _empty.Visibility = _empty.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    private void BuildHeader()
    {
        _header.Children.Clear();
        _header.Children.Add(Subheading("Installed"));
        if (_model.IsDeveloperMode)
        {
            _header.Children.Add(SettingsUi.Buttons(
                SettingsUi.Button("Folder…", OnInstallFolderClicked, automationId: "flash.plugins.install"),
                SettingsUi.Button("Git…", OpenGitSheet, automationId: "flash.plugins.installGit"),
                SettingsUi.Button("New…", OpenCreateSheet, automationId: "flash.plugins.create")));
        }
    }

    private void OnSearchChanged()
    {
        if (_model.List.SetQuery(_search.Text))
        {
            ShowRows();
        }
        ShowEmptyText();
    }

    // Down or Enter moves from the search into the list, on the selected row or else the first; Esc empties a
    // search that has text, so a second Esc reaches the window.
    private void OnSearchKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key is VirtualKey.Down or VirtualKey.Enter && _model.List.Visible.Count > 0)
        {
            e.Handled = true;
            if (_list.SelectedIndex < 0)
            {
                _list.SelectedIndex = 0;
            }
            FocusSelectedRow();
        }
        else if (e.Key == VirtualKey.Escape && _search.Text.Length > 0)
        {
            e.Handled = true;
            _search.Text = "";
        }
    }

    // A selected row scrolled out of view has no container until the list lays it out again, so the list is
    // brought to it and laid out once before the focus moves; otherwise the key would do nothing.
    private void FocusSelectedRow()
    {
        var at = _list.SelectedIndex;
        if (at < 0)
        {
            return;
        }
        if (_list.ContainerFromIndex(at) is not ListViewItem)
        {
            _list.ScrollIntoView(_list.SelectedItem);
            _list.UpdateLayout();
        }
        if (_list.ContainerFromIndex(at) is ListViewItem item)
        {
            _ = item.Focus(FocusState.Keyboard);
        }
    }

    // One reset of the list's source per change of the shown rows: the list recycles its containers rather
    // than building one per plugin, and a keystroke never reaches the core.
    private void ShowRows()
    {
        var visible = _model.List.Visible;
        var rows = _model.List.Rows;
        _shown = new (int, string)[visible.Count];
        var items = new object[visible.Count];
        for (var i = 0; i < visible.Count; i++)
        {
            _shown[i] = (visible[i], rows[visible[i]].Id);
            items[i] = visible[i];
        }
        _isSyncingSelection = true;
        _list.ItemsSource = new ObservableCollection<object>(items);
        _isSyncingSelection = false;
        SyncSelection();
    }

    private bool SameShown()
    {
        var visible = _model.List.Visible;
        var rows = _model.List.Rows;
        if (visible.Count != _shown.Length)
        {
            return false;
        }
        for (var i = 0; i < visible.Count; i++)
        {
            if (_shown[i].Index != visible[i] || !string.Equals(_shown[i].Id, rows[visible[i]].Id, StringComparison.Ordinal))
            {
                return false;
            }
        }
        return true;
    }

    private int SelectedRowIndex() => _list.SelectedItem is int index ? index : -1;

    // The list scrolls only when another plugin became the selected one (a target opened, a plugin
    // installed), never on a rebind or a new search: a switch flipped far down the list must leave the list
    // where it is, and a search shows its best matches from the top.
    private void SyncSelection()
    {
        var id = _model.SelectedPluginId;
        var at = _model.List.ShownIndexOf(id);
        if (_list.SelectedIndex != at)
        {
            _isSyncingSelection = true;
            _list.SelectedIndex = at;
            _isSyncingSelection = false;
        }
        if (!string.Equals(_scrolledToId, id, StringComparison.Ordinal))
        {
            _scrolledToId = id;
            if (at >= 0 && _list.SelectedItem is { } item)
            {
                _list.ScrollIntoView(item);
            }
        }
        Restyle();
    }

    private void OnRowPicked()
    {
        Restyle();
        if (_isSyncingSelection || _list.SelectedItem is not int index || index >= _model.List.Rows.Count)
        {
            return;
        }
        var id = _model.List.Rows[index].Id;
        if (id.Length > 0 && !string.Equals(id, _model.SelectedPluginId, StringComparison.Ordinal))
        {
            _model.SelectPlugin(id);
        }
    }

    private void Restyle()
    {
        var selected = SelectedRowIndex();
        foreach (var view in _rows.Values)
        {
            view.SetSelected(view.Index >= 0 && view.Index == selected);
        }
    }

    private void OnRowShown(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue || args.Item is not int index || index >= _model.List.Rows.Count
            || args.ItemContainer is not { } container || container.ContentTemplateRoot is not Grid grid)
        {
            return;
        }
        if (!_rows.TryGetValue(grid, out var view))
        {
            view = new PluginRowView(container, grid, OnRowSwitch);
            _rows.Add(grid, view);
        }
        view.Bind(index, _model.List.Rows[index], index == SelectedRowIndex(), Picture);
        args.Handled = true;
    }

    private void OnRowSwitch(int index, bool isOn)
    {
        if (index >= 0 && index < _model.List.Rows.Count && _model.List.Rows[index].Id is { Length: > 0 } id)
        {
            _ = _model.SetEnabled(id, isOn);
        }
    }

    // Decoded once per page at the size drawn, so scrolling back to a row never decodes its icon again. A
    // path that is no URI, or whose picture failed to load, leaves the row its glyph; a failure is
    // remembered, since a recycled row given the failed picture later would show nothing at all.
    private BitmapImage? Picture(string path)
    {
        if (_brokenPictures.Contains(path))
        {
            return null;
        }
        if (_pictures.TryGetValue(path, out var picture))
        {
            return picture;
        }
        if (!Uri.TryCreate(path, UriKind.Absolute, out var uri))
        {
            return null;
        }
        var scale = XamlRoot?.RasterizationScale ?? 1.0;
        picture = new BitmapImage
        {
            DecodePixelWidth = (int)Math.Ceiling(SettingsLayout.PluginIconSize * scale),
            UriSource = uri,
        };
        picture.ImageFailed += (_, _) =>
        {
            _ = _pictures.Remove(path);
            _ = _brokenPictures.Add(path);
        };
        _pictures.Add(path, picture);
        return picture;
    }
}
