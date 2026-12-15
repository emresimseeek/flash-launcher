using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Automation.Peers;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Flash.App.Launcher;

/// <summary>
/// WinUI 3 host for the in-app Plugin Store (3-column marketplace grid, OS-compatibility &amp;
/// category filter pills, kill-list / safety notice banner, and detail / permission / source drawer).
/// Uses <see cref="FlashTokens"/> and <see cref="SettingsUi"/> with zero hardcoded colors.
/// </summary>
internal sealed class StoreSurfaceHost
{
    private const string StorePathPrefix = "storeicon:path:";
    private const string StoreItemPrefix = "store:";
    private const string OfficialAuthorPrefix = "flash/";

    private readonly ScrollViewer _scroll;
    private readonly StackPanel _body;
    private readonly Dictionary<string, BitmapImage> _icons = new(StringComparer.Ordinal);
    private readonly HashSet<string> _brokenIcons = new(StringComparer.Ordinal);

    public StoreSurfaceHost()
    {
        _body = new StackPanel
        {
            Spacing = FlashTokens.Space.S,
            Padding = new Thickness(
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.S,
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Space.Xl),
        };
        _scroll = new ScrollViewer
        {
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            Content = _body,
        };
        AutomationProperties.SetAutomationId(_scroll, "flash.store.surface");
    }

    public UIElement Root => _scroll;

    public void Render(
        StoreMarketplaceModel model,
        Action<int, Pick> onActivateRow)
    {
        _body.Children.Clear();

        if (model.ActiveNotice is { } notice)
        {
            var closeNotice = SettingsUi.Button("Hide notice", model.DismissNotice);
            _body.Children.Add(SettingsUi.Card(
                SettingsUi.Heading(notice.Title),
                SettingsUi.Row(notice.Body, closeNotice)));
        }

        if (model.StatusMessage is { Length: > 0 } status)
        {
            _body.Children.Add(SettingsUi.Note(status));
        }

        if (model.IsDetailOpen && model.DetailItem is { } detail)
        {
            RenderDetail(model, detail, onActivateRow);
            return;
        }

        RenderLoadState(model);
        RenderGrid(model, onActivateRow);
    }

    // The built-in rows still follow: the core lists them without the store's index.
    private void RenderLoadState(StoreMarketplaceModel model)
    {
        switch (model.LoadState)
        {
            case StoreLoadState.Loading:
                var ring = new ProgressRing
                {
                    Width = FlashTokens.RichUi.BadgeHeight,
                    Height = FlashTokens.RichUi.BadgeHeight,
                    IsActive = true,
                };
                AutomationProperties.SetName(ring, "Loading the store");
                var loading = SettingsUi.Card(SettingsUi.Row("Loading the store\u2026", ring));
                AutomationProperties.SetAutomationId(loading, "flash.store.loading");
                _body.Children.Add(loading);
                break;
            case StoreLoadState.Unavailable:
                var retry = SettingsUi.Button("Retry", model.Retry, primary: true, automationId: "flash.store.retry");
                var offline = SettingsUi.Card(SettingsUi.Row(
                    "The store is unavailable",
                    retry,
                    SettingsUi.Note("It may be offline or have nothing to list right now.")));
                AutomationProperties.SetAutomationId(offline, "flash.store.unavailable");
                _body.Children.Add(offline);
                RenderInstalledFallback(model.InstalledFallback);
                break;
        }
    }

    private void RenderInstalledFallback(IReadOnlyList<InstalledPlugin> installed)
    {
        if (installed.Count == 0)
        {
            return;
        }
        var rows = new List<UIElement> { SettingsUi.Heading("Installed plugins") };
        foreach (var plugin in installed)
        {
            var name = plugin.Name.Length > 0 ? plugin.Name : plugin.Id;
            rows.Add(SettingsUi.Text(name, "SettingsRowTitle"));
            if (plugin.Description.Length > 0)
            {
                rows.Add(SettingsUi.Note(plugin.Description));
            }
        }
        var card = SettingsUi.Card([.. rows]);
        AutomationProperties.SetAutomationId(card, "flash.store.installed");
        _body.Children.Add(card);
    }

