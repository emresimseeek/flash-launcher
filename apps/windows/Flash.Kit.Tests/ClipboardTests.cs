using System.Text;
using Flash.Core;
using Flash.Kit.Clipboard;
using Flash.Kit.Launcher;
using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

internal sealed class FakeProcesses : IProcessLookup
{
    public uint Owner { get; set; } = 10;
    public uint Front { get; set; } = 20;
    public Dictionary<uint, string> Aumids { get; } = [];
    public Dictionary<uint, string> Exes { get; } = new() { [10] = "Copier.EXE", [20] = "front.exe" };
    public int OwnerReads { get; private set; }

    public uint OwnerProcess()
    {
        OwnerReads++;
        return Owner;
    }

    public uint ForegroundProcess() => Front;

    public string? Aumid(uint process) => Aumids.GetValueOrDefault(process);

    public string? ExeName(uint process) => Exes.GetValueOrDefault(process);
}

public sealed class ClipboardTests
{
    private readonly ClockedTimers _clock = new();
    private readonly FakeClipboard _io = new();
    private readonly OwnWrites _own = new();
    private readonly FakeProcesses _processes = new();
    private readonly List<CapturedClip> _captured = [];
    private readonly List<(ClipContent Content, string? Source)> _changed = [];
    private readonly List<string> _lines = [];
    private readonly ClipboardWatcher _watcher;
    private readonly ClipFormats _ids;

    public ClipboardTests()
    {
        _ids = ClipFormats.Register(_io);
        _watcher = new ClipboardWatcher(_io, () => _ids, _own, new SourceIdentity(_processes), _clock, _captured.Add);
        Assert.Equal(WatcherState.On, _watcher.Start());
    }

    private void Process()
    {
        var processor = new CaptureProcessor((c, s) => _changed.Add((c, s)), _lines.Add);
        foreach (var clip in _captured)
        {
            processor.Process(clip);
        }
        _captured.Clear();
    }

    private void Copy(string text, params (uint Format, byte[] Data)[] extra)
    {
        _io.UserCopies(text, extra);
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Process();
    }

    private static byte[] Dword(uint value) => BitConverter.GetBytes(value);

    [Fact]
    public void StartRecordsTheSequenceAndReadsNothing()
    {
        var io = new FakeClipboard();
        io.UserCopies("there before the start");
        io.Calls.Clear();
        var watcher = new ClipboardWatcher(io, () => ClipFormats.Register(io), _own, new SourceIdentity(_processes), _clock, _captured.Add);
        Assert.Equal(WatcherState.On, watcher.Start());
        Assert.Equal(io.Seq, watcher.LastSequence);
        Assert.Equal(["seq"], io.Calls);
        _clock.AdvanceMs(1000);
        Assert.Empty(_captured);
    }

    [Fact]
    public void NoClipboardAccessLeavesTheWatcherOff()
    {
        var io = new FakeClipboard { Seq = 0 };
        var watcher = new ClipboardWatcher(io, () => ClipFormats.Register(io), _own, new SourceIdentity(_processes), _clock, _captured.Add);
        Assert.Equal(WatcherState.NoAccess, watcher.Start());
        io.UserCopies("x");
        watcher.OnUpdate();
        _clock.AdvanceMs(200);
        Assert.Empty(_captured);
    }

    [Fact]
    public void UpdatesInsideTheQuietWindowGiveOneCapture()
    {
        _io.UserCopies("one");
        _watcher.OnUpdate();
        _clock.AdvanceMs(60);
        _watcher.OnUpdate();
        _clock.AdvanceMs(60);
        _watcher.OnUpdate();
        _clock.AdvanceMs(99);
        Assert.Empty(_captured);
        _clock.AdvanceMs(1);
        Assert.Single(_captured);
        Assert.Equal(1, _watcher.Captures);
    }

    [Fact]
    public void CopyLandingDuringTheOpenRetriesIsNotReadWithTheOldChecks()
    {
        _io.UserCopies("from the first app");
        _watcher.OnUpdate();
        _io.OpenFailures = 1;
        // A password manager holds the clipboard open while it writes a marked copy; its update has not
        // reached the watcher yet.
        _io.OpenFailed = () =>
        {
            _io.UserCopies("secret", (_ids.Exclude, Dword(1)));
            _processes.Owner = 20;
        };
        _clock.AdvanceMs(150);
        // The capture started over: the marker check ran on the new content, before any read.
        var clip = Assert.Single(_captured);
        Assert.Equal(SkipReason.Marker, clip.Skipped);
        Assert.Null(clip.Content);
        Assert.Equal(1, _watcher.Superseded);
    }

