using Flash.App.Look;
using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Icons;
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
/// category filter pills, slim offline strip when built-in plugins are listed, kill-list / safety
/// notice banner, and detail / permission / source drawer). Uses <see cref="FlashTokens"/> and
/// <see cref="SettingsUi"/> with zero hardcoded colors or literal sizes.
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
                FlashTokens.Space.L),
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

    // The built-in rows still follow: when built-in plugins are already shown, use a compact slim offline strip
    // instead of a tall hero card so the 3-column plugin grid leads immediately.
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
                if (model.FilteredItems.Count > 0)
                {
                    _body.Children.Add(BuildCompactOfflineStrip(model));
                }
                else
                {
                    var retry = SettingsUi.Button("Retry", model.Retry, primary: true, automationId: "flash.store.retry");
                    var offline = SettingsUi.Card(SettingsUi.Row(
                        "The store is unavailable",
                        retry,
                        SettingsUi.Note("It may be offline or have nothing to list right now.")));
                    AutomationProperties.SetAutomationId(offline, "flash.store.unavailable");
                    _body.Children.Add(offline);
                }
                RenderInstalledFallback(model.InstalledFallback);
                break;
        }
    }

    private static Border BuildCompactOfflineStrip(StoreMarketplaceModel model)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var glyph = NotesLook.Glyph(Symbol.Globe, FlashTokens.Clipboard.InfoIconSize, "FlashTextTertiaryBrush");
        var label = NotesLook.Line(
            "Online store unavailable \u2014 showing built-in plugins",
            "SettingsNote",
            FlashTokens.Font.Size.SectionHeader,
            "FlashTextSecondaryBrush");
        var retry = NotesLook.Pill("flash.store.retry", "Retry loading store", model.Retry);
        retry.Content = NotesLook.Line("Retry", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush");
        NotesLook.Paint(retry, isActive: false, "FlashFillControlBrush");

        Grid.SetColumn(label, 1);
        Grid.SetColumn(retry, 2);
        row.Children.Add(glyph);
        row.Children.Add(label);
        row.Children.Add(retry);

        var strip = new Border
        {
            Background = NotesLook.Brush("FlashBgCardBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Child = row,
        };
        AutomationProperties.SetAutomationId(strip, "flash.store.unavailable");
        return strip;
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
        var pillBar = new Grid { ColumnSpacing = FlashTokens.Space.S };
        pillBar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        pillBar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var pills = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        foreach (var cat in Enum.GetValues<StoreCategory>())
        {
            var captured = cat;
            pills.Children.Add(FilterChip(
                $"flash.store.cat.{captured.ToString().ToLowerInvariant()}",
                captured.ToString(),
                active: model.SelectedCategory == captured,
                () => model.SelectCategory(captured)));
        }

        var platformChip = FilterChip(
            "flash.store.platform",
            model.OnlyCompatible ? "Windows only" : "All platforms",
            active: model.OnlyCompatible,
            () => model.SetOnlyCompatible(!model.OnlyCompatible));
        Grid.SetColumn(platformChip, 1);

        pillBar.Children.Add(pills);
        pillBar.Children.Add(platformChip);
        _body.Children.Add(pillBar);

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

    private static Button FilterChip(string automationId, string label, bool active, Action onClick)
    {
        var chip = NotesLook.Pill(automationId, label, onClick);
        chip.CornerRadius = new CornerRadius(FlashTokens.Radius.Capsule);
        chip.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0);
        chip.Content = NotesLook.Line(
            label,
            active ? "SettingsBodyMedium" : "SettingsBody",
            FlashTokens.Font.Size.SectionHeader,
            active ? "FlashTextPrimaryBrush" : "FlashTextSecondaryBrush");
        chip.Background = NotesLook.Brush(active ? "FlashFillSelectedElevatedBrush" : "FlashBgCardBrush");
        chip.BorderBrush = NotesLook.Brush(active ? "FlashStrokeOverlayBrush" : "FlashStrokeDividerBrush");
        return chip;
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
        card.BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush");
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
        var layout = new Grid { RowSpacing = FlashTokens.Space.S };
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        layout.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        layout.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        var iconSlot = BuildIconSlot(item, FlashTokens.Launcher.StoreIconSize, FlashTokens.Radius.Row);
        header.Children.Add(iconSlot);

        var titleStack = new StackPanel { VerticalAlignment = VerticalAlignment.Center };
        var title = SettingsUi.Text(item.Title, "SettingsRowTitle");
        title.TextWrapping = TextWrapping.NoWrap;
        title.TextTrimming = TextTrimming.CharacterEllipsis;
        titleStack.Children.Add(title);
        var badge = item.Accessory.Length > 0 ? item.Accessory : (item.IsNative ? "Built-in" : "Store");
        var metaLine = NotesLook.Line(badge, "SettingsNote", FlashTokens.Font.Size.Keycap, "FlashTextTertiaryBrush");
        titleStack.Children.Add(metaLine);
        Grid.SetColumn(titleStack, 1);
        header.Children.Add(titleStack);
        Grid.SetRow(header, 0);
        layout.Children.Add(header);

        var description = SettingsUi.Note(item.Subtitle);
        description.MaxLines = 2;
        description.TextTrimming = TextTrimming.CharacterEllipsis;
        Grid.SetRow(description, 1);
        layout.Children.Add(description);

        var footer = new Grid { ColumnSpacing = FlashTokens.Space.S, Margin = new Thickness(0, FlashTokens.Space.Xs, 0, 0) };
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var detailsBtn = NotesLook.Pill($"flash.store.details.{item.RowIndex}", $"Details for {item.Title}", onInspect);
        detailsBtn.Content = NotesLook.Line("Details", "SettingsBody", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
        NotesLook.Paint(detailsBtn, isActive: false, "FlashFillControlBrush");
        Grid.SetColumn(detailsBtn, 0);
        footer.Children.Add(detailsBtn);

        var isUpdate = item.IsInstalled && string.Equals(item.Accessory, "Update", StringComparison.Ordinal);
        if (item.IsInstalled && !isUpdate)
        {
            var installedRow = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
            installedRow.Children.Add(NotesLook.Glyph(Symbol.Accept, FlashTokens.Font.Size.Keycap, "FlashStatusSuccessBrush"));
            installedRow.Children.Add(NotesLook.Line("Installed", "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush"));
            var installedBadge = new Border
            {
                Background = NotesLook.Brush("FlashBadgeNeutralBgBrush"),
                CornerRadius = new CornerRadius(FlashTokens.Radius.Capsule),
                Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
                VerticalAlignment = VerticalAlignment.Center,
                Child = installedRow,
            };
            Grid.SetColumn(installedBadge, 2);
            footer.Children.Add(installedBadge);
        }
        else
        {
            var actionLabel = isUpdate ? "Update" : "Install";
            var actionBtn = NotesLook.Pill($"flash.store.action.{item.RowIndex}", $"{actionLabel} {item.Title}", onPrimary);
            actionBtn.Content = NotesLook.Line(actionLabel, "SettingsBodyMedium", FlashTokens.Font.Size.SectionHeader, "FlashTextPrimaryBrush");
            actionBtn.Background = NotesLook.Brush("FlashFillSelectedElevatedBrush");
            actionBtn.BorderBrush = NotesLook.Brush("FlashStrokeOverlayBrush");
            Grid.SetColumn(actionBtn, 2);
            footer.Children.Add(actionBtn);
        }

        Grid.SetRow(footer, 2);
        layout.Children.Add(footer);

        return new Border
        {
            Background = NotesLook.Brush("FlashBgCardBrush"),
            BorderBrush = NotesLook.Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Card),
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            VerticalAlignment = VerticalAlignment.Stretch,
            Child = layout,
        };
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
        var tone = FallbackTone(item);
        var fallback = IconBadge.Create(size, radius, FlashTokens.Icon.Semantic.Size);
        IconBadge.Paint(fallback, tone, FallbackSymbol(item));

        var bitmap = LoadIcon(item, size);
        if (bitmap is null)
        {
            return fallback;
        }

        var layers = new Grid();
        fallback.Visibility = Visibility.Collapsed;
        layers.Children.Add(fallback);

        var image = new Image
        {
            Source = bitmap,
            HorizontalAlignment = HorizontalAlignment.Stretch,
            VerticalAlignment = VerticalAlignment.Stretch,
            Stretch = Stretch.UniformToFill,
        };
        image.ImageFailed += (_, _) =>
        {
            image.Visibility = Visibility.Collapsed;
            fallback.Visibility = Visibility.Visible;
        };
        layers.Children.Add(image);

        var slot = new Border
        {
            Width = size,
            Height = size,
            CornerRadius = new CornerRadius(radius),
            VerticalAlignment = VerticalAlignment.Center,
            Child = layers,
        };
        AutomationProperties.SetAccessibilityView(slot, AccessibilityView.Raw);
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

    private static BadgeTone FallbackTone(StoreCardItem item) =>
        item.IconKey switch
        {
            "storeicon:native.projects" => BadgeTone.Azure,
            "storeicon:native.obsidian" => BadgeTone.Violet,
            "storeicon:native.onepassword" or "storeicon:native.bitwarden" => BadgeTone.Indigo,
            "storeicon:native.browsers" => BadgeTone.Sky,
            "storeicon:native.calendar" => BadgeTone.Coral,
            "storeicon:native.contacts" => BadgeTone.Emerald,
            "storeicon:native.winget" => BadgeTone.Amber,
            "storeicon:warning" => BadgeTone.Rose,
            _ => BadgeTone.Magenta,
        };
}
