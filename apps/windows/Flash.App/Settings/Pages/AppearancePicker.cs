using Flash.App.Look;
using Flash.Design;
using Flash.Kit.Look;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// The General page's theme gallery and accent strip. Each theme tile is a miniature window drawn in that theme's
/// own colours (sidebar, card, title and subtitle lines, accent button); System shows Space Black and Warm Cream
/// side by side. Each swatch shows the accent it picks, the Windows one the live personalization colour. The
/// choice is written to the core, whose change event repaints every window.
/// </summary>
internal static class AppearancePicker
{
    private const string ThemeGroup = "theme", AccentGroup = "accent";

    /// <summary>The Theme row: the chosen theme's name and what it does, with the gallery under it.</summary>
    public static Grid ThemeRow(IAppearanceSettingsModel model, UIElement? error)
    {
        var theme = ThemeCatalog.ParseTheme(model.Theme);
        var under = new StackPanel { Spacing = FlashTokens.Space.Xs };
        under.Children.Add(Gallery(model));
        if (error is not null)
        {
            under.Children.Add(error);
        }
        return Row("Theme", Note(ThemeSummary(theme)), under);
    }

    /// <summary>The Accent row: the swatch strip, with the chosen accent's name under it.</summary>
    public static Grid AccentRow(IAppearanceSettingsModel model, UIElement? error)
    {
        var accent = ThemeCatalog.ParseAccent(model.Accent);
        var under = new StackPanel { Spacing = FlashTokens.Space.Xs };
        under.Children.Add(Accents(model));
        under.Children.Add(Note(AccentSummary(accent)));
        if (error is not null)
        {
            under.Children.Add(error);
        }
        return Row("Accent", null, under);
    }

    private static string ThemeSummary(FlashTheme theme) => theme switch
    {
        FlashTheme.System => SystemLook.Current.IsDark ? "Follows Windows: dark now" : "Follows Windows: light now",
        _ => ThemeCatalog.Themes.First(t => t.Theme == theme).Label,
    };

    private static string AccentSummary(FlashAccent accent) => accent switch
    {
        FlashAccent.Default => "Default: the theme's own accent.",
        FlashAccent.Windows => "Windows: follows your accent colour in Personalization.",
        _ => ThemeCatalog.Accents.First(a => a.Accent == accent).Label,
    };

    // Four equal columns keep the theme tiles symmetric left-to-right inside the card with uniform gutters.
    private static Grid Gallery(IAppearanceSettingsModel model)
    {
        const int columns = 4;
        var grid = new Grid
        {
            ColumnSpacing = FlashTokens.Settings.ThemeGalleryGap,
            RowSpacing = FlashTokens.Space.M,
            Margin = new Thickness(0, FlashTokens.Space.Xs, 0, 0),
        };
        for (var c = 0; c < columns; c++)
        {
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        }
        AutomationProperties.SetAutomationId(grid, "flash.settings.theme");
        var shown = ThemeCatalog.ParseTheme(model.Theme);
        for (var i = 0; i < ThemeCatalog.Themes.Count; i++)
        {
            if (i % columns == 0)
            {
                grid.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            }
            var (theme, value, label) = ThemeCatalog.Themes[i];
            var chosen = theme == shown;
            var face = theme == FlashTheme.System ? SystemTile() : Tile(ThemeResolution.Preview(theme));
            var choice = Choice(ThemeGroup, face, chosen, () => model.PickTheme(value), "SettingsThemeTileChoice");
            Name(choice, $"flash.settings.theme.{value}", label);
            var column = new StackPanel { Spacing = FlashTokens.Space.Xs, HorizontalAlignment = HorizontalAlignment.Center };
            column.Children.Add(choice);
            var name = new TextBlock
            {
                Text = label,
                Style = StyleOf(chosen ? "SettingsThemeTileNameChosen" : "SettingsThemeTileName"),
                MaxWidth = FlashTokens.Settings.ThemeTileWidth,
            };
            // The name under a tile picks it too: it reads as part of the tile.
            name.Tapped += (_, _) => _ = model.PickTheme(value);
            column.Children.Add(name);
            Grid.SetRow(column, i / columns);
            Grid.SetColumn(column, i % columns);
            grid.Children.Add(column);
        }
        return grid;
    }

