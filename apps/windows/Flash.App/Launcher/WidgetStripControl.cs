using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher;

/// <summary>
/// Opt-in horizontal widget strip rendered above empty Root Search only when <c>[widgets] enabled == true</c>.
/// Collapsed (<c>0 px</c>) when disabled. Every dimension, radius, font, and brush comes strictly from
/// <see cref="FlashTokens"/> and app theme resources (zero literal design values).
/// </summary>
internal sealed class WidgetStripControl
{
    private readonly Border _root;
    private readonly StackPanel _cards;

    /// <summary>Raised when a user clicks or activates one widget card.</summary>
    public event Action<WidgetCard>? CardActivated;

    /// <summary>Creates the collapsed widget strip container.</summary>
    public WidgetStripControl()
    {
        _cards = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Widgets.CardGap,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var scroller = new ScrollViewer
        {
            HorizontalScrollMode = ScrollMode.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Hidden,
            VerticalScrollMode = ScrollMode.Disabled,
            VerticalScrollBarVisibility = ScrollBarVisibility.Disabled,
            IsTabStop = false,
            Content = _cards,
        };
        _root = new Border
        {
            Height = FlashTokens.Widgets.StripHeight,
            Padding = new Thickness(
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Widgets.StripPadTop,
                FlashTokens.Launcher.ContentInset,
                FlashTokens.Widgets.StripPadBottom),
            Visibility = Visibility.Collapsed,
            Child = scroller,
        };
        AutomationProperties.SetAutomationId(_root, "flash.widgets.strip");
        AutomationProperties.SetName(_root, "Root Search Widgets");
    }

    /// <summary>The visual root hosted inside <c>LauncherWindow</c>'s <c>WidgetStripSlot</c>.</summary>
    public UIElement Root => _root;

    /// <summary>True while the strip is visible on screen.</summary>
    public bool IsShown => _root.Visibility == Visibility.Visible;

    /// <summary>Updates the rendered cards; collapses completely when <paramref name="snapshot"/> is disabled, empty, or hidden.</summary>
    public bool Render(WidgetsSnapshot? snapshot, bool showOnEmptyRoot)
    {
        if (!showOnEmptyRoot || snapshot is not { Enabled: true, Cards.Count: > 0 })
        {
            _cards.Children.Clear();
            _root.Visibility = Visibility.Collapsed;
            return false;
        }
        _cards.Children.Clear();
        foreach (var card in snapshot.Cards)
        {
            if (string.Equals(card.Id, "focus", StringComparison.Ordinal))
            {
                continue;
            }
            _cards.Children.Add(BuildCard(card, snapshot.ShowShortcuts));
        }
        if (_cards.Children.Count == 0)
        {
            _root.Visibility = Visibility.Collapsed;
            return false;
        }
        _root.Visibility = Visibility.Visible;
        return true;
    }

