using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for External DDC/CI and Per-Display Monitor Brightness.
/// </summary>
public sealed partial class MonitorBrightnessHudWindow : Window
{
    private readonly Action _onToggleSync;
    private readonly Action _onResetAll;
    private readonly Action<int> _onApplyPercent;
    private readonly Action<int> _onStep;
    private readonly Action<int> _onMoveSelection;
    private readonly Action<int> _onAdjustSelected;
    private readonly Action<string, int> _onSetDisplayBrightness;
    private readonly Action _onRefresh;
    private readonly Action _onHide;
    private readonly Dictionary<string, DisplayRowWidgets> _rowWidgets = new(StringComparer.Ordinal);
    private readonly List<string> _renderedKeys = [];
    private bool _syncing;
    private bool _allowClose;

    private sealed record DisplayRowWidgets(
        Border Container,
        TextBlock PctText,
        Slider Slider);

    /// <summary>Creates the Monitor Brightness HUD window.</summary>
    public MonitorBrightnessHudWindow(
        Action onToggleSync,
        Action onResetAll,
        Action<int> onApplyPercent,
        Action<int> onStep,
        Action<int> onMoveSelection,
        Action<int> onAdjustSelected,
        Action<string, int> onSetDisplayBrightness,
        Action onRefresh,
        Action onHide)
    {
        _onToggleSync = onToggleSync;
        _onResetAll = onResetAll;
        _onApplyPercent = onApplyPercent;
        _onStep = onStep;
        _onMoveSelection = onMoveSelection;
        _onAdjustSelected = onAdjustSelected;
        _onSetDisplayBrightness = onSetDisplayBrightness;
        _onRefresh = onRefresh;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="MonitorBrightnessModel"/> snapshot to the HUD.</summary>
    public void Render(MonitorBrightnessModel model)
    {
        _syncing = true;
        try
        {
            HeaderStatusText.Text = model.FormatSummary();
            SyncAllButton.Content = model.SyncAll ? "Sync All: On" : "Sync All: Off";
            SyncAllButton.Foreground = model.SyncAll
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush");

            var sameRows = _renderedKeys.Count == model.Displays.Count;
            if (sameRows)
            {
                for (var i = 0; i < model.Displays.Count; i++)
                {
                    if (!string.Equals(_renderedKeys[i], model.Displays[i].DisplayKey, StringComparison.Ordinal))
                    {
                        sameRows = false;
                        break;
                    }
                }
            }

            if (sameRows)
            {
                for (var i = 0; i < model.Displays.Count; i++)
                {
                    var disp = model.Displays[i];
                    if (_rowWidgets.TryGetValue(disp.DisplayKey, out var widgets))
                    {
                        widgets.PctText.Text = string.Format(CultureInfo.InvariantCulture, "{0}%", disp.BrightnessPercent);
                        if (Math.Abs(widgets.Slider.Value - disp.BrightnessPercent) >= 0.5)
                        {
                            widgets.Slider.Value = disp.BrightnessPercent;
                        }
                        var isSelected = i == model.SelectedIndex;
                        widgets.Container.BorderThickness = new Thickness(isSelected ? FlashTokens.Space.Xs : 0);
                        widgets.Container.BorderBrush = isSelected ? ResolveBrush("FlashAccentTextBrush") : null;
                    }
                }
            }
            else
            {
                DisplaysPanel.Children.Clear();
                _rowWidgets.Clear();
                _renderedKeys.Clear();
                for (var i = 0; i < model.Displays.Count; i++)
                {
                    var disp = model.Displays[i];
                    var widgets = BuildDisplayRow(disp, i == model.SelectedIndex);
                    _rowWidgets[disp.DisplayKey] = widgets;
                    _renderedKeys.Add(disp.DisplayKey);
                    DisplaysPanel.Children.Add(widgets.Container);
                }
            }
        }
        finally
        {
            _syncing = false;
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
        appWindow.Resize(new SizeInt32(MonitorBrightnessMetrics.WindowWidth, MonitorBrightnessMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - MonitorBrightnessMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - MonitorBrightnessMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        ToolbarRow.Spacing = FlashTokens.Space.S;
        PresetBar.Spacing = FlashTokens.Space.Xs;
        DisplaysPanel.Spacing = FlashTokens.Space.S;
    }

    private void WireControls()
    {
        RefreshButton.Click += (_, _) => _onRefresh();
        HideButton.Click += (_, _) => _onHide();
        SyncAllButton.Click += (_, _) => _onToggleSync();
        ResetButton.Click += (_, _) => _onResetAll();
        StepDownButton.Click += (_, _) => _onStep(-1);
        StepUpButton.Click += (_, _) => _onStep(1);
        var percents = MonitorBrightnessMetrics.QuickPercents;
        Preset25Button.Click += (_, _) => _onApplyPercent(percents[0]);
        Preset50Button.Click += (_, _) => _onApplyPercent(percents[1]);
        Preset75Button.Click += (_, _) => _onApplyPercent(percents[2]);
        Preset100Button.Click += (_, _) => _onApplyPercent(percents[3]);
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
        if (e.Key == VirtualKey.Up)
        {
            e.Handled = true;
            _onMoveSelection(-1);
            return;
        }
        if (e.Key == VirtualKey.Down)
        {
            e.Handled = true;
            _onMoveSelection(1);
            return;
        }
        if (e.Key == VirtualKey.Left || e.Key == VirtualKey.Right)
        {
            e.Handled = true;
            var shift = (InputKeyboardSource.GetKeyStateForCurrentThread(VirtualKey.Shift) & CoreVirtualKeyStates.Down) != 0;
            var step = shift ? MonitorBrightnessMetrics.FineStep : MonitorBrightnessMetrics.DefaultStep;
            _onAdjustSelected(e.Key == VirtualKey.Left ? -step : step);
            return;
        }
        if (e.Key == VirtualKey.S)
        {
            e.Handled = true;
            _onToggleSync();
            return;
        }
        if (e.Key == VirtualKey.R)
        {
            e.Handled = true;
            _onResetAll();
        }
    }

    private DisplayRowWidgets BuildDisplayRow(MonitorDisplayInfo display, bool isSelected)
    {
        var stack = new StackPanel
        {
            Orientation = Orientation.Vertical,
            Spacing = FlashTokens.Space.Xs,
        };

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var labelStack = new StackPanel { Orientation = Orientation.Vertical };
        labelStack.Children.Add(new TextBlock
        {
            Text = display.DisplayLabel,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });
        labelStack.Children.Add(new TextBlock
        {
            Text = display.BackendBadge,
            Foreground = display.Backend == MonitorBrightnessBackend.HardwareDdc
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(labelStack, 0);
        header.Children.Add(labelStack);

        var pctText = new TextBlock
        {
            Text = string.Format(CultureInfo.InvariantCulture, "{0}%", display.BrightnessPercent),
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        };
        Grid.SetColumn(pctText, 1);
        header.Children.Add(pctText);
        stack.Children.Add(header);

        var key = display.DisplayKey;
        var slider = new Slider
        {
            Minimum = MonitorBrightnessMetrics.MinBrightnessPercent,
            Maximum = MonitorBrightnessMetrics.MaxBrightnessPercent,
            Value = display.BrightnessPercent,
        };
        slider.ValueChanged += (_, args) =>
        {
            if (!_syncing)
            {
                _onSetDisplayBrightness(key, (int)Math.Round(args.NewValue));
            }
        };
        stack.Children.Add(slider);

        var container = new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgCardBrush"),
            BorderThickness = new Thickness(isSelected ? FlashTokens.Space.Xs : 0),
            BorderBrush = isSelected ? ResolveBrush("FlashAccentTextBrush") : null,
            Child = stack,
        };
        return new DisplayRowWidgets(container, pctText, slider);
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
