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
/// The General page's theme chips and accent swatches. Each chip previews its theme in that theme's own colours
/// and each swatch shows the accent it picks, all read from the design tokens; the choice is written to the core,
/// whose change event repaints every window.
/// </summary>
internal static class AppearancePicker
{
    /// <summary>One chip per curated theme, named under it.</summary>
    public static StackPanel Themes(GeneralPageModel model)
    {
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        AutomationProperties.SetAutomationId(row, "flash.settings.theme");
        foreach (var (theme, value, label) in ThemeCatalog.Themes)
        {
            var (window, card, stroke, accent) = ThemeResolution.Preview(theme);
            var face = new Grid
            {
                Width = FlashTokens.Settings.ThemeChipWidth,
                Height = FlashTokens.Settings.ThemeChipHeight,
                CornerRadius = new CornerRadius(FlashTokens.Settings.ThemeChipRadius),
                Background = TokenColor.Brush(window),
                BorderBrush = TokenColor.Brush(stroke),
                BorderThickness = new Thickness(SettingsLayout.Border),
            };
            face.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
            face.RowDefinitions.Add(new RowDefinition { Height = new GridLength(FlashTokens.Settings.ThemeChipBarHeight) });
            var body = new Border { Background = TokenColor.Brush(card), Margin = new Thickness(FlashTokens.Space.Xs) };
            var bar = new Border { Background = TokenColor.Brush(accent) };
            Grid.SetRow(bar, 1);
            face.Children.Add(body);
            face.Children.Add(bar);
            var chip = Pick("theme", face, value == model.Theme, () => model.SetTheme(value));
            chip.Width = FlashTokens.Settings.ThemeChipWidth + (2 * FlashTokens.Settings.SwatchStrokeWidth);
            chip.Height = FlashTokens.Settings.ThemeChipHeight + (2 * FlashTokens.Settings.SwatchStrokeWidth);
            Name(chip, $"flash.settings.theme.{value}", label);
            var column = new StackPanel { Spacing = FlashTokens.Space.Xs };
            column.Children.Add(chip);
            var caption = Note(label);
            caption.HorizontalAlignment = HorizontalAlignment.Center;
            column.Children.Add(caption);
            row.Children.Add(column);
        }
        return row;
    }

    /// <summary>One round swatch per accent; Default shows the chosen theme's own accent.</summary>
    public static StackPanel Accents(GeneralPageModel model)
    {
        var shown = ThemeResolution.FromSettings(model.Theme, model.Accent);
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        AutomationProperties.SetAutomationId(row, "flash.settings.accent");
        foreach (var (accent, value, label) in ThemeCatalog.Accents)
        {
            var dot = new Ellipse
            {
                Width = FlashTokens.Settings.SwatchSize,
                Height = FlashTokens.Settings.SwatchSize,
                Fill = TokenColor.Brush(shown.SwatchRgb(accent)),
            };
            var swatch = Pick("accent", dot, value == model.Accent, () => model.SetAccent(value));
            swatch.Width = FlashTokens.Settings.SwatchSize + (2 * FlashTokens.Settings.SwatchStrokeWidth);
            swatch.Height = swatch.Width;
            // A radius past half the side draws a circle, so the token size itself rounds the swatch fully.
            swatch.CornerRadius = new CornerRadius(FlashTokens.Settings.SwatchSize);
            Name(swatch, $"flash.settings.accent.{value}", label);
            row.Children.Add(swatch);
        }
        return row;
    }

    // The settings choice look, with the chosen one ringed: the ring is the only state a colour swatch can show.
    private static RadioButton Pick(string group, UIElement content, bool chosen, Action picked)
    {
        var choice = new RadioButton
        {
            Style = StyleOf("SettingsChoice"),
            GroupName = group,
            Content = content,
            IsChecked = chosen,
            Padding = new Thickness(0),
            BorderThickness = new Thickness(chosen ? FlashTokens.Settings.SwatchStrokeWidth : 0),
        };
        choice.Click += (_, _) =>
        {
            if (!chosen)
            {
                picked();
            }
        };
        return choice;
    }

    // A swatch is a colour alone, so its name is what a screen reader and a hover read.
    private static void Name(FrameworkElement element, string automationId, string label)
    {
        AutomationProperties.SetAutomationId(element, automationId);
        AutomationProperties.SetName(element, label);
        ToolTipService.SetToolTip(element, label);
    }
}
