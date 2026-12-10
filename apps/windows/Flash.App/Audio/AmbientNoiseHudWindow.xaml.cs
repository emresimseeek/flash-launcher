using Flash.App.Settings;
using Flash.Design;
using Flash.Kit.Audio;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Input;
using Windows.Graphics;
using Windows.System;

namespace Flash.App.Audio;

/// <summary>Draggable Space Black Matte mini mixer HUD for Offline Synthesized Ambient Focus Noise.</summary>
internal sealed partial class AmbientNoiseHudWindow : Window
{
    private readonly OverlappedPresenter _presenter;
    private bool _syncing;
    private bool _forceClose;
    private bool _disposed;

    /// <summary>Raised when Play/Pause is clicked or Space is pressed.</summary>
    public event Action? PlayPauseRequested;

    /// <summary>Raised when a studio preset button is clicked.</summary>
    public event Action<AmbientPreset>? PresetRequested;

    /// <summary>Raised when the master volume slider changes.</summary>
    public event Action<int>? MasterVolumeChanged;

    /// <summary>Raised when the Brown layer slider changes.</summary>
    public event Action<int>? BrownVolumeChanged;

    /// <summary>Raised when the Pink layer slider changes.</summary>
    public event Action<int>? PinkVolumeChanged;

    /// <summary>Raised when the Rain layer slider changes.</summary>
    public event Action<int>? RainVolumeChanged;

    /// <summary>Raised when the White layer slider changes.</summary>
    public event Action<int>? WhiteVolumeChanged;

    /// <summary>Raised when the Sleep Timer cycle button is clicked.</summary>
    public event Action? CycleSleepTimerRequested;

    /// <summary>Raised when Hide is clicked or Escape is pressed.</summary>
    public event Action? HideRequested;

    public AmbientNoiseHudWindow(string? appearance)
    {
        InitializeComponent();

        WindowGlue.ApplyAppearance(Root, appearance);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(HeaderBar);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "flash.ico"));

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        AppWindow.SetPresenter(_presenter);

        HeaderBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.Xs);
        HeaderBar.ColumnSpacing = FlashTokens.Space.Xs;
        PresetBar.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        PresetBar.Spacing = FlashTokens.Space.Xs;
        SlidersPanel.Padding = new Thickness(FlashTokens.Space.S, 0, FlashTokens.Space.S, FlashTokens.Space.Xs);
        SlidersPanel.Spacing = FlashTokens.Space.Xs;
        FooterBar.Padding = new Thickness(FlashTokens.Space.S, FlashTokens.Space.Xs, FlashTokens.Space.S, FlashTokens.Space.S);

        var rowGap = FlashTokens.Space.S;
        MasterRow.ColumnSpacing = rowGap;
        BrownRow.ColumnSpacing = rowGap;
        PinkRow.ColumnSpacing = rowGap;
        RainRow.ColumnSpacing = rowGap;
        WhiteRow.ColumnSpacing = rowGap;

        var labelWidth = FlashTokens.Space.Xl * 2;
        MasterLabel.Width = labelWidth;
        BrownLabel.Width = labelWidth;
        PinkLabel.Width = labelWidth;
        RainLabel.Width = labelWidth;
        WhiteLabel.Width = labelWidth;

        var (area, scale) = WindowGlue.CursorMonitor();
        var work = new AmbientNoiseBounds(area.X, area.Y, area.Width, area.Height);
        var bounds = AmbientNoiseModel.TopRightBounds(work, scale);
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));

        PlayPauseButton.Click += (_, _) => PlayPauseRequested?.Invoke();
        HideButton.Click += (_, _) => HideRequested?.Invoke();
        DeepFocusButton.Click += (_, _) => PresetRequested?.Invoke(AmbientPreset.DeepFocus);
        RainyStudyButton.Click += (_, _) => PresetRequested?.Invoke(AmbientPreset.RainyStudy);
        CabinRumbleButton.Click += (_, _) => PresetRequested?.Invoke(AmbientPreset.CabinRumble);
        SleepTimerButton.Click += (_, _) => CycleSleepTimerRequested?.Invoke();

        MasterSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                MasterVolumeChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };
        BrownSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                BrownVolumeChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };
        PinkSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                PinkVolumeChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };
        RainSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                RainVolumeChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };
        WhiteSlider.ValueChanged += (_, e) =>
        {
            if (!_syncing)
            {
                WhiteVolumeChanged?.Invoke((int)Math.Round(e.NewValue));
            }
        };

        Root.KeyDown += OnRootKeyDown;
        AppWindow.Closing += OnAppWindowClosing;
        Closed += OnWindowClosed;
    }

    /// <summary>Synchronizes mixer controls and status readout from <paramref name="model"/>.</summary>
    public void Render(AmbientNoiseModel model)
    {
        if (_disposed)
        {
            return;
        }
        _syncing = true;
        try
        {
            StatusText.Text = model.FormatSummary();
            PlayPauseButton.Content = model.IsPlaying ? "Pause" : "Play";
            MasterSlider.Value = model.MasterVolume;
            BrownSlider.Value = model.BrownVolume;
            PinkSlider.Value = model.PinkVolume;
            RainSlider.Value = model.RainVolume;
            WhiteSlider.Value = model.WhiteVolume;
            SleepTimerButton.Content = $"Sleep: {model.FormatSleepRemaining()}";
        }
        finally
        {
            _syncing = false;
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

    /// <summary>Permanently closes the mixer window during application shutdown.</summary>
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
        else if (e.Key == VirtualKey.Space)
        {
            e.Handled = true;
            PlayPauseRequested?.Invoke();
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
