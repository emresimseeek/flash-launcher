using System.Diagnostics;

namespace Flash.Kit.Files;

/// <summary>One thread that runs posted work in order and timed work when it falls due.</summary>
public interface IWorkLoop
{
    /// <summary>Runs <paramref name="work"/> on the loop after everything posted before it.</summary>
    void Post(Action work);

    /// <summary>Runs <paramref name="work"/> on the loop once <paramref name="delay"/> has passed; disposing
    /// the result before then cancels it.</summary>
    IDisposable After(TimeSpan delay, Action work);

    /// <summary>The loop's clock, in <see cref="Stopwatch"/> ticks.</summary>
    long Now { get; }
}

/// <summary>The loop on its own background thread. Work that throws is logged by count and the loop goes on,
/// so one bad event never stops the watch path.</summary>
public sealed class WorkLoop : IWorkLoop, IDisposable
{
    private readonly object _gate = new();
    private readonly Queue<Action> _queue = new();
    private readonly List<Timed> _timed = [];
    private readonly Thread _thread;
    private bool _stopping;

    /// <summary>Starts the thread.</summary>
    /// <param name="name">The thread's name (for a debugger; never logged).</param>
    /// <param name="failed">Called with the exception's type name when a piece of work throws.</param>
    public WorkLoop(string name, Action<string> failed)
    {
        Failed = failed;
        _thread = new Thread(Run) { IsBackground = true, Name = name };
        _thread.Start();
    }

    private Action<string> Failed { get; }

    /// <inheritdoc/>
    public long Now => Stopwatch.GetTimestamp();

    /// <summary>Whether the caller runs on the loop's own thread.</summary>
    public bool OnLoop => Environment.CurrentManagedThreadId == _thread.ManagedThreadId;

    /// <inheritdoc/>
    public void Post(Action work)
    {
        lock (_gate)
        {
            if (_stopping)
            {
                return;
            }
            _queue.Enqueue(work);
            Monitor.Pulse(_gate);
        }
    }

    /// <inheritdoc/>
    public IDisposable After(TimeSpan delay, Action work)
    {
        var timed = new Timed(this, Now + (long)(delay.TotalSeconds * Stopwatch.Frequency), work);
        lock (_gate)
        {
            if (!_stopping)
            {
                _timed.Add(timed);
                Monitor.Pulse(_gate);
            }
        }
        return timed;
    }

    /// <summary>Runs what is queued, then ends the thread; returns false when it did not end within
    /// <paramref name="limit"/>.</summary>
    public bool Stop(TimeSpan limit)
    {
        lock (_gate)
        {
            _stopping = true;
            _timed.Clear();
            Monitor.Pulse(_gate);
        }
        return OnLoop || _thread.Join(limit);
    }

    /// <inheritdoc/>
    public void Dispose() => _ = Stop(TimeSpan.FromSeconds(1));

    private void Cancel(Timed timed)
    {
        lock (_gate)
        {
            _ = _timed.Remove(timed);
        }
    }

    private void Run()
    {
        while (true)
        {
            Action? work = null;
            lock (_gate)
            {
                while (work is null)
                {
                    if (_queue.Count > 0)
                    {
                        work = _queue.Dequeue();
                        break;
                    }
                    if (_stopping)
                    {
                        return;
                    }
                    var now = Now;
                    var due = _timed.Count == 0 ? (Timed?)null : _timed.MinBy(t => t.Due);
                    if (due is not null && due.Due <= now)
                    {
                        _ = _timed.Remove(due);
                        work = due.Work;
                        break;
                    }
                    var wait = due is null ? Timeout.Infinite : (int)Math.Clamp((due.Due - now) * 1000 / Stopwatch.Frequency + 1, 1, int.MaxValue);
                    _ = Monitor.Wait(_gate, wait);
                }
            }
            try
            {
                work();
            }
            catch (Exception e)
            {
                Failed(e.GetType().Name);
            }
        }
    }

    private sealed class Timed(WorkLoop loop, long due, Action work) : IDisposable
    {
        public long Due { get; } = due;

        public Action Work { get; } = work;

        public void Dispose() => loop.Cancel(this);
    }
}