    [Fact]
    public void MoveWithoutANewCopyIsStillCaptured()
    {
        _io.UserCopies("rendered late");
        _watcher.OnUpdate();
        _io.OpenFailures = 1;
        // Another reader made the owner render delayed data: the number moves, no update follows.
        _io.OpenFailed = () => _io.Seq++;
        _clock.AdvanceMs(150);
        Process();
        var (content, source) = Assert.Single(_changed);
        Assert.Equal("rendered late", Assert.IsType<TextClip>(content).Text);
        Assert.Equal("copier.exe", source);
    }

    [Fact]
    public void MoveWithANewerUpdateWaitingLeavesItToThatUpdate()
    {
        _io.UserCopies("first");
        _watcher.OnUpdate();
        _io.OpenFailures = 1;
        _io.OpenFailed = () =>
        {
            _io.UserCopies("second");
            _watcher.OnUpdate();
        };
        _clock.AdvanceMs(110);
        Assert.Empty(_captured);
        _clock.AdvanceMs(100);
        Process();
        var (content, _) = Assert.Single(_changed);
        Assert.Equal("second", Assert.IsType<TextClip>(content).Text);
    }

    [Fact]
    public void RunningCaptureKeepsOneWaitingSlotNewestWins()
    {
        Action? worker = null;
        var processed = new List<string>();
        var queue = new CaptureQueue(start => worker = start, c => processed.Add(c.Kind));
        queue.Submit(new CapturedClip { Kind = "first" });
        Assert.NotNull(worker);
        var started = worker;
        worker = null;
        queue.Submit(new CapturedClip { Kind = "second" });
        queue.Submit(new CapturedClip { Kind = "third" });
        Assert.Null(worker);
        started!();
        Assert.Equal(["first", "third"], processed);
        Assert.Equal(1, queue.Replaced);
        queue.Submit(new CapturedClip { Kind = "fourth" });
        Assert.NotNull(worker);
    }

    [Fact]
    public void OwnWriteAndRestoreAreSkippedBySequence()
    {
        _io.UserCopies("flash text");
        _own.WriteSeq = _io.Seq;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        _io.UserCopies("restored");
        _own.RestoreSeq = _io.Seq;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Assert.All(_captured, c => Assert.Equal(SkipReason.Own, c.Skipped));
        Assert.Equal(2, _captured.Count);
        Assert.DoesNotContain("open", _io.Calls);
    }

    public static TheoryData<string, string> Markers => new()
    {
        { ClipFormats.OwnName, "marker" },
        { "ExcludeClipboardContentFromMonitorProcessing", "marker" },
        { "Clipboard Viewer Ignore", "marker" },
        { "CanIncludeInClipboardHistory", "history0" },
    };

    [Theory]
    [MemberData(nameof(Markers))]
    public void EachMarkerSkipsBeforeAnyRead(string marker, string word)
    {
        _io.Calls.Clear();
        Copy("secret", (_io.Register(marker), Dword(0)));
        Assert.Empty(_changed);
        Assert.Contains(_lines, l => l.EndsWith($"skipped={word}", StringComparison.Ordinal));
        if (word == "marker")
        {
            Assert.DoesNotContain("open", _io.Calls);
            Assert.DoesNotContain(_io.Calls, c => c.StartsWith("read", StringComparison.Ordinal));
        }
        else
        {
            // Only the DWORD itself is read: never the text.
            Assert.DoesNotContain("read 13", _io.Calls);
        }
    }

    [Fact]
    public void HistoryDwordZeroSkipsAndOneKeeps()
    {
        Copy("zero", (_ids.History, Dword(0)));
        Assert.Empty(_changed);
        Copy("one", (_ids.History, Dword(1)));
        var kept = Assert.Single(_changed);
        Assert.Equal("one", ((TextClip)kept.Content).Text);
    }

    [Fact]
    public void CloudZeroAloneIsKept()
    {
        Copy("synced nowhere", (_ids.Cloud, Dword(0)));
        Assert.Single(_changed);
        Assert.Contains(_lines, l => l.EndsWith("skipped=-", StringComparison.Ordinal));
    }

