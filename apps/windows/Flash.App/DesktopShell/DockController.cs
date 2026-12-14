using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;
using Windows.Win32;

namespace Flash.App.DesktopShell;

/// <summary>What the dock asks the app for.</summary>
internal sealed record DockHost(
    DesktopShellSession Session,
    Func<string?> Appearance,
    Func<DockItem, string?> IconFile,
    Func<string?, string?, string> AppName,
    Func<string, DockPin?> PinForPath,
    Func<ShellMonitor, int> TopInset,
    Action<string> Reveal,
    Action OpenSettings,
    Action TaskbarCheck);

/// <summary>
/// Owns the dock windows (one on the chosen monitor, or one per monitor), the window watch that keeps their items
/// current, smart auto-hide, the window preview a click opens and the optional screen reservation. Every watch runs
/// only while a dock shows: the WinEvent hooks (no polling), a short one-shot timer that gathers a burst of events
/// into one refresh, and the leave and preview timers. The Recycle Bin's state is read off the UI thread, at most once
/// per cooldown. Game Mode and the switch going off take every dock away and give the
/// reserved strips back at once. Titles, paths and names are shown, never logged.
/// </summary>
internal sealed partial class DockController : IDisposable
{
    private readonly DispatcherQueue _queue;
    private readonly DockHost _host;
    private readonly AppBarRegistry _registry;
    private readonly DockIcons _icons;
    private readonly Win32DockWatch _watch;
    private readonly DispatcherQueueTimer _refreshTimer;
    private readonly DispatcherQueueTimer _leaveTimer;
    private readonly List<DockSurface> _docks = [];
    private IReadOnlyList<DockRawWindow> _raw = [];
    private IReadOnlyList<DockWindow> _windows = [];
    private IReadOnlyList<DockItem> _items = [];
    private DockSettings _settings = DockSettings.Default;
    private bool _gameMode;
    private bool _recycleFull;
    private bool _recycleRead;
    private bool _synced;
    private bool _disposed;

    public DockController(DispatcherQueue queue, DockHost host, AppBarRegistry registry)
    {
        _queue = queue;
        _host = host;
        _registry = registry;
        _icons = new DockIcons(host.IconFile, queue);
        _watch = new Win32DockWatch(OnWatch);
        _refreshTimer = queue.CreateTimer();
        _refreshTimer.IsRepeating = false;
        _refreshTimer.Interval = DockVisibility.SettleDelay;
        _refreshTimer.Tick += (_, _) => Guard("refresh", Refresh);
        _leaveTimer = queue.CreateTimer();
        _leaveTimer.IsRepeating = false;
        _leaveTimer.Interval = DockVisibility.LeaveGrace;
        _leaveTimer.Tick += (_, _) => Guard("leave", Arrange);
        _previewTimer = queue.CreateTimer();
        _previewTimer.IsRepeating = false;
        _previewTimer.Interval = DockVisibility.LeaveGrace;
        _previewTimer.Tick += (_, _) => Guard("preview", OnPreviewTimer);
    }

    /// <summary>Applies the dock switches and Game Mode; shows, moves or takes the docks away.</summary>
    public void Update(DockSettings settings, bool gameMode)
    {
        if (_disposed || (_synced && settings == _settings && gameMode == _gameMode))
        {
            return;
        }
        var monitorsChanged = settings.Monitors != _settings.Monitors;
        _settings = settings;
        _gameMode = gameMode;
        _synced = true;
        if (monitorsChanged)
        {
            CloseDocks();
        }
        Sync();
    }

    /// <summary>The displays changed: the docks are placed again on the monitors there are now.</summary>
    public void DisplayChanged()
    {
        if (_disposed)
        {
            return;
        }
        CloseDocks();
        Sync();
    }

    /// <summary>The top bar appeared, moved or went away: a side dock keeps clear of it.</summary>
    public void Relayout()
    {
        if (!_disposed && _docks.Count > 0)
        {
            Arrange();
        }
    }

    /// <summary>Applies a new appearance.</summary>
    public void ApplyAppearance(string? appearance)
    {
        foreach (var dock in _docks)
        {
            dock.Window.ApplyAppearance(appearance);
        }
        _preview?.ApplyAppearance(appearance);
    }

    /// <inheritdoc />
    public void Dispose()
    {
        if (_disposed)
        {
            return;
        }
        _disposed = true;
        StopWatches();
        CloseDocks();
        _preview?.ForceClose();
        _preview = null;
    }

