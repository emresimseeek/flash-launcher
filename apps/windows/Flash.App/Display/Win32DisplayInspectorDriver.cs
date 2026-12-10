using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;

namespace Flash.App.Display;

/// <summary>NativeAOT Win32 multi-monitor enumeration, DPI query, and window teleport driver.</summary>
internal sealed unsafe partial class Win32DisplayInspectorDriver : IDisplayInspectorDriver
{
    private const uint MonitorInfoPrimary = 0x00000001u;
    private const uint EnumCurrentSettings = 0xFFFFFFFFu;
    private const int MdtEffectiveDpi = 0;
    private const uint SwpNoZOrder = 0x0004u;
    private const uint SwpNoActivate = 0x0010u;

    [ThreadStatic]
    private static List<DisplayInfo>? _enumScratch;

    /// <inheritdoc />
    public IReadOnlyList<DisplayInfo> EnumerateDisplays()
    {
        var list = new List<DisplayInfo>(4);
        _enumScratch = list;
        try
        {
            _ = EnumDisplayMonitors(0, 0, &OnMonitorEnum, 0);
        }
        finally
        {
            _enumScratch = null;
        }
        return DisplayInspectorModel.SortDisplays(list);
    }

    /// <inheritdoc />
    public (nint Hwnd, DisplayRect Bounds)? GetActiveWindow()
    {
        var hwnd = GetForegroundWindow();
        if (hwnd == 0)
        {
            return null;
        }
        var rect = new Rect();
        if (!GetWindowRect(hwnd, &rect))
        {
            return null;
        }
        return (hwnd, new DisplayRect(rect.Left, rect.Top, rect.Right - rect.Left, rect.Bottom - rect.Top));
    }

    /// <inheritdoc />
    public bool MoveWindow(nint hwnd, DisplayRect target)
    {
        if (hwnd == 0)
        {
            return false;
        }
        return SetWindowPos(
            hwnd,
            0,
            target.X,
            target.Y,
            target.Width,
            target.Height,
            SwpNoZOrder | SwpNoActivate);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static int OnMonitorEnum(nint hMonitor, nint hdcMonitor, Rect* lprcMonitor, nint dwData)
    {
        var scratch = _enumScratch;
        if (scratch is null)
        {
            return 1;
        }
        var info = new MonitorInfoExW
        {
            CbSize = (uint)sizeof(MonitorInfoExW),
        };
        if (!GetMonitorInfoW(hMonitor, &info))
        {
            return 1;
        }

        var deviceName = new string(info.SzDevice);
        var bounds = new DisplayRect(
            info.RcMonitor.Left,
            info.RcMonitor.Top,
            info.RcMonitor.Right - info.RcMonitor.Left,
            info.RcMonitor.Bottom - info.RcMonitor.Top);
        var workArea = new DisplayRect(
            info.RcWork.Left,
            info.RcWork.Top,
            info.RcWork.Right - info.RcWork.Left,
            info.RcWork.Bottom - info.RcWork.Top);

        var (physW, physH, hz) = ReadDisplayMode(info.SzDevice, bounds.Width, bounds.Height);
        uint dpiX = DisplayInspectorMetrics.BaselineDpi;
        uint dpiY = DisplayInspectorMetrics.BaselineDpi;
        _ = GetDpiForMonitor(hMonitor, MdtEffectiveDpi, &dpiX, &dpiY);

        var orientation = physH > physW ? DisplayOrientation.Portrait : DisplayOrientation.Landscape;
        scratch.Add(new DisplayInfo(
            Index: scratch.Count + 1,
            DeviceName: deviceName,
            FriendlyName: deviceName,
            WidthPx: physW,
            HeightPx: physH,
            WorkArea: workArea,
            Bounds: bounds,
            RefreshHz: hz,
            DpiScalePercent: DisplayInspectorModel.ComputeDpiScalePercent(dpiX),
            IsPrimary: (info.DwFlags & MonitorInfoPrimary) != 0,
            Orientation: orientation));
        return 1;
    }

    private static (int Width, int Height, int Hz) ReadDisplayMode(char* deviceName, int fallbackW, int fallbackH)
    {
        var mode = new DevModeW
        {
            DmSize = (ushort)sizeof(DevModeW),
        };
        if (EnumDisplaySettingsW(deviceName, EnumCurrentSettings, &mode))
        {
            return (
                mode.DmPelsWidth > 0 ? (int)mode.DmPelsWidth : fallbackW,
                mode.DmPelsHeight > 0 ? (int)mode.DmPelsHeight : fallbackH,
                (int)mode.DmDisplayFrequency);
        }
        return (fallbackW, fallbackH, 0);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Rect
    {
        public int Left;
        public int Top;
        public int Right;
        public int Bottom;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct MonitorInfoExW
    {
        public uint CbSize;
        public Rect RcMonitor;
        public Rect RcWork;
        public uint DwFlags;
        public fixed char SzDevice[32];
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct DevModeW
    {
        public fixed char DmDeviceName[32];
        public ushort DmSpecVersion;
        public ushort DmDriverVersion;
        public ushort DmSize;
        public ushort DmDriverExtra;
        public uint DmFields;
        public int DmPositionX;
        public int DmPositionY;
        public uint DmDisplayOrientation;
        public uint DmDisplayFixedOutput;
        public short DmColor;
        public short DmDuplex;
        public short DmYResolution;
        public short DmTTOption;
        public short DmCollate;
        public fixed char DmFormName[32];
        public ushort DmLogPixels;
        public uint DmBitsPerPel;
        public uint DmPelsWidth;
        public uint DmPelsHeight;
        public uint DmDisplayFlags;
        public uint DmDisplayFrequency;
        public uint DmICMMethod;
        public uint DmICMIntent;
        public uint DmMediaType;
        public uint DmDitherType;
        public uint DmReserved1;
        public uint DmReserved2;
        public uint DmPanningWidth;
        public uint DmPanningHeight;
    }

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool EnumDisplayMonitors(
        nint hdc,
        nint lprcClip,
        delegate* unmanaged[Stdcall]<nint, nint, Rect*, nint, int> lpfnEnum,
        nint dwData);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetMonitorInfoW(nint hMonitor, MonitorInfoExW* lpmi);

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool EnumDisplaySettingsW(char* lpszDeviceName, uint iModeNum, DevModeW* lpDevMode);

    [LibraryImport("user32.dll")]
    private static partial nint GetForegroundWindow();

    [LibraryImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    private static partial bool GetWindowRect(nint hWnd, Rect* lpRect);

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

    [LibraryImport("shcore.dll")]
    private static partial int GetDpiForMonitor(nint hMonitor, int dpiType, uint* dpiX, uint* dpiY);
}