    // A miniature window: a sidebar strip on the left, a card holding a title line, a subtitle line and an accent
    // button, all clipped to the tile's rounded corner.
    private static Border Tile(ThemePreview p)
    {
        var inset = FlashTokens.Settings.ThemeTileInset;
        var body = new Grid { Background = TokenColor.Brush(p.Window) };
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(FlashTokens.Settings.ThemeTileSidebarWidth) });
        body.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        body.Children.Add(new Border { Background = TokenColor.Brush(p.Sidebar), BorderBrush = TokenColor.Brush(p.Stroke), BorderThickness = new Thickness(0, 0, SettingsLayout.Border, 0) });
        var lines = new StackPanel { Spacing = FlashTokens.Space.Xs, VerticalAlignment = VerticalAlignment.Top };
        lines.Children.Add(Line(p.Text, FlashTokens.Settings.ThemeTileLineWidth));
        lines.Children.Add(Line(p.SecondaryText, FlashTokens.Settings.ThemeTileLineShortWidth));
        var button = new Border
        {
            Width = FlashTokens.Settings.ThemeTileAccentWidth,
            Height = FlashTokens.Settings.ThemeTileAccentHeight,
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTilePillRadius),
            Background = TokenColor.Brush(p.Accent),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
        };
        var cardBody = new Grid();
        cardBody.Children.Add(lines);
        cardBody.Children.Add(button);
        var card = new Border
        {
            Background = TokenColor.Brush(p.Card),
            BorderBrush = TokenColor.Brush(p.Stroke),
            BorderThickness = new Thickness(SettingsLayout.Border),
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTileCardRadius),
            Padding = new Thickness(inset),
            Margin = new Thickness(inset),
        };
        card.Child = cardBody;
        Grid.SetColumn(card, 1);
        body.Children.Add(card);
        return new Border
        {
            Width = FlashTokens.Settings.ThemeTileWidth,
            Height = FlashTokens.Settings.ThemeTileHeight,
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTileRadius),
            BorderBrush = TokenColor.Brush(p.Stroke),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = body,
        };
    }

    // System: the dark half and the light half of the same miniature, side by side.
    private static Border SystemTile()
    {
        var dark = ThemeResolution.Preview(FlashTheme.System, systemDark: true);
        var light = ThemeResolution.Preview(FlashTheme.System, systemDark: false);
        var row = new Grid();
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        var left = HalfTile(dark);
        var right = HalfTile(light);
        Grid.SetColumn(right, 1);
        row.Children.Add(left);
        row.Children.Add(right);
        return new Border
        {
            Width = FlashTokens.Settings.ThemeTileWidth,
            Height = FlashTokens.Settings.ThemeTileHeight,
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTileRadius),
            BorderBrush = TokenColor.Brush(dark.Stroke),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Child = row,
        };
    }

    private static Grid HalfTile(ThemePreview p)
    {
        var inset = FlashTokens.Settings.ThemeTileInset;
        var cell = new Grid { Background = TokenColor.Brush(p.Window) };
        var lines = new StackPanel { Spacing = FlashTokens.Space.Xs };
        lines.Children.Add(Line(p.Text, FlashTokens.Settings.ThemeTileLineShortWidth));
        lines.Children.Add(Line(p.SecondaryText, FlashTokens.Settings.ThemeTileLineShortWidth / 2));
        var button = new Border
        {
            Width = FlashTokens.Settings.ThemeTileAccentWidth,
            Height = FlashTokens.Settings.ThemeTileAccentHeight,
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTilePillRadius),
            Background = TokenColor.Brush(p.Accent),
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
        };
        var inner = new Grid();
        inner.Children.Add(lines);
        inner.Children.Add(button);
        cell.Children.Add(new Border
        {
            Background = TokenColor.Brush(p.Card),
            BorderBrush = TokenColor.Brush(p.Stroke),
            BorderThickness = new Thickness(SettingsLayout.Border),
            CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTileCardRadius),
            Padding = new Thickness(inset),
            Margin = new Thickness(inset),
            Child = inner,
        });
        return cell;
    }

    private static Border Line(uint rgb, double width) => new()
    {
        Width = width,
        Height = FlashTokens.Settings.ThemeTileLineHeight,
        CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeTileLineRadius),
        Background = TokenColor.Brush(rgb),
        HorizontalAlignment = HorizontalAlignment.Left,
    };

    /// <summary>One round swatch per accent; Default shows the chosen theme's own accent and Windows the live one.</summary>
    private static StackPanel Accents(IAppearanceSettingsModel model)
    {
        var shown = ThemeResolution.FromSettings(model.Theme, model.Accent);
        var chosenAccent = ThemeCatalog.ParseAccent(model.Accent);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        AutomationProperties.SetAutomationId(row, "flash.settings.accent");
        foreach (var (accent, value, label) in ThemeCatalog.Accents)
        {
            var dot = new Ellipse
            {
                Width = FlashTokens.Settings.SwatchSize,
                Height = FlashTokens.Settings.SwatchSize,
                Fill = TokenColor.Brush(shown.SwatchRgb(accent)),
                Stroke = TokenColor.Brush(shown.Rgb(ColorRole.StrokeControl)),
                StrokeThickness = SettingsLayout.Border,
            };
            var swatch = Choice(AccentGroup, dot, accent == chosenAccent, () => model.PickAccent(value), "SettingsSwatchChoice");
            Name(swatch, $"flash.settings.accent.{value}", accent switch
            {
                FlashAccent.Default => "Default (theme accent)",
                FlashAccent.Windows => "Windows accent",
                _ => label,
            });
            row.Children.Add(swatch);
        }
        return row;
    }

    // A choice inside the three appearance rings; the ring's gap and width are tokens, its radius the style's.
    private static RadioButton Choice(string group, UIElement content, bool chosen, Func<bool> picked, string style)
    {
        var choice = new RadioButton
        {
            Style = StyleOf(style),
            GroupName = group,
            Content = content,
            IsChecked = chosen,
            Padding = new Thickness(FlashTokens.Settings.ThemeTileRingGap),
            BorderThickness = new Thickness(FlashTokens.Settings.SwatchStrokeWidth),
        };
        // The model decides against the store at the click; a flag kept from when the page was drawn went stale
        // once another tile was picked, and the tile that was chosen then ignored its next click.
        choice.Click += (_, _) => _ = picked();
        return choice;
    }

    // A tile or swatch is a colour alone, so its name is what a screen reader and a hover read.
    private static void Name(FrameworkElement element, string automationId, string label)
    {
        AutomationProperties.SetAutomationId(element, automationId);
        AutomationProperties.SetName(element, label);
        ToolTipService.SetToolTip(element, label);
    }
}
