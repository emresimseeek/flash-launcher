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

/// <summary>Space Black Matte always-on-top WinUI 3 Floating Quick Checklist HUD.</summary>
internal sealed partial class QuickChecklistHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private double _lastProgress;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when the user submits a new task line.</summary>
    public event Action<string>? AddItemRequested;

    /// <summary>Raised when the user toggles a task checkbox.</summary>
    public event Action<string>? ToggleItemRequested;

    /// <summary>Raised when the user removes a task.</summary>
    public event Action<string>? RemoveItemRequested;

    /// <summary>Raised when the user clicks Clear Done.</summary>
    public event Action? ClearCompletedRequested;

    /// <summary>Raised when the user clicks Copy MD.</summary>
    public event Action? CopyMarkdownRequested;

    /// <summary>Raised when the user clicks Hide or presses Escape.</summary>
    public event Action? HideRequested;

    public QuickChecklistHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(HeaderBar);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = true;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        HeaderBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        HeaderBar.ColumnSpacing = FlashTokens.Space.Xs;
        ProgressTrack.Height = FlashTokens.Space.Xs;
        ProgressFill.Height = FlashTokens.Space.Xs;
        InputBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        InputBar.ColumnSpacing = FlashTokens.Space.Xs;
        ItemsPanel.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.S);
        ItemsPanel.Spacing = FlashTokens.Space.Xs;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new QuickChecklistBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = QuickChecklistModel.TopRightBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        AddButton.Click += (_, _) => SubmitNewItem();
        NewItemBox.KeyDown += (_, e) =>
        {
            if (e.Key == VirtualKey.Enter)
            {
                e.Handled = true;
                SubmitNewItem();
            }
        };
        ClearDoneButton.Click += (_, _) => ClearCompletedRequested?.Invoke();
        CopyMdButton.Click += (_, _) => CopyMarkdownRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();
        ProgressTrack.SizeChanged += (_, _) => UpdateProgressWidth();
        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Renders checklist header, progress bar, and task rows from <paramref name="model"/>.</summary>
    public void Render(QuickChecklistModel model)
    {
        if (_disposed)
        {
            return;
        }
        HeaderText.Text = model.FormatHeader();
        _lastProgress = model.ProgressFraction;
        UpdateProgressWidth();

        ItemsPanel.Children.Clear();
        var primaryBrush = ResolveBrush("FlashTextPrimaryBrush");
        var secondaryBrush = ResolveBrush("FlashTextSecondaryBrush");

        if (model.Items.Count == 0)
        {
            ItemsPanel.Children.Add(new TextBlock
            {
                Text = "No tasks yet. Type above and press Enter.",
                Foreground = secondaryBrush,
            });
            return;
        }

        foreach (var item in model.Items)
        {
            var row = new Grid { ColumnSpacing = FlashTokens.Space.Xs };
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
            row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

            var id = item.Id;
            var check = new CheckBox
            {
                IsChecked = item.IsDone,
                Content = new TextBlock
                {
                    Text = item.Text,
                    TextWrapping = TextWrapping.Wrap,
                    Foreground = item.IsDone ? secondaryBrush : primaryBrush,
                },
            };
            check.Click += (_, _) => ToggleItemRequested?.Invoke(id);

            var removeBtn = new Button
            {
                Content = "x",
                VerticalAlignment = VerticalAlignment.Center,
            };
            removeBtn.Click += (_, _) => RemoveItemRequested?.Invoke(id);

            Grid.SetColumn(check, 0);
            Grid.SetColumn(removeBtn, 1);
            row.Children.Add(check);
            row.Children.Add(removeBtn);
            ItemsPanel.Children.Add(row);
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

    /// <summary>Permanently closes the HUD window during application shutdown.</summary>
    public void ForceClose()
    {
        _forceClose = true;
        if (!_disposed)
        {
            Close();
        }
    }

    private void SubmitNewItem()
    {
        var text = NewItemBox.Text;
        if (string.IsNullOrWhiteSpace(text))
        {
            return;
        }
        NewItemBox.Text = "";
        AddItemRequested?.Invoke(text);
    }

    private void UpdateProgressWidth()
    {
        var trackWidth = ProgressTrack.ActualWidth;
        if (trackWidth > 0)
        {
            ProgressFill.Width = Math.Clamp(trackWidth * _lastProgress, 0.0, trackWidth);
        }
    }

    private Brush? ResolveBrush(string key) =>
        Root.Resources.TryGetValue(key, out var local) && local is Brush lb
            ? lb
            : Application.Current.Resources.TryGetValue(key, out var app) && app is Brush ab
                ? ab
                : null;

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
