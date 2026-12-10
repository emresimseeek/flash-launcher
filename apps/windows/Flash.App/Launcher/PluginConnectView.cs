using Flash.App.Settings;
using Flash.Design;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.System;

namespace Flash.App.Launcher;

/// <summary>
/// The in-launcher Connect surface for a plugin that needs an account, built in code as on the Mac: the
/// service's initial, a title and a line, the browser sign-in button, the status line, a secret token field
/// with Save, and the token page and settings links. No service logo or colours: only Flash tokens.
/// </summary>
internal sealed class PluginConnectView
{
    private const double MaxWidth = FlashTokens.Connect.MaxWidth;
    private const double IconBox = FlashTokens.Connect.IconBoxSize;
    private const double ButtonHeight = FlashTokens.Connect.ButtonHeight;
    private const double FieldHeight = FlashTokens.Connect.FieldHeight;

    private readonly TextBlock _monogram = Text("", "SettingsHeading", FlashTokens.Font.Size.Heading1, "FlashTextPrimaryBrush");
    private readonly TextBlock _title = Text("", "SettingsHeading", FlashTokens.Font.Size.Heading2, "FlashTextPrimaryBrush");
    private readonly Button _signIn = new();
    private readonly TextBlock _status = Text("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashStatusWarningBrush");
    private readonly PasswordBox _token = new();
    private readonly Button _settingsLink = new();

    /// <summary>The surface's root.</summary>
    public Grid Root { get; } = new();

    /// <summary>The sign-in button or Enter in the search field.</summary>
    public event Action? SignInRequested;

    /// <summary>Save, or Enter in the token field, with a token in it.</summary>
    public event Action<string>? SaveTokenRequested;

    /// <summary>The token page link.</summary>
    public event Action? PortalRequested;

    /// <summary>The settings link.</summary>
    public event Action? SettingsRequested;

    /// <summary>Esc in the token field hands the keys back to the search field.</summary>
    public event Action? SearchFieldRequested;

    public PluginConnectView()
    {
        AutomationProperties.SetAutomationId(Root, "flash.plugin.connect");
        var stack = new StackPanel
        {
            Width = MaxWidth,
            Spacing = FlashTokens.Connect.StackGap,
            HorizontalAlignment = HorizontalAlignment.Center,
            VerticalAlignment = VerticalAlignment.Center,
        };
        stack.Children.Add(MonogramBox());
        stack.Children.Add(Header());
        stack.Children.Add(SignInButton());
        _status.TextWrapping = TextWrapping.Wrap;
        _status.TextAlignment = TextAlignment.Center;
        _status.Visibility = Visibility.Collapsed;
        stack.Children.Add(_status);
        stack.Children.Add(TokenRow());
        stack.Children.Add(Links());
        Root.Children.Add(stack);
    }

    /// <summary>Names the service: its initial, the title and the button.</summary>
    public void Configure(string serviceName)
    {
        var name = serviceName.Trim();
        _monogram.Text = name.Length > 0 ? name[..1].ToUpperInvariant() : "";
        _title.Text = $"Connect {name}";
        _signIn.Content = $"Sign in with {name}  Enter";
        _settingsLink.Content = $"{name} Settings";
        AutomationProperties.SetName(_signIn, $"Sign in with {name}");
    }

    /// <summary>Shows <paramref name="line"/> under the button, or hides the line.</summary>
    public void ShowStatus(string? line)
    {
        var text = line?.Trim() ?? "";
        _status.Text = text;
        _status.Visibility = text.Length == 0 ? Visibility.Collapsed : Visibility.Visible;
    }

    /// <summary>Puts the keyboard in the token field.</summary>
    public void FocusToken() => _ = _token.Focus(FocusState.Programmatic);

    /// <summary>Empties the token field: after a save went through, and whenever the launcher hides.</summary>
    public void ClearToken() => _token.Password = "";

    /// <summary>Clears what was typed when the surface goes away.</summary>
    public void Reset()
    {
        _token.Password = "";
        ShowStatus(null);
    }

