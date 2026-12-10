using System.Diagnostics;
using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Files;

/// <summary>
/// The app's half of the file index: load, watch, then scan; the scan triggers; what each status and
/// error means; the one gate every batch passes; and the stop order (watches, then the funnel, then the
/// core). Runs on the UI thread except <see cref="Deliver"/>, which the funnel thread calls.
/// </summary>
public sealed class FileIndexController
{
    /// <summary>How long a quit waits for the funnel's last batch.</summary>
    public static readonly TimeSpan DrainLimit = TimeSpan.FromSeconds(1);

    private readonly ICoreClient _core;
    private readonly IWatchSource _watch;
    private readonly IChangeFunnel? _funnel;
    private readonly Func<string?> _home;
    private readonly Action<string> _timing;
    private readonly FilesStatus _status;
    private bool _started;
    private volatile bool _stopped;
    private volatile bool _cancelled;
    private bool _truncatedSeen;
    private bool _awaitingLoad;
    private bool _planStarting;
    private ScanReason? _pendingReason;
    private bool _scanAsked;
    private bool _scanFailed;
    private int _generation;

    /// <summary>A controller over the core, a watch source and its funnel.</summary>
    /// <param name="core">The core's file calls and settings.</param>
    /// <param name="watch">What follows changes.</param>
    /// <param name="funnel">The batching thread, or null while nothing feeds batches.</param>
    /// <param name="status">The lines the Files page and the tray read.</param>
    /// <param name="home">The home folder the core resolves "~" to.</param>
    /// <param name="timing">Timing lines (clocks and counts only); a no-op outside timing mode.</param>
    public FileIndexController(ICoreClient core, IWatchSource watch, IChangeFunnel? funnel, FilesStatus status, Func<string?> home, Action<string> timing)
    {
        _core = core;
        _watch = watch;
        _funnel = funnel;
        _status = status;
        _home = home;
        _timing = timing;
    }

    /// <summary>The roots and rules the current plan was built from.</summary>
    public RootSet Roots { get; private set; } = new([], 0, 0);

    /// <summary>The rules the current plan was built from.</summary>
    public SkipRules Rules { get; private set; } = new([], true);

    /// <summary>Whether the funnel may still call the core.</summary>
    public bool Feeding => !_stopped && !_cancelled;

    /// <summary>Reads the roots and rules, starts the watches, and scans once they report started.</summary>
    public void Start()
    {
        if (_started)
        {
            return;
        }
        _started = true;
        ReadSettings();
        StartPlan(ScanReason.Start);
    }

    /// <summary>A [files] change (also a hand edit): new roots and rules, a new plan, then one scan.</summary>
    public void OnSettingsChanged(string section)
    {
        if (section != "files" || !_started || _stopped)
        {
            return;
        }
        ReadSettings();
        StartPlan(ScanReason.Settings);
    }

    /// <summary>Rebuild on the Files page: a scan and nothing else.</summary>
    public void Rebuild()
    {
        if (!_stopped)
        {
            Scan(ScanReason.User);
        }
    }

    /// <summary>The PC woke: the watch path recreates what stopped and asks for one full scan.</summary>
    public void OnResume()
    {
        if (_started && !_stopped)
        {
            _watch.OnResume();
        }
    }

    /// <summary>A session change; the watch path decides what it costs.</summary>
    public void OnSessionChanged(SessionChange change)
    {
        if (_started && !_stopped)
        {
            _watch.OnSessionChanged(change);
        }
    }

    /// <summary>The core's progress; on the UI thread.</summary>
    public void OnProgress(IndexStatus status)
    {
        _status.OnProgress(status);
        if (status.IsTruncated != _truncatedSeen)
        {
            _truncatedSeen = status.IsTruncated;
            if (status.IsTruncated)
            {
                AppLog.Warn($"files truncated entries={status.Entries}");
            }
        }
        _timing($"files status state={(uint)status.State} entries={status.Entries} scanned={status.Scanned} skipped={status.Skipped} flags={Flags(status)} t={Stopwatch.GetTimestamp()}");
        if (_stopped)
        {
            return;
        }
        _watch.OnIndexStatus(status);
        if (status.State == IndexState.Scanning)
        {
            return;
        }
        // Until the watches report started nothing scans: the started callback reads the status itself.
        if (_planStarting)
        {
            return;
        }
        if (_awaitingLoad && status.State != IndexState.Loading)
        {
            _awaitingLoad = false;
            Decide(_pendingReason ?? ScanReason.Start, status);
            return;
        }
        if (status.State == IndexState.Ready || status.State == IndexState.Empty)
        {
            var mine = _scanAsked;
            _scanAsked = false;
            // After a scan that ended with an error nothing scans on its own again: the next real
            // trigger (a start, a settings change, Rebuild, a lost-events signal) does.
            if (_scanFailed)
            {
                return;
            }
            if (!mine && (status.State == IndexState.Empty || status.IsStale))
            {
                Scan(status.State == IndexState.Empty ? ScanReason.Empty : ScanReason.Stale);
            }
        }
    }

