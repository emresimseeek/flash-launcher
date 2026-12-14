using Flash.Core;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Shapes;
using static Flash.App.Settings.SettingsUi;

namespace Flash.App.Settings.Pages;

/// <summary>
/// Flash Account, as the Mac's account tab lays it out: the profile card with the state's own actions, the server's
/// notices about a signed-in account, and the way to backup and sync. Built in code from the page model; every look
/// comes from the settings styles and tokens. The email and the sign-in code are shown, never logged.
/// </summary>
internal sealed partial class AccountPage : UserControl
{
    /// <summary>The page id; the sidebar's account card opens it.</summary>
    public const string Id = "account";

    private readonly AccountPageModel _model;
    private readonly SettingsPageHost _host;
    private readonly StackPanel _body = new();

    public AccountPage(SettingsPageHost host, AccountPageModel model)
    {
        _host = host;
        _model = model;
        Content = _body;
        model.Changed += () => DispatcherQueue.TryEnqueue(Build);
        // Signed out, this reads the in-memory snapshot again and nothing else; signed in, it asks for a refresh.
        model.Appeared();
        Build();
    }

    private void Build()
    {
        _body.Children.Clear();
        _body.Children.Add(Card(ProfileRow()));
        if (_model.Banners is { Count: > 0 } banners)
        {
            _body.Children.Add(Heading("Notices"));
            _body.Children.Add(Card(banners.Select(b => (UIElement)Padded(Error(b))).ToArray()));
        }
        _body.Children.Add(Heading("Backup & Sync"));
        _body.Children.Add(Card(Row(
            "Backups, folder sync and encryption",
            Button("Open Advanced", () => _host.ShowPage?.Invoke(SettingsTarget.AdvancedPage), automationId: "flash.account.backupSync"),
            Note(_model.State == AccountState.SignedIn
                ? "Cloud sync settings live with the backups in Advanced."
                : "Backups and folder sync work without an account."))));
    }

    // The avatar, the headline and its lines, and the state's actions at the right.
    private Grid ProfileRow()
    {
        var grid = new Grid
        {
            Padding = new Thickness(SettingsLayout.RowPadding),
            ColumnSpacing = SettingsLayout.RowPadding,
        };
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        grid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var avatar = Avatar(_model.Summary.Initial);
        avatar.VerticalAlignment = VerticalAlignment.Center;
        grid.Children.Add(avatar);

        var lines = new StackPanel { VerticalAlignment = VerticalAlignment.Center, Spacing = SettingsLayout.KeycapGap };
        var headline = Text(_model.Headline, "SettingsAccountName", "flash.account.headline");
        headline.IsTextSelectionEnabled = _model.State == AccountState.AwaitingApproval;
        lines.Children.Add(headline);
        if (_model.Detail.Length > 0)
        {
            var detail = Note(_model.Detail);
            detail.TextWrapping = TextWrapping.WrapWholeWords;
            lines.Children.Add(detail);
        }
        if (_model.DevelopmentServerText is { } dev)
        {
            lines.Children.Add(Text(dev, "SettingsNote", "flash.account.devServer"));
        }
        if (_model.ProblemText is { } problem)
        {
            var error = Error(problem, "flash.account.reason");
            error.TextWrapping = TextWrapping.WrapWholeWords;
            lines.Children.Add(error);
        }
        Grid.SetColumn(lines, 1);
        grid.Children.Add(lines);

        var actions = Actions();
        actions.VerticalAlignment = VerticalAlignment.Center;
        Grid.SetColumn(actions, 2);
        grid.Children.Add(actions);
        return grid;
    }

    private FrameworkElement Actions() => _model.State switch
    {
        AccountState.SignedOut when _model.IsServerConfigured =>
            Buttons(Button("Sign In", _model.SignIn, primary: true, automationId: "flash.account.signIn")),
        AccountState.SignedOut => LocalOnly(),
        AccountState.SignedIn => Buttons(SignedInButtons()),
        AccountState.AwaitingApproval => Buttons(
            Button("Open Browser", _model.OpenBrowser, automationId: "flash.account.openBrowser"),
            Button("Copy Code", _model.CopyCode, automationId: "flash.account.copyCode"),
            Button("Cancel", _model.SignOut, automationId: "flash.account.cancel")),
        _ => Buttons(Button("Cancel", _model.SignOut, automationId: "flash.account.cancel")),
    };

    private UIElement[] SignedInButtons()
    {
        var buttons = new List<UIElement>(3);
        if (_model.CanManage)
        {
            buttons.Add(Button("Manage…", _model.OpenManage, automationId: "flash.account.manage"));
        }
        buttons.Add(Button("Refresh", _model.Refresh, automationId: "flash.account.refresh"));
        buttons.Add(Button("Sign Out of Flash", _model.SignOut, automationId: "flash.account.signOut"));
        return buttons.ToArray();
    }

    // Without a server nothing can be signed into: a quiet badge says so instead of a button that would fail.
    private static FrameworkElement LocalOnly()
    {
        var badge = Keycaps(new[] { "Local Only" });
        AutomationProperties.SetAutomationId(badge, "flash.account.localOnly");
        return badge;
    }

    /// <summary>The account disc: the email's initial when signed in, else the person glyph.</summary>
    internal static Grid Avatar(string? initial)
    {
        var avatar = new Grid { Style = StyleOf("SettingsAvatar") };
        avatar.Children.Add(new Ellipse { Style = StyleOf("SettingsAvatarDisc"), StrokeThickness = SettingsLayout.Border });
        if (initial is null)
        {
            avatar.Children.Add(new Viewbox
            {
                Style = StyleOf("SettingsNavGlyphBox"),
                Child = new SymbolIcon { Symbol = Symbol.Contact, Style = StyleOf("SettingsAvatarGlyph") },
            });
        }
        else
        {
            var letter = Text(initial, "SettingsAccountName");
            letter.HorizontalAlignment = HorizontalAlignment.Center;
            letter.VerticalAlignment = VerticalAlignment.Center;
            avatar.Children.Add(letter);
        }
        AutomationProperties.SetAccessibilityView(avatar, Microsoft.UI.Xaml.Automation.Peers.AccessibilityView.Raw);
        return avatar;
    }

    private static FrameworkElement Padded(FrameworkElement line)
    {
        line.Margin = new Thickness(SettingsLayout.RowPadding, SettingsLayout.ControlGap, SettingsLayout.RowPadding, SettingsLayout.ControlGap);
        if (line is TextBlock text)
        {
            text.TextWrapping = TextWrapping.WrapWholeWords;
        }
        return line;
    }
}
