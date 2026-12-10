using Flash.App.Look;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Clipboard;
using Flash.Kit.PinOverlay;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;

namespace Flash.App.Launcher;

/// <summary>The space an image is fitted to: the inspector's width in epx and the screen's pixels per epx.</summary>
internal readonly record struct ImageFit(double Width, double Scale);

/// <summary>
/// The clipboard history's inspector beside the list: the selected clip's content on a canvas (text or code, a
/// link's host, a colour swatch, the image, the paths) over an information table. Selecting the text with the
/// pointer gives it the keyboard focus; the window sends every key but the copy back to the search field.
/// </summary>
internal sealed class ClipInspectorView
{
    private static readonly Style _textStyle = SettingsUi.StyleOf("ClipTextStyle");
    private static readonly Style _codeStyle = SettingsUi.StyleOf("ClipCodeStyle");

    private readonly PartGrid _root;
    private readonly TextBlock _linkHost;
    private readonly PartGrid _linkPill;
    private readonly PartGrid _swatch;
    private readonly TextBlock _text;
    private readonly ScrollViewer _textScroll;
    private readonly Image _image;
    private readonly Button _pin;
    private readonly Grid _infoRows;
    private readonly PartGrid _info;
    private string? _imagePath;

    public ClipInspectorView()
    {
        _linkHost = new TextBlock { Style = SettingsUi.StyleOf("ClipLinkTextStyle") };
        _linkPill = LinkPill(_linkHost);
        _swatch = Swatch();
        _text = new TextBlock { Style = _textStyle };
        AutomationProperties.SetAutomationId(_text, "flash.clipboard.preview.text");
        _textScroll = new ScrollViewer
        {
            Content = _text,
            VerticalScrollBarVisibility = ScrollBarVisibility.Auto,
            HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled,
            IsTabStop = false,
        };
        _image = new Image { Stretch = Stretch.Uniform, Visibility = Visibility.Collapsed };
        AutomationProperties.SetAutomationId(_image, "flash.clipboard.preview.image");
        _pin = PinButton();
        _pin.Click += (_, _) =>
        {
            if (_imagePath is { } path)
            {
                PinImage?.Invoke(path);
            }
        };
        _infoRows = new Grid { ColumnSpacing = FlashTokens.Space.M, RowSpacing = FlashTokens.Space.Xs };
        _infoRows.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _infoRows.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        _info = Information(_infoRows);
        _root = new PartGrid
        {
            Style = SettingsUi.StyleOf("ClipInspectorStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth, 0, 0, 0),
            Padding = new Thickness(FlashTokens.Space.L, FlashTokens.Space.M, FlashTokens.Launcher.ContentInset, FlashTokens.Space.M),
            Visibility = Visibility.Collapsed,
        };
        _root.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        _root.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        Grid.SetRow(_info, 1);
        _root.Children.Add(Canvas());
        _root.Children.Add(_info);
        AutomationProperties.SetAutomationId(_root, "flash.clipboard.preview");
    }

    /// <summary>The pane placed beside the list.</summary>
    public FrameworkElement Root => _root;

    /// <summary>Pins the shown image to the screen; the app connects it.</summary>
    public Action<string>? PinImage { get; set; }

    /// <summary>Draws one clip's content and information.</summary>
    public void Show(ClipPreview preview, ImageFit fit)
    {
        var body = preview.Body;
        _linkHost.Text = preview.LinkHost;
        _linkPill.Visibility = preview.LinkHost.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
        _swatch.Visibility = body == ClipPreviewBody.Color ? Visibility.Visible : Visibility.Collapsed;
        if (body == ClipPreviewBody.Color)
        {
            _swatch.Background = TokenColor.Brush(preview.ColorRgb);
        }
        var showsText = body is ClipPreviewBody.Text or ClipPreviewBody.Files or ClipPreviewBody.Color;
        _textScroll.Visibility = showsText ? Visibility.Visible : Visibility.Collapsed;
        _text.Text = showsText ? preview.Text : "";
        _text.Style = preview.IsMonospace || body is ClipPreviewBody.Files or ClipPreviewBody.Color ? _codeStyle : _textStyle;
        _ = _textScroll.ChangeView(null, 0, null, true);
        ShowImage(body == ClipPreviewBody.Image ? preview : null, fit);
        ShowInformation(ClipPreviews.Information(preview));
    }

    private static PartGrid LinkPill(TextBlock host)
    {
        var parts = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        parts.Children.Add(new Viewbox
        {
            Width = FlashTokens.Font.Size.SectionHeader,
            Height = FlashTokens.Font.Size.SectionHeader,
            VerticalAlignment = VerticalAlignment.Center,
            Child = new SymbolIcon { Symbol = Symbol.Globe, Style = SettingsUi.StyleOf("SurfaceSecondaryGlyphStyle") },
        });
        parts.Children.Add(host);
        var pill = new PartGrid
        {
            Style = SettingsUi.StyleOf("ClipLinkPillStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs),
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.M),
            Visibility = Visibility.Collapsed,
        };
        pill.Children.Add(parts);
        AutomationProperties.SetAutomationId(pill, "flash.clipboard.preview.link");
        return pill;
    }

    private static PartGrid Swatch()
    {
        var swatch = new PartGrid
        {
            Style = SettingsUi.StyleOf("ClipSwatchStyle"),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            CornerRadius = new CornerRadius(FlashTokens.Emoji.CellRadius),
            // No design value names a swatch's height; the banner's three rows stand in for it.
            Height = PluginHero.Height,
            Margin = new Thickness(0, 0, 0, FlashTokens.Space.M),
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(swatch, "flash.clipboard.preview.swatch");
        return swatch;
    }

    private static Button PinButton()
    {
        var pin = new Button
        {
            Style = SettingsUi.StyleOf("FooterButtonStyle"),
            Content = new Viewbox
            {
                Width = FlashTokens.Font.Size.Body,
                Height = FlashTokens.Font.Size.Body,
                Child = new SymbolIcon { Symbol = Symbol.Pin, Style = SettingsUi.StyleOf("SurfaceSecondaryGlyphStyle") },
            },
            HorizontalAlignment = HorizontalAlignment.Right,
            VerticalAlignment = VerticalAlignment.Bottom,
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            Visibility = Visibility.Collapsed,
        };
        AutomationProperties.SetAutomationId(pin, "flash.clipboard.preview.pin");
        AutomationProperties.SetName(pin, PinOverlayAction.Title);
        ToolTipService.SetToolTip(pin, PinOverlayAction.Title);
        return pin;
    }

    private static PartGrid Information(Grid rows)
    {
        var info = new PartGrid { RowSpacing = FlashTokens.Space.S, Padding = new Thickness(0, FlashTokens.Space.M, 0, 0) };
        FrameworkElement[] parts =
        [
            new Border { Style = SettingsUi.StyleOf("SurfaceDividerStyle") },
            new TextBlock { Style = SettingsUi.StyleOf("CalcHeroMicroStyle"), Text = ClipPreviews.InformationHeader },
            rows,
        ];
        for (var i = 0; i < parts.Length; i++)
        {
            info.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            Grid.SetRow(parts[i], i);
            info.Children.Add(parts[i]);
        }
        AutomationProperties.SetAutomationId(info, "flash.clipboard.preview.info");
        return info;
    }

    // The link pill and the swatch sit over the text, the image and its pin, which share the space left.
    private Grid Canvas()
    {
        var canvas = new Grid();
        canvas.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        canvas.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
        canvas.RowDefinitions.Add(new RowDefinition { Height = new GridLength(1, GridUnitType.Star) });
        Grid.SetRow(_swatch, 1);
        Grid.SetRow(_textScroll, 2);
        Grid.SetRow(_image, 2);
        Grid.SetRow(_pin, 2);
        canvas.Children.Add(_linkPill);
        canvas.Children.Add(_swatch);
        canvas.Children.Add(_textScroll);
        canvas.Children.Add(_image);
        canvas.Children.Add(_pin);
        return canvas;
    }

    // The image decodes at the pane's width or the file's, whichever is less, so a screenshot never costs its full
    // size in memory; and it is drawn no larger than the file, so a small image is never blown up.
    // An image clip whose file cannot be read arrives as text, so the pin shows only beside a drawn image.
    private void ShowImage(ClipPreview? preview, ImageFit fit)
    {
        if (preview is not { ImagePath: { } path, ImagePixels: { } pixels })
        {
            _imagePath = null;
            _image.Visibility = _pin.Visibility = Visibility.Collapsed;
            _image.Source = null;
            return;
        }
        _imagePath = path;
        _image.Visibility = _pin.Visibility = Visibility.Visible;
        var inset = _root.BorderThickness.Left + _root.Padding.Left + _root.Padding.Right;
        var pane = Math.Max(fit.Width - inset, FlashTokens.RichUi.SplitDetailMinWidth);
        _image.MaxWidth = pixels.Width / fit.Scale;
        _image.MaxHeight = pixels.Height / fit.Scale;
        _image.Source = new BitmapImage
        {
            DecodePixelWidth = (int)Math.Min(Math.Ceiling(pane * fit.Scale), pixels.Width),
            UriSource = new Uri(path),
        };
    }

    private void ShowInformation(IReadOnlyList<(string Key, string Value)> rows)
    {
        _info.Visibility = rows.Count == 0 ? Visibility.Collapsed : Visibility.Visible;
        _infoRows.Children.Clear();
        _infoRows.RowDefinitions.Clear();
        for (var i = 0; i < rows.Count; i++)
        {
            _infoRows.RowDefinitions.Add(new RowDefinition { Height = GridLength.Auto });
            var key = new TextBlock { Style = SettingsUi.StyleOf("ClipInfoKeyStyle"), Text = rows[i].Key };
            var value = new TextBlock { Style = SettingsUi.StyleOf("ClipInfoValueStyle"), Text = rows[i].Value };
            Grid.SetRow(key, i);
            Grid.SetRow(value, i);
            Grid.SetColumn(value, 1);
            _infoRows.Children.Add(key);
            _infoRows.Children.Add(value);
        }
    }
}
