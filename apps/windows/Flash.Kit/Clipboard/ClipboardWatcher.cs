using System.Text;
using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.Kit.Clipboard;

/// <summary>The watcher's state as the Clipboard page and the tray show it.</summary>
public enum WatcherState
{
    /// <summary>Not started yet.</summary>
    NotStarted,
    /// <summary>Watching.</summary>
    On,
    /// <summary>Started with the watchers switched off.</summary>
    Off,
    /// <summary>The listener could not be added.</summary>
    ListenerFailed,
    /// <summary>The window station gives no clipboard access (the sequence number is 0).</summary>
    NoAccess,
}

/// <summary>
/// Turns clipboard updates into copies for the core (clipboard thread). An update records its moment
/// and source and starts a quiet window; a further update restarts it, so one copy that arrives as
/// several updates is read once. The skip rules run before any content is read; the read copies bytes
/// out and closes the clipboard at once; conversion and the core call run on the capture worker.
/// Content that was on the clipboard before the start is never read.
/// </summary>
public sealed class ClipboardWatcher(
    IClipboardIo io,
    Func<ClipFormats> ids,
    OwnWrites own,
    ISourceApp source,
    IUiTimers timers,
    Action<CapturedClip> submit)
{
    /// <summary>The quiet window after the last update.</summary>
    public static readonly TimeSpan QuietWindow = TimeSpan.FromMilliseconds(100);

    /// <summary>The largest text kept.</summary>
    public const long MaxText = 10L << 20;

    /// <summary>The largest image format read, and the largest PNG kept.</summary>
    public const long MaxImage = 50L << 20;

    /// <summary>The largest file list block read.</summary>
    public const long MaxFileList = 16L << 20;

    private const int OpenTries = 5;
    private static readonly TimeSpan _openGap = TimeSpan.FromMilliseconds(5);

    private IReadOnlySet<string> _ignored = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
    private CaptureFormats? _formats;
    private IDisposable? _quiet;
    private long _updateStamp;
    private string? _updateSource;

    /// <summary>The state.</summary>
    public WatcherState State { get; private set; } = WatcherState.NotStarted;

    /// <summary>The error number when the listener failed.</summary>
    public int Error { get; private set; }

    /// <summary>The sequence number seen last (at start or at the last update).</summary>
    public uint LastSequence { get; private set; }

    /// <summary>The source identity read when the last update arrived, with that update's sequence number.
    /// Later the owner may be gone and the foreground is Flash itself, so a reader of the same item asks here
    /// first.</summary>
    public (uint Sequence, string? Identity) LastSource { get; private set; }

    /// <summary>How many captures ran.</summary>
    public int Captures { get; private set; }

    /// <summary>The registered capture formats.</summary>
    public CaptureFormats Formats => _formats ??= CaptureFormats.Register(io);

    /// <summary>Starts watching after the listener was added; reads nothing but the sequence number.</summary>
    public WatcherState Start()
    {
        LastSequence = io.Sequence();
        State = LastSequence == 0 ? WatcherState.NoAccess : WatcherState.On;
        return State;
    }

    /// <summary>The listener could not be added: the watcher stays off with the error.</summary>
    public void Failed(int error)
    {
        Error = error;
        State = WatcherState.ListenerFailed;
    }

    /// <summary>The watchers are switched off for this run.</summary>
    public void SwitchedOff() => State = WatcherState.Off;

    /// <summary>The ignored identities (an AUMID or a lowercase exe name).</summary>
    public void SetIgnored(IEnumerable<string> identities) => _ignored = SkipRules.IgnoredSet(identities);

    /// <summary>A clipboard update: the moment and the source are read now, the content later.</summary>
    public void OnUpdate()
    {
        if (State != WatcherState.On)
        {
            return;
        }
        _updateStamp = TimingProbe.Now();
        _updateSource = source.Identity();
        LastSequence = io.Sequence();
        LastSource = (LastSequence, _updateSource);
        _quiet?.Dispose();
        _quiet = timers.Once(QuietWindow, () =>
        {
            _quiet = null;
            Capture();
        });
    }

    /// <summary>Runs a capture still waiting for its quiet window now (before a paste replaces the copy,
    /// or when the clipboard scope opens).</summary>
    public void CheckNow()
    {
        if (_quiet is null)
        {
            return;
        }
        _quiet.Dispose();
        _quiet = null;
        Capture();
    }

    /// <summary>Captures given up because a newer copy replaced the content before the clipboard opened.</summary>
    public int Superseded { get; private set; }

    /// <summary>Whether a capture waits for its quiet window.</summary>
    public bool Pending => _quiet is not null;

    private void Capture()
    {
        Captures++;
        var began = TimingProbe.Now();
        var stamp = _updateStamp;
        var from = _updateSource;
        _updateSource = null;
        CaptureFrom(stamp, began, from, RecheckRounds);
    }

    // How many times a capture starts over when the content moved while the clipboard was being opened.
    private const int RecheckRounds = 2;

    private void CaptureFrom(long stamp, long began, string? from, int rechecks)
    {
        var sequence = io.Sequence();
        var skipped = SkipRules.BeforeOpen(io, ids(), own, sequence);
        if (skipped != SkipReason.None)
        {
            submit(new CapturedClip { Skipped = skipped, UpdateStamp = stamp, CaptureStamp = began, ReadStamp = TimingProbe.Now() });
            return;
        }
        Open(OpenTries, () => Read(stamp, began, from, sequence, rechecks), () =>
            submit(new CapturedClip { Skipped = SkipReason.Timeout, UpdateStamp = stamp, CaptureStamp = began, ReadStamp = TimingProbe.Now() }));
    }

    private void Open(int tries, Action opened, Action failed)
    {
        if (io.Open())
        {
            opened();
            return;
        }
        if (tries > 1)
        {
            _ = timers.Once(_openGap, () => Open(tries - 1, opened, failed));
            return;
        }
        failed();
    }

    private void Read(long stamp, long began, string? from, uint checkedSequence, int rechecks)
    {
        var opened = TimingProbe.Now();
        if (io.Sequence() != checkedSequence)
        {
            // The content moved while the open was retried: the marker checks and the source belong to
            // what was there before, so nothing is read under them. A newer copy whose update is already
            // waiting is captured by that update. Otherwise the move may be a render of delayed data, which
            // comes with no update of its own, so the capture starts over: every check runs on what is
            // there now, and the source is read again.
            io.Close();
            Superseded++;
            if (_quiet is not null)
            {
                return;
            }
            if (rechecks > 0)
            {
                CaptureFrom(stamp, began, source.Identity(), rechecks - 1);
                return;
            }
            // Still moving after the last start-over: counted like a clipboard that never opened.
            submit(new CapturedClip { Skipped = SkipReason.Timeout, UpdateStamp = stamp, CaptureStamp = began, ReadStamp = TimingProbe.Now() });
            return;
        }
        CapturedClip clip;
        try
        {
            clip = ReadOpen(from);
        }
        finally
        {
            io.Close();
        }
        submit(new CapturedClip
        {
            Kind = clip.Kind,
            Content = clip.Content,
            Dib = clip.Dib,
            Bytes = clip.Bytes,
            Skipped = clip.Skipped,
            Source = from,
            UpdateStamp = stamp,
            CaptureStamp = began,
            OpenStamp = opened,
            ReadStamp = TimingProbe.Now(),
        });
    }

    private CapturedClip ReadOpen(string? from)
    {
        var history = SkipRules.History(io, ids());
        if (history != SkipReason.None)
        {
            return new CapturedClip { Skipped = history };
        }
        var ignored = SkipRules.Source(from, _ignored);
        if (ignored != SkipReason.None)
        {
            return new CapturedClip { Skipped = ignored };
        }
        var formats = Formats;
        if (io.Has(StandardFormats.HDrop))
        {
            var read = io.Read(StandardFormats.HDrop, MaxFileList, out var block);
            if (read == FormatRead.TooBig)
            {
                return new CapturedClip { Kind = "files", Skipped = SkipReason.TooBig };
            }
            if (read == FormatRead.Read)
            {
                var paths = DropFiles.Parse(block, out var tooMany);
                if (tooMany)
                {
                    return new CapturedClip { Kind = "files", Bytes = block.Length, Skipped = SkipReason.TooBig };
                }
                if (paths is { Count: > 0 })
                {
                    return new CapturedClip { Kind = "files", Content = new FilesClip(paths), Bytes = block.Length };
                }
            }
        }
        if (io.Has(StandardFormats.UnicodeText))
        {
            // Two more bytes than the cap for the terminating NUL of a text exactly at the cap.
            var read = io.Read(StandardFormats.UnicodeText, MaxText + 2, out var data);
            if (read == FormatRead.TooBig)
            {
                return new CapturedClip { Kind = "text", Skipped = SkipReason.TooBig };
            }
            if (read == FormatRead.Read)
            {
                var text = Encoding.Unicode.GetString(data);
                var end = text.IndexOf('\0', StringComparison.Ordinal);
                if (end >= 0)
                {
                    text = text[..end];
                }
                var html = Side(formats.Html);
                var rtf = Side(formats.Rtf);
                return new CapturedClip
                {
                    Kind = "text",
                    Content = new TextClip(text, html, rtf),
                    Bytes = data.Length + (html?.Length ?? 0) + (rtf?.Length ?? 0),
                };
            }
        }
        if (io.Has(formats.Png))
        {
            var read = io.Read(formats.Png, MaxImage, out var png);
            if (read == FormatRead.TooBig)
            {
                return new CapturedClip { Kind = "image", Skipped = SkipReason.TooBig };
            }
            if (read == FormatRead.Read)
            {
                return new CapturedClip { Kind = "image", Content = new ImageClip(png), Bytes = png.Length };
            }
        }
        if (io.Has(StandardFormats.DibV5))
        {
            var read = io.Read(StandardFormats.DibV5, MaxImage, out var dib);
            if (read == FormatRead.TooBig)
            {
                return new CapturedClip { Kind = "image", Skipped = SkipReason.TooBig };
            }
            if (read == FormatRead.Read)
            {
                return new CapturedClip { Kind = "image", Dib = dib, Bytes = dib.Length };
            }
        }
        return new CapturedClip { Kind = "unknown" };
    }

    // A rich side format over the text cap is dropped on its own; the plain text is still kept.
    private byte[]? Side(uint format) =>
        io.Has(format) && io.Read(format, MaxText, out var data) == FormatRead.Read ? data : null;
}

