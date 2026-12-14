using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.DirectComposition;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>What the dock's window reports; points are window-local physical pixels.</summary>
internal interface IDockWindowInput
{
    /// <summary>Whether a window-local point is over the dock's content (the pill or an icon).</summary>
    bool IsContent(int x, int y);

    /// <summary>The pointer moved to a point (null: it left the window).</summary>
    void PointerMoved(int x, int y);

    /// <summary>The pointer left the window.</summary>
    void PointerLeft();

    /// <summary>A button went down or up (left: true; right: false).</summary>
    void Button(bool left, bool down, int x, int y);

    /// <summary>The pointer capture was lost mid-press.</summary>
    void CaptureLost();

    /// <summary>Files were dropped at a point.</summary>
    void FilesDropped(IReadOnlyList<string> paths, int x, int y);

    /// <summary>A frame of the clock is due.</summary>
    void Frame();

    /// <summary>The theme or the high-contrast state changed.</summary>
    void ThemeChanged();
}

/// <summary>
/// The dock's native window and its composition tree. A <c>WS_POPUP</c> tool window, topmost, with
/// <c>WS_EX_NOREDIRECTIONBITMAP</c> (no redirection surface: only the composition tree is drawn, so every pixel
/// outside it is transparent) and <c>WS_EX_NOACTIVATE</c>; <c>WM_MOUSEACTIVATE</c> answers <c>MA_NOACTIVATE</c>,
/// so a click never takes the focus from the app in front. Input outside the dock's content is left to the apps
/// beneath by the window region (<c>SetWindowRgn</c>), since <c>HTTRANSPARENT</c> only passes a click to windows of
/// the same thread; the hit test still answers it inside the region where nothing is drawn. A frame clock on its own
/// thread waits for each composition pass (<c>DwmFlush</c>) and posts one frame message at a time, and only while
/// something moves. The region is set without a redraw request: nothing is drawn through GDI, and DirectComposition
/// presents the tree on its own. Pages: Extended Window Styles, WM_NCHITTEST, WM_MOUSEACTIVATE, SetWindowRgn, TrackMouseEvent,
/// DragAcceptFiles, WM_DROPFILES, IDCompositionDevice::CreateTargetForHwnd, IDCompositionDevice::Commit.
/// </summary>
internal sealed unsafe partial class DockDcompHost : IDisposable
{
    private const string ClassName = "FlashDockWindow";
    private const uint WmFrame = PInvoke.WM_APP + 0x31;
    // A frame clock without composition (DwmFlush failing) still paces itself near 60 Hz.
    private const int FallbackFrameMs = 16;
    private static readonly Dictionary<nint, DockDcompHost> _live = [];
    private static bool _registered;

    private readonly IDockWindowInput _input;
    private readonly ManualResetEventSlim _run = new(false);
    private HWND _hwnd;
    private IDCompositionTarget* _target;
    private IDCompositionVisual* _root;
    private Thread? _clock;
    private int _posted;
    private volatile bool _stopping;
    private bool _tracking;
    private bool _visible;
    private ShellRect _placed;
    private ShellRect _region = new(-1, -1, -1, -1);

    private DockDcompHost(IDockWindowInput input, DockGpu gpu)
    {
        _input = input;
        Gpu = gpu;
    }

    /// <summary>The device set the tree draws with.</summary>
    public DockGpu Gpu { get; }

    /// <summary>The root visual; everything the dock shows hangs under it.</summary>
    public IDCompositionVisual* Root => _root;

    /// <summary>The window handle.</summary>
    public nint Handle => _hwnd;

    /// <summary>Whether the window is shown.</summary>
    public bool IsVisible => _visible;

