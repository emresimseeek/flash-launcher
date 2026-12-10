using System.Collections.Concurrent;
using System.Diagnostics;
using Flash.Kit.Apps;
using Flash.Kit.Support;

namespace Flash.Kit.Icons;

/// <summary>What one icon pass did.</summary>
public sealed record IconPassResult(IReadOnlyDictionary<string, string> Files, int Drawn, int Failed, double Ms, bool Disabled, int Rechecked = 0, IReadOnlyList<string>? Replaced = null);

/// <summary>
/// The icon worker: one STA thread at the lowest priority that owns the icon cache. Each pass gets an
/// immutable list of entries and posts back the icon file of every entry that has one.
/// </summary>
public sealed class IconPass : IDisposable
{
    private readonly BlockingCollection<(IReadOnlyList<AppEntry> Entries, Action<IconPassResult> Done)> _requests = [];
    private readonly Thread _thread;
    private readonly Action<Action> _post;

    /// <param name="createCache">Builds the cache on the worker thread, where its renderer lives.</param>
    /// <param name="post">Runs work on the UI thread.</param>
    public IconPass(Func<IconCache> createCache, Action<Action> post)
    {
        _post = post;
        _thread = new Thread(() => Loop(createCache)) { IsBackground = true, Name = "icons", Priority = ThreadPriority.Lowest };
        _thread.SetApartmentState(ApartmentState.STA);
        _thread.Start();
    }

    /// <summary>Queues a pass over <paramref name="entries"/>.</summary>
    public void Request(IReadOnlyList<AppEntry> entries, Action<IconPassResult> done) => _requests.Add((entries, done));

    private void Loop(Func<IconCache> createCache)
    {
        var cache = createCache();
        foreach (var (entries, done) in _requests.GetConsumingEnumerable())
        {
            var watch = Stopwatch.StartNew();
            var drawn = cache.Drawn;
            var failed = cache.Failures;
            var rechecked = cache.Rechecked;
            var files = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
            foreach (var entry in entries)
            {
                if (cache.Ensure(entry) is { } path)
                {
                    files[entry.Id] = path;
                }
            }
            var result = new IconPassResult(files, cache.Drawn - drawn, cache.Failures - failed, watch.Elapsed.TotalMilliseconds, cache.Disabled, cache.Rechecked - rechecked, cache.TakeReplaced());
            _post(() => done(result));
        }
    }

    /// <summary>Stops taking passes and waits a bounded time for the running one.</summary>
    public void Dispose()
    {
        _requests.CompleteAdding();
        if (!_thread.Join(TimeSpan.FromSeconds(2)))
        {
            AppLog.Warn("icon worker still busy at quit");
            return;
        }
        _requests.Dispose();
    }
}
