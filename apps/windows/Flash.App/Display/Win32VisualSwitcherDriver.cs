using System.Diagnostics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Flash.Kit.Display;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Dwm;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.Display;

/// <summary>
/// Pure CsWin32 (<c>PInvoke.*</c>) window enumerator, DWM live thumbnail manager, and window activator.
/// Zero hand-written <c>[LibraryImport]</c> or <c>[DllImport]</c>. Releases all <c>HTHUMBNAIL</c> handles
/// immediately on close, filter change, or disposal.
/// </summary>
internal sealed partial class Win32VisualSwitcherDriver : IVisualSwitcherDriver, IDisposable
{
    private const uint DwmTnpRectDestination = 0x00000001;
    private const uint DwmTnpOpacity = 0x00000004;
    private const uint DwmTnpVisible = 0x00000008;
    private const uint DwmTnpSourceClientAreaOnly = 0x00000010;

    private readonly Dictionary<nint, nint> _thumbnails = [];
    private nint _lastHostHwnd;
    private bool _disposed;

    private sealed class EnumState
    {
        public required nint ExcludeHwnd { get; init; }
        public required uint CurrentPid { get; init; }
        public required HWND Foreground { get; init; }
        public List<VisualWindowCard> Cards { get; } = [];
        public List<nint> Monitors { get; } = [];
    }

