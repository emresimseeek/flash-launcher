using Flash.App.Settings;
using Flash.Design;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Notes;

/// <summary>
/// The Notes &amp; Tasks window's parts, built from the Flash tokens the way the Mac's NotesMetrics maps them.
/// </summary>
internal static class NotesLook
{
    public const double PillHeight = FlashTokens.Notes.PillHeight;
    public const double PillPadH = FlashTokens.Notes.PillPadH;
    public const double PillRadius = FlashTokens.Notes.PillRadius;
    public const double FooterHeight = FlashTokens.Notes.FooterHeight;
    public const double SearchHeight = FlashTokens.Notes.SearchFieldHeight;
    public const double DotSize = FlashTokens.Notes.StatusDotSize;
    public const double EditorMaxWidth = FlashTokens.Notes.EditorMaxWidth;

    /// <summary>A brush of the app's theme; under NativeAOT a lookup is type-tested, never cast.</summary>
    public static Brush? Brush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;

    /// <summary>The code font, from the family token.</summary>
    public static FontFamily Mono { get; } = new(string.Join(", ", FlashTokens.Font.Family.Mono));

    /// <summary>A one-line text in a settings text style at a token size.</summary>
    public static TextBlock Line(string text, string style, double size, string brush = "FlashTextPrimaryBrush") => new()
    {
        Style = SettingsUi.StyleOf(style),
        Text = text,
        FontSize = size,
        Foreground = Brush(brush),
        TextWrapping = TextWrapping.NoWrap,
        TextTrimming = TextTrimming.CharacterEllipsis,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A glyph from the Symbol enum scaled to <paramref name="size"/>.</summary>
    public static Viewbox Glyph(Symbol symbol, double size, string brush) => new()
    {
        Width = size,
        Height = size,
        Child = new SymbolIcon(symbol) { Foreground = Brush(brush) },
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>A one-epx divider line.</summary>
    public static Border Hairline(bool isVertical) => isVertical
        ? new Border { Width = FlashTokens.Launcher.DividerWidth, Background = Brush("FlashStrokeDividerBrush") }
        : new Border { Height = FlashTokens.Launcher.DividerWidth, Background = Brush("FlashStrokeDividerBrush") };

    /// <summary>A pill button that never takes the keyboard, named for screen readers and the tooltip.</summary>
    public static Button Pill(string automationId, string tip, Action click)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Height = PillHeight,
            MinWidth = PillHeight,
            Padding = new Thickness(PillPadH, 0, PillPadH, 0),
            CornerRadius = new CornerRadius(PillRadius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(button, automationId);
        AutomationProperties.SetName(button, tip);
        ToolTipService.SetToolTip(button, tip);
        button.Click += (_, _) => click();
        return button;
    }

    /// <summary>Paints a pill as selected (fill and control stroke) or at rest on <paramref name="rest"/>.</summary>
    public static void Paint(Control pill, bool isActive, string rest)
    {
        pill.Background = Brush(isActive ? "FlashFillSelectedBrush" : rest);
        pill.BorderBrush = Brush(isActive ? "FlashStrokeControlBrush" : rest);
    }

    /// <summary>A pill's content: an optional glyph and an optional title.</summary>
    public static StackPanel Face(Symbol? symbol, string? title, string brush)
    {
        var face = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        if (symbol is { } s)
        {
            face.Children.Add(Glyph(s, FlashTokens.Font.Size.Keycap, brush));
        }
        if (title is not null)
        {
            face.Children.Add(Line(title, "SettingsBody", FlashTokens.Font.Size.Footer, brush));
        }
        return face;
    }

    /// <summary>A plain text field in the field fill with a divider stroke, as the Mac's search and quick-add fields.</summary>
    public static TextBox Field(string automationId, string placeholder, double height)
    {
        var box = new TextBox
        {
            Style = SettingsUi.StyleOf("SettingsTextBox"),
            PlaceholderText = placeholder,
            MinHeight = height,
            FontSize = FlashTokens.Font.Size.Footer,
            Background = Brush("FlashFillFieldBrush"),
            BorderBrush = Brush("FlashStrokeDividerBrush"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(PillRadius),
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(box, automationId);
        AutomationProperties.SetName(box, placeholder);
        return box;
    }
}
