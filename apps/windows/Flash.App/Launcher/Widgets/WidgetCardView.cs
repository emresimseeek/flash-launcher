using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Settings;
using Flash.Kit.Studio;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;

namespace Flash.App.Launcher.Widgets;

/// <summary>
/// One widget card: a matte surface with a hairline top rim, a coloured icon badge, an eyebrow label, a
/// status pill and the slot keycaps, around a body the kind's renderer draws. The card keeps its visual
/// tree between snapshots: <see cref="Update"/> rebuilds the body only when the card's content key
/// changed, and <see cref="Tick"/> refreshes the live parts without touching the tree.
/// </summary>
internal sealed class WidgetCardView
{
    private readonly WidgetRenderContext _ctx;
    private readonly Button _button;
    private readonly Grid _surface;
    private readonly Border _rim;
    private readonly Border _accentRing;
    private readonly Border _badge;
    private readonly TextBlock _eyebrow;
    private readonly Border _statusPill;
    private readonly TextBlock _statusText;
    private readonly Border _quietCap;
    private readonly TextBlock _quietCapText;
    private readonly Border _overlayCap;
    private readonly TextBlock _overlayCapText;
    private readonly Border _body;
    private readonly Border _footer;
    private string _key = "";
    private WidgetCardBody _content = WidgetCardBody.Empty;
    private bool _hovered;
    private bool _liveNow;

    /// <summary>Creates an empty card; <see cref="Update"/> fills it.</summary>
    public WidgetCardView(WidgetRenderContext ctx)
    {
        _ctx = ctx;
        _badge = IconBadge.Create(FlashTokens.Widgets.IconBoxSize, FlashTokens.Widgets.IconBoxRadius, FlashTokens.Widgets.IconGlyphSize);
        _eyebrow = WidgetLook.Line("", FlashTokens.Widgets.EyebrowFontSize, "FlashTextTertiaryBrush", strong: true);
        _statusText = WidgetLook.Line("", FlashTokens.Widgets.MicroFontSize, "FlashTextSecondaryBrush", strong: true);
        _statusPill = Cap(_statusText);
        _quietCapText = WidgetLook.Line("", FlashTokens.Widgets.KeycapFontSize, "FlashTextTertiaryBrush");
        _quietCap = Cap(_quietCapText);
        _quietCap.BorderBrush = WidgetLook.BrushOf("FlashStrokeControlBrush");
        _quietCap.BorderThickness = new Thickness(SettingsLayout.Border);
        _overlayCapText = WidgetLook.Line("", FlashTokens.Widgets.KeycapFontSize, "FlashTextPrimaryBrush", strong: true);
        _overlayCap = Cap(_overlayCapText);
        _overlayCap.Background = WidgetLook.BrushOf("FlashFillKeycapBrush");
        _overlayCap.BorderBrush = WidgetLook.BrushOf("FlashStrokeOverlayBrush");
        _overlayCap.BorderThickness = new Thickness(SettingsLayout.Border);
        _overlayCap.Visibility = Visibility.Collapsed;

        var header = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.Children.Add(_badge);
        Grid.SetColumn(_eyebrow, 1);
        header.Children.Add(_eyebrow);
        // Right-aligned trailing slot: collapsed pills occupy zero width and zero spacing so whichever pill
        // is visible sits flush with CardPaddingH (matching the left edge inset).
        var trailing = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Center,
        };
        trailing.Children.Add(_statusPill);
        trailing.Children.Add(_overlayCap);
        trailing.Children.Add(_quietCap);
        Grid.SetColumn(trailing, 2);
        header.Children.Add(trailing);

        _body = new Border { VerticalAlignment = VerticalAlignment.Stretch };
        var stack = new Grid
        {
            RowSpacing = FlashTokens.Space.Xs,
            Padding = new Thickness(FlashTokens.Widgets.CardPaddingH, FlashTokens.Widgets.CardPaddingV, FlashTokens.Widgets.CardPaddingH, FlashTokens.Widgets.CardPaddingV),
        };
        stack.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        stack.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        stack.Children.Add(header);
        Grid.SetRow(_body, 1);
        stack.Children.Add(_body);

