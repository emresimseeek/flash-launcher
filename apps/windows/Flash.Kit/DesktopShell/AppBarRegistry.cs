using System.Globalization;
using System.Text.Json;
using Flash.Kit.Support;

namespace Flash.Kit.DesktopShell;

/// <summary>The screen edge an appbar docks to.</summary>
public enum AppBarEdge
{
    /// <summary>The top edge (the top bar).</summary>
    Top,

    /// <summary>The bottom edge.</summary>
    Bottom,

    /// <summary>The left edge.</summary>
    Left,

    /// <summary>The right edge.</summary>
    Right,
}

/// <summary>The shell's appbar messages (<c>SHAppBarMessage</c>); the app sends them, the tests record.</summary>
public interface IAppBarShell
{
    /// <summary><c>ABM_NEW</c>: registers <paramref name="window"/> as an appbar; false when the shell refused.</summary>
    bool New(nint window, uint callbackMessage);

    /// <summary><c>ABM_QUERYPOS</c> on <paramref name="edge"/>: the shell's adjusted rectangle for <paramref name="proposal"/>.</summary>
    ShellRect QueryPos(nint window, ShellRect proposal, AppBarEdge edge);

    /// <summary><c>ABM_SETPOS</c> on <paramref name="edge"/>: reserves the rectangle and returns what the shell settled on.</summary>
    ShellRect SetPos(nint window, ShellRect rect, AppBarEdge edge);

    /// <summary><c>ABM_REMOVE</c>: unregisters the appbar and gives its strip back (always succeeds).</summary>
    void Remove(nint window);
}

/// <summary>Where the handles of registered appbars are recorded, so a run that died without unregistering them
/// can be cleaned up by the next start or by <c>--restore-shell</c>.</summary>
public interface IAppBarMarkers
{
    /// <summary>The recorded handles; empty when none or unreadable.</summary>
    IReadOnlyList<long> Load();

    /// <summary>Records <paramref name="handles"/>; an empty list removes the record.</summary>
    void Save(IReadOnlyList<long> handles);
}

/// <summary>The record in memory (tests and the memory-store switch).</summary>
public sealed class InMemoryAppBarMarkers : IAppBarMarkers
{
    /// <summary>The handles recorded now.</summary>
    public List<long> Handles { get; } = [];

    /// <inheritdoc />
    public IReadOnlyList<long> Load() => [.. Handles];

    /// <inheritdoc />
    public void Save(IReadOnlyList<long> handles)
    {
        Handles.Clear();
        Handles.AddRange(handles);
    }
}

/// <summary>The record as a small JSON file in the data folder (a list of window handles, nothing else).</summary>
public sealed class FileAppBarMarkers(string path) : IAppBarMarkers
{
    /// <inheritdoc />
    public IReadOnlyList<long> Load()
    {
        try
        {
            if (!File.Exists(path))
            {
                return [];
            }
            using var doc = JsonDocument.Parse(File.ReadAllBytes(path));
            if (doc.RootElement.ValueKind != JsonValueKind.Object
                || !doc.RootElement.TryGetProperty("appbars", out var list)
                || list.ValueKind != JsonValueKind.Array)
            {
                return [];
            }
            var handles = new List<long>();
            foreach (var item in list.EnumerateArray())
            {
                if (item.ValueKind == JsonValueKind.Number && item.TryGetInt64(out var h) && h != 0)
                {
                    handles.Add(h);
                }
            }
            return handles;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return [];
        }
    }

    /// <inheritdoc />
    public void Save(IReadOnlyList<long> handles)
    {
        ArgumentNullException.ThrowIfNull(handles);
        try
        {
            if (handles.Count == 0)
            {
                File.Delete(path);
                return;
            }
            if (Path.GetDirectoryName(path) is { Length: > 0 } dir)
            {
                _ = Directory.CreateDirectory(dir);
            }
            var temp = path + ".tmp";
            using (var stream = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream))
            {
                writer.WriteStartObject();
                writer.WriteStartArray("appbars");
                foreach (var h in handles)
                {
                    writer.WriteNumberValue(h);
                }
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"appbar record not saved type={e.GetType().Name}");
        }
    }
}

/// <summary>
/// The top bar's screen reservations. Each bar window is registered once (<c>ABM_NEW</c>), its strip proposed and
/// set with the two-step <c>ABM_QUERYPOS</c>/<c>ABM_SETPOS</c> exchange the appbar guide prescribes, and the handle
/// recorded before the strip is taken, so a crash leaves a record the next start removes. Every release path
/// (switch off, Game Mode, quit, process exit, an unhandled exception) ends in <see cref="ReleaseAll"/>, which is
/// idempotent and may run on any thread.
/// </summary>
public sealed class AppBarRegistry(IAppBarShell shell, IAppBarMarkers markers) : IDisposable
{
    private readonly object _gate = new();
    private readonly Dictionary<nint, (ShellRect Monitor, int Height, AppBarEdge Edge)> _bars = [];

    // What an earlier run recorded, kept in every save until it is cleaned up, so a reservation made before the
    // cleanup cannot overwrite the record of one that run left behind.
    private readonly List<long> _stale = [.. markers.Load()];

