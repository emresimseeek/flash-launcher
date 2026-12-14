using System.Numerics;
using System.Runtime.InteropServices;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Windows.System;
using Windows.UI.Composition;
using Windows.UI.Composition.Desktop;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;

namespace Flash.App.DesktopShell;

/// <summary>
/// The live frosted backdrop behind the dock's pill: a Windows.UI.Composition desktop target under the window's
/// DirectComposition content (<c>ICompositorDesktopInterop::CreateDesktopWindowTarget</c> with <c>isTopmost</c>
/// false), holding one sprite filled with the host backdrop brush (the blurred desktop behind the window, which the
/// window must allow with <c>DWMWA_USE_HOSTBACKDROPBRUSH</c>) and clipped to the pill's rounded rectangle. That
/// compositor needs a Windows.System dispatcher queue on its thread, and such a queue on the WinUI thread makes
/// WinUI's CoreMessaging fail fast inside a modal menu loop, so it lives on a dedicated queue thread
/// (<c>CreateDispatcherQueueController</c>, <c>DQTYPE_THREAD_DEDICATED</c>). It is built there without blocking the
/// UI thread; until it reports ready the dock paints its glass more opaque, and so it stays when it fails. The
/// pill's place is handed over coalesced, one update in flight. Pages: CreateDesktopWindowTarget,
/// CreateDispatcherQueueController, Compositor.CreateHostBackdropBrush, CompositionGeometricClip, DWMWINDOWATTRIBUTE.
/// </summary>
internal sealed unsafe partial class DockBackdrop : IDisposable
{
    private static readonly Guid _desktopInterop = new(0x29E691FA, 0x4567, 0x4DCA, 0xB3, 0x19, 0xD0, 0xF2, 0x07, 0xEB, 0x68, 0x07);

    private readonly object _gate = new();
    private readonly DispatcherQueueController _controller;
    private readonly DispatcherQueue _queue;
    private Compositor? _compositor;
    private DesktopWindowTarget? _target;
    private SpriteVisual? _glass;
    private CompositionRoundedRectangleGeometry? _shape;
    private (ShellRect Pill, int Radius, float Dx, float Dy, bool Visible) _wanted;
    private (ShellRect Pill, int Radius, float Dx, float Dy, bool Visible) _last;
    private bool _pending;
    private bool _disposed;

    private DockBackdrop(DispatcherQueueController controller)
    {
        _controller = controller;
        _queue = controller.DispatcherQueue;
    }

