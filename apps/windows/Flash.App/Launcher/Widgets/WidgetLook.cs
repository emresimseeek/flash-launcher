using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;

namespace Flash.App.Launcher.Widgets;

/// <summary>What a card renderer needs besides its card: live data, artwork and where inline controls report.</summary>
internal sealed class WidgetRenderContext
{
    /// <summary>Live data, or null in the Settings preview and the gallery.</summary>
    public WidgetLiveCoordinator? Live { get; set; }

    /// <summary>Album art of a media token, or null while it is not read yet.</summary>
    public Func<string, ImageSource?> Artwork { get; set; } = _ => null;

    /// <summary>Raised when an inline control is pressed.</summary>
    public Action<WidgetCard, WidgetInlineAction>? InlineInvoked { get; set; }

    /// <summary>False in previews: controls draw but do nothing.</summary>
    public bool Interactive { get; set; } = true;
}

/// <summary>Brushes, glyphs, text and inline controls of the widget cards, all from tokens and theme resources.</summary>
internal static class WidgetLook
{
    private static readonly Windows.UI.ViewManagement.AccessibilitySettings _accessibility = new();

    /// <summary>A token brush by key as the current theme paints it, or null when the key is missing.</summary>
    public static Brush? BrushOf(string key) =>
        Flash.App.Look.ThemeApplier.ThemedBrush(key, _accessibility.HighContrast)
        ?? (Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null);

    /// <summary>The bright stop of an accent tone, used for the live border and progress.</summary>
    public static Brush? ToneBrush(string accentTone) => BrushOf($"FlashIconTone{Capital(accentTone.Length > 0 ? accentTone : "slate")}TopBrush");

    /// <summary>The card glyph of a semantic icon token.</summary>
    public static Symbol Glyph(string icon) => icon switch
    {
        "music" => Symbol.MusicInfo,
        "calendar" => Symbol.Calendar,
        "cloud.sun" => Symbol.World,
        "cpu" => Symbol.ThreeBars,
        "timer" => Symbol.Clock,
        "globe" => Symbol.Globe,
        "note" => Symbol.Memo,
        "clipboard" => Symbol.Paste,
        "sparkles" => Symbol.Message,
        "puzzle" => Symbol.AllApps,
        "backward" => Symbol.Previous,
        "forward" => Symbol.Next,
        "play" => Symbol.Play,
        "pause" => Symbol.Pause,
        "plus" => Symbol.Add,
        "reset" => Symbol.Refresh,
        "copy" => Symbol.Copy,
        "video" => Symbol.VideoChat,
        "sliders" => Symbol.Setting,
        "arrow.up.right" => Symbol.Go,
        "battery" => Symbol.Remote,
        "circle" => Symbol.Accept,
        _ => Symbol.ViewAll,
    };

    /// <summary>A one-line text in the card type ramp.</summary>
    public static TextBlock Line(string text, double size, string brushKey, bool strong = false) => new()
    {
        Text = text,
        FontSize = size,
        FontWeight = new Windows.UI.Text.FontWeight(strong ? FlashTokens.Font.Weight.Match : FlashTokens.Font.Weight.Regular),
        Foreground = BrushOf(brushKey),
        TextTrimming = TextTrimming.CharacterEllipsis,
        TextWrapping = TextWrapping.NoWrap,
        MaxLines = 1,
        VerticalAlignment = VerticalAlignment.Center,
    };

    /// <summary>The card's title line.</summary>
    public static TextBlock Title(string text) => Line(text, FlashTokens.Widgets.TitleFontSize, "FlashTextPrimaryBrush", strong: true);

    /// <summary>The card's quiet detail line.</summary>
    public static TextBlock Subtitle(string text) => Line(text, FlashTokens.Widgets.SubtitleFontSize, "FlashTextSecondaryBrush");

    /// <summary>A large figure (temperature, countdown).</summary>
    public static TextBlock Hero(string text) => Line(text, FlashTokens.Widgets.HeroFontSize, "FlashTextPrimaryBrush", strong: true);