        // A one-pixel sheen along the top edge reads as a lit rim on the matte surface.
        _rim = new Border
        {
            Height = SettingsLayout.Border,
            VerticalAlignment = VerticalAlignment.Top,
            Margin = new Thickness(FlashTokens.Widgets.CardRadius, 0, FlashTokens.Widgets.CardRadius, 0),
            Background = WidgetLook.BrushOf("FlashChromeSheenBrush"),
            IsHitTestVisible = false,
        };
        _surface = new Grid
        {
            Height = FlashTokens.Widgets.CardHeight,
            CornerRadius = new CornerRadius(FlashTokens.Widgets.CardRadius),
            BorderThickness = new Thickness(SettingsLayout.Border),
        };
        // The bottom edge holds a body's progress track (media position, focus countdown) flush with the corners.
        _footer = new Border
        {
            VerticalAlignment = VerticalAlignment.Bottom,
            Margin = new Thickness(FlashTokens.Widgets.CardRadius, 0, FlashTokens.Widgets.CardRadius, FlashTokens.Space.Xs),
            IsHitTestVisible = false,
        };
        // A live or urgent card gets a faint ring in its tone over the hairline, never a solid accent outline.
        _accentRing = new Border
        {
            CornerRadius = new CornerRadius(FlashTokens.Widgets.CardRadius),
            BorderThickness = new Thickness(SettingsLayout.Border),
            Opacity = FlashTokens.Widgets.SpecularOpacityDark + FlashTokens.Widgets.CornerAuraOpacity,
            IsHitTestVisible = false,
        };
        _surface.ActualThemeChanged += (_, _) => PaintSurface();
        _surface.Children.Add(_accentRing);
        _surface.Children.Add(stack);
        _surface.Children.Add(_footer);
        _surface.Children.Add(_rim);

