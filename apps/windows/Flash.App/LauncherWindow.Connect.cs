using Flash.App.Launcher;
using Flash.Core;
using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>What the Connect surface needs from the app.</summary>
/// <param name="Model">The surface's state and core calls.</param>
/// <param name="OpenUrl">Opens a web page in the default browser.</param>
/// <param name="OpenSettings">Hides the launcher and opens the plugin's settings page by its id.</param>
internal sealed record ConnectGlue(PluginConnectModel Model, Action<Uri> OpenUrl, Action<string> OpenSettings);

/// <summary>
/// The Connect surface a plugin scope shows instead of its lone sign-in row, as the Mac app does: Enter signs in
/// through the system browser, Tab puts the keyboard in the token field, and the footer names both.
/// </summary>
public sealed partial class LauncherWindow
{
    private static readonly string[] _connectAlternateCaps = ["Tab"];
    private readonly PluginConnectView _connectView = new();
    private ConnectGlue? _connect;

    /// <summary>Connects the surface to the app.</summary>
    internal void AttachConnect(ConnectGlue glue)
    {
        _connect = glue;
        _connectView.Configure(PluginConnectModel.ServiceName);
        glue.Model.Changed += () => _connectView.ShowStatus(glue.Model.Status);
        _connectView.SignInRequested += () => Follow(glue.Model.SignIn());
        _connectView.SaveTokenRequested += token =>
        {
            var next = glue.Model.SaveToken(token);
            if (PluginConnectModel.IsSaved(next))
            {
                _connectView.ClearToken();
            }
            Follow(next);
        };
        _connectView.PortalRequested += () => glue.OpenUrl(PluginConnectModel.TokenPortal);
        _connectView.SettingsRequested += () => glue.OpenSettings(PluginConnectModel.BasePluginId(glue.Model.ScopeId));
        _connectView.SearchFieldRequested += () => _ = Query.Focus(FocusState.Programmatic);
    }

    /// <summary>A plugin's grant changed; the surface follows it while it is up.</summary>
    internal void OnPluginOAuthChanged(string plugin)
    {
        if (_connect is { } glue)
        {
            Follow(glue.Model.HandleOAuthChanged(plugin));
        }
    }

    private void Follow(ConnectFollowUp next)
    {
        switch (next)
        {
            case ConnectFollowUp.Research when _session is { } session:
                session.TextChanged(session.Text);
                break;
            case ConnectFollowUp.FocusToken:
                _connectView.FocusToken();
                break;
            default:
                break;
        }
    }

    // The lone sign-in row of a plugin's list asks for the surface; a document over the scope keeps the panel.
    private bool ConnectNow() =>
        _connect is not null
        && _pluginPage is not { IsOpen: true }
        && _session is { InPluginScope: true, View: SessionView.Rows, Block: { } block } session
        && session.LayoutInfo.Kind == BlockLayoutKind.List
        && PluginConnectModel.Wants(block.Count, block.Count > 0 ? block.Record(0).Title : "");

    private bool RenderConnect()
    {
        if (!ConnectNow() || _session is not { } session || _connect is not { } glue)
        {
            if (_connect is { Model.IsActive: true } left)
            {
                left.Model.Leave();
                _connectView.Reset();
            }
            return false;
        }
        glue.Model.Enter(session.PluginId);
        _connectView.ShowStatus(glue.Model.Status);
        _richUiHost.Clear();
        _heroBanner.Clear();
        SetHeroSlot(null);
        _gridHost.Reset();
        _pluginHost.Clear();
        if (!ReferenceEquals(PluginSurface.Child, _connectView.Root))
        {
            PluginSurface.Child = _connectView.Root;
        }
        PluginSurface.Height = FlashTokens.Launcher.MaxVisibleRows * FlashTokens.Launcher.RowHeight;
        ListArea.Visibility = Visibility.Collapsed;
        PluginSurface.Visibility = Visibility.Visible;
        DividerTop.Visibility = DividerBottom.Visibility = Footer.Visibility = Visibility.Visible;
        ShowSearchHint();
        ShowConnectFooter();
        Reframe(ContentNow());
        return true;
    }

    // The footer names the surface's own keys, not the hidden row's.
    private void ShowConnectFooter()
    {
        Primary.Visibility = Visibility.Visible;
        PrimaryLabel.Text = PluginConnectModel.EnterTitle;
        Alternate.Visibility = AlternateGap.Visibility = Visibility.Visible;
        AlternateLabel.Text = PluginConnectModel.AlternateTitle;
        AutomationProperties.SetName(Alternate, $"{PluginConnectModel.AlternateTitle}, Tab");
        if (!_alternateCaps.SequenceEqual(_connectAlternateCaps))
        {
            _alternateCaps = _connectAlternateCaps;
            AlternateCaps.Children.Clear();
            AlternateCaps.Children.Add(Flash.App.Settings.SettingsUi.Keycaps(_connectAlternateCaps));
        }
    }

    // Enter signs in and Tab moves to the token field, from the search field with no modifier; a composition and
    // the open actions panel keep every key.
    private bool ConnectKey(KeyRoutedEventArgs e, bool control)
    {
        if (_connect is not { } glue
            || !ConnectNow()
            || e.Key is not (VirtualKey.Enter or VirtualKey.Tab)
            || control
            || Down(VirtualKey.Shift)
            || Down(VirtualKey.Menu)
            || _session is not { Composing: false }
            || ActionsOpen?.Invoke() == true)
        {
            return false;
        }
        e.Handled = true;
        if (e.Key == VirtualKey.Enter)
        {
            Follow(glue.Model.SignIn());
        }
        else
        {
            _connectView.FocusToken();
        }
        _timing.Line($"key name=connect key={(e.Key == VirtualKey.Enter ? "enter" : "tab")}");
        return true;
    }
}
