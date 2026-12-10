namespace Flash.Kit.Apps;

/// <summary>A change signal from a watcher.</summary>
public abstract record AppSignal
{
    /// <summary>A package of <paramref name="FamilyName"/> was installed, updated, removed or changed state.</summary>
    /// <param name="FamilyName">The package's family name, or empty when the event did not give one.</param>
    /// <param name="IsComplete">Whether the operation has ended.</param>
    public sealed record Package(string FamilyName, bool IsComplete) : AppSignal;

    /// <summary>Something changed under a Start-menu folder.</summary>
    public sealed record Directory : AppSignal;

    /// <summary>A Start-menu watcher lost events (its buffer overflowed): only a full scan knows what changed.</summary>
    public sealed record Overflow : AppSignal;
}

/// <summary>The package and Start-menu change signals; raised on any thread.</summary>
public interface IAppWatchers
{
    /// <summary>A change happened; the handler only queues work.</summary>
    event Action<AppSignal>? Changed;

    /// <summary>Starts watching.</summary>
    void Start();

    /// <summary>Stops watching and releases every handle.</summary>
    void Stop();
}

/// <summary>One-shot timers whose callbacks run on the UI thread.</summary>
public interface IUiTimers
{
    /// <summary>Runs <paramref name="action"/> once after <paramref name="delay"/>; disposing cancels it.</summary>
    IDisposable Once(TimeSpan delay, Action action);
}

/// <summary>
/// Turns change signals into rescans (UI thread). Signals inside the quiet window give one rescan, at
/// most one is pending, and a signal during a rescan schedules exactly one more. Events for Flash's own
/// package never rescan: its own update is not an app-list change. The Start-menu stamps walk every
/// folder under both roots, so they are never read on the UI thread: a scan brings its own, and a wake
/// check asks <paramref name="readStamps"/>, which reads elsewhere and answers on the UI thread.
/// Package events name their family, so when every signal in a window is one of those, only those
/// families are read again (<paramref name="startPackageUpdate"/>); any other signal in the window,
/// or no such callback, gives the full scan, which covers the families too.
/// </summary>
public sealed class RescanScheduler(IUiTimers timers, Action startRescan, string ownFamilyName,
    Action<Action<IReadOnlyList<long>>> readStamps, Action<IReadOnlyCollection<string>>? startPackageUpdate = null)
{
    /// <summary>
    /// The quiet window. PowerToys Run waits 5 s after a Start-menu change "to allow for the installation
    /// process to finish" (Win32ProgramRepository.cs:54-55 at 9ddd86d), since an installer writes its
    /// shortcuts in several steps.
    /// </summary>
    public static readonly TimeSpan QuietWindow = TimeSpan.FromSeconds(5);

    /// <summary>The wait after resume or unlock before the Start-menu roots are compared.</summary>
    public static readonly TimeSpan WakeWait = TimeSpan.FromSeconds(5);

    private IDisposable? _quiet;
    private IDisposable? _wake;
    private bool _running;
    private bool _again;
    private IReadOnlyList<long> _stamps = [];
    private readonly HashSet<string> _families = new(StringComparer.OrdinalIgnoreCase);
    private bool _full;

    /// <summary>Full rescans started so far.</summary>
    public int Started { get; private set; }

    /// <summary>Package updates (reads of named families) started so far.</summary>
    public int PackageUpdates { get; private set; }

    /// <summary>A watcher signal.</summary>
    public void OnSignal(AppSignal signal)
    {
        if (signal is AppSignal.Package p && (!p.IsComplete || string.Equals(p.FamilyName, ownFamilyName, StringComparison.OrdinalIgnoreCase)))
        {
            return;
        }
        // Noted before the running check, so a signal that arrives during a run is not lost for the
        // run that follows it.
        if (signal is AppSignal.Package { FamilyName.Length: > 0 } package)
        {
            _ = _families.Add(package.FamilyName);
        }
        else
        {
            _full = true;
        }
        if (_running)
        {
            _again = true;
            return;
        }
        _quiet?.Dispose();
        _quiet = timers.Once(QuietWindow, Fire);
    }

    /// <summary>A rescan now, without the quiet window (a launch failed on an entry that may be gone).</summary>
    public void Now()
    {
        _full = true;
        if (_running)
        {
            _again = true;
            return;
        }
        _quiet?.Dispose();
        _quiet = null;
        Begin();
    }

    /// <summary>After resume or unlock: compare the Start-menu stamps after a wait, rescan only when they moved.</summary>
    public void OnWake()
    {
        if (_wake is not null)
        {
            return;
        }
        _wake = timers.Once(WakeWait, () =>
        {
            _wake = null;
            readStamps(now =>
            {
                if (!now.SequenceEqual(_stamps))
                {
                    Now();
                }
            });
        });
    }

    /// <summary>The rescan or package update the scheduler started has been applied; <paramref name="stamps"/>
    /// are the ones read before it (null when it never ran or was a package update, which keeps the last ones).</summary>
    public void Finished(IReadOnlyList<long>? stamps)
    {
        if (stamps is not null)
        {
            _stamps = stamps;
        }
        _running = false;
        if (_again)
        {
            _again = false;
            _quiet?.Dispose();
            _quiet = timers.Once(QuietWindow, Fire);
        }
    }

    /// <summary>The start-up scan ran outside the scheduler; its stamps are the baseline.</summary>
    public void Baseline(IReadOnlyList<long>? stamps) => _stamps = stamps ?? [];

    /// <summary>Stops every pending timer.</summary>
    public void Stop()
    {
        _quiet?.Dispose();
        _wake?.Dispose();
        _quiet = _wake = null;
    }

    private void Fire()
    {
        _quiet = null;
        if (_running)
        {
            _again = true;
            return;
        }
        Begin();
    }

    private void Begin()
    {
        _running = true;
        if (_full || startPackageUpdate is null || _families.Count == 0)
        {
            _full = false;
            _families.Clear();
            Started++;
            startRescan();
            return;
        }
        string[] families = [.. _families];
        _families.Clear();
        PackageUpdates++;
        startPackageUpdate(families);
    }
}
