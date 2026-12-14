using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Devices.Display;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// Pure CsWin32 (<c>PInvoke.*</c>) hardware DDC/CI monitor brightness driver with per-display
/// blackout-safe click-through layered dimmer fallback. Zero hand-written <c>[LibraryImport]</c>/<c>[DllImport]</c>.
/// Guarantees <c>DestroyPhysicalMonitors</c> in <c>finally</c> and destroys all dimmer windows at 100% or on disposal.
/// </summary>
internal sealed unsafe partial class Win32MonitorBrightnessDriver : IMonitorBrightnessDriver, IDisposable
{
    private const string DimmerClassName = "FlashMonitorDimmerOverlay";
    private const uint MonitorInfoFlagPrimary = 0x00000001u;
    private const uint WmEraseBkgnd = 0x0014u;
    private static readonly HWND _hwndTopMost = new((void*)-1);

    private static bool _classRegistered;
    private static HBRUSH _blackBrush;

    private readonly Dictionary<string, HWND> _dimmerWindows = new(StringComparer.Ordinal);
    private bool _disposed;

    private sealed class EnumState
    {
        public List<MonitorDisplayInfo> Displays { get; } = [];
    }

    /// <inheritdoc />
    public IReadOnlyList<MonitorDisplayInfo> EnumerateDisplays()
    {
        if (_disposed)
        {
            return [];
        }

        var state = new EnumState();
        var handle = GCHandle.Alloc(state);
        try
        {
            _ = PInvoke.EnumDisplayMonitors(
                default,
                null,
                &EnumMonitorCallback,
                new LPARAM(GCHandle.ToIntPtr(handle)));
        }
        finally
        {
            handle.Free();
        }

        return state.Displays;
    }

    /// <inheritdoc />
    public bool ApplyBrightness(MonitorDisplayInfo display, int brightnessPercent)
    {
        if (_disposed)
        {
            return false;
        }

        var clamped = MonitorBrightnessMetrics.ClampBrightness(brightnessPercent);
        if (display.Backend == MonitorBrightnessBackend.HardwareDdc
            && TrySetHardwareBrightness(new HMONITOR((void*)display.HMonitor), clamped))
        {
            DestroyDimmer(display.DisplayKey);
            return true;
        }

        return ApplyPerDisplayDimmer(display, clamped);
    }