    [Fact]
    public void IgnoredSourceIsSkippedCaseInsensitively()
    {
        _watcher.SetIgnored(["COPIER.exe"]);
        Copy("from an ignored app");
        Assert.Empty(_changed);
        Assert.Contains(_lines, l => l.EndsWith("skipped=ignored", StringComparison.Ordinal));
        _watcher.SetIgnored([]);
        Copy("now kept");
        Assert.Equal("copier.exe", Assert.Single(_changed).Source);
    }

    [Fact]
    public void SourceIsTheAumidOrTheExeName()
    {
        var source = new SourceIdentity(_processes);
        Assert.Equal("copier.exe", source.Identity());
        _processes.Aumids[10] = "Contoso.App_abc!App";
        Assert.Equal("Contoso.App_abc!App", source.Identity());
    }

    [Fact]
    public void NoOwnerFallsBackToTheForegroundProcess()
    {
        _processes.Owner = 0;
        Assert.Equal("front.exe", new SourceIdentity(_processes).Identity());
        _processes.Front = 0;
        Assert.Null(new SourceIdentity(_processes).Identity());
    }

    [Fact]
    public void BrokerOwnerUsesTheForegroundIdentity()
    {
        _processes.Exes[10] = "RuntimeBroker.exe";
        _processes.Aumids[20] = "Contoso.Notes_abc!App";
        Assert.Equal("Contoso.Notes_abc!App", new SourceIdentity(_processes).Identity());
    }

    [Fact]
    public void OwnerIsReadAtTheUpdate()
    {
        _io.UserCopies("copied");
        _watcher.OnUpdate();
        Assert.Equal(1, _processes.OwnerReads);
        _processes.Exes[10] = "changed.exe";
        _clock.AdvanceMs(100);
        Process();
        Assert.Equal("copier.exe", Assert.Single(_changed).Source);
        Assert.Equal(1, _processes.OwnerReads);
    }

    [Fact]
    public void KindsAreReadInOrderFilesTextImage()
    {
        var png = _io.Register("PNG");
        _io.UserCopies("C:\\a.txt", ClipData.Files(["C:\\a.txt"]) is var f ? (f.Format, f.Data) : default, (png, [1, 2, 3]));
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Process();
        Assert.Equal(["C:\\a.txt"], ((FilesClip)Assert.Single(_changed).Content).Paths);
        _changed.Clear();
        Copy("plain", (png, [1, 2, 3]));
        Assert.IsType<TextClip>(Assert.Single(_changed).Content);
        _changed.Clear();
        _io.Content.Clear();
        _io.Content.Add((png, [9, 8, 7]));
        _io.Seq++;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Process();
        Assert.Equal([9, 8, 7], ((ImageClip)Assert.Single(_changed).Content).Png);
    }

    [Fact]
    public void TextCarriesItsHtmlAndRtf()
    {
        var html = Encoding.UTF8.GetBytes("Version:0.9");
        Copy("rich", (_io.Register("HTML Format"), html), (_io.Register("Rich Text Format"), [7]));
        var text = (TextClip)Assert.Single(_changed).Content;
        Assert.Equal(html, text.Html);
        Assert.Equal([7], text.Rtf);
    }

    [Fact]
    public void TextOverTenMiBIsNotKept()
    {
        var big = new string('a', (int)(ClipboardWatcher.MaxText / 2) + 1);
        Copy(big);
        Assert.Empty(_changed);
        Assert.Contains(_lines, l => l.Contains("kind=text") && l.EndsWith("skipped=too_big", StringComparison.Ordinal));
    }

    [Fact]
    public void HugeTextIsNotReadPastItsSize()
    {
        _io.UserCopies("x");
        _io.Content[0] = (StandardFormats.UnicodeText, new byte[(int)ClipboardWatcher.MaxText + 100]);
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        // The fake answers "too big" from the size alone, as the app does from the block's size.
        Assert.Equal(SkipReason.TooBig, Assert.Single(_captured).Skipped);
        Assert.Null(_captured[0].Content);
    }

