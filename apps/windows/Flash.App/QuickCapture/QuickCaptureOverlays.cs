using System.Diagnostics;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.QuickCapture;

/// <summary>
/// The overlay windows of a capture, one per monitor. The monitor under the pointer is frozen and shown first,
/// as the editor; the others are frozen right after its first frame and shown as passive overlays, so the extra
/// screen copies never delay the first one. Windows are kept hidden between captures and reused.
/// </summary>
internal sealed class QuickCaptureOverlays(QuickCaptureSession session)
{
    private readonly List<QuickCaptureWindow> _windows = [];
    private bool _othersPending;

    /// <summary>The overlay the session works on, or null when no capture is open.</summary>
    public QuickCaptureWindow? Editor { get; private set; }

    /// <summary>Raised with the editor's first-frame time when a capture's first overlay is on screen.</summary>
    public event Action<long>? FirstFrameShown;

    /// <summary>Makes the overlay of <paramref name="frame"/> the editor, showing it if it is not shown yet;
    /// the previous editor, if any, turns passive.</summary>
    public void ShowEditor(QuickCaptureFrame frame, QuickCaptureSnapshot snapshot)
    {
        var window = _windows.FirstOrDefault(w => w.IsShown && ReferenceEquals(w.Frame, frame));
        var previous = Editor;
        if (previous is not null && !ReferenceEquals(previous, window))
        {
            // The capture moved off this monitor: what was drawn here goes with it.
            previous.IsEditor = false;
            previous.ClearWork();
            previous.Render(Idle(snapshot), null);
        }
        if (window is not null)
        {
            // A passive overlay the user pressed on: it is on screen already and only takes over, clean.
            Editor = window;
            window.IsEditor = true;
            window.ClearWork();
            window.Render(snapshot, null);
            window.TakeKeyboard();
            return;
        }
        window = Take();
        window.Load(frame);
        window.IsEditor = true;
        Editor = window;
        _othersPending = previous is null;
        window.FirstFrame += OnEditorFirstFrame;
        window.Present(snapshot);
    }

    /// <summary>Redraws the editor.</summary>
    public void Update(QuickCaptureSnapshot snapshot, CaptureImage? preview) => Editor?.Render(snapshot, preview);

    /// <summary>Hides every overlay for the next capture.</summary>
    public void HideAll()
    {
        _othersPending = false;
        Editor = null;
        foreach (var window in _windows)
        {
            window.FirstFrame -= OnEditorFirstFrame;
            window.Conceal();
        }
    }

    /// <summary>Closes every overlay for good, when Flash quits.</summary>
    public void CloseAll()
    {
        HideAll();
        foreach (var window in _windows)
        {
            window.ForceClose();
        }
        _windows.Clear();
    }

    private QuickCaptureWindow Take()
    {
        _ = _windows.RemoveAll(w => w.IsClosed);
        if (_windows.FirstOrDefault(w => !w.IsShown) is { } free)
        {
            return free;
        }
        var window = new QuickCaptureWindow(session, OnPassivePressed);
        _windows.Add(window);
        return window;
    }

    private void OnEditorFirstFrame()
    {
        var at = Stopwatch.GetTimestamp();
        foreach (var window in _windows)
        {
            window.FirstFrame -= OnEditorFirstFrame;
        }
        FirstFrameShown?.Invoke(at);
        if (!_othersPending)
        {
            return;
        }
        _othersPending = false;
        // Queued, so the first frame is on screen before the next copy of the screen starts.
        _ = DispatcherQueue.GetForCurrentThread()?.TryEnqueue(DispatcherQueuePriority.Low, ShowOthers);
    }

    // A queued callback: an exception out of it would end the app, and a monitor that could not be frozen
    // only means that monitor keeps no overlay, so any failure is logged and the capture goes on.
    private void ShowOthers()
    {
        try
        {
            ShowOthersNow();
        }
        catch (Exception e)
        {
            AppLog.Warn($"quick_capture action=others_failed kind={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    private void ShowOthersNow()
    {
        if (Editor is not { } editor || !session.IsActive)
        {
            return;
        }
        var started = Stopwatch.GetTimestamp();
        var shown = 0;
        foreach (var screen in Win32ScreenFreezer.OtherScreens(editor.Frame.Screen))
        {
            if (Win32ScreenFreezer.Freeze(screen) is not { } frame || Editor is null)
            {
                continue;
            }
            var window = Take();
            window.Load(frame);
            window.IsEditor = false;
            window.Present(Idle(session.Model.Snapshot()));
            shown++;
        }
        if (shown > 0)
        {
            // Showing a window can still take the activation from the editor; the keyboard goes back to it, so
            // Esc and the tool keys keep working without a click.
            if (ReferenceEquals(Editor, editor))
            {
                editor.TakeKeyboard();
            }
            AppLog.Info($"quick_capture action=others_shown count={shown} ms={(long)Stopwatch.GetElapsedTime(started).TotalMilliseconds}");
        }
    }

    // A press on a passive overlay moves the capture there; the session calls back into ShowEditor.
    private void OnPassivePressed(QuickCaptureWindow window)
    {
        if (window.IsShown && session.IsActive)
        {
            session.Retarget(window.Frame);
        }
    }

    // What a passive overlay shows: its frozen frame under the scrim and the hint, no selection or bars.
    private static QuickCaptureSnapshot Idle(QuickCaptureSnapshot active) =>
        new(null, QuickCaptureTool.Select, active.Style, active.Flags with { CanUndo = false, CanRedo = false, IsColorPickerShown = false }, []);
}
