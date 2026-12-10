using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using Flash.App.Settings;
using Flash.Kit.QuickCapture;
using Flash.Kit.Support;
using Microsoft.UI.Input;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.Graphics;
using Windows.System;
using Windows.UI.Core;

namespace Flash.App.QuickCapture;

/// <summary>
/// The full-screen editor over one frozen monitor: the frozen frame, the annotations, the selection chrome and
/// the floating bars. It only shows what the session's snapshot says and forwards input to the session.
/// </summary>
internal sealed partial class QuickCaptureWindow : Window
{
    private readonly QuickCaptureFrame _frame;
    private readonly QuickCaptureSession _session;
    // Kept, never read back and cast: under NativeAOT the window's own presenter did not cast.
    private readonly OverlappedPresenter _presenter;
    private readonly QuickCaptureSurface _surface;
    private readonly Canvas _stage;
    private readonly QuickCaptureBrushes _brushes = new();
    private bool _isClosed;
    private bool _hasBeenPressed;

    public QuickCaptureWindow(QuickCaptureFrame frame, QuickCaptureSession session)
    {
        _frame = frame;
        _session = session;
        Title = "Quick Capture";
        var canvas = CanvasSize();
        var bitmap = new WriteableBitmap(frame.Image.Width, frame.Image.Height);
        frame.Image.Pixels.CopyTo(bitmap.PixelBuffer);
        _stage = new Canvas { Width = canvas.Width, Height = canvas.Height, Background = _brushes.HudBg };
        _stage.Children.Add(FrameImage(bitmap, canvas));
        BuildScrim(canvas);
        BuildShapeLayers(canvas);
        BuildChrome();
        BuildBars();
        BuildTextEditor();
        _surface = new QuickCaptureSurface { Content = _stage, IsTabStop = true, UseSystemFocusVisuals = false };
        Content = _surface;
        WindowGlue.ApplyAppearance(_surface, null);

        _presenter = OverlappedPresenter.Create();
        _presenter.IsAlwaysOnTop = true;
        _presenter.IsResizable = false;
        _presenter.IsMaximizable = false;
        _presenter.IsMinimizable = false;
        _presenter.SetBorderAndTitleBar(hasBorder: false, hasTitleBar: false);
        AppWindow.SetPresenter(_presenter);
        AppWindow.IsShownInSwitchers = false;
        PlaceOnMonitor();

        _surface.PointerPressed += OnPointerPressed;
        _surface.PointerMoved += OnPointerMoved;
        _surface.PointerReleased += OnPointerReleased;
        _surface.PointerCaptureLost += OnPointerCaptureLost;
        _surface.DoubleTapped += OnDoubleTapped;
        _surface.PointerWheelChanged += OnPointerWheelChanged;
        _surface.KeyDown += OnKeyDown;
        _surface.CharacterReceived += OnCharacterReceived;
        // Esc is the only way out of a full-screen topmost window, so the keyboard is taken again once the
        // content is loaded: a focus call before that does nothing.
        _surface.Loaded += (_, _) => _ = _surface.Focus(FocusState.Programmatic);
        Closed += OnClosed;
    }

    /// <summary>Shows the window over its monitor with the keyboard, drawing <paramref name="snapshot"/>.</summary>
    public void Present(QuickCaptureSnapshot snapshot)
    {
        Render(snapshot, null);
        if (!WindowGlue.Activate(this))
        {
            AppLog.Warn("quick_capture action=activate_failed at=present");
        }
        // Moving onto a monitor of another DPI resizes the window to the size Windows suggests; place it again.
        PlaceOnMonitor();
        _ = _surface.Focus(FocusState.Programmatic);
    }

    /// <summary>Redraws for <paramref name="snapshot"/>; <paramref name="preview"/> replaces the frame under the shapes.</summary>
    public void Render(QuickCaptureSnapshot snapshot, CaptureImage? preview)
    {
        if (_isClosed)
        {
            return;
        }
        if (preview is not null)
        {
            ShowMarked(preview);
        }
        RenderScrim(snapshot.Selection);
        RenderShapes(snapshot);
        RenderChrome(snapshot);
    }

    /// <summary>Closes the window unless it is already gone.</summary>
    public void Dismiss()
    {
        if (!_isClosed)
        {
            Close();
        }
    }

    private CaptureSize CanvasSize() => new(_frame.Screen.CanvasWidth, _frame.Screen.CanvasHeight);

    private static Image FrameImage(WriteableBitmap bitmap, CaptureSize canvas) => new()
    {
        Source = bitmap,
        Stretch = Stretch.Fill,
        Width = canvas.Width,
        Height = canvas.Height,
        IsHitTestVisible = false,
    };

    private void PlaceOnMonitor()
    {
        var bounds = _frame.Screen.Bounds;
        AppWindow.MoveAndResize(new RectInt32(bounds.X, bounds.Y, bounds.Width, bounds.Height));
    }

    private CapturePoint At(PointerRoutedEventArgs e)
    {
        var position = e.GetCurrentPoint(_stage).Position;
        return new CapturePoint(position.X, position.Y);
    }

    private void OnPointerPressed(object sender, PointerRoutedEventArgs e)
    {
        if (!e.GetCurrentPoint(_stage).Properties.IsLeftButtonPressed)
        {
            return;
        }
        e.Handled = true;
        ActivateOnFirstPress();
        CommitTextEditor();
        _ = _surface.Focus(FocusState.Pointer);
        var at = At(e);
        _ = _surface.CapturePointer(e.Pointer);
        if (_session.PointerDown(at) == QuickCapturePress.BeginText)
        {
            OpenTextEditor(at);
        }
    }