    [Fact]
    public void OverFourThousandNinetySixPathsIsNotKept()
    {
        var paths = Enumerable.Range(0, DropFiles.MaxPaths + 1).Select(i => $"C:\\f{i}").ToList();
        var block = ClipData.Files(paths);
        _io.Content.Clear();
        _io.Content.Add((block.Format, block.Data));
        _io.Seq++;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Process();
        Assert.Empty(_changed);
        Assert.Contains(_lines, l => l.Contains("kind=files") && l.EndsWith("skipped=too_big", StringComparison.Ordinal));
        Assert.Equal(DropFiles.MaxPaths, DropFiles.Parse(ClipData.Files(paths.Take(DropFiles.MaxPaths).ToList()).Data, out var tooMany)!.Count);
        Assert.False(tooMany);
    }

    [Fact]
    public void PathWithALineBreakOrNarrowNamesAreNotFiles()
    {
        Assert.Null(DropFiles.Parse(ClipData.Files(["C:\\a\nb"]).Data, out _));
        var narrow = ClipData.Files(["C:\\a"]).Data;
        narrow[16] = 0;
        Assert.Null(DropFiles.Parse(narrow, out _));
        Assert.Null(DropFiles.Parse(new byte[10], out _));
    }

    [Fact]
    public void ImageOverFiftyMiBIsNotKept()
    {
        var png = _io.Register("PNG");
        _io.Content.Clear();
        _io.Content.Add((png, new byte[(int)ClipboardWatcher.MaxImage + 1]));
        _io.Seq++;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        Process();
        Assert.Empty(_changed);
        Assert.Contains(_lines, l => l.Contains("kind=image") && l.EndsWith("skipped=too_big", StringComparison.Ordinal));
    }

    [Fact]
    public void ClipLineNamesTheSkipReason()
    {
        Copy("kept");
        Copy("marked", (_ids.Exclude, Dword(1)));
        Assert.Matches(@"^clip t_update=\d+ t_capture=\d+ t_open=\d+ t_read=\d+ t_done=\d+ kind=text bytes=<4K skipped=-$", _lines[0]);
        Assert.Matches(@"^clip t_update=\d+ t_capture=\d+ t_open=\d+ t_read=\d+ t_done=\d+ kind=- bytes=0 skipped=marker$", _lines[1]);
    }

