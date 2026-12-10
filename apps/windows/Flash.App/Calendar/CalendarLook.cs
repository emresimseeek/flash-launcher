using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Calendar;

/// <summary>
/// The Calendar window's building blocks, built in code: every brush is a theme token read by key, every
/// size a token, and an event's own colour is core data drawn through the one colour conversion.
/// </summary>
internal static class CalendarLook
{
    /// <summary>A theme brush by key. A pattern check, never a cast: explicit casts of objects read back
    /// from WinUI threw under NativeAOT.</summary>
    public static Brush? BrushOf(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;

    // Built from the token's family list: reading a font family out of the resources threw under NativeAOT.
    public static FontFamily UiFont() => new(string.Join(", ", FlashTokens.Font.Family.Ui));

    /// <summary>One line of text in the UI font, trimmed with an ellipsis when it does not fit.</summary>
    public static TextBlock Text(string text, double size, string brushKey) => new()
    {
        Text = text,
        FontFamily = UiFont(),
        FontSize = size,
        Foreground = BrushOf(brushKey),
        TextTrimming = TextTrimming.CharacterEllipsis,
        TextWrapping = TextWrapping.NoWrap,
    };

    /// <summary>Text in the medium weight, for titles.</summary>
    public static TextBlock Strong(string text, double size, string brushKey)
    {
        var block = Text(text, size, brushKey);
        block.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Medium);
        return block;
    }

    /// <summary>A small square button that shows a symbol and names itself for screen readers and tooltips.</summary>
    public static Button IconButton(Symbol symbol, string name, Action clicked)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Content = new SymbolIcon(symbol),
            Padding = new Thickness(FlashTokens.Space.Xs),
            BorderThickness = new Thickness(SettingsLayout.Border),
            MinWidth = FlashTokens.Settings.TonePillSize,
            MinHeight = FlashTokens.Settings.TonePillSize,
        };
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => clicked();
        return button;
    }

    /// <summary>An event's own colour, or the accent when the provider sent none.</summary>
    public static Brush? EventBrush(string colorHex) =>
        VisualPalette.ParseHex(colorHex) is { } rgb ? TokenColor.Brush(rgb) : BrushOf("FlashAccentFillBrush");

    /// <summary>A one-token divider line, horizontal or vertical.</summary>
    public static Border Divider(bool isVertical) => isVertical
        ? new Border { Width = FlashTokens.Launcher.DividerWidth, Background = BrushOf("FlashStrokeDividerBrush") }
        : new Border { Height = FlashTokens.Launcher.DividerWidth, Background = BrushOf("FlashStrokeDividerBrush") };

    /// <summary>A small rounded badge with a label, the inspector's calendar chip and the week number.</summary>
    public static Border Badge(string text, string backgroundKey, string foregroundKey) => new()
    {
        Background = BrushOf(backgroundKey),
        CornerRadius = new CornerRadius(FlashTokens.RichUi.BadgeRadius),
        Padding = new Thickness(FlashTokens.RichUi.BadgePaddingH, 0, FlashTokens.RichUi.BadgePaddingH, 0),
        MinHeight = FlashTokens.RichUi.BadgeHeight,
        VerticalAlignment = VerticalAlignment.Center,
        Child = new TextBlock
        {
            Text = text,
            FontFamily = UiFont(),
            FontSize = FlashTokens.Font.Size.SectionHeader,
            Foreground = BrushOf(foregroundKey),
            VerticalAlignment = VerticalAlignment.Center,
        },
    };

    /// <summary>A grid column of a fixed token width.</summary>
    public static ColumnDefinition Column(double width) => new() { Width = new GridLength(width) };

    /// <summary>A grid column that takes the rest.</summary>
    public static ColumnDefinition StarColumn() => new() { Width = new GridLength(1, GridUnitType.Star) };

    /// <summary>A grid column sized by its content.</summary>
    public static ColumnDefinition AutoColumn() => new() { Width = GridLength.Auto };

    /// <summary>A grid row sized by its content.</summary>
    public static RowDefinition AutoRow() => new() { Height = GridLength.Auto };

    /// <summary>A grid row that takes the rest.</summary>
    public static RowDefinition StarRow() => new() { Height = new GridLength(1, GridUnitType.Star) };

    /// <summary>Places <paramref name="child"/> in a grid cell and adds it.</summary>
    public static T At<T>(this Grid grid, T child, int row, int column)
        where T : FrameworkElement
    {
        Grid.SetRow(child, row);
        Grid.SetColumn(child, column);
        grid.Children.Add(child);
        return child;
    }
}