    private Border MonogramBox()
    {
        _monogram.FontWeight = new Windows.UI.Text.FontWeight(FlashTokens.Font.Weight.Medium);
        _monogram.HorizontalAlignment = HorizontalAlignment.Center;
        return new Border
        {
            Width = IconBox,
            Height = IconBox,
            CornerRadius = new CornerRadius(FlashTokens.Connect.IconBoxRadius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Background = Brush("FlashBgCardBrush"),
            BorderBrush = Brush("FlashStrokeDividerBrush"),
            HorizontalAlignment = HorizontalAlignment.Center,
            Child = _monogram,
        };
    }

    private StackPanel Header()
    {
        var subtitle = Text("Search pages, preview blocks, and quick-capture.", "SettingsBody", FlashTokens.Font.Size.Footer, "FlashTextSecondaryBrush");
        subtitle.TextWrapping = TextWrapping.Wrap;
        foreach (var line in new[] { _title, subtitle })
        {
            line.HorizontalAlignment = HorizontalAlignment.Center;
            line.TextAlignment = TextAlignment.Center;
        }
        // The column's gap plus this margin make the wider gap the Mac leaves after the header.
        var header = new StackPanel
        {
            Spacing = FlashTokens.Connect.HeaderGap,
            Margin = new Thickness(0, 0, 0, FlashTokens.Connect.SectionGap - FlashTokens.Connect.StackGap),
        };
        header.Children.Add(_title);
        header.Children.Add(subtitle);
        return header;
    }

    private Button SignInButton()
    {
        _signIn.Style = SettingsUi.StyleOf("SettingsPrimaryButton");
        _signIn.Height = ButtonHeight;
        _signIn.HorizontalAlignment = HorizontalAlignment.Stretch;
        _signIn.CornerRadius = new CornerRadius(FlashTokens.Connect.ButtonRadius);
        _signIn.IsTabStop = false;
        _signIn.AllowFocusOnInteraction = false;
        AutomationProperties.SetAutomationId(_signIn, "flash.connect.signIn");
        _signIn.Click += (_, _) => SignInRequested?.Invoke();
        return _signIn;
    }

    private Border TokenRow()
    {
        _token.PlaceholderText = "Or paste ntn_… token  (Tab)";
        _token.Background = Brush("FlashBgCardBrush");
        _token.BorderThickness = new Thickness(0);
        _token.VerticalAlignment = VerticalAlignment.Center;
        AutomationProperties.SetAutomationId(_token, "flash.connect.tokenField");
        AutomationProperties.SetName(_token, "Integration token");
        _token.PreviewKeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                Save();
            }
            else if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                SearchFieldRequested?.Invoke();
            }
        };
        var save = new Button
        {
            Style = SettingsUi.StyleOf("SettingsSecondaryButton"),
            Content = "Save",
            Width = FlashTokens.Connect.InlineButtonWidth,
            Height = FlashTokens.Connect.InlineButtonHeight,
            CornerRadius = new CornerRadius(FlashTokens.Connect.InlineButtonRadius),
            Background = Brush("FlashFillSelectedBrush"),
            BorderBrush = Brush("FlashStrokeDividerBrush"),
            IsTabStop = false,
            VerticalAlignment = VerticalAlignment.Center,
        };
        AutomationProperties.SetAutomationId(save, "flash.connect.saveToken");
        save.Click += (_, _) => Save();
        var row = new Grid { ColumnSpacing = FlashTokens.Connect.FieldPadH };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(save, 1);
        row.Children.Add(_token);
        row.Children.Add(save);
        return new Border
        {
            Height = FieldHeight,
            Padding = new Thickness(FlashTokens.Connect.FieldPadH, 0, FlashTokens.Connect.InlineButtonInset, 0),
            CornerRadius = new CornerRadius(FlashTokens.Connect.FieldRadius),
            BorderThickness = new Thickness(FlashTokens.Launcher.DividerWidth),
            Background = Brush("FlashBgCardBrush"),
            BorderBrush = Brush("FlashStrokeDividerBrush"),
            Child = row,
        };
    }

    private StackPanel Links()
    {
        var portal = Link("Get token ↗", "flash.connect.portal", () => PortalRequested?.Invoke());
        Link(_settingsLink, "flash.connect.settings", () => SettingsRequested?.Invoke());
        var links = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Connect.LinksGap, HorizontalAlignment = HorizontalAlignment.Center };
        links.Children.Add(portal);
        links.Children.Add(Text("·", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextTertiaryBrush"));
        links.Children.Add(_settingsLink);
        return links;
    }

    // As on the Mac, Save with an empty field says so and puts the keyboard there.
    private void Save()
    {
        var token = _token.Password.Trim();
        if (token.Length == 0)
        {
            ShowStatus("Paste your integration token first.");
            FocusToken();
            return;
        }
        // The field keeps the token until the save went through, so a refused one can be fixed and saved again.
        SaveTokenRequested?.Invoke(token);
    }

    private static Button Link(string title, string automationId, Action click)
    {
        var button = new Button { Content = title };
        Link(button, automationId, click);
        return button;
    }

    private static void Link(Button button, string automationId, Action click)
    {
        button.Style = SettingsUi.StyleOf("SettingsLink");
        button.FontSize = FlashTokens.Font.Size.SectionHeader;
        button.Foreground = Brush("FlashTextSecondaryBrush");
        button.IsTabStop = false;
        button.AllowFocusOnInteraction = false;
        AutomationProperties.SetAutomationId(button, automationId);
        button.Click += (_, _) => click();
    }

    private static TextBlock Text(string text, string style, double size, string brush) => new()
    {
        Style = SettingsUi.StyleOf(style),
        Text = text,
        FontSize = size,
        Foreground = Brush(brush),
        VerticalAlignment = VerticalAlignment.Center,
    };

    private static Brush? Brush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var value) && value is Brush brush ? brush : null;
}
