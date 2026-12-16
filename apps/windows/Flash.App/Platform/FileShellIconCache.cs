using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.Platform;

/// <summary>
/// Non-blocking Windows shell icon cache for File Search rows and the File Preview inspector.
/// Icons are keyed by lowercase extension (or <c>folder</c> for directories, or path hash for
/// per-file icon types like <c>.exe</c>/<c>.lnk</c>/<c>.ico</c>) and rendered as PNGs on a
/// short-lived STA worker thread so arrow-key scrolling and search never stall the UI thread.
/// </summary>
internal sealed class FileShellIconCache
{
    private static readonly HashSet<string> _perFileExtensions = new(StringComparer.OrdinalIgnoreCase)
    {
        ".exe", ".lnk", ".ico", ".url", ".appref-ms",
    };

    private readonly string _folder;
    private readonly int _pixels;
    private readonly DispatcherQueue _ui;
    private readonly Action _onIconsReady;
    private readonly ConcurrentDictionary<string, string?> _cache = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentDictionary<string, byte> _queued = new(StringComparer.OrdinalIgnoreCase);
    private readonly ConcurrentQueue<(string CacheKey, string SamplePath, string TargetFile)> _work = new();
    private int _workerRunning;
    private bool _folderReady;

    public FileShellIconCache(string cacheRoot, int pixels, DispatcherQueue ui, Action onIconsReady)
    {
        _folder = Path.Combine(cacheRoot, "filetypes");
        _pixels = Math.Max(pixels, 32);
        _ui = ui;
        _onIconsReady = onIconsReady;
    }

    /// <summary>
    /// Returns the cached PNG path for <paramref name="fullPath"/> immediately if available;
    /// otherwise queues a background STA render and returns null (row uses its badge fallback meanwhile).
    /// </summary>
    public string? TryGetOrQueue(string fullPath, bool isFolder)
    {
        if (string.IsNullOrWhiteSpace(fullPath) || !Path.IsPathFullyQualified(fullPath))
        {
            return null;
        }
        var key = CacheKeyFor(fullPath, isFolder);
        if (_cache.TryGetValue(key, out var cached))
        {
            return cached;
        }
        var target = Path.Combine(_folder, $"{key}_{_pixels}.png");
        if (File.Exists(target))
        {
            _cache[key] = target;
            return target;
        }
        if (_queued.TryAdd(key, 0))
        {
            _work.Enqueue((key, fullPath, target));
            StartWorker();
        }
        return null;
    }

    /// <summary>Looks up an already-cached icon path without touching disk or queueing work.</summary>
    public string? TryGetCached(string fullPath, bool isFolder)
    {
        if (string.IsNullOrWhiteSpace(fullPath) || !Path.IsPathFullyQualified(fullPath))
        {
            return null;
        }
        var key = CacheKeyFor(fullPath, isFolder);
        return _cache.GetValueOrDefault(key);
    }

    private void StartWorker()
    {
        if (Interlocked.Exchange(ref _workerRunning, 1) != 0)
        {
            return;
        }
        var thread = new Thread(Work) { IsBackground = true, Name = "Flash file shell icons" };
        thread.SetApartmentState(ApartmentState.STA);
        thread.Start();
    }

    private void Work()
    {
        using var renderer = new ShellIconSource();
        while (true)
        {
            var drawn = false;
            while (_work.TryDequeue(out var job))
            {
                try
                {
                    if (!_folderReady)
                    {
                        Directory.CreateDirectory(_folder);
                        _folderReady = true;
                    }
                    if (File.Exists(job.TargetFile))
                    {
                        _cache[job.CacheKey] = job.TargetFile;
                        drawn = true;
                        continue;
                    }
                    var hr = renderer.RenderFilePath(job.SamplePath, _pixels, job.TargetFile);
                    if (hr == 0 && File.Exists(job.TargetFile))
                    {
                        _cache[job.CacheKey] = job.TargetFile;
                        drawn = true;
                    }
                    else
                    {
                        _cache[job.CacheKey] = null;
                    }
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    _cache[job.CacheKey] = null;
                    AppLog.Info($"file shell icon skipped type={e.GetType().Name}");
                }
                finally
                {
                    _ = _queued.TryRemove(job.CacheKey, out _);
                }
            }
            if (drawn)
            {
                _ = _ui.TryEnqueue(() => _onIconsReady());
            }
            _ = Interlocked.Exchange(ref _workerRunning, 0);
            if (_work.IsEmpty || Interlocked.Exchange(ref _workerRunning, 1) == 1)
            {
                return;
            }
        }
    }

    private static string CacheKeyFor(string fullPath, bool isFolder)
    {
        if (isFolder)
        {
            return "folder";
        }
        var ext = Path.GetExtension(fullPath);
        if (string.IsNullOrEmpty(ext))
        {
            return "noext";
        }
        if (_perFileExtensions.Contains(ext))
        {
            var hash = SHA256.HashData(Encoding.UTF8.GetBytes(fullPath.ToLowerInvariant()));
            return "file_" + Convert.ToHexString(hash.AsSpan(0, 8)).ToLowerInvariant();
        }
        var clean = new StringBuilder("ext_", ext.Length + 4);
        foreach (var ch in ext.TrimStart('.').ToLowerInvariant())
        {
            clean.Append(char.IsLetterOrDigit(ch) ? ch : '_');
        }
        return clean.ToString();
    }
}
