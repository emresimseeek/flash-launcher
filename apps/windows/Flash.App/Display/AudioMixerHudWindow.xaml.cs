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
/// Space Black Matte WinUI 3 floating HUD for the Per-App and Per-Device Audio Mixer.
/// </summary>
public sealed partial class AudioMixerHudWindow : Window
{
    private readonly Action<AudioMixerTab> _onSelectTab;
    private readonly Action _onToggleTab;
    private readonly Action<int> _onMoveSelection;
    private readonly Action<int> _onAdjustSelectedVolume;
    private readonly Action _onToggleSelectedMute;
    private readonly Action<string, int> _onSetAppVolume;
    private readonly Action<string, bool> _onSetAppMute;
    private readonly Action<string, int> _onSetDeviceVolume;
    private readonly Action<string, bool> _onSetDeviceMute;
    private readonly Action _onRefresh;
    private readonly Action _onHide;
    private readonly Dictionary<string, MixerRowWidgets> _rowWidgets = new(StringComparer.Ordinal);
    private readonly List<string> _renderedIds = [];
    private AudioMixerTab _renderedTab = AudioMixerTab.Apps;
    private bool _syncing;
    private bool _allowClose;

    private sealed class MixerRowWidgets(
        Border container,
        TextBlock pctText,
        Slider slider,
        Button muteButton,
        bool isMuted)
    {
        public Border Container { get; } = container;
        public TextBlock PctText { get; } = pctText;
        public Slider Slider { get; } = slider;
        public Button MuteButton { get; } = muteButton;
        public bool IsMuted { get; set; } = isMuted;
    }

