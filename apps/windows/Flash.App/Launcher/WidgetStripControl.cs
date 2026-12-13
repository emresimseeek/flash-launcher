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
/// <see cref="FlashTokens"/> and app theme resources.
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
                0,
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
            _cards.Children.Add(BuildCard(card, snapshot.ShowShortcuts));
        }
        _root.Visibility = Visibility.Visible;
        return true;
    }

    private Button BuildCard(WidgetCard card, bool showShortcuts)
    {
        var grid = new Grid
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
            Background = BrushOf(card.Active ? "FlashBgElevatedBrush" : "FlashBgCardBrush"),
            BorderBrush = BrushOf(card.Active ? "FlashAccentFillBrush" : "FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });

        var topRow = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        topRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var glyph = SymbolNames.Of(StudioValues.WidgetSymbolName(card.Icon)) ?? Symbol.ViewAll;
        var icon = new Viewbox
        {
            Width = FlashTokens.FontSize.Body,
            Height = FlashTokens.FontSize.Body,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new SymbolIcon
            {
                Symbol = glyph,
                Foreground = BrushOf(card.Active ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush"),
            },
        };
        Grid.SetColumn(icon, 0);
        topRow.Children.Add(icon);

        var title = new TextBlock
        {
            Text = card.Title,
            FontSize = FlashTokens.FontSize.Footer,
            Foreground = BrushOf("FlashTextPrimaryBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(title, 1);
        topRow.Children.Add(title);

        if (showShortcuts && card.Slot is >= 1 and <= 9)
        {
            var cap = new Border
            {
                Style = SettingsUi.StyleOf("SettingsKeycap"),
                BorderThickness = new Thickness(SettingsLayout.Border),
                Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
                Child = new TextBlock
                {
                    Style = SettingsUi.StyleOf("SettingsKeycapText"),
                    Text = $"Alt+{card.Slot}",
                },
            };
            Grid.SetColumn(cap, 2);
            topRow.Children.Add(cap);
        }

        Grid.SetRow(topRow, 0);
        grid.Children.Add(topRow);

        var bottomRow = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bottomRow.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var subtitle = new TextBlock
        {
            Text = card.Subtitle,
            FontSize = FlashTokens.FontSize.Keycap,
            Foreground = BrushOf("FlashTextSecondaryBrush"),
            TextTrimming = TextTrimming.CharacterEllipsis,
            MaxLines = 1,
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(subtitle, 0);
        bottomRow.Children.Add(subtitle);

        if (!string.IsNullOrWhiteSpace(card.Badge))
        {
            var badge = new TextBlock
            {
                Text = card.Badge,
                FontSize = FlashTokens.FontSize.Keycap,
                Foreground = BrushOf(card.Active ? "FlashAccentTextBrush" : "FlashTextTertiaryBrush"),
                MaxLines = 1,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(badge, 1);
            bottomRow.Children.Add(badge);
        }

        Grid.SetRow(bottomRow, 1);
        grid.Children.Add(bottomRow);

        var button = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            IsTabStop = false,
            Content = grid,
        };
        AutomationProperties.SetAutomationId(button, $"flash.widgets.card.{card.Id}");
        AutomationProperties.SetName(button, $"{card.Title}, {card.Badge}");
        button.Click += (_, _) => CardActivated?.Invoke(card);
        return button;
    }

    private static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;
}
