using Flash.App.Notes;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Mcp;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App.Mcp;

/// <summary>
/// Floating Flash MCP Hub window built in code: gateway status/controls, Servers CRUD + probe + pin drift,
/// Client Sync dry-run preview/apply/eject, Access Control editor, Live Watch (with on-demand 500ms tailer
/// active only while the Live Watch tab is open), Doctor diagnostics, and Flash Local MCP Server tools.
/// </summary>
internal sealed partial class McpHubWindow : Window
{
    private readonly McpController _mcp;
    private readonly Action _openSettings;
    private readonly Grid _root = new();
    private readonly Border _drag = new();
    private readonly ContentControl _gatewayBar = new() { IsTabStop = false };
    private readonly StackPanel _tabs = new() { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
    private readonly ScrollViewer _bodyScroll = new() { HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
    private readonly StackPanel _body = new() { Spacing = FlashTokens.Space.M };
    private readonly TextBlock _status = NotesLook.Line("", "SettingsNote", FlashTokens.Font.Size.SectionHeader, "FlashTextSecondaryBrush");

    private McpHubTab _activeTab = McpHubTab.Servers;
    private bool _isClosing;

    // Servers form & probe state (secret drafts cleared immediately on save/reset).
    private bool _showServerForm;
    private string _srvName = "";
    private string _srvTransport = McpValues.TransportStdio;
    private string _srvTarget = "";
    private string _srvArgs = "";
    private string _srvSecrets = "";
    private string _srvTags = "";
    private string _srvCpm = "";
    private McpServerProbeResult? _lastProbe;
    private bool _isProbing;

    // Client sync state.
    private IReadOnlyList<McpClientSyncPreview> _syncPreviews = [];
    private IReadOnlyList<McpClientSyncOutcome> _syncOutcomes = [];

    // Access Control state.
    private McpAclSnapshot _acl = new();
    private string _aclSelectedClient = "";
    private string _aclClientServers = "";
    private string _aclClientMaxTools = "";
    private string _aclClientAllow = "";
    private string _aclClientDeny = "";
    private string _aclClientDrift = McpValues.DriftWarn;
    private string _aclSelectedServer = "";
    private string _aclServerAllow = "";
    private string _aclServerDeny = "";
    private string _aclServerDrift = McpValues.DriftWarn;

    // Live Watch state.
    private string _watchServer = "";
    private string _watchClient = "";
    private string _watchKind = "";
    private IReadOnlyList<McpTrafficEvent> _watchEvents = [];

    // Doctor & Local Tools state.
    private McpDoctorReport? _doctorReport;
    private bool _isRunningDoctor;
    private McpLocalToolsResult _localTools = new();

    public McpHubWindow(McpController mcp, string? appearance, Action openSettings)
    {
        _mcp = mcp;
        _openSettings = openSettings;
        Title = "Flash MCP Hub";
        Content = BuildRoot();
        WindowGlue.ApplyAppearance(_root, appearance);
        _ = WindowGlue.Apply(this, _drag, new WindowGlue.WindowSizing(
            FlashTokens.Settings.Width,
            FlashTokens.Settings.Height,
            IsResizable: true,
            FlashTokens.Settings.Width,
            FlashTokens.Settings.Height));
        _root.PreviewKeyDown += OnWindowKey;
        _mcp.Changed += OnMcpChanged;
        AppWindow.Closing += OnClosing;
        RenderAll();
    }

    /// <summary>Whether the window is currently visible.</summary>
    public bool IsShown => AppWindow.IsVisible;

    /// <summary>Shows the MCP Hub window on <paramref name="tab"/>, optionally opening the Add Server form or triggering Doctor.</summary>
    public void ShowTab(McpHubTab tab, bool openAddServer = false, bool runDoctor = false)
    {
        _activeTab = tab;
        if (openAddServer)
        {
            ResetServerForm();
            _showServerForm = true;
        }
        AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(this);
        _ = _mcp.Refresh();
        SyncWatchSubscription();
        LoadTabData(runDoctor);
        RenderAll();
    }

    /// <summary>Applies the user's appearance theme.</summary>
    public void ApplyAppearance(string? appearance) => WindowGlue.ApplyAppearance(_root, appearance);

    /// <summary>Closes the window permanently on app shutdown and stops any active watch tailer.</summary>
    public void ForceClose()
    {
        _isClosing = true;
        _ = _mcp.SetWatchActive(false);
        _mcp.Changed -= OnMcpChanged;
        Close();
    }

    private Grid BuildRoot()
    {
        _root.Background = NotesLook.Brush("FlashBgWindowBrush");
        AutomationProperties.SetAutomationId(_root, "flash.mcp.hub");
        foreach (var height in new[]
        {
            GridLength.Auto,
            GridLength.Auto,
            GridLength.Auto,
            GridLength.Auto,
            new GridLength(1, GridUnitType.Star),
            GridLength.Auto,
            GridLength.Auto,
        })
        {
            _root.RowDefinitions.Add(new RowDefinition { Height = height });
        }
        Place(BuildToolbar(), 0);
        Place(NotesLook.Hairline(isVertical: false), 1);
        Place(BuildTabStrip(), 2);
        Place(NotesLook.Hairline(isVertical: false), 3);
        _bodyScroll.Padding = new Thickness(FlashTokens.Space.L);
        _bodyScroll.Content = _body;
        Place(_bodyScroll, 4);
        Place(NotesLook.Hairline(isVertical: false), 5);
        Place(BuildFooter(), 6);
        return _root;
    }

    private void Place(FrameworkElement part, int row)
    {
        Grid.SetRow(part, row);
        _root.Children.Add(part);
    }

    private Grid BuildToolbar()
    {
        var bar = new Grid
        {
            Height = FlashTokens.Notes.ToolbarHeight,
            Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M, 0),
            ColumnSpacing = FlashTokens.Space.S,
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
        };
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        bar.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        _drag.Background = NotesLook.Brush("FlashBgElevatedBrush");
        var title = NotesLook.Line("Flash MCP Hub", "SettingsBodyMedium", FlashTokens.Font.Size.Footer, "FlashTextPrimaryBrush");
        Grid.SetColumn(_drag, 1);
        Grid.SetColumn(_gatewayBar, 2);
        bar.Children.Add(title);
        bar.Children.Add(_drag);
        bar.Children.Add(_gatewayBar);
        _root.Loaded += (_, _) =>
        {
            var scale = _root.XamlRoot?.RasterizationScale ?? 1.0;
            bar.Padding = new Thickness(FlashTokens.Space.M, 0, FlashTokens.Space.M + (AppWindow.TitleBar.RightInset / scale), 0);
        };
        return bar;
    }

    private Border BuildTabStrip() => new()
    {
        Background = NotesLook.Brush("FlashBgElevatedBrush"),
        Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
        Child = _tabs,
    };

    private Grid BuildFooter()
    {
        var footer = new Grid
        {
            MinHeight = NotesLook.FooterHeight,
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            ColumnSpacing = FlashTokens.Space.S,
            Background = NotesLook.Brush("FlashBgElevatedBrush"),
        };
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        footer.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        var settingsBtn = McpLook.ActionPill("flash.mcp.hub.settings", Symbol.Setting, "MCP Settings", _openSettings);
        Grid.SetColumn(settingsBtn, 1);
        footer.Children.Add(_status);
        footer.Children.Add(settingsBtn);
        return footer;
    }

    private void SelectTab(McpHubTab tab)
    {
        _activeTab = tab;
        SyncWatchSubscription();
        LoadTabData(runDoctor: false);
        RenderAll();
    }

    private void SyncWatchSubscription()
    {
        var wantWatch = IsShown && _activeTab == McpHubTab.LiveWatch;
        if (wantWatch != _mcp.IsWatchActive)
        {
            _ = _mcp.SetWatchActive(wantWatch);
        }
    }

    private void LoadTabData(bool runDoctor)
    {
        switch (_activeTab)
        {
            case McpHubTab.Clients:
                _syncPreviews = _mcp.PreviewClientSync();
                break;
            case McpHubTab.AccessControl:
                LoadAclDrafts();
                break;
            case McpHubTab.LiveWatch:
                _watchEvents = _mcp.RecentWatch(100, _watchServer, _watchClient, _watchKind);
                break;
            case McpHubTab.Doctor:
                if (runDoctor || _doctorReport is null)
                {
                    _ = RunDoctorAsync(probe: false);
                }
                break;
            case McpHubTab.LocalTools:
                _localTools = _mcp.ListLocalTools();
                break;
            default:
                break;
        }
    }

    private void RenderAll()
    {
        if (_isClosing)
        {
            return;
        }
        RenderGatewayBar();
        RenderTabs();
        RenderActiveTab();
        var s = _mcp.Current;
        _status.Text = _mcp.LastLine
            ?? $"{McpValues.ModeLabel(s)} · {s.Counts.EnabledServers}/{s.Counts.Servers} servers · {s.Counts.SyncedClients} synced";
    }

    private void RenderGatewayBar()
    {
        var s = _mcp.Current;
        var row = new StackPanel { Orientation = Orientation.Horizontal, Spacing = FlashTokens.Space.Xs };
        var tone = s.IsEmbedded
            ? McpLook.BadgeTone.Success
            : s.IsAttached ? McpLook.BadgeTone.Accent : McpLook.BadgeTone.Neutral;
        row.Children.Add(McpLook.Badge(McpValues.ModeLabel(s), tone));
        row.Children.Add(McpLook.ActionPill(
            "flash.mcp.gateway.toggle",
            s.Running ? Symbol.Stop : Symbol.Play,
            s.Running ? (s.IsAttached ? "Disconnect Gateway" : "Stop Gateway") : "Start Gateway",
            () => _ = _mcp.ToggleGateway(),
            primary: !s.Running));
        if (s.Running)
        {
            row.Children.Add(McpLook.ActionPill(
                "flash.mcp.gateway.restart",
                Symbol.Refresh,
                "Restart Gateway",
                () => _ = _mcp.RestartGateway()));
        }
        if (s.HasToken)
        {
            row.Children.Add(McpLook.ActionPill(
                "flash.mcp.token.copy",
                Symbol.Permissions,
                "Copy Token",
                () => _ = _mcp.CopyToken()));
        }
        _gatewayBar.Content = row;
    }

    private void RenderTabs()
    {
        _tabs.Children.Clear();
        (McpHubTab Tab, Symbol Icon, string Label, string Id)[] items =
        [
            (McpHubTab.Servers, Symbol.AllApps, $"Servers ({_mcp.Current.Counts.Servers})", "servers"),
            (McpHubTab.Clients, Symbol.Sync, $"Client Sync ({_mcp.Current.Counts.SyncedClients})", "clients"),
            (McpHubTab.AccessControl, Symbol.Permissions, "Access Control", "acl"),
            (McpHubTab.LiveWatch, Symbol.Preview, "Live Watch", "watch"),
            (McpHubTab.Doctor, Symbol.Repair, "Doctor", "doctor"),
            (McpHubTab.LocalTools, Symbol.Library, "Local Tools", "local"),
        ];
        foreach (var (tab, icon, label, id) in items)
        {
            var selected = tab == _activeTab;
            var btn = NotesLook.Pill($"flash.mcp.tab.{id}", label, () => SelectTab(tab));
            btn.Content = NotesLook.Face(icon, label, selected ? "FlashAccentTextBrush" : "FlashTextSecondaryBrush");
            NotesLook.Paint(btn, selected, "FlashBgElevatedBrush");
            _tabs.Children.Add(btn);
        }
    }

    private void OnMcpChanged() => DispatcherQueue.TryEnqueue(() =>
    {
        if (_isClosing || !IsShown)
        {
            return;
        }
        if (_activeTab == McpHubTab.LiveWatch)
        {
            _watchEvents = _mcp.RecentWatch(100, _watchServer, _watchClient, _watchKind);
        }
        else if (_activeTab == McpHubTab.LocalTools)
        {
            _localTools = _mcp.ListLocalTools();
        }
        RenderAll();
    });

    private void OnWindowKey(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _ = _mcp.SetWatchActive(false);
            AppWindow.Hide();
        }
    }

    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isClosing)
        {
            return;
        }
        args.Cancel = true;
        _ = _mcp.SetWatchActive(false);
        sender.Hide();
    }
}