    /// <summary>Creates the window and its composition target, or null (logged) when it cannot.</summary>
    public static DockDcompHost? Create(IDockWindowInput input)
    {
        if (DockGpu.Create() is not { } gpu)
        {
            return null;
        }
        var host = new DockDcompHost(input, gpu);
        try
        {
            host.Init();
            return host;
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e) || e is InvalidOperationException)
        {
            AppLog.Warn($"dock window not created hr=0x{e.HResult:X8}");
            host.Dispose();
            return null;
        }
    }

    private void Init()
    {
        var module = PInvoke.GetModuleHandle((PCWSTR)null);
        fixed (char* name = ClassName)
        {
            if (!_registered)
            {
                var wc = new WNDCLASSEXW
                {
                    cbSize = (uint)sizeof(WNDCLASSEXW),
                    lpfnWndProc = &WndProc,
                    hInstance = module,
                    lpszClassName = name,
                };
                // 1410: the class exists already (a second dock, or a reload); it is the same class.
                if (PInvoke.RegisterClassEx(&wc) == 0 && Marshal.GetLastPInvokeError() != ClassExists)
                {
                    throw new InvalidOperationException("dock window class not registered");
                }
                _registered = true;
            }
            fixed (char* title = "Flash Dock")
            {
                _hwnd = PInvoke.CreateWindowEx(
                    WINDOW_EX_STYLE.WS_EX_TOOLWINDOW | WINDOW_EX_STYLE.WS_EX_TOPMOST | WINDOW_EX_STYLE.WS_EX_NOACTIVATE | WINDOW_EX_STYLE.WS_EX_NOREDIRECTIONBITMAP,
                    name, title, WINDOW_STYLE.WS_POPUP, 0, 0, 1, 1, HWND.Null, HMENU.Null, module, null);
            }
        }
        if (_hwnd.IsNull)
        {
            throw new InvalidOperationException("dock window not created");
        }
        _live[_hwnd] = this;
        // The rounded system frame would clip the headroom's corners; the dock draws its own shape.
        var corner = DWM_WINDOW_CORNER_PREFERENCE.DWMWCP_DONOTROUND;
        _ = PInvoke.DwmSetWindowAttribute(_hwnd, DWMWINDOWATTRIBUTE.DWMWA_WINDOW_CORNER_PREFERENCE, &corner, sizeof(DWM_WINDOW_CORNER_PREFERENCE));
        PInvoke.DragAcceptFiles(_hwnd, true);
        IDCompositionTarget* target;
        Gpu.Composition->CreateTargetForHwnd(_hwnd, true, &target).ThrowOnFailure();
        _target = target;
        IDCompositionVisual* root;
        Gpu.Composition->CreateVisual(&root).ThrowOnFailure();
        _root = root;
        _target->SetRoot(_root).ThrowOnFailure();
    }

    /// <summary>Moves and sizes the window (no activation, no z-order change).</summary>
    public void Place(ShellRect bounds)
    {
        if (bounds == _placed || _hwnd.IsNull)
        {
            return;
        }
        _placed = bounds;
        _region = new ShellRect(-1, -1, -1, -1);
        _ = PInvoke.SetWindowPos(_hwnd, HWND.HWND_TOPMOST, bounds.X, bounds.Y, bounds.Width, bounds.Height,
            SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_NOOWNERZORDER);
    }

    /// <summary>Sets the part of the window that takes input (and may draw); only a change touches Win32.</summary>
    public void SetRegion(ShellRect band)
    {
        if (band == _region || _hwnd.IsNull)
        {
            return;
        }
        var region = PInvoke.CreateRectRgn(band.X, band.Y, band.Right, band.Bottom);
        if (region.IsNull)
        {
            AppLog.Warn("dock input region not created");
            return;
        }
        // On success the system owns the region; on failure it is still ours.
        if (PInvoke.SetWindowRgn(_hwnd, region, false) == 0)
        {
            _ = PInvoke.DeleteObject(region);
            AppLog.Warn("dock input region not applied");
            return;
        }
        _region = band;
    }

    /// <summary>Shows the window without activating it.</summary>
    public void Show()
    {
        if (!_visible && !_hwnd.IsNull)
        {
            _visible = true;
            _ = PInvoke.ShowWindow(_hwnd, SHOW_WINDOW_CMD.SW_SHOWNOACTIVATE);
        }
    }

    /// <summary>Hides the window.</summary>
    public void Hide()
    {
        if (_visible && !_hwnd.IsNull)
        {
            _visible = false;
            _ = PInvoke.ShowWindow(_hwnd, SHOW_WINDOW_CMD.SW_HIDE);
        }
        StopClock();
    }

    /// <summary>Keeps the window above others, or (while a full-screen app runs, as the appbar guide asks) not.</summary>
    public void SetTopmost(bool topmost)
    {
        if (!_hwnd.IsNull)
        {
            _ = PInvoke.SetWindowPos(_hwnd, topmost ? HWND.HWND_TOPMOST : HWND.HWND_NOTOPMOST, 0, 0, 0, 0,
                SET_WINDOW_POS_FLAGS.SWP_NOMOVE | SET_WINDOW_POS_FLAGS.SWP_NOSIZE | SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE);
        }
    }

    /// <summary>Hands the composed tree to the compositor.</summary>
    public void Commit()
    {
        if (Gpu.Composition is not null)
        {
            var hr = Gpu.Composition->Commit();
            if (hr.Failed)
            {
                AppLog.Warn($"dock commit failed hr=0x{hr.Value:X8}");
            }
        }
    }

    /// <summary>Runs the frame clock until <see cref="StopClock"/>.</summary>
    public void StartClock()
    {
        if (_stopping || _disposed || _hwnd.IsNull)
        {
            return;
        }
        _run.Set();
        if (_clock is null)
        {
            _clock = new Thread(ClockLoop) { IsBackground = true, Name = "Flash dock frames", Priority = ThreadPriority.AboveNormal };
            _clock.Start();
        }
    }

    /// <summary>Stops the frame clock; the thread waits without work until the next start.</summary>
    public void StopClock()
    {
        if (!_disposed)
        {
            _run.Reset();
        }
    }

    private void ClockLoop()
    {
        // The handle is read once: Dispose clears the field, and a post to a destroyed handle just fails.
        var hwnd = _hwnd;
        try
        {
            while (!_stopping)
            {
                _run.Wait();
                if (_stopping)
                {
                    break;
                }
                if (PInvoke.DwmFlush().Failed)
                {
                    Thread.Sleep(FallbackFrameMs);
                }
                // One frame message in flight at a time: a busy UI thread skips frames instead of queueing them.
                if (!_stopping && Interlocked.Exchange(ref _posted, 1) == 0 && !PInvoke.PostMessage(hwnd, WmFrame, default, default))
                {
                    _posted = 0;
                }
            }
        }
        catch (ObjectDisposedException)
        {
            // Dispose gave up waiting for this thread and released the event; the loop is over either way.
        }
    }

    /// <summary>Takes the pointer for a press that may become a drag.</summary>
    public void Capture(bool on)
    {
        if (on)
        {
            _ = PInvoke.SetCapture(_hwnd);
        }
        else if (PInvoke.GetCapture() == _hwnd)
        {
            _ = PInvoke.ReleaseCapture();
        }
    }

    /// <summary>The window's top-left corner on the screen.</summary>
    public (int X, int Y) Origin => (_placed.X, _placed.Y);

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        _stopping = true;
        _run.Set();
        // A DwmFlush returns within a composition pass; the wait is long enough for any real one and never unbounded.
        var exited = _clock is null || _clock.Join(_clockExitWait);
        if (!exited)
        {
            AppLog.Warn("dock frame clock did not stop in time");
        }
        _clock = null;
        if (!_hwnd.IsNull)
        {
            // The window leaves the message map first, so nothing reaches the tree while it is taken apart.
            _ = _live.Remove(_hwnd);
            if (PInvoke.GetCapture() == _hwnd)
            {
                _ = PInvoke.ReleaseCapture();
            }
        }
        if (_target is not null)
        {
            _ = _target->SetRoot(null);
        }
        if (Gpu.Composition is not null)
        {
            // The detached root is handed to the compositor before the objects go, so it never shows a freed tree.
            _ = Gpu.Composition->Commit();
        }
        DockGpu.Release(_root);
        _root = null;
        DockGpu.Release(_target);
        _target = null;
        if (!_hwnd.IsNull)
        {
            _ = PInvoke.DestroyWindow(_hwnd);
            _hwnd = HWND.Null;
        }
        Gpu.Dispose();
        // A clock thread still inside DwmFlush would wait on a disposed event: it is left to the finalizer then.
        if (exited)
        {
            _run.Dispose();
        }
    }

    private static readonly TimeSpan _clockExitWait = TimeSpan.FromSeconds(1);
    private bool _disposed;

    private const int ClassExists = 1410;

    private static (int X, int Y) Point(LPARAM lParam) => ((short)(lParam.Value & 0xFFFF), (short)((lParam.Value >> 16) & 0xFFFF));

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT WndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        try
        {
            if (_live.TryGetValue(hwnd, out var host) && host.OnMessage(msg, wParam, lParam) is { } handled)
            {
                return handled;
            }
        }
        catch (Exception e)
        {
            // Nothing may unwind out of a window procedure: a click, a menu or a drop handler that fails is logged.
            AppLog.Warn($"dock message failed msg=0x{msg:X4} type={e.GetType().Name}");
        }
        return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
    }

    private LRESULT? OnMessage(uint msg, WPARAM wParam, LPARAM lParam)
    {
        switch (msg)
        {
            case PInvoke.WM_NCHITTEST:
                {
                    var (sx, sy) = Point(lParam);
                    return new LRESULT(_input.IsContent(sx - _placed.X, sy - _placed.Y) ? (nint)PInvoke.HTCLIENT : PInvoke.HTTRANSPARENT);
                }
            case PInvoke.WM_MOUSEACTIVATE:
                return new LRESULT((nint)PInvoke.MA_NOACTIVATE);
            case PInvoke.WM_MOUSEMOVE:
                {
                    if (!_tracking)
                    {
                        var track = new TRACKMOUSEEVENT { cbSize = (uint)sizeof(TRACKMOUSEEVENT), dwFlags = TRACKMOUSEEVENT_FLAGS.TME_LEAVE, hwndTrack = _hwnd };
                        _tracking = PInvoke.TrackMouseEvent(&track);
                    }
                    var (x, y) = Point(lParam);
                    _input.PointerMoved(x, y);
                    return new LRESULT(0);
                }
            case PInvoke.WM_MOUSELEAVE:
                _tracking = false;
                _input.PointerLeft();
                return new LRESULT(0);
            case PInvoke.WM_LBUTTONDOWN:
            case PInvoke.WM_LBUTTONUP:
            case PInvoke.WM_RBUTTONDOWN:
            case PInvoke.WM_RBUTTONUP:
                {
                    var (x, y) = Point(lParam);
                    _input.Button(msg is PInvoke.WM_LBUTTONDOWN or PInvoke.WM_LBUTTONUP, msg is PInvoke.WM_LBUTTONDOWN or PInvoke.WM_RBUTTONDOWN, x, y);
                    return new LRESULT(0);
                }
            case PInvoke.WM_CAPTURECHANGED:
                _input.CaptureLost();
                return new LRESULT(0);
            case PInvoke.WM_DROPFILES:
                OnDrop(new HDROP((void*)wParam.Value));
                return new LRESULT(0);
            case WmFrame:
                _posted = 0;
                if (!_disposed)
                {
                    _input.Frame();
                }
                return new LRESULT(0);
            case PInvoke.WM_SETTINGCHANGE:
            case PInvoke.WM_THEMECHANGED:
                _input.ThemeChanged();
                return null;
            case PInvoke.WM_CANCELMODE:
                // The system asks every mode to end (a lock, another app's menu): an open dock menu closes too.
                _ = PInvoke.EndMenu();
                return null;
            case PInvoke.WM_DPICHANGED:
                // The controller places every dock again from the monitor's own scale; the suggested rectangle is not used.
                return new LRESULT(0);
            default:
                return null;
        }
    }

    private void OnDrop(HDROP drop)
    {
        try
        {
            var count = PInvoke.DragQueryFile(drop, uint.MaxValue, null, 0);
            var paths = new List<string>((int)Math.Min(count, 64));
            var buffer = new char[PathBufferLength];
            for (uint i = 0; i < count; i++)
            {
                fixed (char* b = buffer)
                {
                    var length = PInvoke.DragQueryFile(drop, i, b, (uint)buffer.Length);
                    if (length > 0)
                    {
                        paths.Add(new string(b, 0, (int)length));
                    }
                }
            }
            System.Drawing.Point at;
            _ = PInvoke.DragQueryPoint(drop, &at);
            _input.FilesDropped(paths, at.X, at.Y);
        }
        finally
        {
            PInvoke.DragFinish(drop);
        }
    }

    // Long-path aware: Windows paths can exceed MAX_PATH.
    private const int PathBufferLength = 32768;
}