    private void Sync()
    {
        if (!_settings.Enabled || _gameMode)
        {
            StopWatches();
            HidePreview();
            if (!_settings.Enabled)
            {
                // Off: nothing of the dock stays in memory, and every strip it reserved is given back.
                CloseDocks();
            }
            else
            {
                foreach (var dock in _docks)
                {
                    Release(dock);
                    dock.Presence = DockPresence.Off;
                    dock.Window.Hide();
                }
            }
            return;
        }
        if (!_watch.IsRunning && !_watch.Start())
        {
            AppLog.Warn("dock window watch not started");
        }
        _watch.WatchMoves(DockVisibility.WatchesOverlap(_settings, _gameMode));
        Refresh();
    }

    private void StopWatches()
    {
        _watch.Stop();
        _refreshTimer.Stop();
        _leaveTimer.Stop();
        _previewTimer.Stop();
    }

    private void OnWatch(DockWatchEvent kind)
    {
        if (_disposed || !_settings.Enabled || _gameMode)
        {
            return;
        }
        // A burst of events (an app opening several windows, a drag) becomes one refresh once it settles.
        _refreshTimer.Stop();
        _refreshTimer.Start();
    }

    private void Refresh()
    {
        if (_disposed || !_settings.Enabled || _gameMode)
        {
            return;
        }
        // A window showed, hid or moved: Explorer may have brought back a taskbar the dock keeps hidden.
        _host.TaskbarCheck();
        _raw = Win32DockSystem.Windows();
        _windows = Win32DockSystem.Resolve(_raw, _host.AppName);
        if (_settings.ShowRecycleBin && !_recycleRead && !_recycleQuerying)
        {
            QueryRecycleBin(force: true);
        }
        _items = DockModel.Build(_settings, _windows, Win32DockSystem.Foreground(), _recycleFull);
        EnsureDocks();
        Arrange();
        RefreshPreview();
    }

    private void EnsureDocks()
    {
        var monitors = Win32Monitors.All();
        var picks = DockLayout.PickMonitors(_settings.Monitors, monitors.Select(m => (m.Bounds, m.IsPrimary)).ToList(), Win32DockSystem.Cursor());
        var wanted = picks.Select(i => monitors[i]).ToList();
        // The work area moves whenever a strip is reserved, the dock's own included; only the monitors themselves decide.
        if (_docks.Count == wanted.Count && _docks.Select(d => d.Monitor with { Work = default }).SequenceEqual(wanted.Select(m => m with { Work = default })))
        {
            for (var i = 0; i < wanted.Count; i++)
            {
                _docks[i].Monitor = wanted[i];
            }
            return;
        }
        CloseDocks();
        foreach (var monitor in wanted)
        {
            var window = new DockBarWindow(_icons);
            var dock = new DockSurface(window, monitor);
            Wire(dock);
            _docks.Add(dock);
        }
    }

    // Lays out, reserves, draws and shows (or slides away) every dock from the current items and pointer state.
    private void Arrange()
    {
        if (_disposed)
        {
            return;
        }
        var (icons, dividers) = DockModel.Count(_items);
        foreach (var dock in _docks)
        {
            if (dock.Window.IsClosed || dock.Window.Handle == 0)
            {
                // A dock whose window could not be created has nothing to reserve, draw or show.
                continue;
            }
            var monitor = dock.Monitor;
            var area = _settings.HideNativeTaskbar ? monitor.Bounds : monitor.Work;
            if (DockVisibility.Reserves(_settings, _gameMode))
            {
                // SETPOS tells every other appbar (the top bar too) to settle again, so the strip is set only when what it
                // depends on changed, never on each arrange.
                var key = (monitor.Bounds, DockLayout.ReservedThickness(_settings, monitor.Scale), DockLayout.AppBarEdgeOf(_settings.Edge));
                if (dock.Reservation != key || !_registry.IsReserved(dock.Window.Handle))
                {
                    dock.Reservation = null;
                    if (_registry.Reserve(dock.Window.Handle, monitor.Bounds, key.Item2, AppBarSubclass.CallbackMessage, key.Item3) is { } strip)
                    {
                        _ = AppBarSubclass.Attach(dock.Window.Handle, (code, lParam) => OnAppBarNotice(dock, code, lParam));
                        dock.Reservation = key;
                        dock.Strip = strip;
                    }
                }
                if (dock.Reservation is not null)
                {
                    area = dock.Strip;
                }
            }
            else
            {
                Release(dock);
            }
            var inset = DockLayout.IsVertical(_settings.Edge) ? Math.Max(0, _host.TopInset(monitor) - (area.Y - monitor.Bounds.Y)) : 0;
            dock.Area = area;
            dock.Frame = DockFrames.Place(area, monitor.Scale, _settings, icons, dividers, inset);
            var band = DockLayout.EdgeBand(area, _settings.Edge, dock.Frame.Shown);
            var overlapped = DockVisibility.WatchesOverlap(_settings, _gameMode)
                && DockVisibility.Overlaps(_raw.Where(w => !w.Minimized).Select(w => w.Bounds), band);
            var presence = DockVisibility.Decide(new DockVisibilityInputs(_settings.Enabled, _gameMode, _settings.AutoHide, overlapped,
                dock.PointerInside || _leaveTimer.IsRunning, dock.Window.Holding || (_preview?.ShownKey is not null && ReferenceEquals(_previewDock, dock))));
            dock.Window.Render(_items, _settings, dock.Frame, monitor.Scale);
            Show(dock, presence);
        }
    }

