using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Display;

/// <summary>Space Black Matte HUD showing attached display specs and one-click window teleport controls.</summary>
internal sealed partial class DisplayInspectorHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user requests teleporting the active window to the next display.</summary>
    public event Action? NextDisplayRequested;

    /// <summary>Raised when the user requests centering the active window on a specific 1-based display index.</summary>
    public event Action<int>? CenterOnDisplayRequested;

    /// <summary>Raised when the user requests copying the technical specs report.</summary>
    public event Action? CopySpecsRequested;

    /// <summary>Raised when the user requests re-enumerating attached displays.</summary>
    public event Action? RefreshRequested;

    /// <summary>Raised when the user hides the HUD or presses Escape.</summary>
    public event Action? HideRequested;

    public DisplayInspectorHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleBarArea);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        TitleBarArea.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        DisplayCardsPanel.Padding = new Thickness(FlashTokens.Space.S);
        DisplayCardsPanel.Spacing = FlashTokens.Space.Xs;
        FooterActions.Padding = new Thickness(FlashTokens.Space.S);
        FooterActions.Spacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new DisplayRect(area.X, area.Y, area.Width, area.Height);
        var bounds = DisplayInspectorModel.HudBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        NextDisplayButton.Click += (_, _) => NextDisplayRequested?.Invoke();
        CopySpecsButton.Click += (_, _) => CopySpecsRequested?.Invoke();
        RefreshButton.Click += (_, _) => RefreshRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Renders live display cards with per-display center teleport buttons.</summary>
    public void Render(IReadOnlyList<DisplayInfo> displays)
    {
        if (_disposed)
        {
            return;
        }
        HeaderText.Text = $"Display Inspector ({displays.Count})";
        DisplayCardsPanel.Children.Clear();
        foreach (var display in displays)
        {
            var row = new Grid
            {
                ColumnSpacing = FlashTokens.Space.Xs,
            };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var summary = new TextBlock
            {
                Text = DisplayInspectorModel.FormatDisplayLine(display),
                TextTrimming = TextTrimming.CharacterEllipsis,
                VerticalAlignment = VerticalAlignment.Center,
            };
            Grid.SetColumn(summary, 0);

            var targetIndex = display.Index;
            var centerBtn = new Button
            {
                Content = $"Center #{targetIndex}",
            };
            centerBtn.Click += (_, _) => CenterOnDisplayRequested?.Invoke(targetIndex);
            Grid.SetColumn(centerBtn, 1);

            row.Children.Add(summary);
            row.Children.Add(centerBtn);
            DisplayCardsPanel.Children.Add(row);
        }
    }

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    /// <summary>Permanently closes the HUD window during app shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private void OnRootKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            HideRequested?.Invoke();
        }
    }

    private void OnAppWindowClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (!_forceClose)
        {
            args.Cancel = true;
            HideRequested?.Invoke();
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args) => _disposed = true;
}
