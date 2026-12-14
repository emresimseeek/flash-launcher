using Flash.App.Settings;
using Flash.Kit.Display;
using Flash.Kit.Support;

namespace Flash.App.Display;

/// <summary>
/// Owns <see cref="AudioMixerModel"/>, <see cref="Win32AudioMixerDriver"/>, and the lazy HUD window.
/// Zero windows, zero timers, zero held COM objects, and zero CPU while hidden.
/// </summary>
internal sealed partial class AudioMixerController : IAudioMixerHost, IDisposable
{
    private readonly AudioMixerModel _model = new();
    private readonly Win32AudioMixerDriver _driver = new();
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private AudioMixerHudWindow? _window;
    private bool _disposed;

    public AudioMixerController(
        Func<string?> appearance,
        Action<string?> setStatus)
    {
        _appearance = appearance;
        _setStatus = setStatus;
    }

    /// <summary>Toggles Audio Mixer HUD visibility.</summary>
    public void ToggleHud()
    {
        if (_disposed)
        {
            return;
        }
        if (_model.IsVisible)
        {
            HideHud();
        }
        else
        {
            ShowHud();
        }
    }

    /// <summary>Opens the Audio Mixer HUD directly on the Devices tab.</summary>
    public void OpenDevicesTab()
    {
        if (_disposed)
        {
            return;
        }
        _model.SetTab(AudioMixerTab.Devices, this);
        if (!_model.IsVisible)
        {
            ShowHud();
        }
        else
        {
            RefreshNow();
        }
    }

    /// <summary>Refreshes active audio sessions and endpoints immediately.</summary>
    public void RefreshNow()
    {
        if (_disposed)
        {
            return;
        }
        _model.Refresh(_driver, this);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    /// <summary>Applies updated Flash appearance theme when the HUD window exists.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <inheritdoc />
    public void RenderHud()
    {
        if (!_disposed)
        {
            _window?.Render(_model);
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _model.Shutdown();
        var window = _window;
        _window = null;
        window?.ForceClose();
    }

    private void ShowHud()
    {
        var window = EnsureWindow();
        _model.Open(_driver, this);
        window.AppWindow.Show(activateWindow: false);
        _ = WindowGlue.Activate(window);
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private void HideHud()
    {
        _model.Hide(this);
        _window?.AppWindow.Hide();
        _setStatus(_model.FormatSummary());
        AppLog.Info(_model.FormatLogLine());
    }

    private AudioMixerHudWindow EnsureWindow()
    {
        if (_window is not null)
        {
            return _window;
        }
        _window = new AudioMixerHudWindow(
            onSelectTab: tab =>
            {
                _model.SetTab(tab, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onToggleTab: () =>
            {
                _model.ToggleTab(this);
                AppLog.Info(_model.FormatLogLine());
            },
            onMoveSelection: delta => _model.MoveSelection(delta, this),
            onAdjustSelectedVolume: delta =>
            {
                _ = _model.AdjustSelectedVolume(delta, _driver, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onToggleSelectedMute: () =>
            {
                _ = _model.ToggleSelectedMute(_driver, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onSetAppVolume: (id, pct) => _ = _model.SetAppVolume(id, pct, _driver, this),
            onSetAppMute: (id, muted) =>
            {
                _ = _model.SetAppMute(id, muted, _driver, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onSetDeviceVolume: (id, pct) => _ = _model.SetDeviceVolume(id, pct, _driver, this),
            onSetDeviceMute: (id, muted) =>
            {
                _ = _model.SetDeviceMute(id, muted, _driver, this);
                AppLog.Info(_model.FormatLogLine());
            },
            onRefresh: RefreshNow,
            onHide: HideHud);
        _window.WireQuickBar(
            onSetDefaultDevice: id =>
            {
                if (!_model.SetDefaultDevice(id, _driver, this))
                {
                    _setStatus("Audio Mixer: could not switch the device");
                    RenderHud();
                }
                AppLog.Info(_model.FormatLogLine());
            },
            onSetMasterVolume: pct => _ = _model.SetMasterVolume(pct, _driver, this),
            onToggleMasterMute: () =>
            {
                _ = _model.ToggleMasterMute(_driver, this);
                AppLog.Info(_model.FormatLogLine());
            });
        _window.ApplyAppearance(_appearance());
        return _window;
    }
}
