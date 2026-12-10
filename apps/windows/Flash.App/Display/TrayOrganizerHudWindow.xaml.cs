using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 configuration HUD for the Collapsible Quick-Tools Tray Organizer.
/// </summary>
public sealed partial class TrayOrganizerHudWindow : Window
{
    private readonly Action _onToggleEnabled;
    private readonly Action _onToggleExpand;
    private readonly Action<TrayAutoRehideInterval> _onSetAutoRehide;
    private readonly Action<TrayDockEdge> _onSetDockEdge;
    private readonly Action<TrayQuickToolKind> _onTogglePinned;
    private readonly Action<TrayQuickToolKind> _onLaunchTool;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the Tray Organizer configuration HUD window.</summary>
    public TrayOrganizerHudWindow(
        Action onToggleEnabled,
        Action onToggleExpand,
        Action<TrayAutoRehideInterval> onSetAutoRehide,
        Action<TrayDockEdge> onSetDockEdge,
        Action<TrayQuickToolKind> onTogglePinned,
        Action<TrayQuickToolKind> onLaunchTool,
        Action onHide)
    {
        _onToggleEnabled = onToggleEnabled;
        _onToggleExpand = onToggleExpand;
        _onSetAutoRehide = onSetAutoRehide;
        _onSetDockEdge = onSetDockEdge;
        _onTogglePinned = onTogglePinned;
        _onLaunchTool = onLaunchTool;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="TrayOrganizerModel"/> state to the HUD.</summary>
    public void Render(TrayOrganizerModel model)
    {
        HeaderStatusText.Text = model.FormatSummary();
        EnableStripButton.Content = model.IsEnabled ? "Disable Strip" : "Enable Strip";
        ExpandCollapseButton.Content = model.State == TrayOrganizerState.Expanded ? "Collapse" : "Expand";
        ExpandCollapseButton.IsEnabled = model.IsEnabled;

        UpdateOptionVisuals(model);

        ToolsPanel.Children.Clear();
        for (var i = 0; i < TrayOrganizerMetrics.AllTools.Length; i++)
        {
            var tool = TrayOrganizerMetrics.AllTools[i];
            var pinned = model.PinnedTools.Contains(tool);
            ToolsPanel.Children.Add(BuildToolRow(tool, pinned));
        }
    }

    /// <summary>Closes the window unconditionally during controller disposal.</summary>
    public void ForceClose()
    {
        _allowClose = true;
        Close();
    }

    private void ConfigureWindowChrome()
    {
        var appWindow = AppWindow;
        if (appWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMinimizable = false;
            presenter.IsMaximizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false);
        }

        appWindow.IsShownInSwitchers = false;
        appWindow.Resize(new SizeInt32(TrayOrganizerMetrics.HudWidth, TrayOrganizerMetrics.HudHeight));
        PositionBottomRight(appWindow);

        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onHide();
            }
        };
    }

    private static void PositionBottomRight(AppWindow appWindow)
    {
        var display = DisplayArea.GetFromWindowId(appWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var margin = (int)FlashTokens.Space.L;
        var x = work.X + Math.Max(0, work.Width - TrayOrganizerMetrics.HudWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - TrayOrganizerMetrics.HudHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        PrimaryBar.Spacing = FlashTokens.Space.S;
        AutoRehideSection.Spacing = FlashTokens.Space.Xs;
        AutoRehideBar.Spacing = FlashTokens.Space.Xs;
        DockEdgeSection.Spacing = FlashTokens.Space.Xs;
        DockEdgeBar.Spacing = FlashTokens.Space.Xs;
        ToolsPanel.Spacing = FlashTokens.Space.Xs;
    }

    private void WireControls()
    {
        HideButton.Click += (_, _) => _onHide();
        EnableStripButton.Click += (_, _) => _onToggleEnabled();
        ExpandCollapseButton.Click += (_, _) => _onToggleExpand();
        RehideOffButton.Click += (_, _) => _onSetAutoRehide(TrayAutoRehideInterval.Off);
        Rehide5Button.Click += (_, _) => _onSetAutoRehide(TrayAutoRehideInterval.Seconds5);
        Rehide10Button.Click += (_, _) => _onSetAutoRehide(TrayAutoRehideInterval.Seconds10);
        Rehide30Button.Click += (_, _) => _onSetAutoRehide(TrayAutoRehideInterval.Seconds30);
        EdgeTopRightButton.Click += (_, _) => _onSetDockEdge(TrayDockEdge.TopRight);
        EdgeBottomRightButton.Click += (_, _) => _onSetDockEdge(TrayDockEdge.BottomRight);
        EdgeTopCenterButton.Click += (_, _) => _onSetDockEdge(TrayDockEdge.TopCenter);
        Root.PreviewKeyDown += OnRootPreviewKeyDown;
    }

    private void OnRootPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            _onHide();
            return;
        }
        if (e.Key == VirtualKey.Space)
        {
            e.Handled = true;
            _onToggleExpand();
        }
    }

    private void UpdateOptionVisuals(TrayOrganizerModel model)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        EnableStripButton.Foreground = model.IsEnabled ? accent : secondary;
        RehideOffButton.Foreground = model.AutoRehide == TrayAutoRehideInterval.Off ? accent : secondary;
        Rehide5Button.Foreground = model.AutoRehide == TrayAutoRehideInterval.Seconds5 ? accent : secondary;
        Rehide10Button.Foreground = model.AutoRehide == TrayAutoRehideInterval.Seconds10 ? accent : secondary;
        Rehide30Button.Foreground = model.AutoRehide == TrayAutoRehideInterval.Seconds30 ? accent : secondary;
        EdgeTopRightButton.Foreground = model.DockEdge == TrayDockEdge.TopRight ? accent : secondary;
        EdgeBottomRightButton.Foreground = model.DockEdge == TrayDockEdge.BottomRight ? accent : secondary;
        EdgeTopCenterButton.Foreground = model.DockEdge == TrayDockEdge.TopCenter ? accent : secondary;
    }

    private Border BuildToolRow(TrayQuickToolKind tool, bool pinned)
    {
        var row = new Grid { ColumnSpacing = FlashTokens.Space.S };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var label = new TextBlock
        {
            Text = TrayOrganizerMetrics.ToolLabel(tool),
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        };
        Grid.SetColumn(label, 0);
        row.Children.Add(label);

        var pinBtn = new Button
        {
            Content = pinned ? "Shown" : "Add",
            Foreground = pinned ? ResolveBrush("FlashAccentTextBrush") : ResolveBrush("FlashTextSecondaryBrush"),
        };
        pinBtn.Click += (_, _) => _onTogglePinned(tool);
        Grid.SetColumn(pinBtn, 1);
        row.Children.Add(pinBtn);

        var openBtn = new Button { Content = "Launch" };
        openBtn.Click += (_, _) => _onLaunchTool(tool);
        Grid.SetColumn(openBtn, 2);
        row.Children.Add(openBtn);

        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.Xs, FlashTokens.Space.M, FlashTokens.Space.Xs),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgCardBrush"),
            Child = row,
        };
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
