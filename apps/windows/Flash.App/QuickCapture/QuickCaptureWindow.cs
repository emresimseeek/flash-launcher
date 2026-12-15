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
/// The full-screen overlay over one frozen monitor: the frozen frame, the annotations, the selection chrome and
/// the floating bars. It only shows what the session's snapshot says and forwards input to the session. The
/// editor overlay sits on the monitor the session works on; every other monitor gets a passive one that shows
/// its frozen frame and hands the capture over when pressed. A window is kept hidden between captures and
/// loaded with the next frame, so a capture does not pay for building a window.
/// </summary>
internal sealed partial class QuickCaptureWindow : Window
{
    private readonly QuickCaptureSession _session;
    private readonly Action<QuickCaptureWindow> _passivePressed;
    // Kept, never read back and cast: under NativeAOT the window's own presenter did not cast.
    private readonly OverlappedPresenter _presenter;
    private readonly QuickCaptureSurface _surface;
    private readonly Canvas _stage;
    private readonly Image _frameImage;
    private readonly QuickCaptureBrushes _brushes = new();
    private QuickCaptureFrame _frame = null!;
    private WriteableBitmap? _frameBitmap;
    private bool _isClosed;
    private bool _isForceClosing;
    private bool _isShown;
    private bool _wasShown;
    private bool _hasBeenPressed;

    public QuickCaptureWindow(QuickCaptureSession session, Action<QuickCaptureWindow> passivePressed)
    {
        _session = session;
        _passivePressed = passivePressed;
        Title = "Quick Capture";
        _stage = new Canvas { Background = _brushes.HudBg };
        _frameImage = new Image { Stretch = Stretch.Fill, IsHitTestVisible = false };
        _stage.Children.Add(_frameImage);
        BuildScrim();
        BuildShapeLayers();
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
        AppWindow.Closing += OnClosing;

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
        _surface.Loaded += (_, _) =>
        {
            if (IsEditor)
            {
                _ = _surface.Focus(FocusState.Programmatic);
            }
        };
        Closed += OnClosed;
    }

    /// <summary>Raised once per <see cref="Present"/>, when its first frame has been composed and is on screen.</summary>
    public event Action? FirstFrame;

    /// <summary>The frozen monitor this window shows.</summary>
    public QuickCaptureFrame Frame => _frame;

    /// <summary>Whether the session works on this window's frame, rather than this being a passive overlay.</summary>
    public bool IsEditor { get; set; }

    /// <summary>Whether the window is on screen.</summary>
    public bool IsShown => _isShown && !_isClosed;

    /// <summary>Whether the window was closed for good and cannot be loaded again.</summary>
    public bool IsClosed => _isClosed;

    /// <summary>Puts <paramref name="frame"/> on the window and clears whatever the last capture left on it.</summary>
    public void Load(QuickCaptureFrame frame)
    {
        _frame = frame;
        var canvas = CanvasSize();
        if (_frameBitmap is not { } bitmap || bitmap.PixelWidth != frame.Image.Width || bitmap.PixelHeight != frame.Image.Height)
        {
            bitmap = new WriteableBitmap(frame.Image.Width, frame.Image.Height);
            _frameBitmap = bitmap;
            _frameImage.Source = bitmap;
        }
        frame.Image.Pixels.CopyTo(bitmap.PixelBuffer);
        bitmap.Invalidate();
        _stage.Width = canvas.Width;
        _stage.Height = canvas.Height;
        _frameImage.Width = canvas.Width;
        _frameImage.Height = canvas.Height;
        ResetLayers(canvas);
        CancelTextEditor();
        _hasBeenPressed = false;
        PlaceOnMonitor();
    }

    /// <summary>
    /// Shows the window over its monitor drawing <paramref name="snapshot"/>; the editor also takes the keyboard.
    /// A window shown before stays cloaked until its new frame is composed, so the last capture never flashes.
    /// </summary>
    public void Present(QuickCaptureSnapshot snapshot)
    {
        var isReuse = _wasShown;
        _wasShown = true;
        _isShown = true;
        Render(snapshot, null);
        if (isReuse)
        {
            WindowCloak.Set(this, true);
        }
        CompositionTarget.Rendered += OnFirstRendered;
        if (IsEditor)
        {
            if (!WindowGlue.Activate(this))
            {
                AppLog.Warn("quick_capture action=activate_failed at=present");
            }
        }
        else
        {
            AppWindow.Show(activateWindow: false);
        }
        // Moving onto a monitor of another DPI resizes the window to the size Windows suggests; place it again.
        PlaceOnMonitor();
        if (IsEditor)
        {
            _ = _surface.Focus(FocusState.Programmatic);
        }
    }

    /// <summary>Clears the marks, shapes and text field the last selection left on a shown window, when the
    /// capture moves to or from it.</summary>
    public void ClearWork()
    {
        if (IsShown)
        {
            ResetLayers(CanvasSize());
            CancelTextEditor();
        }
    }

