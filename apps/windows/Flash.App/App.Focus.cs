using System.Diagnostics;
using System.Runtime.InteropServices;
using Flash.App.Audio;
using Flash.App.Display;
using Flash.App.FocusDim;
using Flash.Kit.Actions;
using Flash.Kit.Focus;
using Flash.Kit.Settings;
using Flash.Kit.Shell;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Flash Focus: the enforcement controller, its foreground watch (shared with Auto-Quit, since the hook has one
/// callback), the tray countdown and the Focus commands. Nothing watches or ticks while no session exists.
/// </summary>
public partial class App
{
    private const string FocusPageId = "focus";

    private FocusController? _focus;
    private bool _focusTrayCountdown = true;

    private void StartFocus()
    {
        if (_core is null || _timers is null || _runningApps is null)
        {
            return;
        }
        _focus = new FocusController(
            new CoreFocus(new CoreClient(_core)),
            _runningApps,
            new ShellRelauncher(),
            new PairedTools(this),
            _timers,
            line => ((IActionHost)this).SetActionStatus(line),
            launchPathOf: _runningApps.ExePathOf,
            restoreEnabled: () => ReadBool("focus.restore_terminated_apps", true),
            ownAppId: _runningApps.AppIdOf((uint)Environment.ProcessId));
        _focus.Changed += OnFocusStateChanged;
        _focusTrayCountdown = ReadBool("focus.show_menubar_countdown", true);
        _focus.Refresh();
    }

    /// <summary>A FocusChanged event from the core (a command from search, another window, expiry).</summary>
    private void OnFocusChangedEvent()
    {
        _focus?.Refresh();
        _settings?.OnSettingsChanged(FocusPageId);
    }

    /// <summary>A <c>[focus]</c> settings change.</summary>
    private void OnFocusSettingsChanged()
    {
        _focusTrayCountdown = ReadBool("focus.show_menubar_countdown", true);
        UpdateFocusTip();
    }

    private void OnFocusStateChanged()
    {
        RefreshForegroundWatch();
        UpdateFocusTip();
    }

    private void UpdateFocusTip()
    {
        if (_trayIcon is not null && _focus is not null && _trayIcon.SetTip(_focus.TrayTooltip(_focusTrayCountdown)) != 0)
        {
            AppLog.Warn("tray tooltip not updated");
        }
    }

    /// <summary>The tray's Focus section, or null.</summary>
    private FocusTrayStatus? FocusTraySection() => _focus?.TrayStatus(_focusTrayCountdown);

    /// <summary>Runs a tray command if it is Focus's.</summary>
    private void RunFocusTrayCommand(TrayCommand command) => _ = _focus?.RunTray(command);

    // The foreground hook holds one callback: Auto-Quit and Focus share it, and it stops only when neither wants it.
    private void RefreshForegroundWatch()
    {
        if (_runningApps is null)
        {
            return;
        }
        var autoQuit = _idleApps?.Settings.IsEnabled == true;
        var focus = _focus?.NeedsForegroundWatch == true;
        if (!autoQuit && !focus)
        {
            _runningApps.StopWatching();
            return;
        }
        if (!_runningApps.WatchForeground(id =>
        {
            _idleApps?.Activated(id);
            _focus?.Foreground(id);
        }))
        {
            AppLog.Warn("foreground watch not started");
        }
    }

    private void RunFocusCommand(string name)
    {
        if (_focus is null)
        {
            ((IActionHost)this).SetActionStatus("Focus needs the core, which did not start");
            return;
        }
        switch (name)
        {
            case "focus_start":
                _ = _focus.Start();
                break;
            case "focus_toggle":
                _focus.Toggle();
                break;
            case "focus_pause":
                _focus.PauseOrResume();
                break;
            case "focus_complete":
                _focus.Complete();
                break;
            default:
                // Edit and Categories open the Focus page, where the session and the categories are edited.
                OpenSettingsWindow(new SettingsTarget(FocusPageId, "", SettingsFocus.Plugin));
                break;
        }
    }

    private void DisposeFocus()
    {
        if (_focus is null)
        {
            return;
        }
        _focus.Changed -= OnFocusStateChanged;
        _focus.Stop();
        _focus = null;
    }

    /// <summary>Opens an app again through the shell, as Explorer would (no window of Flash's comes to the front).</summary>
    private sealed class ShellRelauncher : IFocusRelauncher
    {
        public bool Launch(string target)
        {
            try
            {
                using var process = Process.Start(new ProcessStartInfo(target) { UseShellExecute = true });
                return true;
            }
            catch (Exception e) when (e is System.ComponentModel.Win32Exception or InvalidOperationException or FileNotFoundException or COMException)
            {
                // The target is a user's app path: only the kind is logged.
                AppLog.Warn($"focus relaunch failed type={e.GetType().Name}");
                return false;
            }
        }
    }

    /// <summary>The tools a session pairs with, over the app's own controllers (created on first use).</summary>
    private sealed class PairedTools(App app) : IFocusPairedTools
    {
        public bool DimmerOn => app._focusDim?.IsEnabled == true;

        public void SetDimmer(bool on)
        {
            app._focusDim ??= new Win32FocusDimOverlay();
            if (app._focusDim.IsEnabled != on)
            {
                _ = app._focusDim.Toggle();
            }
        }

        public bool AmbientPlaying => app._ambientNoise?.IsPlaying == true;

        public void SetAmbient(bool on)
        {
            app._ambientNoise ??= new AmbientNoiseController(app.Appearance, line => ((IActionHost)app).SetActionStatus(line));
            if (app._ambientNoise.IsPlaying != on)
            {
                app._ambientNoise.TogglePlayback();
            }
        }

        public bool TimerRunning => app._floatingTimer?.IsRunning == true;

        public void StartTimer(int seconds, string label)
        {
            app._floatingTimer ??= new FloatingTimerController(app.Appearance, line => ((IActionHost)app).SetActionStatus(line));
            app._floatingTimer.StartPreset(seconds, label);
            app._floatingTimer.ShowHud();
        }

        public void StopTimer() => app._floatingTimer?.Stop();
    }
}