    /// <summary>A core error; true when it was the index's.</summary>
    public bool OnError(FlashException error)
    {
        if (!_status.OnError(error))
        {
            return false;
        }
        _scanFailed = true;
        AppLog.Warn($"files error kind={error.Kind} number={FilesStatus.ErrorNumber(error)}");
        return true;
    }

    /// <summary>One batch from the funnel thread. A refused batch costs one full rescan, so nothing is
    /// lost silently; a closing core stops the feeding. Returns the records the core skipped.</summary>
    public int Deliver(IReadOnlyList<FileChange> batch)
    {
        if (!Feeding || batch.Count == 0)
        {
            return 0;
        }
        try
        {
            return _core.FilesChanged(batch, 0);
        }
        catch (FlashException e) when (e.Kind == FlashErrorKind.Cancelled)
        {
            _cancelled = true;
            return 0;
        }
        catch (FlashException e) when (e.Kind == FlashErrorKind.InvalidArgument)
        {
            AppLog.Error($"files batch refused kind={e.Kind} records={batch.Count}");
            _timing($"files refused records={batch.Count} t={Stopwatch.GetTimestamp()}");
            try
            {
                _ = _core.FilesChanged([new FileChange(FileChangeKind.RescanAll, false, "", "")], 0);
            }
            catch (FlashException again)
            {
                AppLog.Error($"files rescan not queued kind={again.Kind}");
            }
            return 0;
        }
    }

    /// <summary>The quit order's files part: every watch disposed, then the funnel drained within
    /// <see cref="DrainLimit"/>; the core is freed after this returns.</summary>
    public void Stop()
    {
        if (_stopped)
        {
            return;
        }
        _watch.Stop();
        var cut = _funnel?.DrainAndStop(DrainLimit) ?? 0;
        _stopped = true;
        if (cut > 0)
        {
            AppLog.Warn($"files quit cut={cut}");
        }
    }

    private void ReadSettings()
    {
        var fragment = Read("files.roots");
        var roots = fragment is null ? null : Settings.Toml.StringArray(fragment);
        if (roots is null)
        {
            AppLog.Warn("files roots not read");
        }
        Roots = EffectiveRoots.Resolve(roots ?? [], _home());
        var skip = Read("files.skip");
        if (skip is not null && Settings.Toml.StringArray(skip) is null)
        {
            AppLog.Warn("files skip names not read");
        }
        Rules = SkipRules.FromSettings(skip, Read("files.skip_hidden"));
    }

    private string? Read(string key)
    {
        try
        {
            return _core.GetSetting(key);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"files setting not read kind={e.Kind}");
            return null;
        }
    }

    // The watches start before the scan is asked for, so no change falls between the walk and the watch.
    private void StartPlan(ScanReason reason)
    {
        var generation = ++_generation;
        _planStarting = true;
        _watch.Start(Roots, Rules, () =>
        {
            if (generation != _generation || _stopped)
            {
                return;
            }
            _planStarting = false;
            var status = ReadStatus();
            if (status is null)
            {
                return;
            }
            if (status.Value.State == IndexState.Loading)
            {
                _awaitingLoad = true;
                _pendingReason = reason;
                return;
            }
            Decide(reason, status.Value);
        });
    }

    private void Decide(ScanReason reason, IndexStatus status) =>
        Scan(status.State == IndexState.Empty ? ScanReason.Empty : status.IsStale && reason == ScanReason.Start ? ScanReason.Stale : reason);

    private IndexStatus? ReadStatus()
    {
        try
        {
            return _core.GetIndexStatus();
        }
        catch (FlashException e)
        {
            AppLog.Warn($"files status not read kind={e.Kind}");
            return null;
        }
    }

    private void Scan(ScanReason reason)
    {
        try
        {
            _core.ScanFiles();
            _scanAsked = true;
            _scanFailed = false;
            _timing($"files scan reason={reason.ToString().ToLowerInvariant()} t={Stopwatch.GetTimestamp()}");
        }
        catch (FlashException e)
        {
            AppLog.Warn($"files scan not asked kind={e.Kind}");
        }
    }

    private static uint Flags(IndexStatus s) =>
        (s.IsStale ? 1u : 0) | (s.WasDiscarded ? 2u : 0) | (s.IsTruncated ? 4u : 0);
}