    private void OnPointerMoved(object sender, PointerRoutedEventArgs e)
    {
        var at = At(e);
        if (e.Pointer.IsInContact)
        {
            _session.PointerMove(at, IsDown(VirtualKey.Shift));
        }
        _surface.ShowCursor(CursorFor(at));
    }

    // The release ends the drag here; releasing the capture then raises PointerCaptureLost, which finds no
    // drag left, so a drag never ends twice. An instant copy has closed the window by then; nothing is held.
    private void OnPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        Forget(_session.PointerUpAsync());
        if (!_isClosed)
        {
            _surface.ReleasePointerCapture(e.Pointer);
        }
    }

    // A drag the system takes away (a toast, a lock) ends where it was.
    private void OnPointerCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        if (_session.IsDragging)
        {
            Forget(_session.PointerUpAsync());
        }
    }

    // The overlay asks for the foreground when it opens, but Windows may refuse it while another app holds it;
    // the first click is a user's input, so asking again then is allowed.
    private void ActivateOnFirstPress()
    {
        if (_hasBeenPressed)
        {
            return;
        }
        _hasBeenPressed = true;
        if (!WindowGlue.IsForeground(this) && !WindowGlue.Activate(this))
        {
            AppLog.Warn("quick_capture action=activate_failed at=press");
        }
    }

    private void OnDoubleTapped(object sender, DoubleTappedRoutedEventArgs e)
    {
        var position = e.GetPosition(_stage);
        Forget(_session.DoubleTapAsync(new CapturePoint(position.X, position.Y)));
    }

    private void OnPointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        e.Handled = true;
        _session.Wheel(e.GetCurrentPoint(_stage).Properties.MouseWheelDelta);
    }

    private void OnKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (IsEditingText)
        {
            // The field may have lost the keyboard to the surface (a click on the bars); Esc still drops it.
            if (e.Key == VirtualKey.Escape)
            {
                e.Handled = true;
                CancelTextEditor();
            }
            return;
        }
        var modifiers = new QuickCaptureModifiers(IsDown(VirtualKey.Control), IsDown(VirtualKey.Shift), IsDown(VirtualKey.Menu));
        if (QuickCaptureKeys.ForKey((uint)e.Key, modifiers) is { } intent)
        {
            e.Handled = true;
            Forget(_session.ApplyAsync(intent));
        }
    }

    // Tool keys come from the typed character, so they follow the keyboard layout; Ctrl shortcuts were read
    // from the key, and AltGr (Ctrl+Alt) still types its character here.
    private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        if (IsEditingText || (IsDown(VirtualKey.Control) && !IsDown(VirtualKey.Menu)))
        {
            return;
        }
        if (QuickCaptureKeys.ForCharacter(e.Character) is { } intent)
        {
            e.Handled = true;
            Forget(_session.ApplyAsync(intent));
        }
    }

    private InputSystemCursorShape CursorFor(CapturePoint at)
    {
        var model = _session.Model;
        if (model.Selection is not { } selection || model.IsInstantCopy)
        {
            return InputSystemCursorShape.Cross;
        }
        return model.HitHandle(at) switch
        {
            QuickCaptureHandle.TopLeft or QuickCaptureHandle.BottomRight => InputSystemCursorShape.SizeNorthwestSoutheast,
            QuickCaptureHandle.TopRight or QuickCaptureHandle.BottomLeft => InputSystemCursorShape.SizeNortheastSouthwest,
            QuickCaptureHandle.Top or QuickCaptureHandle.Bottom => InputSystemCursorShape.SizeNorthSouth,
            QuickCaptureHandle.Left or QuickCaptureHandle.Right => InputSystemCursorShape.SizeWestEast,
            _ when !selection.Contains(at) => InputSystemCursorShape.Cross,
            _ => model.Tool switch
            {
                QuickCaptureTool.Select => InputSystemCursorShape.SizeAll,
                QuickCaptureTool.Text => InputSystemCursorShape.IBeam,
                _ => InputSystemCursorShape.Cross,
            },
        };
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    // Input handlers cannot await, and an exception out of an async void handler would end the app. A failure
    // of the OS calls is expected and only logged; anything else also closes the capture, so a full-screen
    // topmost window is never left behind in a broken state.
    private async void Forget(Task task)
    {
        try
        {
            await task;
        }
        catch (Exception e) when (e is COMException or IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"quick_capture action=failed kind={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
        catch (Exception e)
        {
            AppLog.Error($"quick_capture action=crashed kind={e.GetType().Name} hr=0x{e.HResult:X8}");
            if (_session.IsActive)
            {
                _session.Stop();
            }
        }
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _isClosed = true;
        // Closed from outside (Alt+F4): the capture ends with it.
        if (_session.IsActive)
        {
            _session.Stop();
        }
    }
}

/// <summary>The editor's focusable root: it holds the keyboard and sets the pointer's shape.</summary>
internal sealed partial class QuickCaptureSurface : UserControl
{
    private InputSystemCursorShape? _shape;

    /// <summary>Shows <paramref name="shape"/> over the editor.</summary>
    public void ShowCursor(InputSystemCursorShape shape)
    {
        if (_shape != shape)
        {
            _shape = shape;
            ProtectedCursor = InputSystemCursor.Create(shape);
        }
    }
}
