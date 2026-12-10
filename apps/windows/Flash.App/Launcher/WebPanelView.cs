using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.WebPanel;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Flash.App.Launcher;

/// <summary>
/// The Mini Browser's chrome under the search row, as on the Mac: back, forward and reload (stop while loading),
/// the page title and the host pill (Not Secure in the warning colour), the inline address field, the loading
/// line, the status line, and the web view's slot.
/// </summary>
internal sealed class WebPanelView
{
    private readonly Button _back;
    private readonly Button _forward;
    private readonly Button _reload;
    private readonly TextBlock _title = Line("", "SettingsBodyMedium", FlashTokens.Font.Size.Body, "FlashTextPrimaryBrush");
    private readonly Button _hostPill = new();
    private readonly TextBlock _hostText = Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");
    private readonly TextBox _address = new();
    private readonly TextBlock _zoom = Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush");
    private readonly ProgressBar _progress = new() { IsIndeterminate = true, Height = FlashTokens.Web.ProgressHeight, MinHeight = 0 };
    private readonly TextBlock _status = Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusWarningBrush");
    private string _currentUrl = "";
    private bool _isComposing;

    /// <summary>The surface's root.</summary>
    public Grid Root { get; } = new();

    /// <summary>Where the web view goes.</summary>
    public Border Slot { get; } = new();

    /// <summary>Whether the address field is up.</summary>
    public bool IsEditingAddress => _address.Visibility == Visibility.Visible;

    /// <summary>A chrome button: back, forward or reload.</summary>
    public event Action<Flash.Core.RowActionKind>? ActionRequested;

    /// <summary>Address input to load.</summary>
    public event Action<string>? AddressSubmitted;

    /// <summary>Esc left the address field.</summary>
    public event Action? AddressCancelled;

