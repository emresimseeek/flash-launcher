using System.Collections.ObjectModel;
using Flash.App.Look;
using Flash.Kit.Icons;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media.Imaging;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Commands: a search over titles, aliases and hotkeys, filter pills by where each item comes from, and one card
/// whose rows line up in columns: the item with its source, its alias pill, its hotkey recorder and its switch in
/// search. The list is virtualized, so only rows on screen are built; a model change refreshes the rows in place,
/// keeping the search text, the filter and the scroll position.
/// </summary>
internal sealed partial class CommandsPage : UserControl
{
    private static readonly (CommandSource? Source, string Label, string Id)[] _filters =
    [
        (null, "All", "all"),
        (CommandSource.BuiltIn, "Built-in", "builtin"),
        (CommandSource.Apps, "Apps", "apps"),
        (CommandSource.Plugins, "Plugins", "plugins"),
        (CommandSource.Custom, "Custom", "custom"),
    ];

    private readonly SettingsPageHost _host;
    private readonly CommandsPageModel _model;
    private readonly ShortcutRecorder _recorder;
    private readonly ObservableCollection<object> _keys = [];
    private readonly Dictionary<string, CommandRow> _byKey = new(StringComparer.Ordinal);
    private readonly Dictionary<ListViewItem, ShortcutRecorderControl> _recorders = [];
    private readonly Dictionary<string, BitmapImage> _appIcons = new(StringComparer.OrdinalIgnoreCase);
    private readonly HashSet<string> _brokenIcons = new(StringComparer.OrdinalIgnoreCase);
    private readonly List<RadioButton> _pills = [];
    private readonly Action _onModelChanged;
    private CommandSource? _source;

    public CommandsPage(SettingsPageHost host, CommandsPageModel model, ShortcutRecorder recorder)
    {
        _host = host;
        _model = model;
        _recorder = recorder;
        _onModelChanged = () => _ = DispatcherQueue.TryEnqueue(Refresh);
        InitializeComponent();
        LayOut();
        BuildFilters();
        Rows.ItemsSource = _keys;
        Rows.ItemTemplate = TemplateOf("SettingsCommandRowTemplate");
        Rows.ItemContainerStyle = StyleOf("SettingsCommandItem");
        Rows.ContainerContentChanging += OnContainerContentChanging;
        Search.TextChanged += (_, _) => Refresh();
        model.Changed += _onModelChanged;
        Unloaded += (_, _) =>
        {
            _model.Changed -= _onModelChanged;
            CancelRecording();
        };
        Refresh();
    }

    /// <summary>Cancels a recording in progress.</summary>
    public void CancelRecording()
    {
        foreach (var r in _recorders.Values)
        {
            r.Cancel();
        }
    }

    // Offsets a Thickness or a grid column carries, which XAML cannot take from a token.
    private void LayOut()
    {
        Search.Padding = new Thickness(SettingsLayout.RowPadding + Flash.Design.FlashTokens.Settings.SidebarGlyphSize + SettingsLayout.ControlGap,
            SettingsLayout.KeycapPadding, SettingsLayout.FieldPadding, SettingsLayout.KeycapPadding);
        Search.BorderThickness = new Thickness(SettingsLayout.Border);
        SearchGlyphBox.Margin = new Thickness(SettingsLayout.RowPadding, 0, 0, 0);
        FilterBar.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
        Filters.Spacing = SettingsLayout.ControlGap;
        Dangling.Margin = new Thickness(0, SettingsLayout.ControlGap, 0, 0);
        Card.BorderThickness = new Thickness(SettingsLayout.Border);
        Card.Margin = new Thickness(0, SettingsLayout.HeadingGap, 0, 0);
        var fill = CardFill();
        Grid.SetRowSpan(fill, 3);
        CardBody.Children.Insert(0, fill);
        var inset = SettingsLayout.ListInset + SettingsLayout.RowPadding;
        Header.Padding = new Thickness(inset, SettingsLayout.ControlGap, inset, SettingsLayout.ControlGap);
        Columns(Header);
        Grid.SetColumn(AliasHeader, 2);
        Grid.SetColumn(HotkeyHeader, 3);
        Grid.SetColumn(OnHeader, 4);
        Grid.SetColumnSpan(CommandHeader, 2);
        Rows.Padding = new Thickness(SettingsLayout.ListInset);
        Empty.Margin = new Thickness(SettingsLayout.PageInset);
    }