    private static void Show(DockSurface dock, DockPresence presence)
    {
        dock.Presence = presence;
        if (presence == DockPresence.Off)
        {
            dock.Window.Hide();
            return;
        }
        // The window keeps its frame; hiding slides the pill to the edge and leaves only the reveal strip live.
        dock.Window.SetHidden(presence == DockPresence.Hidden);
        dock.Window.Show();
    }

    private void OnAppBarNotice(DockSurface surface, nuint code, nint lParam)
    {
        if (code == PInvoke.ABN_POSCHANGED)
        {
            // The answer the appbar guide asks for; the dock moves only when its strip really moved.
            if (_registry.Reposition(surface.Window.Handle) is { } strip && strip != surface.Strip)
            {
                surface.Strip = strip;
                Arrange();
            }
        }
        else if (code == PInvoke.ABN_FULLSCREENAPP)
        {
            foreach (var dock in _docks)
            {
                // The guide: a full-screen app opening sends the appbar to the bottom of the z-order until it closes.
                dock.Window.SetTopmost(lParam == 0);
            }
        }
    }

    private void Release(DockSurface dock)
    {
        dock.Reservation = null;
        var handle = dock.Window.Handle;
        AppBarSubclass.Detach(handle);
        _registry.Release(handle);
    }

    private void CloseDocks()
    {
        HidePreview();
        foreach (var dock in _docks)
        {
            Release(dock);
            dock.Window.ForceClose();
        }
        _docks.Clear();
    }

    // Timer ticks run straight off the UI queue, where an escaping exception ends the whole app.
    private static void Guard(string what, Action action)
    {
        try
        {
            action();
        }
        catch (Exception e)
        {
            AppLog.Warn($"dock {what} failed type={e.GetType().Name} hr=0x{e.HResult:X8}");
        }
    }

    // SHQueryRecycleBin walks every drive, so it runs on the pool; the answer comes back on the UI queue and redraws
    // only when it changed. Hovering asks at most once per cooldown; a first read or an emptying always asks.
    private void QueryRecycleBin(bool force)
    {
        if (_disposed || !_settings.ShowRecycleBin)
        {
            return;
        }
        if (_recycleQuerying)
        {
            _recycleAgain |= force;
            return;
        }
        var now = Environment.TickCount64;
        if (!force && _recycleRead && now - _recycleAskedAt < RecycleCooldownMs)
        {
            return;
        }
        _recycleQuerying = true;
        _recycleAskedAt = now;
        _ = Task.Run(() =>
        {
            bool? full = null;
            try
            {
                full = Win32DockSystem.RecycleBinFull();
            }
            catch (Exception e)
            {
                AppLog.Info($"dock recycle bin not read type={e.GetType().Name}");
            }
            if (!_queue.TryEnqueue(() => Guard("recycle bin", () => OnRecycleBin(full))))
            {
                _recycleQuerying = false;
            }
        });
    }

    private void OnRecycleBin(bool? full)
    {
        _recycleQuerying = false;
        if (_disposed)
        {
            return;
        }
        if (full is { } value)
        {
            _recycleRead = true;
            if (value != _recycleFull)
            {
                _recycleFull = value;
                _items = DockModel.Build(_settings, _windows, Win32DockSystem.Foreground(), _recycleFull);
                Arrange();
            }
        }
        if (_recycleAgain)
        {
            _recycleAgain = false;
            QueryRecycleBin(force: true);
        }
    }

    private const long RecycleCooldownMs = 30_000;
    private bool _recycleQuerying;
    private bool _recycleAgain;
    private long _recycleAskedAt;

    /// <summary>One dock window and what it knows about its monitor and the pointer.</summary>
    private sealed class DockSurface(DockBarWindow window, ShellMonitor monitor)
    {
        public DockBarWindow Window { get; } = window;

        public ShellMonitor Monitor { get; set; } = monitor;

        public ShellRect Area { get; set; }

        public DockFrame Frame { get; set; }

        public DockPresence Presence { get; set; } = DockPresence.Off;

        public bool PointerInside { get; set; }

        public (ShellRect Monitor, int Thickness, AppBarEdge Edge)? Reservation { get; set; }

        public ShellRect Strip { get; set; }

    }
}