/// <summary>
/// The capture worker's step: converts a bitmap to PNG, hands the copy to the core and writes the
/// timing line (counts, kinds, buckets and clocks only).
/// </summary>
public sealed class CaptureProcessor(Action<ClipContent, string?> changed, Action<string> timingLine)
{
    /// <summary>Converts, passes on and reports one capture.</summary>
    public void Process(CapturedClip clip)
    {
        var skipped = clip.Skipped;
        var content = clip.Content;
        if (skipped == SkipReason.None && content is null && clip.Dib is { } dib)
        {
            var png = DibPng.Encode(dib);
            if (png is null)
            {
                // A bitmap form this does not read, or more pixels than the cap holds.
                skipped = (long)DibPixels(dib) * 4 > DibPng.MaxPixelBytes ? SkipReason.TooBig : SkipReason.None;
            }
            else if (png.Length > ClipboardWatcher.MaxImage)
            {
                skipped = SkipReason.TooBig;
            }
            else
            {
                content = new ImageClip(png);
            }
        }
        if (skipped == SkipReason.None && content is not null)
        {
            try
            {
                changed(content, clip.Source);
            }
            catch (FlashException e)
            {
                AppLog.Warn($"clip not kept kind={e.Kind}");
            }
        }
        var kind = skipped is SkipReason.Own or SkipReason.Marker or SkipReason.History0 or SkipReason.Ignored or SkipReason.Timeout ? "-" : clip.Kind;
        timingLine($"clip t_update={clip.UpdateStamp} t_capture={clip.CaptureStamp} t_open={clip.OpenStamp} t_read={clip.ReadStamp} t_done={TimingProbe.Now()} kind={kind} bytes={SizeBuckets.Of(clip.Bytes)} skipped={SkipRules.Word(skipped)}");
    }

    private static long DibPixels(ReadOnlySpan<byte> dib) =>
        dib.Length < 12 ? 0 : Math.Abs((long)BitConverter.ToInt32(dib[4..])) * Math.Abs((long)BitConverter.ToInt32(dib[8..]));
}
