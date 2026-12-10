using System.Text;
using Flash.Kit.Paste;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class PasteTests
{
    private readonly ClockedTimers _clock = new();
    private readonly FakeClipboard _io = new();
    private readonly FakeInjector _input;
    private readonly FakeFront _front;
    private readonly List<string> _lines = [];
    private readonly List<string> _order = [];
    private readonly PasteService _paste;

    public PasteTests()
    {
        _input = new FakeInjector(_clock);
        _front = new FakeFront(_clock);
        _paste = new PasteService(_io, _input, _front, _clock, () => _clock.Now, () => _order.Add("check-now"), _lines.Add);
    }

    private static (uint, byte[]) Marker(uint format, uint value) => (format, BitConverter.GetBytes(value));

    private string? Paste(string text = "answer")
    {
        string? result = "pending";
        _paste.PasteTemporary(text, line => result = line);
        _clock.AdvanceMs(200);
        return result;
    }

    [Fact]
    public void TemporaryPasteSavesWritesSendsAndRestores()
    {
        _io.UserCopies("mine");
        _io.Calls.Clear();
        Assert.Null(Paste());
        Assert.Equal("check-now", _order.Single());
        var calls = string.Join(",", _io.Calls);
        Assert.StartsWith("open,seq,formats,hung?,read 13", calls);
        Assert.True(calls.IndexOf("empty", StringComparison.Ordinal) > calls.IndexOf("read 13", StringComparison.Ordinal));
        var sent = Assert.Single(_input.Sent);
        Assert.Equal(TimeSpan.FromMilliseconds(20), sent.At);
        Assert.Equal("answer", _io.Text());
        _clock.AdvanceMs(299 - 20 - 200 + 20);
        Assert.Equal("answer", _io.Text());
        _clock.AdvanceMs(300);
        Assert.Equal("mine", _io.Text());
        Assert.Contains(_lines, l => l.StartsWith("paste ", StringComparison.Ordinal) && l.Contains("restored=1") && l.Contains("target=medium") && l.Contains("saved=<4K"));
    }

    [Fact]
    public void RestoreSkippedWhenTheClipboardChangedMeanwhile()
    {
        _io.UserCopies("mine");
        Assert.Null(Paste());
        _io.UserCopies("copied meanwhile");
        _clock.AdvanceMs(400);
        Assert.Equal("copied meanwhile", _io.Text());
        Assert.Contains(_lines, l => l.Contains("restored=0"));
    }

    [Fact]
    public void OwnWriteCarriesTheFourMarkers()
    {
        _io.UserCopies("mine");
        _ = Paste();
        var ids = _paste.Ids;
        Assert.Equal(1u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Own).Data));
        Assert.Equal(1u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Exclude).Data));
        Assert.Equal(0u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.History).Data));
        Assert.Equal(0u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Cloud).Data));
        Assert.True(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void OwnMarkerIsAFourByteBlockNeverNull()
    {
        _ = Paste();
        var ids = _paste.Ids;
        foreach (var format in new[] { ids.Own, ids.Exclude, ids.History, ids.Cloud })
        {
            Assert.Equal(4, _io.Content.Single(c => c.Format == format).Data.Length);
        }
    }

    [Fact]
    public void RestoreCarriesOwnMarkerAndExcludeAndKeepsSavedMarkers()
    {
        var ids = _paste.Ids;
        _io.UserCopies("mine", Marker(ids.Cloud, 0));
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal("mine", _io.Text());
        Assert.Contains(_io.Content, c => c.Format == ids.Own);
        Assert.Contains(_io.Content, c => c.Format == ids.Exclude);
        Assert.Equal(0u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Cloud).Data));
        Assert.True(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void MarkedSaveIsNotRestoredAndTheClipboardIsEmptied()
    {
        var ids = _paste.Ids;
        _io.UserCopies("secret", Marker(ids.Exclude, 1));
        Assert.Null(Paste());
        _clock.AdvanceMs(400);
        Assert.Empty(_io.Content);
        Assert.Contains(_lines, l => l.Contains("restored=marked"));
    }

    [Fact]
    public void MarkerWithNoDataStillCountsAsMarked()
    {
        var ids = _paste.Ids;
        _io.UserCopies("secret", (ids.ViewerIgnore, []));
        _io.NoBytes.Add(ids.ViewerIgnore);
        Assert.Null(Paste());
        _clock.AdvanceMs(400);
        Assert.Empty(_io.Content);
        Assert.Contains(_lines, l => l.Contains("restored=marked"));
    }

    [Fact]
    public void FailedWriteAfterTheEmptyGivesTheSaveBack()
    {
        _io.UserCopies("mine");
        _io.FailPuts = 1;
        Assert.NotNull(Paste());
        Assert.Empty(_input.Sent);
        _clock.AdvanceMs(10);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void FailedSecondWriteGivesTheFirstSaveBack()
    {
        _io.UserCopies("mine");
        string? first = "pending";
        _paste.PasteTemporary("one", line => first = line);
        _clock.AdvanceMs(100);
        Assert.Null(first);
        _io.FailPuts = 1;
        Assert.NotNull(Paste("two"));
        _clock.AdvanceMs(10);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void SecondPasteAfterARestoreRestoresAgain()
    {
        _io.UserCopies("mine");
        _ = Paste("one");
        _clock.AdvanceMs(400);
        Assert.Equal("mine", _io.Text());
        _ = Paste("two");
        _clock.AdvanceMs(400);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void OverlappingPastesKeepTheFirstSave()
    {
        _io.UserCopies("mine");
        _ = Paste("one");
        _ = Paste("two");
        Assert.Equal("two", _io.Text());
        _clock.AdvanceMs(400);
        Assert.Equal("mine", _io.Text());
        Assert.Single(_lines, l => l.Contains("restored=1"));
    }

    [Fact]
    public void SaveOverFiftyMiBIsNotTaken()
    {
        _io.Content.Add((0xC500, new byte[(int)ClipboardSnapshot.MaxBytes + 1]));
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal("answer", _io.Text());
        Assert.Contains(_lines, l => l.Contains("saved=0") && l.Contains("restored=0"));
    }

    [Fact]
    public void SlowDelayedRenderSkipsSaveAndRestore()
    {
        _io.UserCopies("mine", (0xC501, [1, 2]));
        _io.OnRead = _ => _clock.AdvanceMs(300);
        _paste.PasteTemporary("answer", _ => { });
        _io.OnRead = null;
        _clock.AdvanceMs(1000);
        Assert.Equal("answer", _io.Text());
    }

    [Fact]
    public void HungOwnerSkipsTheSave()
    {
        _io.UserCopies("mine");
        _io.Hung = true;
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal("answer", _io.Text());
        Assert.DoesNotContain("read 13", _io.Calls);
    }

    [Fact]
    public void SynthesizedFormatsAreNotSaved()
    {
        _io.UserCopies("mine", (StandardFormats.Locale, [9, 4, 0, 0]), (StandardFormats.Text, [65, 0]), (StandardFormats.OemText, [65, 0]));
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal([StandardFormats.UnicodeText, StandardFormats.Locale], _io.Content.Where(c => c.Format < 0xC000).Select(c => c.Format));
    }

    [Fact]
    public void FirstEnumeratedMemberOfAFamilyIsKept()
    {
        _io.Content.Add((StandardFormats.Dib, [1, 2, 3]));
        _io.Content.Add((StandardFormats.Bitmap, [9]));
        _io.Content.Add((StandardFormats.DibV5, [4, 5, 6]));
        _io.Content.Add((StandardFormats.Palette, [7]));
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal([StandardFormats.Dib], _io.Content.Where(c => c.Format < 0xC000).Select(c => c.Format));
    }

    [Fact]
    public void NonHGlobalFormatsAreNotCopiedAsBytes()
    {
        _io.Content.Add((StandardFormats.Bitmap, [9]));
        _io.Content.Add((StandardFormats.DibV5, [4, 5, 6]));
        _ = Paste();
        Assert.DoesNotContain($"read {StandardFormats.Bitmap}", _io.Calls);
        Assert.Contains($"read {StandardFormats.DibV5}", _io.Calls);
    }

    [Fact]
    public void UnsavableFormatMeansCannotSave()
    {
        _io.UserCopies("mine", (StandardFormats.EnhMetafile, [1]));
        _ = Paste();
        _clock.AdvanceMs(400);
        Assert.Equal("answer", _io.Text());
        Assert.Contains(_lines, l => l.Contains("saved=0"));
    }

    [Fact]
    public void HeldModifiersAreAwaitedThenSent()
    {
        _input.Held.Add(VirtualKeys.Control);
        _input.ReleaseAt = TimeSpan.FromMilliseconds(60);
        _ = Paste();
        var sent = Assert.Single(_input.Sent);
        Assert.InRange(sent.At.TotalMilliseconds, 60, 70);
        Assert.Equal(4, sent.Strokes.Count);
    }

    [Fact]
    public void HeldModifiersAreReleasedAfterTheWait()
    {
        _input.Held.AddRange([VirtualKeys.RightControl, VirtualKeys.RightAlt, VirtualKeys.RightShift]);
        _ = Paste();
        _clock.AdvanceMs(400);
        var sent = Assert.Single(_input.Sent);
        Assert.InRange(sent.At.TotalMilliseconds, 270, 290);
        Assert.Equal(
            [new(VirtualKeys.RightControl, true), new(VirtualKeys.RightAlt, true), new(VirtualKeys.RightShift, true), new(VirtualKeys.Control, false), new(VirtualKeys.V, false), new(VirtualKeys.V, true), new(VirtualKeys.Control, true)],
            sent.Strokes);
    }

    [Fact]
    public void HeldModifiersAreReadAndReleasedPerSide()
    {
        Assert.Equal(
            [VirtualKeys.LeftShift, VirtualKeys.RightShift, VirtualKeys.LeftControl, VirtualKeys.RightControl, VirtualKeys.LeftAlt, VirtualKeys.RightAlt, VirtualKeys.LeftWin, VirtualKeys.RightWin],
            VirtualKeys.Modifiers);
        Assert.DoesNotContain(VirtualKeys.Shift, VirtualKeys.Modifiers);
        Assert.Equal([VirtualKeys.RightControl, VirtualKeys.RightAlt, VirtualKeys.LeftWin, VirtualKeys.RightWin], VirtualKeys.Modifiers.Where(VirtualKeys.IsExtended));
    }

    [Fact]
    public void CtrlVIsOneTaggedArrayOfFour()
    {
        _ = Paste();
        var sent = Assert.Single(_input.Sent);
        Assert.Equal([new KeyStroke(VirtualKeys.Control, false), new(VirtualKeys.V, false), new(VirtualKeys.V, true), new(VirtualKeys.Control, true)], sent.Strokes);
        Assert.Equal(0x464C5348u, InputTag.Value);
    }

    [Fact]
    public void ShortSendInputCountShowsTheStatus()
    {
        _input.InsertLimit = 2;
        Assert.Equal(PasteService.KeysBlockedText, Paste());
    }

    [Fact]
    public void IntegrityIsCheckedBeforeTheModifierWait()
    {
        _input.Held.Add(VirtualKeys.Control);
        _input.ReleaseAt = TimeSpan.FromMilliseconds(100);
        _ = Paste();
        // Once when the target comes to the front, before the wait, and once more right before the keys.
        Assert.Equal(2, _front.Calls.Count);
        Assert.Equal("integrity at=20", _front.Calls[0]);
        Assert.Equal("integrity at=100", _front.Calls[1]);
    }

    [Fact]
    public void ElevatedTargetGetsNoKeysAndTheText()
    {
        _io.UserCopies("mine");
        _front.Level = TargetIntegrity.Elevated;
        _input.Held.Add(VirtualKeys.Control);
        Assert.Equal(PasteService.ElevatedText, Paste());
        _clock.AdvanceMs(400);
        Assert.Empty(_input.Sent);
        Assert.Equal("answer", _io.Text());
        Assert.Contains(_lines, l => l.Contains("target=elevated"));
    }

    [Fact]
    public void UnreadableTargetCountsAsElevated()
    {
        _front.Level = TargetIntegrity.Unreadable;
        Assert.Equal(PasteService.ElevatedText, Paste());
        Assert.Empty(_input.Sent);
    }

    [Fact]
    public void NoForegroundChangeTimesOutWithTheStatus()
    {
        _front.AppAt = TimeSpan.MaxValue;
        string? result = "pending";
        _paste.PasteTemporary("answer", l => result = l);
        _clock.AdvanceMs(499);
        Assert.Equal("pending", result);
        _clock.AdvanceMs(10);
        Assert.Equal(PasteService.NoAppText, result);
        Assert.Empty(_input.Sent);
    }

    [Fact]
    public void ShellInFrontGetsNoKeys()
    {
        _front.After = FrontKind.Shell;
        string? result = "pending";
        _paste.PasteTemporary("answer", l => result = l);
        _clock.AdvanceMs(600);
        Assert.Equal(PasteService.NoAppText, result);
        Assert.Empty(_input.Sent);
        Assert.Contains(_lines, l => l.Contains("target=shell"));
    }

    [Fact]
    public void BusyClipboardShowsTheStatus()
    {
        _io.OpenFailures = 10;
        string? result = "pending";
        _paste.PasteTemporary("answer", l => result = l);
        _clock.AdvanceMs(1000);
        Assert.Equal(PasteService.BusyText, result);
        Assert.Equal(1, _paste.BusyCount);
    }

    [Fact]
    public void OpenClipboardRetriesThenCounts()
    {
        _io.OpenFailures = 9;
        Assert.Null(Paste());
        Assert.Equal(10, _io.Calls.Count(c => c == "open"));
        Assert.Equal(0, _paste.BusyCount);
    }

    [Fact]
    public void FailedRestoreOpenIsRetriedThenDropped()
    {
        _io.UserCopies("mine");
        _ = Paste();
        _io.Calls.Clear();
        _io.OpenFailures = 5;
        _clock.AdvanceMs(1000);
        Assert.Equal(5, _io.Calls.Count(c => c == "open"));
        Assert.Equal("answer", _io.Text());
        Assert.Contains(_lines, l => l.Contains("restored=busy"));
    }

    [Fact]
    public void CopyMadeDuringTheRestoreRetriesWins()
    {
        _io.UserCopies("mine");
        _ = Paste();
        _io.OpenFailures = 1;
        // The app that held the clipboard open was writing the user's new copy.
        _io.OpenFailed = () => _io.UserCopies("copied while busy");
        _clock.AdvanceMs(1000);
        Assert.Equal("copied while busy", _io.Text());
        Assert.Contains(_lines, l => l.Contains("restored=0"));
        Assert.False(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void FrontIsCheckedAgainAfterTheModifierWait()
    {
        _input.Held.Add(VirtualKeys.Control);
        _input.ReleaseAt = TimeSpan.FromMilliseconds(60);
        _front.ShellAt = TimeSpan.FromMilliseconds(40);
        string? result = "pending";
        _paste.PasteTemporary("answer", l => result = l);
        _clock.AdvanceMs(600);
        Assert.Equal(PasteService.NoAppText, result);
        Assert.Empty(_input.Sent);
        Assert.Contains(_lines, l => l.Contains("target=shell"));
    }

    [Fact]
    public void TextClipWritesItsRichSideFormats()
    {
        var ids = new Flash.Kit.Clipboard.CaptureFormats(0xC100, 0xC101, 0xC102);
        var html = Encoding.UTF8.GetBytes("Version:0.9\r\n<b>x</b>");
        var rtf = Encoding.ASCII.GetBytes("{\\rtf1 x}");
        var all = ClipData.Text("x", ids, html, rtf);
        Assert.Equal([StandardFormats.UnicodeText, 0xC101u, 0xC102u], all.Select(f => f.Format));
        Assert.Equal(html, all[1].Data);
        Assert.Equal(rtf, all[2].Data);
        // A side file that was not read drops only its own format.
        Assert.Equal([StandardFormats.UnicodeText, 0xC102u], ClipData.Text("x", ids, null, rtf).Select(f => f.Format));
        Assert.Single(ClipData.Text("x", ids, [], null));
    }

    [Fact]
    public void WrittenTextUsesCrLf()
    {
        _ = Paste("a\nb\r\nc");
        Assert.Equal("a\r\nb\r\nc", _io.Text());
    }

    [Fact]
    public void QuitFlushesAPendingRestore()
    {
        _io.UserCopies("mine");
        _ = Paste();
        _paste.FlushPendingRestore();
        Assert.Equal("mine", _io.Text());
        _clock.AdvanceMs(1000);
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void ClipPasteWritesEveryFormatUnmarkedWithoutRestore()
    {
        _io.UserCopies("mine");
        string? result = "pending";
        _paste.PasteFormats([ClipData.UnicodeText("clip"), ClipData.Files([@"C:\a.txt"])], l => result = l);
        _clock.AdvanceMs(1000);
        Assert.Null(result);
        Assert.Single(_input.Sent);
        Assert.Equal([StandardFormats.UnicodeText, StandardFormats.HDrop], _io.Content.Select(c => c.Format));
        Assert.Equal("clip", _io.Text());
        Assert.False(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void ClipCopyNeverSendsKeys()
    {
        string? result = "pending";
        _paste.Copy([ClipData.UnicodeText("clip")], l => result = l);
        _clock.AdvanceMs(1000);
        Assert.Null(result);
        Assert.Empty(_input.Sent);
        Assert.Equal("clip", _io.Text());
    }

    [Fact]
    public void FilesClipIsADropFilesBlock()
    {
        var data = ClipData.Files([@"C:\a", @"C:\b"]).Data;
        Assert.Equal(20u, BitConverter.ToUInt32(data, 0));
        Assert.Equal(1u, BitConverter.ToUInt32(data, 16));
        Assert.Equal("C:\\a\0C:\\b\0\0", Encoding.Unicode.GetString(data, 20, data.Length - 20));
    }

    [Fact]
    public void ListenerRunsDuringAPasteWait()
    {
        _front.AppAt = TimeSpan.FromMilliseconds(200);
        var seen = new List<double>();
        _ = _clock.Once(TimeSpan.FromMilliseconds(100), () => seen.Add(_clock.Now.TotalMilliseconds));
        _paste.PasteTemporary("answer", _ => { });
        _clock.AdvanceMs(1000);
        Assert.Equal([100.0], seen);
        Assert.Equal(200, _input.Sent.Single().At.TotalMilliseconds);
    }

    [Fact]
    public void EveryClipboardCallRunsOnTheClipboardThread()
    {
        var thread = new Thread(() =>
        {
            _io.UserCopies("mine");
            _ = Paste();
            _clock.AdvanceMs(400);
        });
        thread.Start();
        thread.Join();
        Assert.Equal([thread.ManagedThreadId], _io.Threads);
    }

    private string? CopyConcealed(string text = "s3cr3t")
    {
        string? result = "pending";
        _paste.CopyConcealed(text, line => result = line);
        return result;
    }

    [Fact]
    public void ConcealedCopyWritesTheTextAndEveryExclusionInOneOpen()
    {
        _io.UserCopies("mine");
        _io.Calls.Clear();
        Assert.Null(CopyConcealed());
        var ids = _paste.Ids;
        Assert.Equal("check-now", _order.Single());
        Assert.Single(_io.Calls, c => c == "open");
        Assert.Equal([StandardFormats.UnicodeText, ids.Own, ids.Exclude, ids.History, ids.Cloud], _io.Content.Select(c => c.Format));
        Assert.Equal("s3cr3t", _io.Text());
        Assert.Equal(1u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Own).Data));
        Assert.Equal(1u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Exclude).Data));
        Assert.Equal(0u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.History).Data));
        Assert.Equal(0u, BitConverter.ToUInt32(_io.Content.Single(c => c.Format == ids.Cloud).Data));
        Assert.True(_paste.Own.IsOwn(_io.Seq));
        Assert.Empty(_input.Sent);
    }

    [Fact]
    public void TheWatcherNeverStoresAConcealedCopy()
    {
        var captured = new List<Flash.Kit.Clipboard.CapturedClip>();
        var watcher = new Flash.Kit.Clipboard.ClipboardWatcher(_io, () => _paste.Ids, _paste.Own, new Flash.Kit.Clipboard.SourceIdentity(new FakeProcesses()), _clock, captured.Add);
        _ = watcher.Start();
        Assert.Null(CopyConcealed());
        watcher.OnUpdate();
        _clock.AdvanceMs(100);
        var clip = Assert.Single(captured);
        Assert.Equal(Flash.Kit.Clipboard.SkipReason.Own, clip.Skipped);
        Assert.Null(clip.Content);
        Assert.DoesNotContain(_io.Calls, c => c == $"read {StandardFormats.UnicodeText}");
    }

    [Fact]
    public void ConcealedCopyIsClearedAfterItsTimeoutWhileTheClipboardStillHoldsIt()
    {
        Assert.Null(CopyConcealed());
        _clock.Advance(PasteService.ConcealedClearAfter - TimeSpan.FromMilliseconds(1));
        Assert.Equal("s3cr3t", _io.Text());
        _clock.AdvanceMs(2);
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
        // The clear is Flash's own write too: the watcher does not record an empty item.
        Assert.True(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void ConcealedClearLeavesALaterCopyAlone()
    {
        Assert.Null(CopyConcealed());
        _io.UserCopies("mine");
        _clock.Advance(PasteService.ConcealedClearAfter + TimeSpan.FromSeconds(1));
        Assert.Equal("mine", _io.Text());
        Assert.False(_paste.ConcealedClearPending);
    }

    [Fact]
    public void ANewerConcealedCopyReplacesThePendingClear()
    {
        Assert.Null(CopyConcealed("first"));
        _clock.Advance(TimeSpan.FromSeconds(60));
        Assert.Null(CopyConcealed("second"));
        _clock.Advance(TimeSpan.FromSeconds(31));
        Assert.Equal("second", _io.Text());
        _clock.Advance(PasteService.ConcealedClearAfter - TimeSpan.FromSeconds(31) - TimeSpan.FromMilliseconds(1));
        Assert.Equal("second", _io.Text());
        _clock.AdvanceMs(2);
        Assert.Empty(_io.Content);
    }

    [Fact]
    public void AConcealedCopyWhoseMarksFailFailsAndLeavesNoText()
    {
        _io.UserCopies("mine");
        _io.FailFormats.Add(_paste.Ids.Exclude);
        Assert.Equal(PasteService.BusyText, CopyConcealed());
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
        Assert.True(_paste.Own.IsOwn(_io.Seq));
    }

    [Fact]
    public void AConcealedCopyThatCannotOpenFails()
    {
        _io.UserCopies("mine");
        _io.OpenFailures = 100;
        string? result = "pending";
        _paste.CopyConcealed("s3cr3t", line => result = line);
        _clock.AdvanceMs(1000);
        Assert.Equal(PasteService.BusyText, result);
        Assert.Equal("mine", _io.Text());
        Assert.False(_paste.ConcealedClearPending);
    }

    [Fact]
    public void AConcealedCopyDuringAPendingRestoreWinsOverTheRestore()
    {
        _io.UserCopies("mine");
        Assert.Null(Paste());
        Assert.Null(CopyConcealed());
        _clock.AdvanceMs(400);
        Assert.Equal("s3cr3t", _io.Text());
    }

    [Fact]
    public void ATemporaryPasteKeepsTheClearOnTheRestoredSecret()
    {
        Assert.Null(CopyConcealed());
        Assert.Null(Paste());
        _clock.AdvanceMs(400);
        Assert.Equal("s3cr3t", _io.Text());
        Assert.True(_paste.ConcealedClearPending);
        _clock.Advance(PasteService.ConcealedClearAfter);
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
    }

    [Fact]
    public void ATimeoutDuringATemporaryPasteEmptiesInsteadOfRestoring()
    {
        Assert.Null(CopyConcealed());
        _clock.Advance(PasteService.ConcealedClearAfter - TimeSpan.FromMilliseconds(250));
        Assert.Null(Paste());
        Assert.Equal("answer", _io.Text());
        _clock.AdvanceMs(400);
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
        Assert.Contains(_lines, l => l.Contains("restored=marked"));
    }

    [Fact]
    public void QuitClearsAConcealedCopyStillOnTheClipboard()
    {
        Assert.Null(CopyConcealed());
        _paste.FlushPendingRestore();
        _paste.ClearConcealedOnQuit();
        Assert.Empty(_io.Content);
    }

    [Fact]
    public void QuitClearsTheSecretARestoreBroughtBack()
    {
        Assert.Null(CopyConcealed());
        _ = Paste();
        _paste.FlushPendingRestore();
        Assert.Equal("s3cr3t", _io.Text());
        _paste.ClearConcealedOnQuit();
        Assert.Empty(_io.Content);
    }

    [Fact]
    public void AClearThatFoundTheClipboardBusyIsTriedAgainAtQuit()
    {
        Assert.Null(CopyConcealed());
        _io.OpenFailures = 100;
        _clock.Advance(PasteService.ConcealedClearAfter + TimeSpan.FromSeconds(1));
        Assert.Equal("s3cr3t", _io.Text());
        Assert.True(_paste.ConcealedClearPending);
        _io.OpenFailures = 0;
        _paste.ClearConcealedOnQuit();
        Assert.Empty(_io.Content);
    }

    [Fact]
    public void AClearThatFoundTheClipboardBusyTriesAgainLater()
    {
        Assert.Null(CopyConcealed());
        _io.OpenFailures = 5;
        _clock.Advance(PasteService.ConcealedClearAfter + TimeSpan.FromSeconds(1));
        Assert.Equal("s3cr3t", _io.Text());
        _clock.Advance(PasteService.ConcealedRetryAfter);
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
    }

    [Fact]
    public void AClearThatStaysBusyGivesUpUntilQuit()
    {
        Assert.Null(CopyConcealed());
        _io.OpenFailures = 1000;
        _clock.Advance(PasteService.ConcealedClearAfter + TimeSpan.FromMinutes(5));
        Assert.Equal("s3cr3t", _io.Text());
        Assert.True(_paste.ConcealedClearPending);
        var opens = _io.Calls.Count(c => c == "open");
        _clock.Advance(TimeSpan.FromMinutes(5));
        Assert.Equal(opens, _io.Calls.Count(c => c == "open"));
        _io.OpenFailures = 0;
        _paste.ClearConcealedOnQuit();
        Assert.Empty(_io.Content);
    }

    [Fact]
    public void ATemporaryPasteWhileTheClearRetriesDoesNotBringTheSecretBack()
    {
        Assert.Null(CopyConcealed());
        _io.OpenFailures = 1;
        _clock.Advance(PasteService.ConcealedClearAfter);
        Assert.Equal("s3cr3t", _io.Text());
        Assert.Null(Paste());
        _clock.AdvanceMs(400);
        Assert.Empty(_io.Content);
        Assert.False(_paste.ConcealedClearPending);
    }

    [Fact]
    public void QuitLeavesTheUsersLaterCopy()
    {
        Assert.Null(CopyConcealed());
        _io.UserCopies("mine");
        _paste.ClearConcealedOnQuit();
        Assert.Equal("mine", _io.Text());
    }

    [Fact]
    public void ConcealedCopyAndItsClearRunOnTheClipboardThread()
    {
        var thread = new Thread(() =>
        {
            _io.UserCopies("mine");
            _ = CopyConcealed();
            _ = Paste();
            _clock.Advance(PasteService.ConcealedClearAfter + TimeSpan.FromSeconds(1));
            _paste.ClearConcealedOnQuit();
        });
        thread.Start();
        thread.Join();
        Assert.Equal([thread.ManagedThreadId], _io.Threads);
    }

    [Theory]
    [InlineData(0, "0")]
    [InlineData(1, "<4K")]
    [InlineData(4096, "<16K")]
    [InlineData(1048575, "<1M")]
    [InlineData(67108864, ">=64M")]
    public void SizesAreBucketed(long bytes, string bucket) => Assert.Equal(bucket, SizeBuckets.Of(bytes));
}
