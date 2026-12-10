using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Flash.App.Display;

/// <summary>
/// Compact Space Black Matte docked capsule/strip window for pinned Flash quick tools.
/// Created strictly when <c>TrayOrganizerModel.IsEnabled == true</c> and destroyed when disabled.
/// </summary>
public sealed partial class TrayOrganizerStripWindow : Window
{
    private readonly Action _onToggleExpand;
    private readonly Action<TrayQuickToolKind> _onLaunchTool;
    private readonly Action _onOpenOrganizer;
    private bool _allowClose;

    /// <summary>Creates the docked Quick-Tools strip window.</summary>
    public TrayOrganizerStripWindow(
        Action onToggleExpand,
        Action<TrayQuickToolKind> onLaunchTool,
        Action onOpenOrganizer)
    {
        _onToggleExpand = onToggleExpand;
        _onLaunchTool = onLaunchTool;
        _onOpenOrganizer = onOpenOrganizer;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the collapsed capsule or expanded pinned tools bar and positions it on the configured edge.</summary>
    public void Render(TrayOrganizerModel model)
    {
        StripPanel.Children.Clear();
        var accent = ResolveBrush("FlashAccentTextBrush");

        if (model.State == TrayOrganizerState.Collapsed)
        {
            var expandBtn = new Button
            {
                Content = "Flash >",
                Foreground = accent,
            };
            expandBtn.Click += (_, _) => _onToggleExpand();
            StripPanel.Children.Add(expandBtn);
            ResizeAndPosition(TrayOrganizerMetrics.StripCollapsedWidth, model.DockEdge);
            return;
        }

        var collapseBtn = new Button
        {
            Content = "<",
            Foreground = accent,
        };
        collapseBtn.Click += (_, _) => _onToggleExpand();
        StripPanel.Children.Add(collapseBtn);

        for (var i = 0; i < model.PinnedTools.Count; i++)
        {
            var tool = model.PinnedTools[i];
            var btn = new Button
            {
                Content = TrayOrganizerMetrics.ToolLabel(tool),
            };
            btn.Click += (_, _) => _onLaunchTool(tool);
            StripPanel.Children.Add(btn);
        }

        var settingsBtn = new Button { Content = "..." };
        settingsBtn.Click += (_, _) => _onOpenOrganizer();
        StripPanel.Children.Add(settingsBtn);

        var width = 110 + (model.PinnedTools.Count * TrayOrganizerMetrics.StripToolChipWidth);
        ResizeAndPosition(width, model.DockEdge);
    }

    /// <summary>Closes the strip window unconditionally when disabled or disposed.</summary>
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
        appWindow.Closing += (_, args) =>
        {
            if (!_allowClose)
            {
                args.Cancel = true;
                _onToggleExpand();
            }
        };
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        StripPanel.Spacing = FlashTokens.Space.Xs;
    }

    private void ResizeAndPosition(int desiredWidthDip, TrayDockEdge edge)
    {
        var display = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary);
        var work = display.WorkArea;
        var rawScale = Root.XamlRoot?.RasterizationScale ?? 1.0;
        var scale = rawScale > 0.0 && !double.IsNaN(rawScale) && !double.IsInfinity(rawScale) ? rawScale : 1.0;

        var margin = (int)Math.Round(FlashTokens.Space.M * scale);
        var minWidth = (int)Math.Round(TrayOrganizerMetrics.StripCollapsedWidth * scale);
        var desiredPx = (int)Math.Round(desiredWidthDip * scale);
        var width = Math.Min(Math.Max(minWidth, desiredPx), Math.Max(minWidth, work.Width - (margin * 2)));
        var height = (int)Math.Round(TrayOrganizerMetrics.StripHeight * scale);
        AppWindow.Resize(new SizeInt32(width, height));

        var x = edge switch
        {
            TrayDockEdge.TopCenter => work.X + Math.Max(0, (work.Width - width) / 2),
            _ => work.X + Math.Max(0, work.Width - width - margin),
        };
        var topRightTitlebarClearance = (int)Math.Round(48.0 * scale);
        var y = edge switch
        {
            TrayDockEdge.BottomRight => work.Y + Math.Max(0, work.Height - height - margin),
            TrayDockEdge.TopRight => work.Y + topRightTitlebarClearance,
            _ => work.Y + margin,
        };
        AppWindow.Move(new PointInt32(x, y));
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