    /// <summary>Creates the Audio Mixer HUD window.</summary>
    public AudioMixerHudWindow(
        Action<AudioMixerTab> onSelectTab,
        Action onToggleTab,
        Action<int> onMoveSelection,
        Action<int> onAdjustSelectedVolume,
        Action onToggleSelectedMute,
        Action<string, int> onSetAppVolume,
        Action<string, bool> onSetAppMute,
        Action<string, int> onSetDeviceVolume,
        Action<string, bool> onSetDeviceMute,
        Action onRefresh,
        Action onHide)
    {
        _onSelectTab = onSelectTab;
        _onToggleTab = onToggleTab;
        _onMoveSelection = onMoveSelection;
        _onAdjustSelectedVolume = onAdjustSelectedVolume;
        _onToggleSelectedMute = onToggleSelectedMute;
        _onSetAppVolume = onSetAppVolume;
        _onSetAppMute = onSetAppMute;
        _onSetDeviceVolume = onSetDeviceVolume;
        _onSetDeviceMute = onSetDeviceMute;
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

    /// <summary>Renders the current <see cref="AudioMixerModel"/> snapshot to the HUD.</summary>
    public void Render(AudioMixerModel model)
    {
        _syncing = true;
        try
        {
            HeaderStatusText.Text = model.FormatSummary();
            UpdateTabVisuals(model.ActiveTab);
            RenderQuickBar(model);

            if (!model.IsAvailable)
            {
                ClearRows();
                BannerText.Text = "Windows Core Audio unavailable";
                BannerText.Visibility = Visibility.Visible;
                return;
            }

            if (model.ActiveTab == AudioMixerTab.Apps)
            {
                if (model.Apps.Count == 0)
                {
                    ClearRows();
                    BannerText.Text = "No active application audio sessions";
                    BannerText.Visibility = Visibility.Visible;
                }
                else
                {
                    BannerText.Visibility = Visibility.Collapsed;
                    RenderAppRows(model);
                }
            }
            else
            {
                if (model.Devices.Count == 0)
                {
                    ClearRows();
                    BannerText.Text = "No active audio endpoints found";
                    BannerText.Visibility = Visibility.Visible;
                }
                else
                {
                    BannerText.Visibility = Visibility.Collapsed;
                    RenderDeviceRows(model);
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
        appWindow.Resize(new SizeInt32(AudioMixerMetrics.WindowWidth, AudioMixerMetrics.WindowHeight));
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
        var x = work.X + Math.Max(0, work.Width - AudioMixerMetrics.WindowWidth - margin);
        var y = work.Y + Math.Max(0, work.Height - AudioMixerMetrics.WindowHeight - margin);
        appWindow.Move(new PointInt32(x, y));
    }

    private void ApplySpacingTokens()
    {
        Root.Padding = new Thickness(FlashTokens.Space.L);
        Root.RowSpacing = FlashTokens.Space.M;
        HeaderBar.ColumnSpacing = FlashTokens.Space.S;
        TabBar.Spacing = FlashTokens.Space.S;
        RowsPanel.Spacing = FlashTokens.Space.S;
    }

    private void WireControls()
    {
        RefreshButton.Click += (_, _) => _onRefresh();
        HideButton.Click += (_, _) => _onHide();
        AppsTabButton.Click += (_, _) => _onSelectTab(AudioMixerTab.Apps);
        DevicesTabButton.Click += (_, _) => _onSelectTab(AudioMixerTab.Devices);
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
        if (e.Key == VirtualKey.Tab)
        {
            e.Handled = true;
            _onToggleTab();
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
            var step = shift ? AudioMixerMetrics.FineVolumeStep : AudioMixerMetrics.DefaultVolumeStep;
            _onAdjustSelectedVolume(e.Key == VirtualKey.Left ? -step : step);
            return;
        }
        if (e.Key == VirtualKey.M)
        {
            e.Handled = true;
            _onToggleSelectedMute();
        }
    }

    private void UpdateTabVisuals(AudioMixerTab active)
    {
        var accent = ResolveBrush("FlashAccentTextBrush");
        var secondary = ResolveBrush("FlashTextSecondaryBrush");

        AppsTabButton.Foreground = active == AudioMixerTab.Apps ? accent : secondary;
        DevicesTabButton.Foreground = active == AudioMixerTab.Devices ? accent : secondary;
    }

    private void ClearRows()
    {
        RowsPanel.Children.Clear();
        _rowWidgets.Clear();
        _renderedIds.Clear();
    }

    private void RenderAppRows(AudioMixerModel model)
    {
        var sameRows = _renderedTab == AudioMixerTab.Apps && _renderedIds.Count == model.Apps.Count;
        if (sameRows)
        {
            for (var i = 0; i < model.Apps.Count; i++)
            {
                if (!string.Equals(_renderedIds[i], model.Apps[i].SessionId, StringComparison.Ordinal))
                {
                    sameRows = false;
                    break;
                }
            }
        }

        if (sameRows)
        {
            for (var i = 0; i < model.Apps.Count; i++)
            {
                var app = model.Apps[i];
                if (_rowWidgets.TryGetValue(app.SessionId, out var w))
                {
                    UpdateRowWidgets(w, app.VolumePercent, app.IsMuted, i == model.SelectedIndex);
                }
            }
            return;
        }

        ClearRows();
        _renderedTab = AudioMixerTab.Apps;
        for (var i = 0; i < model.Apps.Count; i++)
        {
            var app = model.Apps[i];
            var w = BuildAppRow(app, i == model.SelectedIndex);
            _rowWidgets[app.SessionId] = w;
            _renderedIds.Add(app.SessionId);
            RowsPanel.Children.Add(w.Container);
        }
    }

    private void RenderDeviceRows(AudioMixerModel model)
    {
        var sameRows = _renderedTab == AudioMixerTab.Devices && _renderedIds.Count == model.Devices.Count;
        if (sameRows)
        {
            for (var i = 0; i < model.Devices.Count; i++)
            {
                if (!string.Equals(_renderedIds[i], model.Devices[i].DeviceId, StringComparison.Ordinal))
                {
                    sameRows = false;
                    break;
                }
            }
        }

        if (sameRows)
        {
            for (var i = 0; i < model.Devices.Count; i++)
            {
                var dev = model.Devices[i];
                if (_rowWidgets.TryGetValue(dev.DeviceId, out var w))
                {
                    UpdateRowWidgets(w, dev.VolumePercent, dev.IsMuted, i == model.SelectedIndex);
                }
            }
            return;
        }

        ClearRows();
        _renderedTab = AudioMixerTab.Devices;
        for (var i = 0; i < model.Devices.Count; i++)
        {
            var dev = model.Devices[i];
            var w = BuildDeviceRow(dev, i == model.SelectedIndex);
            _rowWidgets[dev.DeviceId] = w;
            _renderedIds.Add(dev.DeviceId);
            RowsPanel.Children.Add(w.Container);
        }
    }

    private void UpdateRowWidgets(MixerRowWidgets w, int volumePercent, bool isMuted, bool isSelected)
    {
        w.IsMuted = isMuted;
        w.PctText.Text = isMuted ? "Muted" : string.Format(CultureInfo.InvariantCulture, "{0}%", volumePercent);
        w.PctText.Foreground = isMuted ? ResolveBrush("FlashAccentTextBrush") : ResolveBrush("FlashTextSecondaryBrush");
        if (Math.Abs(w.Slider.Value - volumePercent) >= 0.5)
        {
            w.Slider.Value = volumePercent;
        }
        w.MuteButton.Content = isMuted ? "Unmute" : "Mute";
        w.Container.BorderThickness = new Thickness(isSelected ? FlashTokens.Space.Xs : 0);
        w.Container.BorderBrush = isSelected ? ResolveBrush("FlashAccentTextBrush") : null;
    }

    private MixerRowWidgets BuildAppRow(AudioAppSessionInfo app, bool isSelected)
    {
        var stack = new StackPanel
        {
            Orientation = Orientation.Vertical,
            Spacing = FlashTokens.Space.Xs,
        };

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        header.Children.Add(Badge(app));

        var label = app.Pid > 0
            ? string.Format(CultureInfo.InvariantCulture, "{0} (PID {1})", app.DisplayName, app.Pid)
            : app.DisplayName;
        var titleBlock = new TextBlock
        {
            Text = label,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        };
        Grid.SetColumn(titleBlock, 1);
        header.Children.Add(titleBlock);

        var pctBlock = new TextBlock
        {
            Text = app.IsMuted ? "Muted" : string.Format(CultureInfo.InvariantCulture, "{0}%", app.VolumePercent),
            Foreground = app.IsMuted ? ResolveBrush("FlashAccentTextBrush") : ResolveBrush("FlashTextSecondaryBrush"),
        };
        Grid.SetColumn(pctBlock, 2);
        header.Children.Add(pctBlock);
        stack.Children.Add(header);

        var controls = new Grid { ColumnSpacing = FlashTokens.Space.S };
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var sessionId = app.SessionId;
        var slider = new Slider
        {
            Minimum = 0,
            Maximum = 100,
            Value = app.VolumePercent,
            VerticalAlignment = VerticalAlignment.Center,
        };
        slider.ValueChanged += (_, args) =>
        {
            if (!_syncing)
            {
                _onSetAppVolume(sessionId, (int)Math.Round(args.NewValue));
            }
        };
        Grid.SetColumn(slider, 0);
        controls.Children.Add(slider);

        var muteBtn = new Button
        {
            Content = app.IsMuted ? "Unmute" : "Mute",
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(muteBtn, 1);
        controls.Children.Add(muteBtn);
        stack.Children.Add(controls);

        var presets = new StackPanel
        {
            Orientation = Orientation.Horizontal,
            Spacing = FlashTokens.Space.Xs,
        };
        for (var i = 0; i < AudioMixerMetrics.QuickPresets.Length; i++)
        {
            var pct = AudioMixerMetrics.QuickPresets[i];
            var btn = new Button
            {
                Content = pct == 0 ? "0%" : string.Format(CultureInfo.InvariantCulture, "{0}%", pct),
            };
            btn.Click += (_, _) => _onSetAppVolume(sessionId, pct);
            presets.Children.Add(btn);
        }
        stack.Children.Add(presets);

        var container = WrapRowCard(stack, isSelected);
        var widgets = new MixerRowWidgets(container, pctBlock, slider, muteBtn, app.IsMuted);
        muteBtn.Click += (_, _) => _onSetAppMute(sessionId, !widgets.IsMuted);
        return widgets;
    }

    private MixerRowWidgets BuildDeviceRow(AudioDeviceEndpointInfo device, bool isSelected)
    {
        var stack = new StackPanel
        {
            Orientation = Orientation.Vertical,
            Spacing = FlashTokens.Space.Xs,
        };

        var header = new Grid { ColumnSpacing = FlashTokens.Space.S };
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        header.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var nameStack = new StackPanel { Orientation = Orientation.Vertical };
        nameStack.Children.Add(new TextBlock
        {
            Text = device.DisplayName,
            TextTrimming = TextTrimming.CharacterEllipsis,
            Foreground = ResolveBrush("FlashTextPrimaryBrush"),
        });
        nameStack.Children.Add(new TextBlock
        {
            Text = device.FlowBadge,
            Foreground = device.IsDefault
                ? ResolveBrush("FlashAccentTextBrush")
                : ResolveBrush("FlashTextSecondaryBrush"),
        });
        Grid.SetColumn(nameStack, 0);
        header.Children.Add(nameStack);

        var pctBlock = new TextBlock
        {
            Text = device.IsMuted ? "Muted" : string.Format(CultureInfo.InvariantCulture, "{0}%", device.VolumePercent),
            VerticalAlignment = VerticalAlignment.Center,
            Foreground = device.IsMuted ? ResolveBrush("FlashAccentTextBrush") : ResolveBrush("FlashTextSecondaryBrush"),
        };
        Grid.SetColumn(pctBlock, 1);
        header.Children.Add(pctBlock);
        stack.Children.Add(header);

        var controls = new Grid { ColumnSpacing = FlashTokens.Space.S };
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(1, GridUnitType.Star) });
        controls.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });

        var deviceId = device.DeviceId;
        var slider = new Slider
        {
            Minimum = 0,
            Maximum = 100,
            Value = device.VolumePercent,
            VerticalAlignment = VerticalAlignment.Center,
        };
        slider.ValueChanged += (_, args) =>
        {
            if (!_syncing)
            {
                _onSetDeviceVolume(deviceId, (int)Math.Round(args.NewValue));
            }
        };
        Grid.SetColumn(slider, 0);
        controls.Children.Add(slider);

        var muteBtn = new Button
        {
            Content = device.IsMuted ? "Unmute" : "Mute",
            VerticalAlignment = VerticalAlignment.Center,
        };
        Grid.SetColumn(muteBtn, 1);
        controls.Children.Add(muteBtn);
        stack.Children.Add(controls);

        var container = WrapRowCard(stack, isSelected);
        var widgets = new MixerRowWidgets(container, pctBlock, slider, muteBtn, device.IsMuted);
        muteBtn.Click += (_, _) => _onSetDeviceMute(deviceId, !widgets.IsMuted);
        return widgets;
    }

    private Border WrapRowCard(UIElement child, bool isSelected) => new()
    {
        Padding = new Thickness(FlashTokens.Space.M, FlashTokens.Space.S, FlashTokens.Space.M, FlashTokens.Space.S),
        CornerRadius = new CornerRadius(FlashTokens.Radius.Row),
        Background = ResolveBrush("FlashBgCardBrush"),
        BorderThickness = new Thickness(isSelected ? FlashTokens.Space.Xs : 0),
        BorderBrush = isSelected ? ResolveBrush("FlashAccentTextBrush") : null,
        Child = child,
    };

    private Brush? ResolveBrush(string key) =>
        Application.Current.Resources.TryGetValue(key, out var val) && val is Brush brush
            ? brush
            : null;
}