        _button = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            // The footer button style pins the footer's height; a card is a card tall.
            Height = FlashTokens.Widgets.CardHeight,
            Padding = new Thickness(0),
            BorderThickness = new Thickness(0),
            HorizontalAlignment = HorizontalAlignment.Stretch,
            HorizontalContentAlignment = HorizontalAlignment.Stretch,
            VerticalContentAlignment = VerticalAlignment.Stretch,
            IsTabStop = false,
            Content = _surface,
        };
        _button.PointerEntered += (_, _) =>
        {
            _hovered = true;
            PaintSurface();
        };
        _button.PointerExited += (_, _) =>
        {
            _hovered = false;
            PaintSurface();
        };
        _button.Click += (_, _) =>
        {
            if (_ctx.Interactive && Card is { } card)
            {
                Activated?.Invoke(card);
            }
        };
    }

    /// <summary>Raised when the card itself (not an inline control) is clicked.</summary>
    public event Action<WidgetCard>? Activated;

    /// <summary>The card shown now, or null before the first update.</summary>
    public WidgetCard? Card { get; private set; }

    /// <summary>The element placed in a Bento row.</summary>
    public FrameworkElement Root => _button;

    /// <summary>Shows <paramref name="card"/>; the body is rebuilt only when what it shows changed.</summary>
    public void Update(WidgetCard card, string shortcutMode, bool altHeld)
    {
        Card = card;
        var key = WidgetValues.CardKey(card);
        if (key != _key)
        {
            _key = key;
            var tone = WidgetValues.ToneOf(card.AccentTone);
            IconBadge.Paint(_badge, tone, WidgetLook.Glyph(card.Icon));
            _eyebrow.Text = (WidgetValues.Builtin(card.Id)?.Eyebrow ?? WidgetValues.Label(card.Id)).ToUpperInvariant();
            _content = WidgetCardBodies.Build(card, _ctx);
            _body.Child = _content.Element;
            _footer.Child = _content.Footer;
            AutomationProperties.SetAutomationId(_button, $"flash.widgets.card.{card.Id}");
            AutomationProperties.SetName(_button, card.Subtitle.Length == 0 ? card.Title : $"{card.Title}, {card.Subtitle}");
            PaintSurface();
        }
        UpdateKeycaps(shortcutMode, altHeld);
        Tick();
    }

    /// <summary>Shows or hides the slot keycaps for the shortcut mode and the Alt key.</summary>
    public void UpdateKeycaps(string shortcutMode, bool altHeld)
    {
        if (Card is not { } card)
        {
            return;
        }
        var slot = card.Slot is >= 1 and <= 9 ? card.Slot.ToString(System.Globalization.CultureInfo.InvariantCulture) : "";
        _quietCapText.Text = slot;
        _overlayCapText.Text = $"Alt+{slot}";
        _quietCap.Visibility = slot.Length > 0 && WidgetLayout.ShowsQuietKeycap(shortcutMode) ? Visibility.Visible : Visibility.Collapsed;
        _overlayCap.Visibility = slot.Length > 0 && WidgetLayout.ShowsOverlayKeycap(shortcutMode, altHeld) ? Visibility.Visible : Visibility.Collapsed;
        _statusPill.Visibility = _statusText.Text.Length > 0 && _overlayCap.Visibility == Visibility.Collapsed ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Refreshes the live parts (timer, media, system sample) in place.</summary>
    public void Tick()
    {
        if (Card is not { } card)
        {
            return;
        }
        var status = _content.Live?.Invoke() ?? card.Badge;
        _statusText.Text = status;
        // A timer or track running on this PC is live even when the core's snapshot predates it.
        var liveNow = status is "Running" or "Playing";
        if (liveNow != _liveNow)
        {
            _liveNow = liveNow;
            PaintSurface();
        }
        _statusPill.Visibility = status.Length > 0 && _overlayCap.Visibility == Visibility.Collapsed ? Visibility.Visible : Visibility.Collapsed;
    }

    private void PaintSurface()
    {
        if (Card is not { } card)
        {
            return;
        }
        // Only a live or urgent card carries an accent border; idle cards stay matte with a hairline.
        var accent = (_liveNow ? "live" : card.StatusKind) switch
        {
            "urgent" => WidgetLook.BrushOf("FlashStatusDangerBrush"),
            "live" => WidgetLook.ToneBrush(card.AccentTone),
            _ => null,
        };
        _surface.Background = WidgetLook.BrushOf(_hovered && _ctx.Interactive ? "FlashBgElevatedBrush" : "FlashBgCardBrush");
        _rim.Opacity = _surface.ActualTheme == ElementTheme.Light ? FlashTokens.Widgets.SpecularOpacityLight : FlashTokens.Widgets.SpecularOpacityDark;
        _surface.BorderBrush = WidgetLook.BrushOf(_hovered && _ctx.Interactive ? "FlashStrokeOverlayBrush" : "FlashStrokeControlBrush");
        _accentRing.BorderBrush = accent;
        _accentRing.Visibility = accent is null ? Visibility.Collapsed : Visibility.Visible;
        _statusText.Foreground = (_liveNow ? "live" : card.StatusKind) switch
        {
            "urgent" => WidgetLook.BrushOf("FlashStatusDangerBrush"),
            "live" => WidgetLook.BrushOf("FlashTextPrimaryBrush"),
            _ => WidgetLook.BrushOf("FlashTextSecondaryBrush"),
        };
    }

    private static Border Cap(TextBlock text)
    {
        text.HorizontalAlignment = HorizontalAlignment.Center;
        text.VerticalAlignment = VerticalAlignment.Center;
        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.Xs, 0, FlashTokens.Space.Xs, 0),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Keycap),
            Background = WidgetLook.BrushOf("FlashFillControlBrush"),
            VerticalAlignment = VerticalAlignment.Center,
            Child = text,
        };
    }
}

/// <summary>A card body and the function that refreshes its live parts, returning the status pill text.</summary>
/// <param name="Element">The body element.</param>
/// <param name="Live">Refreshes the live parts and returns the status text, or null when the body has none.</param>
/// <param name="Footer">An optional element along the card's bottom edge.</param>
internal sealed record WidgetCardBody(UIElement Element, Func<string>? Live, UIElement? Footer = null)
{
    /// <summary>An empty body.</summary>
    public static WidgetCardBody Empty { get; } = new(new Grid(), null);
}