    /// <inheritdoc />
    public void ClearAllDimmers()
    {
        if (_dimmerWindows.Count == 0)
        {
            return;
        }
        foreach (var entry in _dimmerWindows)
        {
            try
            {
                if (entry.Value.Value != null)
                {
                    _ = PInvoke.DestroyWindow(entry.Value);
                }
            }
            catch
            {
                // Ignore window teardown races.
            }
        }
        _dimmerWindows.Clear();
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        ClearAllDimmers();
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static BOOL EnumMonitorCallback(HMONITOR hMonitor, HDC hdc, RECT* lprcMonitor, LPARAM dwData)
    {
        try
        {
            if (dwData.Value == nint.Zero || hMonitor.Value == null)
            {
                return true;
            }
            if (GCHandle.FromIntPtr(dwData.Value).Target is not EnumState state)
            {
                return true;
            }

            var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
            if (!PInvoke.GetMonitorInfo(hMonitor, ref info))
            {
                return true;
            }

            var isPrimary = (info.dwFlags & MonitorInfoFlagPrimary) != 0;
            var key = string.Format(CultureInfo.InvariantCulture, "display-{0}", state.Displays.Count + 1);
            var hasDdc = TryReadHardwareBrightness(hMonitor, out var hwPct);
            var backend = hasDdc ? MonitorBrightnessBackend.HardwareDdc : MonitorBrightnessBackend.Dimmer;
            var pct = hasDdc ? MonitorBrightnessMetrics.ClampBrightness(hwPct) : MonitorBrightnessMetrics.MaxBrightnessPercent;

            state.Displays.Add(new MonitorDisplayInfo(
                DisplayKey: key,
                HMonitor: (nint)hMonitor.Value,
                IsPrimary: isPrimary,
                Backend: backend,
                BrightnessPercent: pct,
                BoundsLeft: info.rcMonitor.left,
                BoundsTop: info.rcMonitor.top,
                BoundsWidth: Math.Max(1, info.rcMonitor.right - info.rcMonitor.left),
                BoundsHeight: Math.Max(1, info.rcMonitor.bottom - info.rcMonitor.top)));
            return true;
        }
        catch
        {
            return true;
        }
    }

    // DDC/CI through the physical monitor handles of one display: VCP 0x10 (luminance), scaled against the maximum
    // each monitor reports. A display without DDC/CI (most laptop panels, some docks) fails the read and falls back
    // to the dimmer. The handles are always given back with DestroyPhysicalMonitors.
    private static bool TryReadHardwareBrightness(HMONITOR hMonitor, out int percent)
    {
        var read = MonitorBrightnessMetrics.MaxBrightnessPercent;
        var ok = WithPhysicalMonitors(hMonitor, monitors =>
        {
            foreach (var monitor in monitors)
            {
                if (ReadVcpBrightness(monitor.hPhysicalMonitor) is { } value)
                {
                    read = value;
                    return true;
                }
            }
            return false;
        });
        percent = read;
        return ok;
    }

    // Every physical monitor behind the display gets the value (a cloned output drives more than one); the write
    // counts when one of them took it.
    private static bool TrySetHardwareBrightness(HMONITOR hMonitor, int brightnessPercent)
    {
        if (hMonitor.Value == null)
        {
            return false;
        }
        return WithPhysicalMonitors(hMonitor, monitors =>
        {
            var any = false;
            foreach (var monitor in monitors)
            {
                any |= WriteVcpBrightness(monitor.hPhysicalMonitor, brightnessPercent);
            }
            return any;
        });
    }

    private static int? ReadVcpBrightness(HANDLE physical)
    {
        MC_VCP_CODE_TYPE type;
        uint current = 0;
        uint maximum = 0;
        if (PInvoke.GetVCPFeatureAndVCPFeatureReply(physical, DdcVcp.BrightnessCode, &type, &current, &maximum) == 0)
        {
            return null;
        }
        return DdcVcp.ToPercent(current, maximum);
    }

    // The maximum is read first: monitors do not all use 100 as their top value.
    private static bool WriteVcpBrightness(HANDLE physical, int percent)
    {
        MC_VCP_CODE_TYPE type;
        uint current = 0;
        uint maximum = 0;
        if (PInvoke.GetVCPFeatureAndVCPFeatureReply(physical, DdcVcp.BrightnessCode, &type, &current, &maximum) == 0 || maximum == 0)
        {
            return false;
        }
        return PInvoke.SetVCPFeature(physical, DdcVcp.BrightnessCode, DdcVcp.ToRaw(percent, maximum)) != 0;
    }

    private static bool WithPhysicalMonitors(HMONITOR hMonitor, Func<PHYSICAL_MONITOR[], bool> use)
    {
        try
        {
            if (!PInvoke.GetNumberOfPhysicalMonitorsFromHMONITOR(hMonitor, out var count) || count == 0)
            {
                return false;
            }
            var monitors = new PHYSICAL_MONITOR[count];
            fixed (PHYSICAL_MONITOR* pMon = monitors)
            {
                if (!PInvoke.GetPhysicalMonitorsFromHMONITOR(hMonitor, count, pMon))
                {
                    return false;
                }
                try
                {
                    return use(monitors);
                }
                finally
                {
                    _ = PInvoke.DestroyPhysicalMonitors(count, pMon);
                }
            }
        }
        catch (Exception e) when (e is COMException or InvalidOperationException or ArgumentException)
        {
            return false;
        }
    }

    private bool ApplyPerDisplayDimmer(MonitorDisplayInfo display, int brightnessPercent)
    {
        var alpha = MonitorBrightnessMetrics.ComputeDimmerAlpha(brightnessPercent);
        if (alpha == 0)
        {
            DestroyDimmer(display.DisplayKey);
            return true;
        }

        if (!EnsureDimmerClassRegistered())
        {
            return false;
        }

        if (!_dimmerWindows.TryGetValue(display.DisplayKey, out var hwnd) || hwnd.Value == null || !PInvoke.IsWindow(hwnd))
        {
            var exStyle = WINDOW_EX_STYLE.WS_EX_LAYERED
                | WINDOW_EX_STYLE.WS_EX_TRANSPARENT
                | WINDOW_EX_STYLE.WS_EX_TOOLWINDOW
                | WINDOW_EX_STYLE.WS_EX_NOACTIVATE
                | WINDOW_EX_STYLE.WS_EX_TOPMOST;

            fixed (char* clsPtr = DimmerClassName)
            {
                hwnd = PInvoke.CreateWindowEx(
                    exStyle,
                    new PCWSTR(clsPtr),
                    default,
                    WINDOW_STYLE.WS_POPUP,
                    display.BoundsLeft,
                    display.BoundsTop,
                    display.BoundsWidth,
                    display.BoundsHeight,
                    default,
                    default,
                    PInvoke.GetModuleHandle((PCWSTR)null),
                    null);
            }

            if (hwnd.Value == null)
            {
                return false;
            }
            _dimmerWindows[display.DisplayKey] = hwnd;
        }

        _ = PInvoke.SetLayeredWindowAttributes(hwnd, new COLORREF(0), alpha, LAYERED_WINDOW_ATTRIBUTES_FLAGS.LWA_ALPHA);
        _ = PInvoke.SetWindowPos(
            hwnd,
            _hwndTopMost,
            display.BoundsLeft,
            display.BoundsTop,
            display.BoundsWidth,
            display.BoundsHeight,
            SET_WINDOW_POS_FLAGS.SWP_NOACTIVATE | SET_WINDOW_POS_FLAGS.SWP_SHOWWINDOW);
        _ = PInvoke.InvalidateRect(hwnd, null, true);
        return true;
    }

    private void DestroyDimmer(string displayKey)
    {
        if (_dimmerWindows.Remove(displayKey, out var hwnd) && hwnd.Value != null)
        {
            try
            {
                _ = PInvoke.DestroyWindow(hwnd);
            }
            catch
            {
                // Ignore window teardown races.
            }
        }
    }

    private static bool EnsureDimmerClassRegistered()
    {
        if (_classRegistered)
        {
            return true;
        }

        if (_blackBrush.Value == null)
        {
            _blackBrush = PInvoke.CreateSolidBrush(new COLORREF(0));
        }

        fixed (char* clsPtr = DimmerClassName)
        {
            var wc = new WNDCLASSEXW
            {
                cbSize = (uint)sizeof(WNDCLASSEXW),
                lpfnWndProc = &DimmerWndProc,
                hInstance = PInvoke.GetModuleHandle((PCWSTR)null),
                hbrBackground = _blackBrush,
                lpszClassName = new PCWSTR(clsPtr),
            };
            var atom = PInvoke.RegisterClassEx(wc);
            _classRegistered = atom != 0;
        }

        return _classRegistered;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static LRESULT DimmerWndProc(HWND hwnd, uint msg, WPARAM wParam, LPARAM lParam)
    {
        if (msg == WmEraseBkgnd && _blackBrush.Value != null)
        {
            var hdc = new HDC((void*)wParam.Value);
            if (PInvoke.GetWindowRect(hwnd, out var rc))
            {
                var client = new RECT(0, 0, rc.right - rc.left, rc.bottom - rc.top);
                _ = PInvoke.FillRect(hdc, &client, _blackBrush);
                return new LRESULT(1);
            }
        }
        return PInvoke.DefWindowProc(hwnd, msg, wParam, lParam);
    }
}
