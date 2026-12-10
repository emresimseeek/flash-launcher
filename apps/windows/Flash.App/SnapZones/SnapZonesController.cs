using System.Runtime.InteropServices;
using Flash.App.Settings;
using Flash.Kit.SnapZones;

namespace Flash.App.SnapZones;

/// <summary>Owns the lazy <see cref="SnapZonesWindow"/> overlay and NativeAOT Win32 window snapping.</summary>
internal sealed partial class SnapZonesController : ISnapZoneApplier
{
    private const uint SwpNoZOrder = 0x0004u;
    private const uint SwpNoActivate = 0x0010u;
    private const int SwRestore = 9;

    private readonly SnapZonesModel _model;
    private readonly Func<string?> _appearance;
    private readonly Action<string?> _setStatus;
    private SnapZonesWindow? _window;
    private nint _targetHwnd;

    public SnapZonesController(string dataDir, Func<string?> appearance, Action<string?> setStatus)
    {
        var storage = new FileSnapZonesStorage(Path.Combine(dataDir, "snap_zones.json"));
        _model = new SnapZonesModel(storage);
        _appearance = appearance;
        _setStatus = setStatus;
    }

    /// <summary>True while the Snap Zones overlay window is open.</summary>
    public bool IsOpen => _window is not null;

    /// <summary>Opens the Snap Zones overlay targeting <paramref name="targetHwnd"/> (or current foreground window).</summary>
    public void Show(nint targetHwnd = 0)
    {
        _targetHwnd = targetHwnd != 0 ? targetHwnd : GetForegroundWindow();
        if (_window is null)
        {
            var created = new SnapZonesWindow(_model, _appearance());
            created.ZoneSelected += OnZoneSelected;
            created.Gone += () => _window = null;
            _window = created;
        }
        _ = WindowGlue.Activate(_window);
    }

    /// <summary>Applies updated appearance theme if the overlay is open.</summary>
    public void ApplyAppearance(string? appearance) => _window?.ApplyAppearance(appearance);

    /// <summary>Closes the Snap Zones overlay cleanly on app shutdown.</summary>
    public void Close()
    {
        var window = _window;
        _window = null;
        window?.Close();
    }

    /// <inheritdoc />
    public bool ApplyZone(nint hwnd, SnapZoneRect targetRect)
    {
        if (hwnd == 0 || !IsWindow(hwnd))
        {
            return false;
        }
        if (IsIconic(hwnd))
        {
            _ = ShowWindow(hwnd, SwRestore);
        }
        return SetWindowPos(
            hwnd,
            0,
            targetRect.X,
            targetRect.Y,
            targetRect.Width,
            targetRect.Height,
            SwpNoZOrder | SwpNoActivate);
    }

    private void OnZoneSelected(string zoneId)
    {
        if (_window is null)
        {
            return;
        }
        var ok = _model.ApplyZone(zoneId, _targetHwnd, _window.WorkArea, this);
        _setStatus(ok ? "Snapped window to zone" : "Could not snap that window");
    }

    [LibraryImport("user32.dll")]
    private static partial nint GetForegroundWindow();

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsWindow(nint hWnd);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool IsIconic(nint hWnd);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool ShowWindow(nint hWnd, int nCmdShow);

    [LibraryImport("user32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool SetWindowPos(
        nint hWnd,
        nint hWndInsertAfter,
        int x,
        int y,
        int cx,
        int cy,
        uint uFlags);
}