    [Fact]
    public void DibIsConvertedToPngOffTheUiThread()
    {
        var dib = Dib(2, 2, 32);
        _io.Content.Clear();
        _io.Content.Add((StandardFormats.DibV5, dib));
        _io.Seq++;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100);
        var clip = Assert.Single(_captured);
        Assert.Null(clip.Content);
        Assert.NotNull(clip.Dib);
        var ui = Environment.CurrentManagedThreadId;
        var worker = -1;
        var thread = new Thread(() =>
        {
            worker = Environment.CurrentManagedThreadId;
            new CaptureProcessor((c, s) => _changed.Add((c, s)), _lines.Add).Process(clip);
        });
        thread.Start();
        thread.Join();
        Assert.NotEqual(ui, worker);
        var png = ((ImageClip)Assert.Single(_changed).Content).Png;
        Assert.Equal([0x89, 0x50, 0x4E, 0x47], png[..4]);
    }

    [Fact]
    public void DibPngDecodesBackToTheSamePixels()
    {
        var dib = Dib(3, 2, 24);
        var png = DibPng.Encode(dib)!;
        // IHDR: width 3, height 2, 8 bits, RGBA.
        Assert.Equal(3, System.Buffers.Binary.BinaryPrimitives.ReadInt32BigEndian(png.AsSpan(16)));
        Assert.Equal(2, System.Buffers.Binary.BinaryPrimitives.ReadInt32BigEndian(png.AsSpan(20)));
        Assert.Equal(6, png[25]);
        var idatLength = System.Buffers.Binary.BinaryPrimitives.ReadInt32BigEndian(png.AsSpan(33));
        using var input = new MemoryStream(png, 41, idatLength);
        using var zlib = new System.IO.Compression.ZLibStream(input, System.IO.Compression.CompressionMode.Decompress);
        using var rows = new MemoryStream();
        zlib.CopyTo(rows);
        var raw = rows.ToArray();
        Assert.Equal(2 * (1 + (3 * 4)), raw.Length);
        // Bottom-up source: the first PNG row is the DIB's last; the fill gives pixel (x, y) blue = x, green = y.
        Assert.Equal((byte)0, raw[0]);
        Assert.Equal(new byte[] { 10, 0, 0, 255 }, raw[1..5]);
        Assert.Equal(new byte[] { 10, 0, 2, 255 }, raw[9..13]);
        Assert.Equal(new byte[] { 10, 1, 1, 255 }, raw[18..22]);
    }

    [Fact]
    public void DibPaletteEntriesAreSkipped()
    {
        var plain = Dib(2, 2, 24);
        var withTable = new byte[plain.Length + 8];
        plain.AsSpan(0, 40).CopyTo(withTable);
        BitConverter.GetBytes(2u).CopyTo(withTable, 32);
        plain.AsSpan(40).CopyTo(withTable.AsSpan(48));
        Assert.Equal(DibPng.Encode(plain), DibPng.Encode(withTable));
    }

    [Fact]
    public void UnreadableDibsGiveNoImage()
    {
        Assert.Null(DibPng.Encode(new byte[12]));
        var eight = Dib(2, 2, 32);
        eight[14] = 8;
        Assert.Null(DibPng.Encode(eight));
        var truncated = Dib(4, 4, 32)[..60];
        Assert.Null(DibPng.Encode(truncated));
    }

    // A bottom-up BITMAPINFOHEADER DIB; pixel (x, row y from the top) is red 10, green y, blue x.
    private static byte[] Dib(int width, int height, int bits)
    {
        var stride = ((width * bits) + 31) / 32 * 4;
        var data = new byte[40 + (stride * height)];
        BitConverter.GetBytes(40).CopyTo(data, 0);
        BitConverter.GetBytes(width).CopyTo(data, 4);
        BitConverter.GetBytes(height).CopyTo(data, 8);
        BitConverter.GetBytes((ushort)1).CopyTo(data, 12);
        BitConverter.GetBytes((ushort)bits).CopyTo(data, 14);
        for (var y = 0; y < height; y++)
        {
            var row = 40 + ((height - 1 - y) * stride);
            for (var x = 0; x < width; x++)
            {
                var at = row + (x * bits / 8);
                data[at] = (byte)x;
                data[at + 1] = (byte)y;
                data[at + 2] = 10;
            }
        }
        return data;
    }

    [Fact]
    public void ReadTimeoutPassesNothing()
    {
        _io.UserCopies("held open elsewhere");
        _io.OpenFailures = 5;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100 + 30);
        Process();
        Assert.Empty(_changed);
        Assert.Equal(5, _io.Calls.Count(c => c == "open"));
        Assert.Contains(_lines, l => l.EndsWith("skipped=timeout", StringComparison.Ordinal));
    }

    [Fact]
    public void ReadRetriesThenKeeps()
    {
        _io.UserCopies("busy for a moment");
        _io.OpenFailures = 2;
        _watcher.OnUpdate();
        _clock.AdvanceMs(100 + 30);
        Process();
        Assert.Single(_changed);
    }

    [Fact]
    public void CheckNowRunsThePendingCapture()
    {
        _io.UserCopies("just copied");
        _watcher.OnUpdate();
        _clock.AdvanceMs(10);
        Assert.True(_watcher.Pending);
        _watcher.CheckNow();
        Assert.Single(_captured);
        Assert.False(_watcher.Pending);
        _clock.AdvanceMs(200);
        Assert.Single(_captured);
        _watcher.CheckNow();
        Assert.Single(_captured);
    }

    [Fact]
    public void ListenerRunsDuringAPasteWait()
    {
        var input = new FakeInjector(_clock);
        var front = new FakeFront(_clock) { AppAt = TimeSpan.FromMilliseconds(250) };
        var paste = new PasteService(_io, input, front, _clock, () => _clock.Now, _watcher.CheckNow, _ => { });
        _io.UserCopies("before");
        paste.PasteTemporary("temporary", _ => { });
        // The user copies while the paste waits for the target; the capture runs before the restore.
        _clock.AdvanceMs(50);
        _io.UserCopies("copied during the wait");
        _watcher.OnUpdate();
        _clock.AdvanceMs(150);
        Process();
        Assert.Contains(_changed, c => c.Content is TextClip { Text: "copied during the wait" });
        _clock.AdvanceMs(600);
        Assert.Equal("copied during the wait", _io.Text());
    }

    [Fact]
    public void ClipboardChangedNeverRunsOnTheUiThread()
    {
        var ui = Environment.CurrentManagedThreadId;
        var threads = new List<int>();
        var done = new ManualResetEventSlim();
        var queue = new CaptureQueue(start => new Thread(() => start()).Start(), c =>
        {
            lock (threads)
            {
                threads.Add(Environment.CurrentManagedThreadId);
            }
            new CaptureProcessor((_, _) => { }, _ => { }).Process(c);
            done.Set();
        });
        queue.Submit(new CapturedClip { Kind = "text", Content = new TextClip("x") });
        Assert.True(done.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
        Assert.DoesNotContain(ui, threads);
    }

    [Fact]
    public void NothingIsLoggedButCountsAndKinds()
    {
        _watcher.SetIgnored(["nobody.exe"]);
        Copy("flsecret-text-12345");
        Copy("flsecret-marked", (_ids.Exclude, Dword(1)));
        foreach (var line in _lines)
        {
            Assert.DoesNotContain("flsecret", line, StringComparison.Ordinal);
            Assert.DoesNotContain("copier", line, StringComparison.OrdinalIgnoreCase);
            Assert.Matches(@"^clip t_update=\d+ t_capture=\d+ t_open=\d+ t_read=\d+ t_done=\d+ kind=[a-z-]+ bytes=(0|[<>=0-9KM]+) skipped=[a-z_0-9-]+$", line);
        }
    }

    [Fact]
    public void ListenerFailureShowsTheErrorNumber()
    {
        _watcher.Failed(5);
        Assert.Equal("Clipboard history is off: Flash could not watch the clipboard (error 5)", ClipboardScope.StateLine(_watcher.State, _watcher.Error));
        Assert.Equal("Clipboard history is on", ClipboardScope.StateLine(WatcherState.On, 0));
    }
}

