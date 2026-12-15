using System.Diagnostics;
using System.Runtime.InteropServices;
using Flash.App.PinOverlay;
using Flash.App.QuickCapture;
using Flash.Kit.Actions;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>Quick Capture: freeze the monitor under the pointer, select, annotate, then copy, save, pin or read the text.</summary>
public partial class App
{
    private QuickCaptureSession? _quickCapture;
    private QuickCaptureDriver? _quickCaptureDriver;
    private QuickCaptureStatusModel? _quickCaptureStatus;
    private QuickCaptureStatusWindow? _quickCaptureStatusWindow;
    // When a command hotkey last fired and when a Flash surface (the launcher, the tray menu) last left the
    // screen (Stopwatch timestamps): the capture's timing line starts at the key, and only a surface that just
    // left needs the composed frame waited out.
    private long _commandHotkeyAt;
    private long _surfaceLeftAt;
    private static readonly TimeSpan _recentHide = TimeSpan.FromMilliseconds(300);
    private static readonly TimeSpan _recentHotkey = TimeSpan.FromMilliseconds(500);

    // An async void edge: an exception out of it would end the app. A failed OS call is expected and only
    // logged; anything else also closes the capture, so no full-screen topmost window is left behind.
    private void StartQuickCapture(bool isInstantCopy) =>
        StartCapture(isInstantCopy ? QuickCaptureMode.InstantCopy : QuickCaptureMode.Editor);

    // Screen OCR: the same frozen-screen overlay, where releasing the selection copies its text.
    private void StartScreenOcr() => StartCapture(QuickCaptureMode.InstantText);

    private async void StartCapture(QuickCaptureMode mode)
    {
        try
        {
            var session = _quickCapture ??= BuildQuickCapture();
            if (_quickCaptureDriver is { } driver && !session.IsActive)
            {
                driver.TriggeredAt = _commandHotkeyAt != 0 && Stopwatch.GetElapsedTime(_commandHotkeyAt) < _recentHotkey
                    ? _commandHotkeyAt
                    : Stopwatch.GetTimestamp();
            }
            // The last capture's pill would otherwise be in the next frozen frame.
            _quickCaptureStatus?.Dismiss();
            await session.StartAsync(mode);
        }
        catch (COMException e)
        {
            AppLog.Warn($"quick_capture action=start_failed hr=0x{e.HResult:X8}");
            StopQuickCapture();
        }
        catch (Exception e)
        {
            AppLog.Error($"quick_capture action=start_crashed kind={e.GetType().Name} hr=0x{e.HResult:X8}");
            StopQuickCapture();
        }
    }

    // Built on first use: no window, timer or frame exists until a capture starts.
    private QuickCaptureSession BuildQuickCapture()
    {
        var driver = new QuickCaptureDriver(new QuickCaptureServices(
            HideLauncherForCapture,
            (formats, done) => OnClipboard((p, back) => p.Copy(formats, back), done),
            () => _clipFormats?.Png ?? 0,
            PinQuickCapture,
            Path.Combine(_paths.Cache, "quick-capture"),
            ShowQuickCaptureStatus));
        var session = new QuickCaptureSession(driver) { TextEngine = new WinRtScreenTextEngine() };
        driver.Bind(session);
        _quickCaptureDriver = driver;
        return session;
    }

    private bool HideLauncherForCapture()
    {
        var wasShown = _controller?.IsVisible == true
            || (_surfaceLeftAt != 0 && Stopwatch.GetElapsedTime(_surfaceLeftAt) < _recentHide);
        ((IActionHost)this).HideForAction();
        return wasShown;
    }

    private void StopQuickCapture()
    {
        if (_quickCapture is { IsActive: true } session)
        {
            session.Stop();
        }
    }

    private void ShowQuickCaptureStatus(string line, QuickCaptureStatusKind kind)
    {
        if (_quickCaptureStatus is null)
        {
            _quickCaptureStatus = new QuickCaptureStatusModel(_timers!);
            _quickCaptureStatus.Changed += SyncQuickCaptureStatus;
        }
        _quickCaptureStatus.Show(line, kind);
    }

    private void SyncQuickCaptureStatus()
    {
        if (_quickCaptureStatus is not { } model)
        {
            return;
        }
        if (!model.IsShown)
        {
            _quickCaptureStatusWindow?.Conceal();
            return;
        }
        _quickCaptureStatusWindow ??= new QuickCaptureStatusWindow();
        _quickCaptureStatusWindow.Present(model);
    }

    private void DisposeQuickCapture()
    {
        StopQuickCapture();
        _quickCaptureStatus?.Dismiss();
        _quickCaptureStatusWindow?.ForceClose();
        _quickCaptureStatusWindow = null;
        _quickCaptureDriver?.CloseWindows();
        // The pins close with Flash; their files go with them.
        _quickCaptureDriver?.DeletePins();
    }

    private void PinQuickCapture(string path, CaptureSize size) => _ = PinOverlays().PinImageFile(path, size.Width, size.Height);

    // One pin controller for every pin source; a capture's pin file is deleted when its window goes.
    private PinOverlayController PinOverlays()
    {
        if (_pinOverlay is null)
        {
            _pinOverlay = new PinOverlayController(Appearance, CopyImageFile);
            _pinOverlay.ImageReleased += path => _quickCaptureDriver?.ReleasePin(path);
        }
        return _pinOverlay;
    }
}