    private void RenderGrid(StoreMarketplaceModel model, Action<int, Pick> onActivateRow)
    {
        var pills = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.S,
        };
        foreach (var cat in Enum.GetValues<StoreCategory>())
        {
            var captured = cat;
            pills.Children.Add(SettingsUi.Button(
                cat.ToString(),
                () => model.SelectCategory(captured),
                primary: model.SelectedCategory == captured));
        }
        pills.Children.Add(SettingsUi.Button(
            model.OnlyCompatible ? "Windows only" : "All platforms",
            () => model.SetOnlyCompatible(!model.OnlyCompatible)));
        _body.Children.Add(pills);

        var visible = model.FilteredItems;
        if (visible.Count == 0)
        {
            _body.Children.Add(SettingsUi.Card(
                SettingsUi.Note("No matching plugins in the store.")));
            return;
        }

        // Render warning/kill-list rows as full-width cards above the 3-column grid.
        var selectedKey = model.SelectedItem?.ItemKey;
        var notices = visible.Where(i => i.IsNotice).ToList();
        foreach (var item in notices)
        {
            var inspect = SettingsUi.Button("Details", () => model.OpenDetail(item));
            var under = item.Subtitle.Length > 0 ? SettingsUi.Note(item.Subtitle) : null;
            _body.Children.Add(Selectable(SettingsUi.Card(SettingsUi.Row(item.Title, inspect, under)), item, selectedKey));
        }

        var cards = visible.Where(i => !i.IsNotice).ToList();
        if (cards.Count == 0)
        {
            return;
        }

