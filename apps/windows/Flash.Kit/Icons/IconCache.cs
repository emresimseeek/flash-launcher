using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Icons;

/// <summary>Draws one app's icon into a PNG file; returns an HRESULT (0 when the file was written).</summary>
public interface IIconRenderer
{
    /// <summary>Renders <paramref name="id"/>'s icon at <paramref name="pixels"/> into <paramref name="path"/>.</summary>
    int Render(string id, int pixels, string path);
}

/// <summary>
/// The icon files on disk, used only on the icon worker. The folder is listed once; an icon is drawn
/// only when its file (id, version, size, theme) is missing; older versions of the same id are deleted
/// by exact name, never by pattern. A failed draw is not retried until the entry's icon version changes,
/// and a folder that cannot be written turns the pass off for the rest of the run.
/// </summary>
public sealed class IconCache
{
    private readonly string _folder;
    private readonly IIconRenderer _renderer;
    private readonly int _pixels;
    private readonly bool _dark;
    private readonly HashSet<string> _files = new(StringComparer.OrdinalIgnoreCase);
    private readonly HashSet<string> _failed = new(StringComparer.OrdinalIgnoreCase);
    private readonly List<string> _replaced = [];

    // The folder itself cannot take files: E_ACCESSDENIED and HRESULT_FROM_WIN32(ERROR_DISK_FULL).
    private const int AccessDenied = unchecked((int)0x80070005);
    private const int DiskFull = unchecked((int)0x80070070);

    /// <summary>Lists <paramref name="folder"/> once; the renderer draws missing icons at <paramref name="pixels"/>.</summary>
    public IconCache(string folder, IIconRenderer renderer, int pixels, bool dark)
    {
        _folder = folder;
        _renderer = renderer;
        _pixels = pixels;
        _dark = dark;
        try
        {
            Directory.CreateDirectory(folder);
            foreach (var file in Directory.EnumerateFiles(folder, "*.png"))
            {
                _files.Add(Path.GetFileName(file));
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Disable(e);
        }
    }

    /// <summary>Whether the pass is off because the folder cannot be written.</summary>
    public bool Disabled { get; private set; }

    /// <summary>Icons drawn so far.</summary>
    public int Drawn { get; private set; }

    /// <summary>Draws that failed so far.</summary>
    public int Failures { get; private set; }

    /// <summary>Icons of entries with an unknown version drawn again to check them, so far.</summary>
    public int Rechecked { get; private set; }

    /// <summary>Paths whose picture a recheck replaced under the same name, since the last call.</summary>
    public IReadOnlyList<string> TakeReplaced()
    {
        var replaced = _replaced.ToList();
        _replaced.Clear();
        return replaced;
    }

    /// <summary>The file for <paramref name="entry"/> at this cache's size and theme.</summary>
    public string FileFor(AppEntry entry) => IconNames.File(entry.Id, entry.IconVersion, _pixels, _dark);

    /// <summary>The full path of an existing icon file for <paramref name="entry"/>, or null (the slot stays empty).</summary>
    public string? Existing(AppEntry entry)
    {
        var name = FileFor(entry);
        return _files.Contains(name) ? Path.Combine(_folder, name) : null;
    }

    /// <summary>Makes sure <paramref name="entry"/>'s icon file exists; returns its path, or null.</summary>
    public string? Ensure(AppEntry entry)
    {
        if (Disabled)
        {
            return null;
        }
        var name = FileFor(entry);
        if (_files.Contains(name))
        {
            // No version says whether this icon changed, so it is drawn again and compared.
            return entry.IconVersionUnknown ? Recheck(entry, name) : Path.Combine(_folder, name);
        }
        if (_failed.Contains(name))
        {
            return null;
        }
        var path = Path.Combine(_folder, name);
        var hr = _renderer.Render(entry.Id, _pixels, path);
        if (hr is AccessDenied or DiskFull)
        {
            DisableAfterWriteFailure(hr);
            return null;
        }
        if (hr != 0)
        {
            Failures++;
            _failed.Add(name);
            AppLog.Warn($"icon not drawn hr=0x{hr:X8}");
            return null;
        }
        Drawn++;
        _files.Add(name);
        DeleteOlder(entry.Id, name);
        return path;
    }

    // Drawn beside the file and swapped in only when the picture differs, so an unchanged icon costs a
    // draw but never a write, and a changed one keeps its name (the caller drops its decoded copy).
    private string? Recheck(AppEntry entry, string name)
    {
        var path = Path.Combine(_folder, name);
        var fresh = path + ".tmp";
        Rechecked++;
        var hr = _renderer.Render(entry.Id, _pixels, fresh);
        if (hr is AccessDenied or DiskFull)
        {
            DisableAfterWriteFailure(hr);
            return path;
        }
        try
        {
            if (hr != 0)
            {
                Failures++;
                AppLog.Warn($"icon not checked hr=0x{hr:X8}");
                return path;
            }
            if (!File.ReadAllBytes(fresh).AsSpan().SequenceEqual(File.ReadAllBytes(path)))
            {
                File.Move(fresh, path, overwrite: true);
                _replaced.Add(path);
            }
            return path;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"icon not checked hr=0x{e.HResult:X8}");
            return path;
        }
        finally
        {
            TryDelete(fresh);
        }
    }

    private static void TryDelete(string path)
    {
        try
        {
            File.Delete(path);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            AppLog.Warn($"icon scratch not deleted hr=0x{e.HResult:X8}");
        }
    }

    // The same id at another version, size or theme: deleted by its exact listed name.
    private void DeleteOlder(string id, string keep)
    {
        var prefix = IconNames.Prefix(id);
        foreach (var old in _files.Where(f => f.StartsWith(prefix, StringComparison.OrdinalIgnoreCase) && !string.Equals(f, keep, StringComparison.OrdinalIgnoreCase)).ToList())
        {
            try
            {
                File.Delete(Path.Combine(_folder, old));
                _files.Remove(old);
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                AppLog.Warn($"old icon not deleted hr=0x{e.HResult:X8}");
            }
        }
    }

    private void Disable(Exception e)
    {
        Disabled = true;
        AppLog.Warn($"icon cache off hr=0x{e.HResult:X8}");
    }

    /// <summary>The renderer could not write into the folder at all: the pass stops for this run.</summary>
    public void DisableAfterWriteFailure(int hr)
    {
        if (!Disabled)
        {
            Disabled = true;
            AppLog.Warn($"icon cache off hr=0x{hr:X8}");
        }
    }
}

/// <summary>
/// Decoded icons in memory, keyed by the full file name: a new icon version or theme is another name,
/// so an update always misses and loads the new file.
/// </summary>
public sealed class IconMemory<T>(int capacity) where T : class
{
    private readonly Dictionary<string, T> _items = new(StringComparer.OrdinalIgnoreCase);
    private readonly Queue<string> _order = new();

    /// <summary>Drops <paramref name="path"/>'s decoded copy: its file was replaced under the same name.</summary>
    public void Forget(string path) => _ = _items.Remove(path);

    /// <summary>The decoded icon for <paramref name="path"/>, loading it once with <paramref name="load"/>.</summary>
    public T Get(string path, Func<string, T> load)
    {
        if (_items.TryGetValue(path, out var hit))
        {
            return hit;
        }
        var item = load(path);
        _items[path] = item;
        _order.Enqueue(path);
        while (_order.Count > capacity)
        {
            _ = _items.Remove(_order.Dequeue());
        }
        return item;
    }
}
