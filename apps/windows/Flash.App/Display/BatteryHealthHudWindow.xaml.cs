using System.Globalization;
using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Display;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Flash.App.Display;

/// <summary>
/// Space Black Matte WinUI 3 floating HUD for Battery Health, Capacity, and Charge-Target Alerts.
/// </summary>
public sealed partial class BatteryHealthHudWindow : Window
{
    private readonly Action _onRefresh;
    private readonly Action<BatteryChargeTarget> _onTargetChanged;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the Battery Health HUD window.</summary>
    public BatteryHealthHudWindow(
        Action onRefresh,
        Action<BatteryChargeTarget> onTargetChanged,
        Action onHide)
    {
        _onRefresh = onRefresh;
        _onTargetChanged = onTargetChanged;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme.</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="BatteryHealthModel"/> snapshot to the HUD.</summary>
    public void Render(BatteryHealthModel model)
    {
        var r = model.Reading;
        HeaderStatusText.Text = model.FormatSummary();

        if (!r.HasBattery)
        {
            ChargePercentText.Text = "AC Power";
            ChargeBar.Value = 100;
            HealthValueText.Text = r.ConditionLabel;
            CapacityValueText.Text = "--";
            PowerValueText.Text = "--";
            TimeValueText.Text = "--";
        }
        else
        {
            ChargePercentText.Text = string.Format(CultureInfo.InvariantCulture, "{0}%", r.CurrentPercent);
            ChargeBar.Value = r.CurrentPercent;

            HealthValueText.Text = r.MaxCapacityPercent is { } maxPct
                ? string.Format(CultureInfo.InvariantCulture, "{0}% ({1})", maxPct, r.ConditionLabel)
                : r.ConditionLabel;

            CapacityValueText.Text = (r.FullChargeCapacityMwh is { } full && r.DesignCapacityMwh is { } design)
                ? string.Format(CultureInfo.InvariantCulture, "{0} / {1} mWh", full, design)
                : "--";

            PowerValueText.Text = r.Watts is { } w
                ? string.Format(CultureInfo.InvariantCulture, "{0:+0.0;-0.0;0.0} W", w)
                : "--";

            TimeValueText.Text = r.MinutesRemaining is { } mins
                ? FormatMinutes(mins)
                : "--";
        }

        AlertBanner.Visibility = model.TargetReachedAlertActive
            ? Visibility.Visible
            : Visibility.Collapsed;

        UpdateTargetVisuals(model.Config.ChargeTarget);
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
        appWindow.Resize(new SizeInt32(BatteryHealthMetrics.WindowWidth, BatteryHealthMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - BatteryHealthMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - BatteryHealthMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        ChargePanel.Spacing = FlashTokens.Space.Xs;
        MetricsGrid.ColumnSpacing = FlashTokens.Space.S;
        MetricsGrid.RowSpacing = FlashTokens.Space.S;
        TargetSection.Spacing = FlashTokens.Space.Xs;
        TargetBar.Spacing = FlashTokens.Space.Xs;

        var cardPad = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S);
        var cardRadius = new CornerRadius(FlashTokens.Radius.Row);
        AlertBanner.Padding = cardPad;
        AlertBanner.CornerRadius = cardRadius;
        HealthCard.Padding = cardPad;
        HealthCard.CornerRadius = cardRadius;
        CapacityCard.Padding = cardPad;
        CapacityCard.CornerRadius = cardRadius;
        PowerCard.Padding = cardPad;
        PowerCard.CornerRadius = cardRadius;
        TimeCard.Padding = cardPad;
        TimeCard.CornerRadius = cardRadius;
    }

    private void WireControls()
    {
        RefreshButton.Click += (_, _) => _onRefresh();
        HideButton.Click += (_, _) => _onHide();
        TargetOffButton.Click += (_, _) => _onTargetChanged(BatteryChargeTarget.Off);
        Target75Button.Click += (_, _) => _onTargetChanged(BatteryChargeTarget.Pct75);
        Target80Button.Click += (_, _) => _onTargetChanged(BatteryChargeTarget.Pct80);
        Target85Button.Click += (_, _) => _onTargetChanged(BatteryChargeTarget.Pct85);
        Target90Button.Click += (_, _) => _onTargetChanged(BatteryChargeTarget.Pct90);
    }

    private void UpdateTargetVisuals(BatteryChargeTarget active)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        TargetOffButton.Foreground = active == BatteryChargeTarget.Off ? accent : secondary;
        Target75Button.Foreground = active == BatteryChargeTarget.Pct75 ? accent : secondary;
        Target80Button.Foreground = active == BatteryChargeTarget.Pct80 ? accent : secondary;
        Target85Button.Foreground = active == BatteryChargeTarget.Pct85 ? accent : secondary;
        Target90Button.Foreground = active == BatteryChargeTarget.Pct90 ? accent : secondary;
    }

    private static string FormatMinutes(int totalMinutes)
    {
        var hours = totalMinutes / 60;
        var mins = totalMinutes % 60;
        return hours > 0
            ? string.Format(CultureInfo.InvariantCulture, "{0}h {1}m", hours, mins)
            : string.Format(CultureInfo.InvariantCulture, "{0}m", mins);
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