        const int columns = 3;
        var grid = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            RowSpacing = FlashTokens.Space.S,
        };
        for (var c = 0; c < columns; c++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }
        var rowCount = (cards.Count + columns - 1) / columns;
        for (var r = 0; r < rowCount; r++)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        }

        for (var i = 0; i < cards.Count; i++)
        {
            var item = cards[i];
            var card = Selectable(
                BuildStoreCard(item, () => model.OpenDetail(item), () => onActivateRow(item.RowIndex, Pick.Primary)),
                item,
                selectedKey);
            Grid.SetRow(card, i / columns);
            Grid.SetColumn(card, i % columns);
            grid.Children.Add(card);
        }
        _body.Children.Add(grid);
    }

    // The keyboard's entry gets the selection fill and a quiet brighter edge (never the accent), and is
    // scrolled into view once laid out, so PageDown never leaves it below the fold.
    private static Border Selectable(Border card, StoreCardItem item, string? selectedKey)
    {
        AutomationProperties.SetAutomationId(card, $"flash.store.card.{item.RowIndex}");
        if (!string.Equals(item.ItemKey, selectedKey, StringComparison.Ordinal))
        {
            return card;
        }
        card.Background = NotesLook.Brush("FlashFillSelectedElevatedBrush");
        card.BorderBrush = NotesLook.Brush("FlashTextTertiaryBrush");
        AutomationProperties.SetItemStatus(card, "Selected");
        card.Loaded += (_, _) => card.StartBringIntoView();
        return card;
    }

    private void RenderDetail(
        StoreMarketplaceModel model,
        StoreCardItem item,
        Action<int, Pick> onActivateRow)
    {
        var back = SettingsUi.Button("Back", model.CloseDetail);
        var primaryLabel = item.IsInstalled
            ? (string.Equals(item.Accessory, "Update", StringComparison.Ordinal) ? "Update" : "Manage")
            : "Install";
        var primaryBtn = SettingsUi.Button(
            primaryLabel,
            () => onActivateRow(item.RowIndex, Pick.Primary),
            primary: true);
        var altBtn = SettingsUi.Button(
            "Inspect source",
            () => onActivateRow(item.RowIndex, Pick.Alternate));
        _body.Children.Add(SettingsUi.Buttons(back, primaryBtn, altBtn));

        var header = BuildDetailHeader(item, model.DetailLines);

        if (model.DetailLines.Count == 0)
        {
            var fallback = new List<UIElement> { header };
            if (item.Subtitle.Length > 0)
            {
                fallback.Add(SettingsUi.Note(item.Subtitle));
            }
            if (item.Accessory.Length > 0)
            {
                fallback.Add(SettingsUi.Note(item.Accessory));
            }
            _body.Children.Add(SettingsUi.Card([.. fallback]));
            return;
        }

        var detailElements = new List<UIElement> { header };
        foreach (var line in model.DetailLines)
        {
            if (line.Kind is StoreLineKind.Title or StoreLineKind.Byline)
            {
                continue;
            }
            detailElements.Add(RenderDetailLine(line));
        }
        _body.Children.Add(SettingsUi.Card([.. detailElements]));
    }

    private static UIElement RenderDetailLine(StoreDetailLine line)
    {
        var prefix = line.IsNew ? "[New] " : "";
        return line.Kind switch
        {
            StoreLineKind.Title => SettingsUi.Title(prefix + line.Text),
            StoreLineKind.Heading => SettingsUi.Heading(prefix + line.Text),
            StoreLineKind.Code => BuildCodeBlock(line.Text),
            StoreLineKind.Warning => SettingsUi.Error("Warning: " + prefix + line.Text),
            StoreLineKind.Item => SettingsUi.Text("\u2022 " + prefix + line.Text, "SettingsRowTitle"),
            StoreLineKind.ItemNone or StoreLineKind.Byline or StoreLineKind.Note =>
                SettingsUi.Note(prefix + line.Text),
            _ => SettingsUi.Text(prefix + line.Text, "SettingsRowTitle"),
        };
    }

    private static TextBlock BuildCodeBlock(string text)
    {
        var block = SettingsUi.Note(text);
        block.IsTextSelectionEnabled = true;
        return block;
    }

    private Border BuildStoreCard(
        StoreCardItem item,
        Action onInspect,
        Action onPrimary)
    {
        var content = new StackPanel { Spacing = FlashTokens.Space.S };

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var iconSlot = BuildIconSlot(item, FlashTokens.Launcher.StoreIconSize, FlashTokens.Radius.Row);
        header.Children.Add(iconSlot);

        var titleStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        titleStack.Children.Add(SettingsUi.Text(item.Title, "SettingsRowTitle"));
        var badge = item.Accessory.Length > 0 ? item.Accessory : (item.IsNative ? "Built-in" : "Store");
        titleStack.Children.Add(SettingsUi.Note(badge));
        Grid.SetColumn(titleStack, 1);
        header.Children.Add(titleStack);

        content.Children.Add(header);
        if (item.Subtitle.Length > 0)
        {
            content.Children.Add(SettingsUi.Note(item.Subtitle));
        }
        var actionLabel = item.IsInstalled
            ? (string.Equals(item.Accessory, "Update", StringComparison.Ordinal) ? "Update" : "Details")
            : "Install";
        content.Children.Add(SettingsUi.Buttons(
            SettingsUi.Button("Details", onInspect),
            SettingsUi.Button(actionLabel, onPrimary, primary: !item.IsInstalled)));

        return SettingsUi.Card(content);
    }

    private Grid BuildDetailHeader(StoreCardItem item, IReadOnlyList<StoreDetailLine> lines)
    {
        var header = new Grid { ColumnSpacing = FlashTokens.Space.M };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var iconSlot = BuildIconSlot(item, FlashTokens.Launcher.StoreDrawerIconSize, FlashTokens.Radius.Popover);
        header.Children.Add(iconSlot);

        var meta = new StackPanel
        {
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var titleLine = lines.FirstOrDefault(l => l.Kind == StoreLineKind.Title)?.Text;
        meta.Children.Add(SettingsUi.Heading(string.IsNullOrEmpty(titleLine) ? item.Title : titleLine));
        var byline = lines.FirstOrDefault(l => l.Kind == StoreLineKind.Byline)?.Text;
        meta.Children.Add(SettingsUi.Note(
            !string.IsNullOrEmpty(byline) ? byline : (item.IsNative ? "Built into Flash" : "Flash Store Extension")));
        Grid.SetColumn(meta, 1);
        header.Children.Add(meta);
        return header;
    }

    private Border BuildIconSlot(StoreCardItem item, double size, double radius)
    {
        var fallback = new Viewbox
        {
            Width = FlashTokens.Font.Size.Subtitle,
            Height = FlashTokens.Font.Size.Subtitle,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new SymbolIcon(FallbackSymbol(item))
            {
                Foreground = NotesLook.Brush("FlashTextSecondaryBrush"),
            },
        };

        var layers = new Grid();
        layers.Children.Add(fallback);

        var slot = new Border
        {
            Width = size,
            Height = size,
            CornerRadius = new CornerRadius(radius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            Background = NotesLook.Brush("FlashFillControlBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            Child = layers,
        };
        AutomationProperties.SetAccessibilityView(slot, AccessibilityView.Raw);

        var bitmap = LoadIcon(item, size);
        if (bitmap is not null)
        {
            var image = new Image
            {
                Source = bitmap,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                VerticalAlignment = VerticalAlignment.Stretch,
                Stretch = Stretch.UniformToFill,
            };
            fallback.Visibility = Visibility.Collapsed;
            slot.Background = null;
            image.ImageFailed += (_, _) =>
            {
                image.Visibility = Visibility.Collapsed;
                fallback.Visibility = Visibility.Visible;
                slot.Background = NotesLook.Brush("FlashFillControlBrush");
            };
            layers.Children.Add(image);
        }

        return slot;
    }

    private BitmapImage? LoadIcon(StoreCardItem item, double size)
    {
        var uri = ResolveIconUri(item);
        if (uri is null)
        {
            return null;
        }
        var scale = _scroll.XamlRoot?.RasterizationScale ?? 1.0;
        var decodeWidth = Math.Max(1, (int)Math.Ceiling(size * scale));
        var cacheKey = $"{decodeWidth}|{uri.AbsoluteUri}";
        if (_brokenIcons.Contains(cacheKey))
        {
            return null;
        }
        if (_icons.TryGetValue(cacheKey, out var cached))
        {
            return cached;
        }
        var bitmap = new BitmapImage
        {
            DecodePixelWidth = decodeWidth,
            UriSource = uri,
        };
        bitmap.ImageFailed += (_, _) =>
        {
            _ = _icons.Remove(cacheKey);
            _ = _brokenIcons.Add(cacheKey);
        };
        _icons.Add(cacheKey, bitmap);
        return bitmap;
    }

    private static Uri? ResolveIconUri(StoreCardItem item)
    {
        if (item.IconKey.StartsWith(StorePathPrefix, StringComparison.Ordinal))
        {
            var path = item.IconKey[StorePathPrefix.Length..];
            if (path.Length > 0 && File.Exists(path) && Uri.TryCreate(path, UriKind.Absolute, out var diskUri))
            {
                return diskUri;
            }
        }
        if (TryExtractOfficialSlug(item.ItemKey, out var slug))
        {
            var bundledPath = Path.Combine(AppContext.BaseDirectory, "Assets", "StoreIcons", $"{slug}.png");
            if (File.Exists(bundledPath))
            {
                return new Uri($"ms-appx:///Assets/StoreIcons/{slug}.png");
            }
        }
        return null;
    }

    private static bool TryExtractOfficialSlug(string itemKey, out string slug)
    {
        var trimmed = itemKey.StartsWith(StoreItemPrefix, StringComparison.Ordinal)
            ? itemKey[StoreItemPrefix.Length..]
            : itemKey;
        if (trimmed.StartsWith(OfficialAuthorPrefix, StringComparison.Ordinal))
        {
            var candidate = trimmed[OfficialAuthorPrefix.Length..];
            if (candidate.Length > 0
                && !candidate.Contains('/')
                && !candidate.Contains('\\')
                && !candidate.Contains("..", StringComparison.Ordinal))
            {
                slug = candidate;
                return true;
            }
        }
        slug = "";
        return false;
    }

    private static Symbol FallbackSymbol(StoreCardItem item) =>
        item.IconKey switch
        {
            "storeicon:native.projects" => Symbol.Folder,
            "storeicon:native.obsidian" => Symbol.Document,
            "storeicon:native.onepassword" or "storeicon:native.bitwarden" => Symbol.Permissions,
            "storeicon:native.browsers" => Symbol.Globe,
            "storeicon:native.calendar" => Symbol.Calendar,
            "storeicon:native.contacts" => Symbol.Contact,
            "storeicon:native.winget" => Symbol.Download,
            "storeicon:warning" => Symbol.Important,
            _ => Symbol.AllApps,
        };
}
