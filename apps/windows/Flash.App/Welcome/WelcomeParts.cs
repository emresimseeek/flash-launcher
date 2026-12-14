using Flash.App.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using O = Flash.Design.FlashTokens.Onboarding;
using T = Flash.Design.FlashTokens;

namespace Flash.App.Welcome;

/// <summary>The welcome pages' building blocks: brushes and type from WelcomeStyles.xaml, every size from the
/// onboarding tokens.</summary>
internal static class WelcomeParts
{
    /// <summary>The one hairline every card, stage, keycap and capsule draws.</summary>
    public static Thickness Hairline => new(T.Launcher.DividerWidth);

    /// <summary>A page: centred in the step area.</summary>
    public static StackPanel Page() => new()
    {
        HorizontalAlignment = HorizontalAlignment.Center,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A text block in a welcome style.</summary>
    public static TextBlock Text(string? text, string style) => new() { Text = text ?? "", Style = SettingsUi.StyleOf(style) };

    /// <summary>A step's title and the line under it.</summary>
    public static StackPanel Header(string title, string subtitle)
    {
        var header = new StackPanel { Spacing = O.TitleGap, Margin = new Thickness(0, 0, 0, O.HeaderBottom) };
        var heading = Text(title, "WelcomeTitle");
        Microsoft.UI.Xaml.Automation.AutomationProperties.SetHeadingLevel(heading, Microsoft.UI.Xaml.Automation.Peers.AutomationHeadingLevel.Level1);
        header.Children.Add(heading);
        header.Children.Add(Text(subtitle, "WelcomeBody"));
        return header;
    }

    /// <summary>A card face: the card fill and hairline, or the selection's.</summary>
    public static Border Card(UIElement child, bool selected) => new()
    {
        Style = SettingsUi.StyleOf(selected ? "WelcomeCardSelected" : "WelcomeCard"),
        CornerRadius = new CornerRadius(O.CardRadius),
        BorderThickness = Hairline,
        Child = child,
    };

    /// <summary>A highlight pill: a glyph and a few words.</summary>
    public static Border Pill(Symbol glyph, string text)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = T.Space.S, VerticalAlignment = VerticalAlignment.Center };
        row.Children.Add(new Viewbox
        {
            Width = T.Font.Size.Footer,
            Height = T.Font.Size.Footer,
            Child = new SymbolIcon { Symbol = glyph, Style = SettingsUi.StyleOf("WelcomePillGlyph") },
        });
        row.Children.Add(Text(text, "WelcomeLabel"));
        return new Border
        {
            Style = SettingsUi.StyleOf("WelcomePill"),
            CornerRadius = new CornerRadius(O.PillHeight),
            BorderThickness = Hairline,
            Height = O.PillHeight,
            Padding = new Thickness(O.PillPadH, 0, O.PillPadH, 0),
            Child = row,
        };
    }

    /// <summary>The accent badge beside a card title.</summary>
    public static Border Badge(string text) => new()
    {
        Style = SettingsUi.StyleOf("WelcomeBadge"),
        CornerRadius = new CornerRadius(O.BadgeHeight),
        Height = O.BadgeHeight,
        Padding = new Thickness(O.BadgePadH, 0, O.BadgePadH, 0),
        VerticalAlignment = VerticalAlignment.Center,
        Child = Text(text, "WelcomeBadgeText"),
    };

    /// <summary>A combo's keycaps: the hotkey cards' size, or the last page's larger one. Space is wider.</summary>
    public static StackPanel Keycaps(IEnumerable<string> caps, bool large)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = O.KeyGap, HorizontalAlignment = HorizontalAlignment.Center };
        foreach (var cap in caps)
        {
            var space = cap == "Space";
            row.Children.Add(new Border
            {
                Style = SettingsUi.StyleOf("WelcomeKeycap"),
                CornerRadius = new CornerRadius(O.KeyRadius),
                BorderThickness = Hairline,
                Height = large ? O.ReadyKeyHeight : O.KeyHeight,
                MinWidth = space ? (large ? O.ReadySpaceMinWidth : O.SpaceMinWidth) : (large ? O.ReadyModMinWidth : O.KeyMinWidth),
                Padding = new Thickness(large && space ? O.ReadySpacePadH : O.KeyPadH, 0, large && space ? O.ReadySpacePadH : O.KeyPadH, 0),
                Child = Text(cap, large ? "WelcomeReadyKeycapText" : "WelcomeKeycapText"),
            });
        }
        return row;
    }

    /// <summary>A setup card: an icon tile, a title over a note, and the switch at the right.</summary>
    public static Border SetupCard(Symbol glyph, string title, string note, FrameworkElement control)
    {
        var grid = new Grid { ColumnSpacing = T.Space.M };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var tile = new Border
        {
            Style = SettingsUi.StyleOf("WelcomeIconBox"),
            CornerRadius = new CornerRadius(O.SetupIconRadius),
            BorderThickness = Hairline,
            Width = O.SetupIconSize,
            Height = O.SetupIconSize,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new Viewbox
            {
                Width = O.SetupGlyphSize,
                Height = O.SetupGlyphSize,
                Child = new SymbolIcon { Symbol = glyph, Style = SettingsUi.StyleOf("WelcomeIconGlyph") },
            },
        };
        grid.Children.Add(tile);
        var words = new StackPanel { Spacing = T.Space.Xs, VerticalAlignment = VerticalAlignment.Center };
        words.Children.Add(Text(title, "WelcomeCardTitle"));
        var line = Text(note, "WelcomeCardNote");
        line.MaxLines = 2;
        words.Children.Add(line);
        Grid.SetColumn(words, 1);
        grid.Children.Add(words);
        control.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(control, 2);
        grid.Children.Add(control);
        var card = Card(grid, selected: false);
        card.Height = O.SetupCardHeight;
        card.Padding = new Thickness(O.SetupCardPadding);
        return card;
    }
}