    // The five columns every row and the header share: icon, text, alias, hotkey, switch.
    private static void Columns(Grid grid)
    {
        grid.ColumnSpacing = SettingsLayout.ColumnGap;
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Flash.Design.FlashTokens.Settings.CommandIconBox) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Flash.Design.FlashTokens.Settings.CommandAliasColumn) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Flash.Design.FlashTokens.Settings.CommandHotkeyColumn) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(Flash.Design.FlashTokens.Settings.SwitchWidth) });
    }

    private void BuildFilters()
    {
        foreach (var (source, label, id) in _filters)
        {
            var pill = new RadioButton
            {
                Style = StyleOf("SettingsFilterPill"),
                GroupName = "commandSource",
                IsChecked = source is null,
                Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
                BorderThickness = new Thickness(SettingsLayout.Border),
            };
            AutomationProperties.SetAutomationId(pill, "flash.settings.commands.filter." + id);
            pill.Checked += (_, _) =>
            {
                _source = source;
                Refresh();
            };
            _pills.Add(pill);
            Filters.Children.Add(pill);
        }
    }

    // Brings the list in line with the model, the search and the filter without rebuilding the page.
    private void Refresh()
    {
        var focus = _model.TakeFocus();
        if (focus is not null && (Search.Text.Length > 0 || _source is not null))
        {
            // The row asked for must be on screen: the search and the filter step aside for it.
            Search.Text = "";
            _pills[0].IsChecked = true;
            _source = null;
        }
        _byKey.Clear();
        foreach (var row in _model.Rows)
        {
            _byKey[row.ItemKey] = row;
        }
        var shown = CommandsPageModel.Filter(_model.Rows, Search.Text, _source);
        Sync(shown.Select(r => r.ItemKey).ToList());
        UpdateCounts(shown.Count);
        Dangling.Text = _model.DanglingLine ?? "";
        Dangling.Visibility = _model.DanglingLine is null ? Visibility.Collapsed : Visibility.Visible;
        Empty.Text = _model.Rows.Count == 0 ? "No commands to show." : "No commands match.";
        Empty.Visibility = shown.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        RefillRealized();
        if (focus is not null && _byKey.TryGetValue(focus.ItemKey, out var target))
        {
            OpenFocus(focus, target);
        }
    }

    // Changes the shown keys with as few inserts and removes as it takes, so rows that stay keep their place.
    private void Sync(IReadOnlyList<string> keys)
    {
        for (var i = 0; i < keys.Count; i++)
        {
            if (i < _keys.Count && Equals(_keys[i], keys[i]))
            {
                continue;
            }
            var later = -1;
            for (var j = i + 1; j < _keys.Count; j++)
            {
                if (Equals(_keys[j], keys[i]))
                {
                    later = j;
                    break;
                }
            }
            if (later > 0)
            {
                for (var n = later - i; n > 0; n--)
                {
                    _keys.RemoveAt(i);
                }
            }
            else
            {
                _keys.Insert(i, keys[i]);
            }
        }
        while (_keys.Count > keys.Count)
        {
            _keys.RemoveAt(_keys.Count - 1);
        }
    }

    private void UpdateCounts(int shown)
    {
        for (var i = 0; i < _pills.Count; i++)
        {
            var (source, label, _) = _filters[i];
            var count = source is null ? _model.Rows.Count : _model.Rows.Count(r => r.Source == source);
            _pills[i].Content = $"{label}  {count}";
            AutomationProperties.SetName(_pills[i], $"{label}, {count}");
        }
        Summary.Text = shown == _model.Rows.Count ? $"{shown} commands" : $"{shown} of {_model.Rows.Count} commands";
    }

    // Rows already on screen are built again from the new model; one that is recording keeps its recorder.
    private void RefillRealized()
    {
        for (var i = 0; i < _keys.Count; i++)
        {
            if (Rows.ContainerFromIndex(i) is ListViewItem container && container.ContentTemplateRoot is Grid root
                && !(_recorders.TryGetValue(container, out var r) && r.IsRecording))
            {
                Fill(container, root, (string)_keys[i], i);
            }
        }
    }

    private void OnContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.ItemContainer is not ListViewItem container)
        {
            return;
        }
        if (args.InRecycleQueue)
        {
            // A recycled row must not keep listening for a combo for a row that is gone.
            if (_recorders.Remove(container, out var gone))
            {
                gone.Cancel();
            }
            return;
        }
        if (args.Item is string key && container.ContentTemplateRoot is Grid root)
        {
            Fill(container, root, key, args.ItemIndex);
        }
        args.Handled = true;
    }

    // Builds one row's parts into its template root.
    private void Fill(ListViewItem container, Grid root, string key, int index)
    {
        if (!_byKey.TryGetValue(key, out var row))
        {
            return;
        }
        if (_recorders.Remove(container, out var old))
        {
            old.Cancel();
        }
        root.Children.Clear();
        root.ColumnDefinitions.Clear();
        root.Padding = new Thickness(SettingsLayout.RowPadding, 0, SettingsLayout.RowPadding, 0);
        Columns(root);

        // Real shell icon for installed apps when cached, else the coloured badge matching the launcher.
        root.Children.Add(RowIcon(row));

        var text = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var title = new TextBlock { Text = row.Title, Style = StyleOf(row.Missing || !row.Enabled ? "SettingsCommandTitleOff" : "SettingsCommandTitle") };
        // A narrow window trims a long title; the whole of it shows on hover.
        ToolTipService.SetToolTip(title, row.Title);
        text.Children.Add(title);
        text.Children.Add(Caption(row));
        Grid.SetColumn(text, 1);
        root.Children.Add(text);

        var alias = AliasPill(row);
        Grid.SetColumn(alias, 2);
        root.Children.Add(alias);

        var recorder = new ShortcutRecorderControl(_recorder, row.Hotkey, "flash.settings.command-shortcut", $"Shortcut for {row.Title}",
            isClearable: true, faceStyle: "SettingsGhostChipButton", emptyText: "Record hotkey")
        {
            Taken = combo => _model.SetHotkey(key, combo),
            Cleared = () => _model.RemoveHotkey(key),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        _recorders[container] = recorder;
        Grid.SetColumn(recorder, 3);
        root.Children.Add(recorder);

        var toggle = Switch(row.Enabled, $"Show {row.Title} in search", on => _model.SetEnabled(key, on), "flash.settings.command-enabled");
        toggle.HorizontalAlignment = HorizontalAlignment.Center;
        toggle.VerticalAlignment = VerticalAlignment.Center;
        toggle.IsEnabled = !row.Missing;
        Grid.SetColumn(toggle, 4);
        root.Children.Add(toggle);

        // A hairline under every row but the last, inset to the text as Windows 11 Settings draws it.
        if (index < _keys.Count - 1)
        {
            var line = new Border { Style = StyleOf("SettingsDivider"), VerticalAlignment = VerticalAlignment.Bottom };
            Grid.SetColumn(line, 1);
            Grid.SetColumnSpan(line, 4);
            root.Children.Add(line);
        }

        AutomationProperties.SetName(container, row.Title);
    }

    private UIElement RowIcon(CommandRow row)
    {
        if (row.IconPath is { Length: > 0 } path && AppBitmap(path) is { } bitmap)
        {
            return new Image
            {
                Source = bitmap,
                Width = Flash.Design.FlashTokens.Settings.CommandIconBox,
                Height = Flash.Design.FlashTokens.Settings.CommandIconBox,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
            };
        }
        var badge = IconBadge.Create(Flash.Design.FlashTokens.Settings.CommandIconBox, Flash.Design.FlashTokens.Radius.Badge,
            Flash.Design.FlashTokens.Settings.CommandGlyphSize);
        IconBadge.Paint(badge, BadgeTones.ForCommandItem(row.ItemKey, SourceTone(row.Source)), SymbolOf(row));
        return badge;
    }

    private BitmapImage? AppBitmap(string path)
    {
        if (_brokenIcons.Contains(path))
        {
            return null;
        }
        if (_appIcons.TryGetValue(path, out var cached))
        {
            return cached;
        }
        if (!Uri.TryCreate(path, UriKind.Absolute, out var uri))
        {
            return null;
        }
        var scale = XamlRoot?.RasterizationScale ?? 1.0;
        var bmp = new BitmapImage
        {
            DecodePixelWidth = (int)Math.Ceiling(Flash.Design.FlashTokens.Settings.CommandIconBox * scale),
            UriSource = uri,
        };
        bmp.ImageFailed += (_, _) =>
        {
            _ = _appIcons.Remove(path);
            _ = _brokenIcons.Add(path);
        };
        _appIcons[path] = bmp;
        return bmp;
    }

    // The line under the title: what went wrong with the hotkey, else the item's category and state.
    private TextBlock Caption(CommandRow row)
    {
        var control = PageModel.HotkeyControl(row.ItemKey);
        var error = _model.ErrorOf(control) ?? _model.ErrorOf(PageModel.AliasControl(row.ItemKey))
            ?? _model.ErrorOf(CommandsPageModel.EnabledControl(row.ItemKey)) ?? row.HotkeyStatus;
        var warning = _model.WarningOf(control);
        var (text, style) = error is not null ? (error, "SettingsCommandCaptionError")
            : warning is not null ? (warning, "SettingsCommandCaptionWarning")
            : (SourceLine(row), "SettingsCommandCaption");
        var caption = new TextBlock { Text = text, Style = StyleOf(style) };
        if (error is not null || warning is not null)
        {
            AutomationProperties.SetAutomationId(caption, error is not null ? "flash.settings.shortcut-error" : "flash.settings.shortcut-warning");
            AutomationProperties.SetLiveSetting(caption, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        }
        return caption;
    }

    private static string SourceLine(CommandRow row) =>
        row.Missing ? "Not installed" : row.Enabled ? row.Category : "Hidden from search";

    // The glyph the launcher draws for the same item where it has one, else one for the item's source.
    private static Symbol SymbolOf(CommandRow row)
    {
        var colon = row.ItemKey.IndexOf(':', StringComparison.Ordinal);
        var plugin = colon < 0 ? "" : row.ItemKey[..colon];
        var rest = row.ItemKey[(colon + 1)..];
        var name = plugin switch
        {
            "commands" => Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.Command, rest),
            "quicklinks" => Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.Quicklink, rest),
            "snippets" => Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.Snippet, rest),
            "files" => Flash.Kit.Icons.RowGlyphs.For(Flash.Kit.Actions.RecordKinds.File, rest),
            _ => null,
        };
        return (name is null ? null : SymbolNames.Of(name)) ?? SourceSymbol(row.Source);
    }

    private static BadgeTone SourceTone(CommandSource source) => source switch
    {
        CommandSource.BuiltIn => BadgeTone.Violet,
        CommandSource.Apps => BadgeTone.Slate,
        CommandSource.Plugins => BadgeTone.Magenta,
        _ => BadgeTone.Sky,
    };

    private static Symbol SourceSymbol(CommandSource source) => source switch
    {
        CommandSource.BuiltIn => Symbol.Setting,
        CommandSource.Apps => Symbol.AllApps,
        CommandSource.Plugins => Symbol.Repair,
        _ => Symbol.Link,
    };

    // The alias column: a chip with the first alias (and how many more) that opens the alias sheet, or a calm
    // muted "Add alias" ghost pill discoverable right at rest.
    private Button AliasPill(CommandRow row)
    {
        var has = row.Aliases.Count > 0;
        var pill = new Button
        {
            Style = StyleOf(has ? "SettingsChipButton" : "SettingsGhostChipButton"),
            Content = has ? (row.Aliases.Count > 1 ? $"{row.Aliases[0]} +{row.Aliases.Count - 1}" : row.Aliases[0]) : "Add alias",
            Padding = new Thickness(SettingsLayout.ButtonPadding, 0, SettingsLayout.ButtonPadding, 0),
            BorderThickness = new Thickness(SettingsLayout.Border),
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            MaxWidth = Flash.Design.FlashTokens.Settings.CommandAliasColumn,
        };
        AutomationProperties.SetAutomationId(pill, "flash.settings.command-alias");
        AutomationProperties.SetName(pill, has ? $"Aliases for {row.Title}: {string.Join(", ", row.Aliases)}" : $"Add an alias for {row.Title}");
        ToolTipService.SetToolTip(pill, has ? string.Join(", ", row.Aliases) : "Add alias");
        pill.Click += (_, _) => EditAliases(row);
        return pill;
    }

    // Opens the editor a row action asked for once its row is on screen: the recorder, or the alias sheet.
    private void OpenFocus(SettingsTarget focus, CommandRow row)
    {
        Rows.ScrollIntoView(row.ItemKey);
        _ = DispatcherQueue.TryEnqueue(() =>
        {
            if (focus.Focus != SettingsFocus.Hotkey)
            {
                EditAliases(row);
                return;
            }
            Rows.UpdateLayout();
            if (Rows.ContainerFromItem(row.ItemKey) is ListViewItem container && _recorders.TryGetValue(container, out var recorder))
            {
                recorder.Begin();
            }
        });
    }

    private void EditAliases(CommandRow row) =>
        _ = _host.OpenSheet(AliasSheet.Build(_host, row.Title, row.Aliases,
            alias => _model.AddAlias(row.ItemKey, alias),
            alias => _ = _model.RemoveAlias(row.ItemKey, alias),
            () => _model.ErrorOf(PageModel.AliasControl(row.ItemKey))));
}
