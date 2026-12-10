using Flash.App.Settings;
using Flash.Kit.Settings;
using Flash.Kit.Welcome;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Welcome;

/// <summary>The first-run window: the shortcut, the login switch, the privacy line, and the way out.</summary>
internal sealed partial class WelcomeWindow : Window
{
    private readonly WelcomeModel _model;
    private readonly LoginToggle? _login;
    private readonly Action _openSettings;
    private readonly string _shortcutLine;
    private readonly bool _hasCombo;

    /// <summary>Raised when the window closed.</summary>
    public event Action? Gone;

    public WelcomeWindow(WelcomeModel model, LoginToggle? login, string shortcutLine, bool hasCombo, Action openSettings)
    {
        _model = model;
        _login = login;
        _openSettings = openSettings;
        _shortcutLine = shortcutLine;
        _hasCombo = hasCombo;
        InitializeComponent();
        TitleText.Margin = new Thickness(Flash.Design.FlashTokens.Space.L, 0, 0, 0);
        _ = WindowGlue.Apply(this, TitleBarArea, SettingsLayout.SmallWidth, SettingsLayout.SmallHeight, resizable: false);
        Body.Padding = new Thickness(SettingsLayout.PageInset);
        Body.Spacing = SettingsLayout.SheetSpacing;
        Root.Loaded += (_, _) => TitleBarArea.Height = AppWindow.TitleBar.Height / (Root.XamlRoot?.RasterizationScale ?? 1);
        Activated += (_, e) =>
        {
            if (e.WindowActivationState != WindowActivationState.Deactivated)
            {
                _ = RefreshLogin();
            }
        };
        Closed += (_, _) => Gone?.Invoke();
        Build();
    }

    /// <summary>The window root, whose theme follows the appearance setting.</summary>
    public FrameworkElement RootElement => Root;

    private void Build()
    {
        Body.Children.Clear();
        Body.Children.Add(Text("Welcome to Flash", "SettingsPageTitle"));
        Body.Children.Add(Text(_shortcutLine));
        if (!_hasCombo)
        {
            Body.Children.Add(Button("Change Shortcut…", Finish(_openSettings)));
        }
        var state = _login?.Switch ?? LoginSwitch.For(LoginState.Unavailable);
        var toggle = Switch(state.IsOn, "Open Flash at login", on => _ = Toggle(on), "flash.welcome.login");
        toggle.IsEnabled = state.CanToggle;
        Body.Children.Add(Card(Row("Open Flash at login", toggle, Note(state.Note))));
        Body.Children.Add(Text("Clipboard history and snippets", "SettingsHeading"));
        Body.Children.Add(Text(WelcomeModel.PrivacyText));
        var done = Button("Done", Finish(null), primary: true, automationId: "flash.welcome.done");
        Body.Children.Add(Buttons(Button("Open Settings", Finish(_openSettings)), Button("Skip", Finish(null)), done));
        AutomationProperties.SetName(done, "Done");
    }

    // Each way out keeps the window from coming back on its own.
    private Action Finish(Action? then) => () =>
    {
        _model.Finish();
        Close();
        then?.Invoke();
    };

    private async Task Toggle(bool on)
    {
        if (_login is not null)
        {
            await _login.ToggleAsync(on);
            Build();
        }
    }

    private async Task RefreshLogin()
    {
        if (_login is not null)
        {
            await _login.RefreshAsync();
            Build();
        }
    }
}