    /// <summary>How many bars hold a reservation now.</summary>
    public int Count
    {
        get
        {
            lock (_gate)
            {
                return _bars.Count;
            }
        }
    }

    /// <summary>Whether <paramref name="window"/> holds a reservation.</summary>
    public bool IsReserved(nint window)
    {
        lock (_gate)
        {
            return _bars.ContainsKey(window);
        }
    }

    /// <summary>Reserves a strip <paramref name="height"/> pixels thick along <paramref name="edge"/> of <paramref name="monitor"/>
    /// (the top by default) for <paramref name="window"/>; returns the strip the shell settled on, or null when it refused.</summary>
    public ShellRect? Reserve(nint window, ShellRect monitor, int height, uint callbackMessage, AppBarEdge edge = AppBarEdge.Top)
    {
        if (window == 0 || height <= 0)
        {
            return null;
        }
        lock (_gate)
        {
            if (!_bars.ContainsKey(window))
            {
                if (!shell.New(window, callbackMessage))
                {
                    AppLog.Warn("appbar not registered");
                    return null;
                }
                _bars[window] = (monitor, height, edge);
                // Recorded before the strip is taken: a crash from here on leaves a handle the next start removes.
                SaveLocked();
            }
            _bars[window] = (monitor, height, edge);
            return PlaceLocked(window, monitor, height, edge);
        }
    }

    /// <summary>Settles <paramref name="window"/>'s strip again (the shell said another bar or the taskbar moved);
    /// null when it holds none.</summary>
    public ShellRect? Reposition(nint window)
    {
        lock (_gate)
        {
            return _bars.TryGetValue(window, out var bar) ? PlaceLocked(window, bar.Monitor, bar.Height, bar.Edge) : null;
        }
    }

    /// <summary>Gives <paramref name="window"/>'s strip back; nothing happens when it holds none.</summary>
    public void Release(nint window)
    {
        lock (_gate)
        {
            if (!_bars.Remove(window))
            {
                return;
            }
            shell.Remove(window);
            SaveLocked();
        }
    }

    /// <summary>Gives every strip back; safe to call any number of times, from any thread.</summary>
    public void ReleaseAll()
    {
        lock (_gate)
        {
            if (_bars.Count == 0)
            {
                return;
            }
            foreach (var window in _bars.Keys)
            {
                shell.Remove(window);
            }
            _bars.Clear();
            SaveLocked();
        }
    }

    /// <summary>Removes the reservations a previous run recorded and never gave back (it crashed or was killed);
    /// returns how many. Handles this run holds are kept.</summary>
    public int CleanupStale()
    {
        lock (_gate)
        {
            var stale = _stale.Concat(markers.Load()).Where(h => !_bars.ContainsKey((nint)h)).Distinct().ToList();
            _stale.Clear();
            foreach (var handle in stale)
            {
                // ABM_REMOVE matches the handle in the shell's list and always succeeds, also for a window gone.
                shell.Remove((nint)handle);
            }
            SaveLocked();
            if (stale.Count > 0)
            {
                AppLog.Info(string.Create(CultureInfo.InvariantCulture, $"appbar stale reservations removed count={stale.Count}"));
            }
            return stale.Count;
        }
    }

    /// <inheritdoc />
    public void Dispose() => ReleaseAll();

    /// <summary>The strip the shell approves for a top bar: proposed across the monitor's top, the shell's answer
    /// kept for the edges it moved, the height always the bar's own.</summary>
    public static ShellRect Settle(ShellRect answer, int height) => Settle(answer, height, AppBarEdge.Top);

    /// <summary>The strip the shell approves on <paramref name="edge"/>: the shell's answer kept for the edges it moved,
    /// the thickness always the bar's own, measured from the edge side of the answer.</summary>
    public static ShellRect Settle(ShellRect answer, int thickness, AppBarEdge edge) => edge switch
    {
        AppBarEdge.Bottom => new(answer.X, answer.Bottom - thickness, answer.Width, thickness),
        AppBarEdge.Left => new(answer.X, answer.Y, thickness, answer.Height),
        AppBarEdge.Right => new(answer.Right - thickness, answer.Y, thickness, answer.Height),
        _ => new(answer.X, answer.Y, answer.Width, thickness),
    };

    /// <summary>The first proposal for a strip <paramref name="thickness"/> pixels thick along <paramref name="edge"/>.</summary>
    public static ShellRect Proposal(ShellRect monitor, int thickness, AppBarEdge edge) => edge switch
    {
        AppBarEdge.Bottom => new(monitor.X, monitor.Bottom - thickness, monitor.Width, thickness),
        AppBarEdge.Left => new(monitor.X, monitor.Y, thickness, monitor.Height),
        AppBarEdge.Right => new(monitor.Right - thickness, monitor.Y, thickness, monitor.Height),
        _ => new(monitor.X, monitor.Y, monitor.Width, thickness),
    };

    private ShellRect PlaceLocked(nint window, ShellRect monitor, int height, AppBarEdge edge)
    {
        var queried = Settle(shell.QueryPos(window, Proposal(monitor, height, edge), edge), height, edge);
        return Settle(shell.SetPos(window, queried, edge), height, edge);
    }

    private void SaveLocked() => markers.Save([.. _stale.Concat(_bars.Keys.Select(h => (long)h)).Distinct()]);
}