    private Button BuildCard(WidgetCard card, bool showShortcuts)
    {
        var restingBg = BrushOf(card.Active ? "FlashBgElevatedBrush" : "FlashBgCardBrush");
        var hoverBg = BrushOf("FlashFillHoverBrush");
        var restingBorder = BrushOf(card.Active ? "FlashAccentFillBrush" : "FlashStrokeControlBrush");
        var hoverBorder = BrushOf(card.Active ? "FlashAccentFillBrush" : "FlashStrokeOverlayBrush");

        var surface = new Grid
        {
            MinWidth = FlashTokens.Widgets.CardMinWidth,
            MaxWidth = FlashTokens.Widgets.CardMaxWidth,
            Height = FlashTokens.Widgets.CardHeight,
            Padding = new Thickness(
                FlashTokens.Widgets.CardPaddingH,
                FlashTokens.Widgets.CardPaddingV,
                FlashTokens.Widgets.CardPaddingH,
                FlashTokens.Widgets.CardPaddingV),
            CornerRadius = new CornerRadius(FlashTokens.Widgets.CardRadius),
            Background = restingBg,
            BorderBrush = restingBorder,
            BorderThickness = new Thickness(SettingsLayout.Border),
            ColumnSpacing = FlashTokens.Space.S,
        };
        surface.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        surface.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });

        // Left: semantic squircle icon tile.
        var (tileBgKey, tileFgKey) = IconBrushKeys(card.Icon, card.Active);
        var glyph = SymbolNames.Of(StudioValues.WidgetSymbolName(card.Icon)) ?? Symbol.ViewAll;
        var iconTile = new Border
        {
            Width = FlashTokens.Widgets.IconBoxSize,
            Height = FlashTokens.Widgets.IconBoxSize,
            CornerRadius = new CornerRadius(FlashTokens.Widgets.IconBoxRadius),
            Background = BrushOf(tileBgKey),
            VerticalAlignment = VerticalAlignment.Center,
            Child = new Viewbox
            {
                Width = FlashTokens.Widgets.IconGlyphSize,
                Height = FlashTokens.Widgets.IconGlyphSize,
                HorizontalAlignment = HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Child = new SymbolIcon
                {
                    Symbol = glyph,
                    Foreground = BrushOf(tileFgKey),
                },
            },
        };
        Grid.SetColumn(iconTile, 0);
        surface.Children.Add(iconTile);

        // Right: clean 2-line vertical stack (title + quiet keycap on line 1; full-width subtitle on line 2).
        var textStack = new Grid { VerticalAlignment = VerticalAlignment.Center };
        textStack.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        textStack.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var headerRow = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        headerRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        headerRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var title = new TextBlock
        {
            Text = card.Title,
            FontSize = FlashTokens.Font.Size.Footer,
            FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Match),
            Foreground = BrushOf("FlashTextPrimaryBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(title, 0);
        headerRow.Children.Add(title);

        if (showShortcuts && card.Slot is >= 1 and <= 9)
        {
            var cap = new Border
            {
                Style = SettingsUi.StyleOf("SettingsKeycap"),
                BorderThickness = new Thickness(SettingsLayout.Border),
                Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
                VerticalAlignment = VerticalAlignment.Center,
                Child = new TextBlock
                {
                    Style = SettingsUi.StyleOf("SettingsKeycapText"),
                    Text = $"Alt+{card.Slot}",
                },
            };
            Grid.SetColumn(cap, 1);
            headerRow.Children.Add(cap);
        }
        else if (!string.IsNullOrWhiteSpace(card.Badge))
        {
            var badge = new TextBlock
            {
                Text = card.Badge,
                FontSize = FlashTokens.Font.Size.Keycap,
                Foreground = BrushOf(card.Active ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush"),
                MaxLines = 1,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(badge, 1);
            headerRow.Children.Add(badge);
        }

        Grid.SetRow(headerRow, 0);
        textStack.Children.Add(headerRow);

        var detailLine = !string.IsNullOrWhiteSpace(card.Subtitle) ? card.Subtitle : card.Badge;
        var subtitle = new TextBlock
        {
            Text = detailLine,
            FontSize = FlashTokens.Font.Size.Keycap,
            Foreground = BrushOf("FlashTextSecondaryBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetRow(subtitle, 1);
        textStack.Children.Add(subtitle);

        Grid.SetColumn(textStack, 1);
        surface.Children.Add(textStack);

        var button = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            IsTabStop = false,
            Content = surface,
        };
        button.PointerEntered += (_, _) =>
        {
            surface.Background = hoverBg;
            surface.BorderBrush = hoverBorder;
        };
        button.PointerExited += (_, _) =>
        {
            surface.Background = restingBg;
            surface.BorderBrush = restingBorder;
        };
        AutomationProperties.SetAutomationId(button, $"flash.widgets.card.{card.Id}");
        AutomationProperties.SetName(button, string.IsNullOrWhiteSpace(detailLine) ? card.Title : $"{card.Title}, {detailLine}");
        button.Click += (_, _) => CardActivated?.Invoke(card);
        return button;
    }

    private static (string BgKey, string FgKey) IconBrushKeys(string icon, bool active)
    {
        if (active)
        {
            return ("FlashBadgeAccentBgBrush", "FlashBadgeAccentFgBrush");
        }
        return icon switch
        {
            "calendar" => ("FlashBadgeAccentBgBrush", "FlashBadgeAccentFgBrush"),
            "music" => ("FlashBadgeDangerBgBrush", "FlashBadgeDangerFgBrush"),
            "note" => ("FlashBadgeWarningBgBrush", "FlashBadgeWarningFgBrush"),
            "sparkles" => ("FlashBadgePurpleBgBrush", "FlashBadgePurpleFgBrush"),
            "puzzle" => ("FlashBadgeSuccessBgBrush", "FlashBadgeSuccessFgBrush"),
            _ => ("FlashBadgeNeutralBgBrush", "FlashBadgeNeutralFgBrush"),
        };
    }

    private static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;
}
