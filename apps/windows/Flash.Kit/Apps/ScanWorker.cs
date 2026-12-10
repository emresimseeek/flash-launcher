using System.Collections.Concurrent;
using System.Diagnostics;
using Flash.Kit.Support;

namespace Flash.Kit.Apps;

/// <summary>One finished scan with its cost: the worker thread's own CPU time and the wall time, the
/// Start-menu root stamps read just before it (null when the scan never ran or read none), and the
/// Stopwatch timestamp when its work began (0 when it never ran), so the UI thread can time the work
/// up to its own end.</summary>
public sealed record TimedScan(AppScan Scan, long CpuNs, long WallNs, IReadOnlyList<long>? Stamps = null, long StartedAt = 0);

/// <summary>
/// The catalog worker: one thread below normal priority that runs the shell enumeration, so a slow or
/// hung shell call never blocks the UI thread. A scan past its time box is reported as timed out at
/// once and its late result is dropped. Package reads run on the same thread, in the same queue, so
/// they never overlap a full scan and share its time box.
/// </summary>
public sealed class ScanWorker : IDisposable
{
    private readonly IAppSource _source;
    private readonly IPackageSource? _packages;
    private readonly TimeSpan _timeBox;
    private readonly Action<Action> _post;
    private readonly Func<IReadOnlyList<long>> _stamps;
    private readonly BlockingCollection<Pending> _requests = [];
    private readonly Thread _thread;
    private Pending? _current;
    private int _stuckLogged;

    /// <param name="source">The enumeration.</param>
    /// <param name="timeBox">How long a scan may take, from its request, before it counts as failed.</param>
    /// <param name="post">Runs work on the UI thread (false when the app is shutting down).</param>
    /// <param name="apartment">The worker's COM apartment.</param>
    /// <param name="stamps">Reads the Start-menu root stamps; file-system work, so it runs here too.</param>
    /// <param name="packages">Reads named package families again, or null when only full scans run.</param>
    public ScanWorker(IAppSource source, TimeSpan timeBox, Action<Action> post, ApartmentState apartment,
        Func<IReadOnlyList<long>>? stamps = null, IPackageSource? packages = null)
    {
        _source = source;
        _packages = packages;
        _timeBox = timeBox;
        _post = post;
        _stamps = stamps ?? (() => []);
        _thread = new Thread(Loop) { IsBackground = true, Name = "catalog", Priority = ThreadPriority.BelowNormal };
        _thread.SetApartmentState(apartment);
        _thread.Start();
    }

    /// <summary>Queues one scan; <paramref name="done"/> runs on the UI thread with its result.</summary>
    /// <remarks>The time box starts here, not when the scan starts: behind a scan that hangs in a shell
    /// call, a queued request would otherwise wait forever and never report.</remarks>
    public void Request(Action<TimedScan> done) => _requests.Add(new Pending(this, _source.Scan, true, done));

    /// <summary>Queues one read of <paramref name="families"/> (null: every family); no Start-menu
    /// stamps are read for it. <paramref name="done"/> runs on the UI thread with its result.</summary>
    public void RequestPackages(IReadOnlyCollection<string>? families, Action<TimedScan> done)
    {
        var packages = _packages ?? throw new InvalidOperationException("this worker has no package source");
        _requests.Add(new Pending(this, cancel => packages.Read(families, cancel), false, done));
    }

    private void Loop()
    {
        foreach (var pending in _requests.GetConsumingEnumerable())
        {
            using (pending)
            {
                if (pending.Reported)
                {
                    // It timed out in the queue; a scan now would only bring an answer nobody waits for.
                    continue;
                }
                Volatile.Write(ref _current, pending);
                // Read before the scan, so a change made while it runs moves the stamps after it; and
                // outside the measured cost, which is the enumeration's own.
                IReadOnlyList<long>? stamps = null;
                try
                {
                    stamps = pending.ReadStamps ? _stamps() : null;
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    AppLog.Warn($"start menu stamps not read hr=0x{e.HResult:X8}");
                }
                var cpu = ThreadCpu.Now();
                var wall = Stopwatch.GetTimestamp();
                AppScan scan;
                try
                {
                    scan = pending.Work(pending.Token);
                }
                catch (Exception e) when (e is not OutOfMemoryException)
                {
                    // Kind and number only: a shell message can name an app or a path.
                    scan = new AppScan.Failed(e.HResult);
                }
                var cpuNs = (ThreadCpu.Now() - cpu) * 100;
                var wallNs = (long)Stopwatch.GetElapsedTime(wall).TotalNanoseconds;
                Volatile.Write(ref _current, null);
                _ = Interlocked.Exchange(ref _stuckLogged, 0);
                pending.Report(new TimedScan(scan, cpuNs, wallNs, stamps, wall));
            }
        }
    }

    // A request's box ran out while another scan still holds the worker: said once per stuck scan.
    private void TimedOutBehind(Pending pending)
    {
        if (Volatile.Read(ref _current) is { } running && running != pending && Interlocked.Exchange(ref _stuckLogged, 1) == 0)
        {
            AppLog.Warn("catalog worker stuck: a scan is still running past its time box");
        }
    }

    /// <summary>Stops taking requests and waits a bounded time for a running scan.</summary>
    public void Dispose()
    {
        _requests.CompleteAdding();
        if (!_thread.Join(TimeSpan.FromSeconds(2)))
        {
            // The background thread ends with the process; its queue stays alive until then.
            AppLog.Warn("catalog worker still busy at quit");
            return;
        }
        _requests.Dispose();
    }

    private sealed class Pending : IDisposable
    {
        private readonly ScanWorker _worker;
        private readonly Action<TimedScan> _done;
        private readonly Func<CancellationToken, AppScan> _work;
        private readonly bool _readStamps;
        private readonly CancellationTokenSource _cancel = new();
        private readonly Timer _box;
        private int _reported;

        public Pending(ScanWorker worker, Func<CancellationToken, AppScan> work, bool readStamps, Action<TimedScan> done)
        {
            _worker = worker;
            _work = work;
            _readStamps = readStamps;
            _done = done;
            _box = new Timer(_ => Expire(), null, worker._timeBox, Timeout.InfiniteTimeSpan);
        }

        public CancellationToken Token => _cancel.Token;

        public Func<CancellationToken, AppScan> Work => _work;

        public bool ReadStamps => _readStamps;

        public bool Reported => Volatile.Read(ref _reported) == 1;

        public void Report(TimedScan result)
        {
            if (Interlocked.Exchange(ref _reported, 1) == 0)
            {
                _worker._post(() => _done(result));
            }
        }

        private void Expire()
        {
            // Reported before the cancel, so a scan that ends because of the cancel cannot win.
            Report(new TimedScan(new AppScan.TimedOut(), 0, (long)_worker._timeBox.TotalMilliseconds * 1_000_000));
            _worker.TimedOutBehind(this);
            try
            {
                _cancel.Cancel();
            }
            catch (ObjectDisposedException)
            {
                // The scan ended right at the box and its token is gone: nothing left to cancel.
            }
        }

        public void Dispose()
        {
            _box.Dispose();
            _cancel.Dispose();
        }
    }
}