    /// <inheritdoc />
    public unsafe IReadOnlyList<VisualWindowCard> EnumerateWindows(nint excludeHwnd)
    {
        if (_disposed)
        {
            return [];
        }

        var state = new EnumState
        {
            ExcludeHwnd = excludeHwnd,
            CurrentPid = (uint)Environment.ProcessId,
            Foreground = PInvoke.GetForegroundWindow(),
        };

        var handle = GCHandle.Alloc(state);
        try
        {
            _ = PInvoke.EnumWindows(&EnumWindowCallback, new LPARAM(GCHandle.ToIntPtr(handle)));
        }
        finally
        {
            handle.Free();
        }

        return state.Cards;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvStdcall)])]
    private static unsafe BOOL EnumWindowCallback(HWND hwnd, LPARAM lParam)
    {
        try
        {
            var hwndInt = (nint)hwnd.Value;
            if (lParam.Value == nint.Zero || hwndInt == nint.Zero)
            {
                return true;
            }
            if (GCHandle.FromIntPtr(lParam.Value).Target is not EnumState state)
            {
                return true;
            }
            if (hwndInt == state.ExcludeHwnd || !PInvoke.IsWindowVisible(hwnd))
            {
                return true;
            }

            var exStyle = PInvoke.GetWindowLong(hwnd, WINDOW_LONG_PTR_INDEX.GWL_EXSTYLE);
            if ((exStyle & (int)WINDOW_EX_STYLE.WS_EX_TOOLWINDOW) != 0)
            {
                return true;
            }

            if (PInvoke.GetAncestor(hwnd, GET_ANCESTOR_FLAGS.GA_ROOTOWNER) != hwnd)
            {
                return true;
            }

            if (IsCloaked(hwnd))
            {
                return true;
            }

            var pid = GetProcessId(hwnd);
            if (pid == 0 || pid == state.CurrentPid)
            {
                return true;
            }

            var title = ReadWindowTitle(hwnd);
            if (string.IsNullOrWhiteSpace(title))
            {
                return true;
            }

            var processName = ReadProcessName(pid);
            var isMinimized = PInvoke.IsIconic(hwnd);
            var isForeground = hwnd == state.Foreground;
            var monitor = PInvoke.MonitorFromWindow(hwnd, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
            var monInt = (nint)monitor.Value;
            var monIdx = state.Monitors.IndexOf(monInt);
            if (monIdx < 0)
            {
                monIdx = state.Monitors.Count;
                state.Monitors.Add(monInt);
            }

            state.Cards.Add(new VisualWindowCard(
                Hwnd: hwndInt,
                Title: title,
                ProcessName: processName,
                IsMinimized: isMinimized,
                IsForeground: isForeground,
                MonitorIndex: monIdx));
            return true;
        }
        catch
        {
            return true;
        }
    }

    /// <inheritdoc />
    public bool ActivateWindow(VisualWindowCard card)
    {
        if (_disposed || card.Hwnd == nint.Zero)
        {
            return false;
        }
        try
        {
            var hwnd = new HWND(card.Hwnd);
            if (!PInvoke.IsWindow(hwnd))
            {
                return false;
            }
            if (card.IsMinimized || PInvoke.IsIconic(hwnd))
            {
                _ = PInvoke.ShowWindowAsync(hwnd, SHOW_WINDOW_CMD.SW_RESTORE);
            }
            return PInvoke.SetForegroundWindow(hwnd);
        }
        catch
        {
            return false;
        }
    }

    /// <inheritdoc />
    public void SyncThumbnails(nint hostHwnd, IReadOnlyList<ThumbnailPlacement> placements)
    {
        if (_disposed || hostHwnd == nint.Zero)
        {
            ClearThumbnails();
            return;
        }

        if (_lastHostHwnd != hostHwnd)
        {
            ClearThumbnails();
            _lastHostHwnd = hostHwnd;
        }

        var wanted = new HashSet<nint>(placements.Count);
        for (var i = 0; i < placements.Count; i++)
        {
            wanted.Add(placements[i].SourceHwnd);
        }

        // Immediately unregister thumbnails for any filtered-out or closed cards.
        if (_thumbnails.Count > 0)
        {
            var stale = _thumbnails.Keys.Where(k => !wanted.Contains(k)).ToList();
            for (var i = 0; i < stale.Count; i++)
            {
                UnregisterSingle(stale[i]);
            }
        }

        var destHwnd = new HWND(hostHwnd);
        for (var i = 0; i < placements.Count; i++)
        {
            var p = placements[i];
            if (p.SourceHwnd == nint.Zero || p.Right <= p.Left || p.Bottom <= p.Top)
            {
                continue;
            }

            if (!_thumbnails.TryGetValue(p.SourceHwnd, out var thumbHandle))
            {
                if (!TryRegisterThumbnail(destHwnd, new HWND(p.SourceHwnd), out thumbHandle))
                {
                    continue;
                }
                _thumbnails[p.SourceHwnd] = thumbHandle;
            }

            var props = new DWM_THUMBNAIL_PROPERTIES
            {
                dwFlags = DwmTnpRectDestination | DwmTnpVisible | DwmTnpOpacity | DwmTnpSourceClientAreaOnly,
                rcDestination = new RECT(p.Left, p.Top, p.Right, p.Bottom),
                opacity = 255,
                fVisible = true,
                fSourceClientAreaOnly = true,
            };

            if (PInvoke.DwmUpdateThumbnailProperties(thumbHandle, props).Failed)
            {
                UnregisterSingle(p.SourceHwnd);
            }
        }
    }

    /// <inheritdoc />
    public void ClearThumbnails()
    {
        if (_thumbnails.Count == 0)
        {
            return;
        }
        foreach (var entry in _thumbnails)
        {
            try
            {
                _ = PInvoke.DwmUnregisterThumbnail(entry.Value);
            }
            catch
            {
                // Ignore teardown errors.
            }
        }
        _thumbnails.Clear();
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        ClearThumbnails();
    }

    private void UnregisterSingle(nint sourceHwnd)
    {
        if (_thumbnails.Remove(sourceHwnd, out var handle))
        {
            try
            {
                _ = PInvoke.DwmUnregisterThumbnail(handle);
            }
            catch
            {
                // Ignore unregister races.
            }
        }
    }

    private static unsafe bool IsCloaked(HWND hwnd)
    {
        int cloaked = 0;
        var hr = PInvoke.DwmGetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE.DWMWA_CLOAKED,
            &cloaked,
            (uint)sizeof(int));
        return hr.Succeeded && cloaked != 0;
    }

    private static unsafe uint GetProcessId(HWND hwnd)
    {
        uint pid = 0;
        _ = PInvoke.GetWindowThreadProcessId(hwnd, &pid);
        return pid;
    }

    private static unsafe string ReadWindowTitle(HWND hwnd)
    {
        var len = PInvoke.GetWindowTextLength(hwnd);
        if (len <= 0)
        {
            return string.Empty;
        }
        var cap = Math.Min(len + 1, 256);
        var buf = new char[cap];
        fixed (char* ptr = buf)
        {
            var copied = PInvoke.GetWindowText(hwnd, ptr, cap);
            return copied > 0 ? new string(buf, 0, copied).Trim() : string.Empty;
        }
    }

    private static string ReadProcessName(uint pid)
    {
        try
        {
            using var proc = Process.GetProcessById((int)pid);
            return proc.ProcessName;
        }
        catch
        {
            return "App";
        }
    }

    private static bool TryRegisterThumbnail(HWND destHwnd, HWND srcHwnd, out nint thumbHandle)
    {
        try
        {
            var hr = PInvoke.DwmRegisterThumbnail(destHwnd, srcHwnd, out thumbHandle);
            return hr.Succeeded && thumbHandle != nint.Zero;
        }
        catch
        {
            thumbHandle = nint.Zero;
            return false;
        }
    }
}