    /// <summary>Starts building the backdrop under <paramref name="hwnd"/>'s content; <paramref name="ready"/> runs on
    /// <paramref name="ui"/> once it shows. Null (logged) when no backdrop thread can be made.</summary>
    public static DockBackdrop? Attach(nint hwnd, Microsoft.UI.Dispatching.DispatcherQueue ui, Action ready)
    {
        if (DockPaint.HighContrast())
        {
            return null;
        }
        try
        {
            // DQTYPE_THREAD_DEDICATED (1), DQTAT_COM_STA (2): a thread of its own with the apartment a compositor wants.
            var options = new DispatcherQueueOptions { Size = sizeof(DispatcherQueueOptions), ThreadType = 1, ApartmentType = 2 };
            var hr = CreateDispatcherQueueController(options, out var raw);
            if (hr < 0 || raw == 0)
            {
                AppLog.Info($"dock backdrop queue not created hr=0x{hr:X8}");
                return null;
            }
            DispatcherQueueController controller;
            try
            {
                controller = DispatcherQueueController.FromAbi(raw);
            }
            finally
            {
                _ = Marshal.Release(raw);
            }
            var backdrop = new DockBackdrop(controller);
            var allow = (BOOL)true;
            _ = PInvoke.DwmSetWindowAttribute(new HWND(hwnd), DWMWINDOWATTRIBUTE.DWMWA_USE_HOSTBACKDROPBRUSH, &allow, (uint)sizeof(BOOL));
            if (!backdrop._queue.TryEnqueue(() => backdrop.Build(hwnd, ui, ready)))
            {
                backdrop.Dispose();
                return null;
            }
            return backdrop;
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e) || e is InvalidOperationException or EntryPointNotFoundException or DllNotFoundException)
        {
            AppLog.Info($"dock backdrop not available hr=0x{e.HResult:X8}");
            return null;
        }
    }

    /// <summary>Moves the backdrop to the pill (window-local pixels), slid toward the edge by <paramref name="slide"/>.</summary>
    public void Update(ShellRect pill, int radius, DockEdge edge, float slide, bool visible)
    {
        var dx = edge switch { DockEdge.Left => -slide, DockEdge.Right => slide, _ => 0f };
        var dy = edge == DockEdge.Bottom ? slide : 0f;
        lock (_gate)
        {
            _wanted = (pill, radius, dx, dy, visible);
            if (_pending || _disposed)
            {
                return;
            }
            _pending = true;
        }
        if (!_queue.TryEnqueue(Apply))
        {
            lock (_gate)
            {
                _pending = false;
            }
        }
    }

    /// <inheritdoc />
    public void Dispose()
    {
        lock (_gate)
        {
            if (_disposed)
            {
                return;
            }
            _disposed = true;
        }
        _ = _queue.TryEnqueue(() =>
        {
            if (_target is not null)
            {
                _target.Root = null;
            }
            _glass?.Dispose();
            _shape?.Dispose();
            _target?.Dispose();
            _compositor?.Dispose();
        });
        // The queue runs what is queued (the release above) before its thread ends.
        _ = _controller.ShutdownQueueAsync();
    }

    // On the backdrop thread.
    private void Build(nint hwnd, Microsoft.UI.Dispatching.DispatcherQueue ui, Action ready)
    {
        try
        {
            var compositor = new Compositor();
            var target = CreateTarget(compositor, hwnd);
            if (target is null)
            {
                compositor.Dispose();
                return;
            }
            var root = compositor.CreateContainerVisual();
            var shape = compositor.CreateRoundedRectangleGeometry();
            var glass = compositor.CreateSpriteVisual();
            glass.Brush = compositor.CreateHostBackdropBrush();
            glass.Clip = compositor.CreateGeometricClip(shape);
            glass.IsVisible = false;
            root.Children.InsertAtTop(glass);
            target.Root = root;
            lock (_gate)
            {
                (_compositor, _target, _glass, _shape) = (compositor, target, glass, shape);
            }
            AppLog.Info("dock backdrop attached");
            _ = ui.TryEnqueue(() => ready());
            Apply();
        }
        catch (Exception e) when (DockPaint.IsGpuFailure(e) || e is InvalidOperationException)
        {
            AppLog.Info($"dock backdrop not built hr=0x{e.HResult:X8}");
        }
    }

    // On the backdrop thread: the latest place wins.
    private void Apply()
    {
        (ShellRect Pill, int Radius, float Dx, float Dy, bool Visible) now;
        SpriteVisual? glass;
        CompositionRoundedRectangleGeometry? shape;
        lock (_gate)
        {
            _pending = false;
            now = _wanted;
            (glass, shape) = (_glass, _shape);
            if (_disposed || now == _last || glass is null || shape is null)
            {
                return;
            }
            _last = now;
        }
        glass.IsVisible = now.Visible && now.Pill.Width > 0 && now.Pill.Height > 0;
        glass.Offset = new Vector3(now.Pill.X + now.Dx, now.Pill.Y + now.Dy, 0);
        glass.Size = new Vector2(now.Pill.Width, now.Pill.Height);
        shape.Size = new Vector2(now.Pill.Width, now.Pill.Height);
        shape.CornerRadius = new Vector2(now.Radius, now.Radius);
    }

    // The interop interface is plain COM: slot 3 after IUnknown is CreateDesktopWindowTarget(hwnd, isTopmost, out target).
    private static DesktopWindowTarget? CreateTarget(Compositor compositor, nint hwnd)
    {
        var unknown = ((WinRT.IWinRTObject)compositor).NativeObject.ThisPtr;
        var iid = _desktopInterop;
        if (Marshal.QueryInterface(unknown, in iid, out var interop) < 0)
        {
            return null;
        }
        try
        {
            nint target = 0;
            var vtable = *(nint**)interop;
            var create = (delegate* unmanaged[Stdcall]<nint, nint, int, nint*, int>)vtable[3];
            var hr = create(interop, hwnd, 0, &target);
            if (hr < 0 || target == 0)
            {
                AppLog.Info($"dock backdrop target not created hr=0x{hr:X8}");
                return null;
            }
            try
            {
                return DesktopWindowTarget.FromAbi(target);
            }
            finally
            {
                _ = Marshal.Release(target);
            }
        }
        finally
        {
            _ = Marshal.Release(interop);
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct DispatcherQueueOptions
    {
        public int Size;
        public int ThreadType;
        public int ApartmentType;
    }

    [LibraryImport("CoreMessaging.dll")]
    private static partial int CreateDispatcherQueueController(DispatcherQueueOptions options, out nint controller);
}