    /// <summary>Gives a shown window the foreground and the keyboard, once it became the editor.</summary>
    public void TakeKeyboard()
    {
        if (!WindowGlue.IsForeground(this) && !WindowGlue.Activate(this))
        {
            AppLog.Warn("quick_capture action=activate_failed at=retarget");
        }
        _ = _surface.Focus(FocusState.Programmatic);
    }

    /// <summary>Redraws for <paramref name="snapshot"/>; <paramref name="preview"/> replaces the frame under the shapes.</summary>
    public void Render(QuickCaptureSnapshot snapshot, CaptureImage? preview)
    {
        if (_isClosed || !_isShown)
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

    /// <summary>Hides the window for the next capture and lets go of the frozen pixels.</summary>
    public void Conceal()
    {
        if (_isClosed || !_isShown)
        {
            return;
        }
        _isShown = false;
        IsEditor = false;
        CompositionTarget.Rendered -= OnFirstRendered;
        AppWindow.Hide();
        _frameImage.Source = null;
        _frameBitmap = null;
        ReleaseMarked();
        // A hidden window keeps no screen pixels: the next capture loads its own frame.
        _frame = null!;
    }

    /// <summary>Closes the window for good, when Flash quits.</summary>
    public void ForceClose()
    {
        if (!_isClosed)
        {
            _isForceClosing = true;
            Close();
        }
    }

    private void OnFirstRendered(object? sender, RenderedEventArgs e)
    {
        CompositionTarget.Rendered -= OnFirstRendered;
        WindowCloak.Set(this, false);
        FirstFrame?.Invoke();
    }

    private CaptureSize CanvasSize() => new(_frame.Screen.CanvasWidth, _frame.Screen.CanvasHeight);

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
        if (!IsEditor)
        {
            // The press moves the capture onto this monitor, which makes this window the editor.
            _passivePressed(this);
            if (!IsEditor)
            {
                return;
            }
        }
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
        if (!IsEditor)
        {
            _surface.ShowCursor(InputSystemCursorShape.Cross);
            return;
        }
        var at = At(e);
        if (e.Pointer.IsInContact)
        {
            _session.PointerMove(at, IsDown(VirtualKey.Shift));
        }
        _surface.ShowCursor(CursorFor(at));
    }

    // The release ends the drag here; releasing the capture then raises PointerCaptureLost, which finds no
    // drag left, so a drag never ends twice. An instant copy has hidden the window by then; nothing is held.
    private void OnPointerReleased(object sender, PointerRoutedEventArgs e)
    {
        if (!IsEditor)
        {
            return;
        }
        Forget(_session.PointerUpAsync());
        if (!_isClosed)
        {
            _surface.ReleasePointerCapture(e.Pointer);
        }
    }

    // A drag the system takes away (a toast, a lock) ends where it was.
    private void OnPointerCaptureLost(object sender, PointerRoutedEventArgs e)
    {
        if (IsEditor && _session.IsDragging)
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
        if (!IsEditor)
        {
            return;
        }
        var position = e.GetPosition(_stage);
        Forget(_session.DoubleTapAsync(new CapturePoint(position.X, position.Y)));
    }

    private void OnPointerWheelChanged(object sender, PointerRoutedEventArgs e)
    {
        e.Handled = true;
        if (IsEditor)
        {
            _session.Wheel(e.GetCurrentPoint(_stage).Properties.MouseWheelDelta);
        }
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
        // A passive overlay only answers Esc: every other key acts on the editor's selection.
        if (!IsEditor && e.Key != VirtualKey.Escape)
        {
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
        if (!IsEditor || IsEditingText || (IsDown(VirtualKey.Control) && !IsDown(VirtualKey.Menu)))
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

    // Alt+F4 and the system close end the capture but keep the window for the next one; only Flash quitting
    // closes it for good.
    private void OnClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (_isForceClosing)
        {
            return;
        }
        args.Cancel = true;
        if (_session.IsActive)
        {
            _session.Stop();
        }
    }

    private void OnClosed(object sender, WindowEventArgs args)
    {
        _isClosed = true;
        CompositionTarget.Rendered -= OnFirstRendered;
        if (!_isForceClosing && _session.IsActive)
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

/// <summary>DWM cloaking: a cloaked window is still composed by DWM but not shown, so a reused window can draw
/// its new content before anyone sees it.</summary>
internal static class WindowCloak
{
    /// <summary>Cloaks or uncloaks <paramref name="window"/>.</summary>
    public static unsafe void Set(Window window, bool cloaked)
    {
        var hwnd = new Windows.Win32.Foundation.HWND(WinRT.Interop.WindowNative.GetWindowHandle(window));
        Windows.Win32.Foundation.BOOL value = cloaked;
        _ = Windows.Win32.PInvoke.DwmSetWindowAttribute(hwnd, Windows.Win32.Graphics.Dwm.DWMWINDOWATTRIBUTE.DWMWA_CLOAK, &value, (uint)sizeof(Windows.Win32.Foundation.BOOL));
    }
}
