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
/// Space Black Matte WinUI 3 floating HUD for paired Bluetooth audio quick-connect and battery status.
/// </summary>
public sealed partial class BluetoothHudWindow : Window
{
    private readonly Action _onRefresh;
    private readonly Action<BluetoothDeviceFilter> _onFilter;
    private readonly Action<string> _onToggleConnection;
    private readonly Action _onHide;
    private bool _allowClose;

    /// <summary>Creates the Bluetooth Audio Quick-Connect and Battery HUD window.</summary>
    public BluetoothHudWindow(
        Action onRefresh,
        Action<BluetoothDeviceFilter> onFilter,
        Action<string> onToggleConnection,
        Action onHide)
    {
        _onRefresh = onRefresh;
        _onFilter = onFilter;
        _onToggleConnection = onToggleConnection;
        _onHide = onHide;

        InitializeComponent();
        ConfigureWindowChrome();
        ApplySpacingTokens();
        WireControls();
    }

    /// <summary>Applies the active Flash appearance theme (Space Black Matte / Light / System).</summary>
    public void ApplyAppearance(string? appearance) =>
        WindowGlue.ApplyAppearance(Root, appearance);

    /// <summary>Renders the current <see cref="BluetoothHudModel"/> snapshot to the HUD.</summary>
    public void Render(BluetoothHudModel model)
    {
        StatusTitleText.Text = model.IsBusy
            ? "Bluetooth Audio - Scanning..."
            : model.FormatSummary();

        RefreshButton.IsEnabled = !model.IsBusy;
        UpdateFilterButtonVisuals(model.Filter);

        var visible = model.VisibleDevices;
        if (!model.IsAvailable)
        {
            BannerText.Text = model.StatusBanner ?? "Bluetooth unavailable";
            BannerText.Visibility = Visibility.Visible;
        }
        else if (visible.Count == 0)
        {
            BannerText.Text = model.IsBusy
                ? "Scanning paired Bluetooth devices..."
                : "No matching paired Bluetooth devices";
            BannerText.Visibility = Visibility.Visible;
        }
        else
        {
            BannerText.Text = string.Empty;
            BannerText.Visibility = Visibility.Collapsed;
        }

        DeviceListPanel.Children.Clear();
        for (var i = 0; i < visible.Count; i++)
        {
            DeviceListPanel.Children.Add(BuildDeviceRow(visible[i], model.IsBusy));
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
        appWindow.Resize(new SizeInt32(BluetoothHudMetrics.WindowWidth, BluetoothHudMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - BluetoothHudMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - BluetoothHudMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        FilterBar.Spacing = FlashTokens.Space.S;
        DeviceListPanel.Spacing = FlashTokens.Space.S;
    }

    private void WireControls()
    {
        RefreshButton.Click += (_, _) => _onRefresh();
        HideButton.Click += (_, _) => _onHide();
        FilterAllButton.Click += (_, _) => _onFilter(BluetoothDeviceFilter.All);
        FilterAudioButton.Click += (_, _) => _onFilter(BluetoothDeviceFilter.Audio);
        FilterConnectedButton.Click += (_, _) => _onFilter(BluetoothDeviceFilter.Connected);
    }

    private void UpdateFilterButtonVisuals(BluetoothDeviceFilter active)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        FilterAllButton.Foreground = active == BluetoothDeviceFilter.All ? accent : secondary;
        FilterAudioButton.Foreground = active == BluetoothDeviceFilter.Audio ? accent : secondary;
        FilterConnectedButton.Foreground = active == BluetoothDeviceFilter.Connected ? accent : secondary;
    }

    private Border BuildDeviceRow(BluetoothDeviceInfo device, bool isBusy)
    {
        var rowGrid = new Grid
        {
            ColumnSpacing = FlashTokens.Space.S,
        };
        rowGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        rowGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        rowGrid.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var infoStack = new StackPanel { Orientation = Orientation.Vertical };
        var titleBlock = new TextBlock
        {
            Text = device.DisplayName,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        };
        var stateLabel = device.IsConnected ? "Connected" : "Paired";
        var subtitleBlock = new TextBlock
        {
            Text = string.Concat(device.KindLabel, " - ", stateLabel),
            Foreground = device.IsConnected
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        };
        infoStack.Children.Add(titleBlock);
        infoStack.Children.Add(subtitleBlock);
        Grid.SetColumn(infoStack, 0);
        rowGrid.Children.Add(infoStack);

        var batteryBlock = new TextBlock
        {
            Text = device.FormatBatteryBadge(),
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = device.IsLowBattery
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        };
        Grid.SetColumn(batteryBlock, 1);
        rowGrid.Children.Add(batteryBlock);

        var actionButton = new Button
        {
            Content = device.IsConnected ? "Disconnect" : "Connect",
            IsEnabled = !isBusy,
            VerticalAlignment = VerticalAlignment.Center,
        };
        var capturedId = device.Id;
        actionButton.Click += (_, _) => _onToggleConnection(capturedId);
        Grid.SetColumn(actionButton, 2);
        rowGrid.Children.Add(actionButton);

        return new Border
        {
            Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
            CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
            Background = ResolveBrush("FlashBgRowHoverBrush"),
            Child = rowGrid,
        };
    }

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