    public WebPanelView()
    {
        _back = NavButton(Symbol.Back, "flash.web.back", "Back (Ctrl+[)", Flash.Core.RowActionKind.WebBack);
        _forward = NavButton(Symbol.Forward, "flash.web.forward", "Forward (Ctrl+])", Flash.Core.RowActionKind.WebForward);
        _reload = NavButton(Symbol.Refresh, "flash.web.reload", "Reload (Ctrl+R)", Flash.Core.RowActionKind.WebReload);
        AutomationProperties.SetAutomationId(Root, "flash.web");
        foreach (var height in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star) })
        {
            Root.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        var bar = Bar();
        Grid.SetRow(_progress, 1);
        Grid.SetRow(_status, 2);
        Grid.SetRow(Slot, 3);
        _status.Margin = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs);
        _status.TextWrapping = TextWrapping.Wrap;
        Slot.Background = Brush("FlashBgWindowBrush");
        Root.Children.Add(bar);
        Root.Children.Add(_progress);
        Root.Children.Add(_status);
        Root.Children.Add(Slot);
    }

    private Grid Bar()
    {
        var bar = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
        };
        foreach (var width in new[] { GridLength.Auto, GridLength.Auto, GridLength.Auto, new GridLength(1, GridUnitType.Star), GridLength.Auto, GridLength.Auto })
        {
            bar.ColumnDefinitions.Add(new ColumnDefinition { Width = width });
        }
        _hostPill.Style = SettingsUi.StyleOf("SettingsSecondaryButton");
        _hostPill.Height = FlashTokens.Web.HostPillHeight;
        _hostPill.MaxWidth = FlashTokens.Web.HostMaxWidth;
        _hostPill.Padding = new Thickness(FlashTokens.Web.HostPillPadH, 0, FlashTokens.Web.HostPillPadH, 0);
        _hostPill.CornerRadius = new CornerRadius(FlashTokens.Web.HostPillRadius);
        _hostPill.Background = Brush("FlashFillControlBrush");
        _hostPill.BorderBrush = Brush("FlashStrokeDividerBrush");
        _hostPill.IsTabStop = false;
        _hostPill.AllowFocusOnInteraction = false;
        _hostPill.Content = _hostText;
        AutomationProperties.SetAutomationId(_hostPill, "flash.web.host");
        ToolTipService.SetToolTip(_hostPill, "Edit Address (Ctrl+L)");
        _hostPill.Click += (_, _) => BeginAddressEdit(_currentUrl);
        _address.Style = SettingsUi.StyleOf("SettingsTextBox");
        _address.PlaceholderText = "Search or enter address";
        _address.Visibility = Visibility.Collapsed;
        _address.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetAutomationId(_address, "flash.web.address");
        AutomationProperties.SetName(_address, "Address");
        // An input method's Enter and Esc commit or cancel what it composes, so they stay with it meanwhile.
        _address.TextCompositionStarted += (_, _) => _isComposing = true;
        _address.TextCompositionEnded += (_, _) => _isComposing = false;
        _address.PreviewKeyDown += (_, e) =>
        {
            if (_isComposing)
            {
                return;
            }
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                var text = _address.Text;
                EndAddressEdit();
                AddressSubmitted?.Invoke(text);
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                EndAddressEdit();
                AddressCancelled?.Invoke();
            }
        };
        _title.VerticalAlignment = VerticalAlignment.Center;
        FrameworkElement[] parts = [_back, _forward, _reload, _title, _zoom, _hostPill];
        for (var i = 0; i < parts.Length; i++)
        {
            Grid.SetColumn(parts[i], i);
            bar.Children.Add(parts[i]);
        }
        Grid.SetColumn(_address, 3);
        Grid.SetColumnSpan(_address, 3);
        bar.Children.Add(_address);
        return bar;
    }

    /// <summary>Draws the panel's state.</summary>
    public void Render(WebPanelController panel)
    {
        _currentUrl = panel.CurrentUrl;
        var isShown = panel.IsShown;
        _back.IsEnabled = isShown && panel.CanGoBack;
        _forward.IsEnabled = isShown && panel.CanGoForward;
        _reload.IsEnabled = isShown;
        var loading = isShown && panel.IsLoading;
        _reload.Content = Glyph(loading ? Symbol.Cancel : Symbol.Refresh);
        var reloadName = loading ? "Stop (Ctrl+R)" : "Reload (Ctrl+R)";
        ToolTipService.SetToolTip(_reload, reloadName);
        AutomationProperties.SetName(_reload, reloadName);
        _title.Text = panel.DisplayTitle;
        _hostText.Text = panel.IsNotSecure ? $"Not Secure · {panel.HostLabel}" : panel.HostLabel;
        _hostText.Foreground = Brush(panel.IsNotSecure ? "FlashStatusWarningBrush" : "FlashTextSecondaryBrush");
        _hostPill.Visibility = panel.HostLabel.Length == 0 || IsEditingAddress ? Visibility.Collapsed : Visibility.Visible;
        var zoomed = Math.Abs(panel.PageZoom - WebPanelController.DefaultZoom) > double.Epsilon;
        _zoom.Text = zoomed ? panel.ZoomLabel : "";
        _zoom.Visibility = zoomed && !IsEditingAddress ? Visibility.Visible : Visibility.Collapsed;
        _progress.Visibility = loading ? Visibility.Visible : Visibility.Collapsed;
        _status.Text = panel.StatusMessage ?? "";
        _status.Visibility = panel.StatusMessage is null ? Visibility.Collapsed : Visibility.Visible;
        Slot.Visibility = isShown ? Visibility.Visible : Visibility.Collapsed;
    }

    /// <summary>Gives the keys to the page; true when it has them. The web view passes focus on to its page once
    /// that page is ready, so this may run before the first load.</summary>
    public bool FocusPage()
    {
        if (Slot.Child is not Control page || Slot.Visibility != Visibility.Visible)
        {
            return false;
        }
        // Focusing again while it already has focus would only repeat the move into the page.
        return Root.XamlRoot is { } root && ReferenceEquals(FocusManager.GetFocusedElement(root), page)
            || page.Focus(FocusState.Programmatic);
    }

    /// <summary>Shows the address field over the title with <paramref name="url"/> selected.</summary>
    public void BeginAddressEdit(string url)
    {
        _address.Text = url;
        _address.Visibility = Visibility.Visible;
        _title.Visibility = _hostPill.Visibility = _zoom.Visibility = Visibility.Collapsed;
        _ = _address.Focus(FocusState.Programmatic);
        _address.SelectAll();
    }

    /// <summary>Puts the title and host pill back.</summary>
    public void EndAddressEdit()
    {
        _address.Visibility = Visibility.Collapsed;
        _title.Visibility = Visibility.Visible;
        _hostPill.Visibility = _hostText.Text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    private Button NavButton(Symbol symbol, string automationId, string name, Flash.Core.RowActionKind kind)
    {
        var button = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Content = Glyph(symbol),
            Width = FlashTokens.Web.NavButtonSize,
            Height = FlashTokens.Web.NavButtonSize,
            Padding = new Thickness(0),
            CornerRadius = new CornerRadius(FlashTokens.Web.NavButtonRadius),
            Background = Brush("FlashBgElevatedBrush"),
            BorderBrush = Brush("FlashBgElevatedBrush"),
            IsTabStop = false,
            AllowFocusOnInteraction = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(button, automationId);
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        button.Click += (_, _) => ActionRequested?.Invoke(kind);
        return button;
    }

    private static Viewbox Glyph(Symbol symbol) => new()
    {
        Width = FlashTokens.Web.NavGlyphSize,
        Height = FlashTokens.Web.NavGlyphSize,
        Child = new SymbolIcon(symbol) { Foreground = Brush("FlashTextSecondaryBrush") },
    };

    private static TextBlock Line(string text, string style, double size, string brush) => new()
    {
        Style = SettingsUi.StyleOf(style),
        Text = text,
        FontSize = size,
        Foreground = Brush(brush),
        TextTrimming = TextTrimming.CharacterEllipsis,
        TextWrapping = TextWrapping.NoWrap,
        VerticalAlignment = VerticalAlignment.Center,
    };

    private static Brush? Brush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;
}
