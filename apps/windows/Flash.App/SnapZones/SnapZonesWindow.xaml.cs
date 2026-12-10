using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.SnapZones;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.SnapZones;

/// <summary>Always-on-top Space Black Matte Custom Snap Zones preview overlay.</summary>
internal sealed partial class SnapZonesWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private readonly SnapZoneRect _workArea;
    private readonly double _scale;
    private bool _disposed;

    /// <summary>Raised when the user picks a snap zone by click or 1..9 key.</summary>
    public event Action<string>? ZoneSelected;

    /// <summary>Raised once when the overlay window closes.</summary>
    public event Action? Gone;

    public SnapZonesWindow(SnapZonesModel model, string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        _presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        AppWindow.SetPresenter(_presenter);

        HeaderPill.Margin = new Thickness(FlashTokens.Space.S);
        HeaderPill.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);

        var (area, scale) = WindowGlue.CursorMonitor();
        _scale = scale > 0 ? scale : 1.0;
        _workArea = new SnapZoneRect(area.X, area.Y, area.Width, area.Height);
        AppWindow.MoveAndResize(new RectInt32(area.X, area.Y, area.Width, area.Height));

        RenderZones(model);

        Root.KeyDown += (_, e) => OnRootKeyDown(model, e);
        Closed += OnWindowClosed;
    }

    /// <summary>Work area captured when this overlay opened.</summary>
    public SnapZoneRect WorkArea => _workArea;

    /// <summary>Applies updated appearance theme.</summary>
    public void ApplyAppearance(string? appearance)
    {
        if (!_disposed)
        {
            WindowGlue.ApplyAppearance(Root, appearance);
        }
    }

    private void RenderZones(SnapZonesModel model)
    {
        ZonesCanvas.Children.Clear();
        var zones = model.Zones;
        var count = Math.Min(zones.Count, SnapZonesMetrics.MaxQuickSlotCount);
        var localArea = new SnapZoneRect(
            0,
            0,
            (int)Math.Round(_workArea.Width / _scale),
            (int)Math.Round(_workArea.Height / _scale));

        for (var i = 0; i < count; i++)
        {
            var zone = zones[i];
            var slot = i + 1;
            var rect = zone.ProjectRect(localArea, SnapZonesMetrics.DefaultGapPx);

            var button = new Button
            {
                Content = SnapZonesModel.FormatSlotLabel(slot, zone),
                Width = rect.Width,
                Height = rect.Height,
                HorizontalAlignment = HorizontalAlignment.Stretch,
                VerticalAlignment = VerticalAlignment.Stretch,
            };
            var zoneId = zone.Id;
            button.Click += (_, _) =>
            {
                ZoneSelected?.Invoke(zoneId);
                Close();
            };
            Canvas.SetLeft(button, rect.X);
            Canvas.SetTop(button, rect.Y);
            ZonesCanvas.Children.Add(button);
        }
    }

    private void OnRootKeyDown(SnapZonesModel model, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Escape)
        {
            e.Handled = true;
            Close();
            return;
        }

        var slot = e.Key switch
        {
            VirtualKey.Number1 or VirtualKey.NumberPad1 => 1,
            VirtualKey.Number2 or VirtualKey.NumberPad2 => 2,
            VirtualKey.Number3 or VirtualKey.NumberPad3 => 3,
            VirtualKey.Number4 or VirtualKey.NumberPad4 => 4,
            VirtualKey.Number5 or VirtualKey.NumberPad5 => 5,
            VirtualKey.Number6 or VirtualKey.NumberPad6 => 6,
            VirtualKey.Number7 or VirtualKey.NumberPad7 => 7,
            VirtualKey.Number8 or VirtualKey.NumberPad8 => 8,
            VirtualKey.Number9 or VirtualKey.NumberPad9 => 9,
            _ => 0,
        };
        if (slot > 0 && model.ZoneForSlot(slot) is { } zone)
        {
            e.Handled = true;
            ZoneSelected?.Invoke(zone.Id);
            Close();
        }
    }

    private void OnWindowClosed(object sender, WindowEventArgs args)
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        ZonesCanvas.Children.Clear();
        Gone?.Invoke();
    }
}