    /// <summary>A title over a subtitle, left-aligned and trimmed.</summary>
    public static StackPanel TitleBlock(string title, string subtitle)
    {
        var stack = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = 0 };
        stack.Children.Add(Title(title));
        if (subtitle.Length > 0)
        {
            stack.Children.Add(Subtitle(subtitle));
        }
        return stack;
    }

    /// <summary>A horizontal run of children with the tight gap.</summary>
    public static StackPanel Row(params UIElement[] children)
    {
        var row = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            VerticalAlignment = VerticalAlignment.Center,
        };
        foreach (var child in children)
        {
            row.Children.Add(child);
        }
        return row;
    }

    /// <summary>A two-column body: the left content fills, the right controls keep their width.</summary>
    public static Grid Split(UIElement left, UIElement? right)
    {
        var grid = new Grid { ColumnSpacing = FlashTokens.Space.S, VerticalAlignment = VerticalAlignment.Stretch };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.Children.Add(left);
        if (right is not null)
        {
            Grid.SetColumn((FrameworkElement)right, 1);
            grid.Children.Add(right);
        }
        return grid;
    }

    /// <summary>
    /// An inline control of a card: an icon button (<c>"icon"</c>), the accent pill (<c>"primary"</c>) or a quiet
    /// pill or chip. In a preview it draws the same and does nothing.
    /// </summary>
    public static Button Inline(WidgetCard card, WidgetInlineAction action, WidgetRenderContext ctx, string? labelOverride = null, string? iconOverride = null)
    {
        var label = labelOverride ?? action.Label;
        var icon = iconOverride ?? action.Icon;
        var iconOnly = action.Style == "icon" || label.Length == 0;
        var primary = action.Style == "primary";
        var foreground = primary ? "FlashAccentOnFillBrush" : "FlashTextPrimaryBrush";
        UIElement content;
        if (iconOnly)
        {
            content = GlyphBox(Glyph(icon), FlashTokens.Widgets.IconGlyphSize, foreground);
        }
        else
        {
            content = Line(label, FlashTokens.Widgets.MicroFontSize, foreground, strong: true);
        }
        // The footer button style draws only its content, so the pill is a border inside it.
        var pill = new Border
        {
            Child = content,
            MinWidth = iconOnly ? FlashTokens.Widgets.SecondaryButtonSize : 0,
            Height = iconOnly ? FlashTokens.Widgets.SecondaryButtonSize : FlashTokens.Widgets.InlinePillHeight,
            Padding = new Thickness(iconOnly ? 0 : FlashTokens.Widgets.InlinePillPadH, 0, iconOnly ? 0 : FlashTokens.Widgets.InlinePillPadH, 0),
            CornerRadius = new CornerRadius(FlashTokens.Widgets.InlinePillRadius),
            Background = BrushOf(primary ? "FlashAccentFillBrush" : "FlashFillControlBrush"),
            BorderBrush = BrushOf("FlashStrokeControlBrush"),
            BorderThickness = new Thickness(primary ? 0 : SettingsLayout.Border),
        };
        if (content is FrameworkElement inner)
        {
            inner.HorizontalAlignment = HorizontalAlignment.Center;
        }
        var button = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Content = pill,
            Height = pill.Height,
            Padding = new Thickness(0),
            VerticalAlignment = VerticalAlignment.Center,
            IsTabStop = ctx.Interactive,
        };
        AutomationProperties.SetAutomationId(button, $"flash.widgets.card.{card.Id}.{action.Id}{(action.Target.Length > 0 && action.Style is "chip" or "checkbox" ? "." + action.Target : "")}");
        AutomationProperties.SetName(button, label.Length > 0 ? label : action.Label.Length > 0 ? action.Label : action.Id);
        button.Click += (_, _) =>
        {
            if (ctx.Interactive)
            {
                ctx.InlineInvoked?.Invoke(card, action);
            }
        };
        return button;
    }

    /// <summary>The first inline action of <paramref name="card"/> with <paramref name="id"/>, or null.</summary>
    public static WidgetInlineAction? ActionOf(WidgetCard card, string id) =>
        card.Actions.FirstOrDefault(a => string.Equals(a.Id, id, StringComparison.Ordinal));

    /// <summary>A system glyph scaled into a square box.</summary>
    public static Viewbox GlyphBox(Symbol symbol, double size, string brushKey) => new()
    {
        Width = size,
        Height = size,
        VerticalAlignment = VerticalAlignment.Center,
        Child = new SymbolIcon { Symbol = symbol, Foreground = BrushOf(brushKey) },
    };

    /// <summary>A thin progress track filled to <paramref name="fraction"/>.</summary>
    public static ProgressBar Progress(double fraction, string accentTone) => new()
    {
        Minimum = 0,
        Maximum = 1,
        Value = Math.Clamp(fraction, 0, 1),
        Height = FlashTokens.Widgets.ProgressBarHeight,
        MinHeight = FlashTokens.Widgets.ProgressBarHeight,
        Foreground = ToneBrush(accentTone),
        Background = BrushOf("FlashFillControlBrush"),
        VerticalAlignment = VerticalAlignment.Bottom,
        IsTabStop = false,
    };

    /// <summary>The width class of a card: a quarter row, a half row or wider.</summary>
    public static WidgetWidth WidthOf(WidgetCard card) => WidgetLayout.SpanOf(card) switch
    {
        <= 4 => WidgetWidth.Compact,
        <= 6 => WidgetWidth.Medium,
        _ => WidgetWidth.Wide,
    };

    private static string Capital(string s) => s.Length == 0 ? s : char.ToUpperInvariant(s[0]) + s[1..];
}

/// <summary>How much room a card has, which decides how many controls it shows.</summary>
internal enum WidgetWidth
{
    /// <summary>A quarter or third of the row.</summary>
    Compact,

    /// <summary>Half the row.</summary>
    Medium,

    /// <summary>More than half the row.</summary>
    Wide,
}