public sealed class ClipboardScopeTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly List<PickedAction> _performed = [];
    private readonly SearchSession _session;
    private int _checks;

    public ClipboardScopeTests()
    {
        _session = new SearchSession(_core, _timers, _performed.Add) { CheckNow = () => _checks++ };
    }

    [Fact]
    public void ShowListClipboardEntersTheScope()
    {
        _session.EnterClipboardScope();
        Assert.True(_session.InClipboardScope);
        Assert.Equal(1, _checks);
        Assert.Equal(SearchScope.Clipboard, _core.Scopes.Last());
        Assert.Equal("", _core.Searches.Last());
    }

    [Fact]
    public void TabOnEmptyRootQueryEntersTheScope()
    {
        Assert.True(_session.Tab());
        Assert.True(_session.InClipboardScope);
        Assert.Equal("", _core.Searches.Last());
        Assert.False(_session.Tab());
    }

    [Fact]
    public void TabOnATypedRootQueryOpensTheClipboardSearchingIt()
    {
        _session.TextChanged("abc");
        Assert.True(_session.Tab());
        Assert.True(_session.InClipboardScope);
        Assert.Equal("abc", _session.Text);
        Assert.Equal(SearchScope.Clipboard, _core.Scopes.Last());
        Assert.Equal("abc", _core.Searches.Last());
        Assert.Equal(1, _checks);
    }

    [Fact]
    public void TypingSearchesTheScope()
    {
        _session.EnterClipboardScope();
        _session.TextChanged("fl");
        Assert.Equal(SearchScope.Clipboard, _core.Scopes.Last());
        Assert.Equal("fl", _core.Searches.Last());
    }

    [Fact]
    public void EscapeInScopeClearsTextThenReturnsToRootThenHides()
    {
        _session.EnterClipboardScope();
        _session.TextChanged("abc");
        Assert.True(_session.Escape());
        Assert.Equal("", _session.Text);
        Assert.True(_session.InClipboardScope);
        Assert.True(_session.Escape());
        Assert.False(_session.InClipboardScope);
        Assert.True(_session.IsHome);
        Assert.False(_session.Escape());
    }

    [Fact]
    public void BackspaceOnEmptyFieldLeavesTheScope()
    {
        _session.EnterClipboardScope();
        _session.TextChanged("a");
        Assert.False(_session.BackspaceOnEmpty());
        _session.TextChanged("");
        Assert.True(_session.BackspaceOnEmpty());
        Assert.False(_session.InClipboardScope);
    }

    [Fact]
    public void EmptyScopeShowsNoHistoryYet()
    {
        var queryNo = _core.Search("probe");
        _session.EnterClipboardScope();
        Assert.Equal(SessionView.SearchOnly, _session.View);
        _session.OnResults(new FakeBlock(queryNo + 1, 1));
        Assert.Equal(SessionView.ScopeEmpty, _session.View);
        Assert.Equal("No clipboard history yet", ClipboardScope.EmptyLine);
    }

    [Fact]
    public void ScopeShowsTheWatcherOffReason()
    {
        Assert.Null(ClipboardScope.OffLine(WatcherState.On, 0));
        Assert.Equal("Clipboard history is off for this run", ClipboardScope.OffLine(WatcherState.Off, 0));
        Assert.Contains("error 1418", ClipboardScope.OffLine(WatcherState.ListenerFailed, 1418));
    }

    [Fact]
    public void ScopeIsNeverReplacedByHome()
    {
        _session.EnterClipboardScope();
        var homes = _core.HomeCount;
        _session.LoadHome(keepSelection: true);
        _session.BeforeShow();
        Assert.Equal(homes, _core.HomeCount);
        Assert.True(_session.InClipboardScope);
        Assert.False(_session.IsHome);
    }

    [Fact]
    public void StaleResultsRerunTheScopeWithTheSelectionKept()
    {
        _session.EnterClipboardScope();
        var searches = _core.Searches.Count;
        _session.ResultsStale(visible: true);
        Assert.Equal(searches + 1, _core.Searches.Count);
        Assert.Equal(SearchScope.Clipboard, _core.Scopes.Last());
    }

    [Fact]
    public void HideLeavesTheScope()
    {
        _session.EnterClipboardScope();
        _session.Clear();
        Assert.False(_session.InClipboardScope);
    }

    [Fact]
    public void ThumbnailKeyMustMatchTheImagePattern()
    {
        var hex = new string('a', 64);
        Assert.True(ClipboardScope.IsThumbnailKey($"images/{hex}.png"));
        Assert.False(ClipboardScope.IsThumbnailKey($"images/../{hex}.png"));
        Assert.False(ClipboardScope.IsThumbnailKey($"images/{hex.ToUpperInvariant()}.png"));
        Assert.False(ClipboardScope.IsThumbnailKey($"images/{hex}.png\n"));
        Assert.False(ClipboardScope.IsThumbnailKey($"C:/images/{hex}.png"));
        Assert.False(ClipboardScope.IsThumbnailKey(null));
        Assert.False(ClipboardScope.IsThumbnailKey("Microsoft.Paint_8wekyb3d8bbwe!App"));
    }

    [Fact]
    public void ExeSourceShowsTheIconOfTheAppThatTargetsIt()
    {
        var entries = new[]
        {
            new Flash.Kit.Apps.AppEntry("packaged!App", "Packaged", Flash.Kit.Apps.AppKind.Packaged, null, 0, "1"),
            new Flash.Kit.Apps.AppEntry(@"{guid}\notes.exe", "Notes", Flash.Kit.Apps.AppKind.Classic, @"C:\Tools\Notes.exe", 0, "1"),
        };
        Assert.Equal(@"{guid}\notes.exe", ClipboardScope.AppIdForExe("notes.exe", entries));
        Assert.Null(ClipboardScope.AppIdForExe("other.exe", entries));
        Assert.Null(ClipboardScope.AppIdForExe(@"C:\Tools\notes.exe", entries));
        Assert.Null(ClipboardScope.AppIdForExe("packaged!App", entries));
    }

    [Fact]
    public void ThumbnailsAreDecodedLazilyAndCapped()
    {
        var cache = new ThumbnailCache<string>(ClipboardScope.ThumbnailLimit, key => "decoded " + key);
        Assert.Equal(0, cache.Decodes);
        string Key(int i) => $"images/{i:x64}.png";
        for (var i = 0; i < 250; i++)
        {
            Assert.NotNull(cache.Get(Key(i)));
        }
        Assert.Equal(250, cache.Decodes);
        Assert.Equal(ClipboardScope.ThumbnailLimit, cache.Count);
        _ = cache.Get(Key(249));
        Assert.Equal(250, cache.Decodes);
        _ = cache.Get(Key(0));
        Assert.Equal(251, cache.Decodes);
        Assert.Null(cache.Get("images/../x.png"));
    }
}
