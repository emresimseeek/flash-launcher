using System.Diagnostics;
using System.Globalization;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// File search in the real app: the large fixture of the run's scratch folder indexed, then followed
/// through creates, renames, removes, moves, a new top-level folder, an overflow, the skip rules, long
/// paths, a restart, a settings change and a deleted child. Names are counted or matched, never logged.
/// </summary>
public sealed partial class RealAppScenarios
{
    private const string BurstCombo = "ctrl+alt+shift+F4";

    private static string? _fixture;
    private static long _admitted;

    private static string FilesScratch => Path.Combine(_scratchRoot!, $"{_runStamp}-files");

    private static string Fixture => _fixture ?? throw new InvalidOperationException("the large fixture was not made");

    private static string FilesData => Path.Combine(FilesScratch, "data");

    // The large fixture's main instance: a fresh data folder whose only root is the fixture.
    private static string FilesFirstScanIndexesTheFixture(Suite suite)
    {
        _fixture = FileFixture.Large(FilesScratch, out _admitted, out var generated);
        FileFixture.WriteRoots(FilesData, Fixture);
        var app = suite.RelaunchMain(FilesScratch);
        var ready = app.Lines().First(l => l.StartsWith("ready ", StringComparison.Ordinal));
        Assert.Equal("on", AppUnderTest.Field(ready, "files"));
        Assert.Equal("watch", AppUnderTest.Field(ready, "files_source"));
        Assert.Equal("1", AppUnderTest.Field(ready, "files_roots"));
        var scan = app.WaitForLine("files scan reason=", TimeSpan.FromSeconds(30));
        Assert.True(scan is not null, "no scan was asked for on a fresh data folder");
        Assert.Equal("empty", AppUnderTest.Field(scan!, "reason"));
        var done = WaitForEntries(app, _admitted, TimeSpan.FromSeconds(60), "files status ");
        Assert.True(done is not null, $"the first scan did not reach {_admitted} entries within 60 s (last: {LastFiles(app, "files status ")})");
        var uia = new UiaReader();
        foreach (var skipped in FileFixture.Skipped)
        {
            var name = $"flfxskipped{skipped.TrimStart('.').ToLowerInvariant()}007.txt";
            Assert.False(Searchable(app, uia, name), $"a name inside a skipped child ({skipped}) was found");
        }
        var watch = LastFiles(app, "files watch ");
        return $"entries={_admitted} scan_ms={Ms(Stamp(done!, "t") - Stamp(scan!, "t")):F0} generated_ms={generated} watch=[{watch}]";
    }

    private static string CreatedFileBecomesSearchable(Suite suite)
    {
        var app = suite.RequireMain();
        var path = Path.Combine(Fixture, "flfxchild05", "flfxcreated45q.txt");
        var watch = Stopwatch.StartNew();
        File.WriteAllBytes(path, []);
        var ms = UntilSearch(app, new UiaReader(), "flfxcreated45q.txt", present: true, TimeSpan.FromSeconds(2), rowZero: true);
        Assert.True(ms >= 0, "the created file was not row 0 within 2 s of the write");
        return $"found_ms={watch.ElapsedMilliseconds}";
    }

    private static string RenamedFileFollows(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        var from = Path.Combine(Fixture, "flfxchild05", "flfxcreated45q.txt");
        var to = Path.Combine(Fixture, "flfxchild05", "flfxrenamed46q.txt");
        var watch = Stopwatch.StartNew();
        File.Move(from, to);
        Assert.True(UntilSearch(app, uia, "flfxrenamed46q.txt", present: true, TimeSpan.FromSeconds(2)) >= 0, "the new name was not found within 2 s");
        Assert.True(UntilSearch(app, uia, "flfxcreated45q.txt", present: false, TimeSpan.FromSeconds(2) - watch.Elapsed) >= 0, "the old name was still found 2 s after the rename");
        return $"followed_ms={watch.ElapsedMilliseconds}";
    }

    private static string RemovedFileDisappears(Suite suite)
    {
        var app = suite.RequireMain();
        var watch = Stopwatch.StartNew();
        File.Delete(Path.Combine(Fixture, "flfxchild05", "flfxrenamed46q.txt"));
        Assert.True(UntilSearch(app, new UiaReader(), "flfxrenamed46q.txt", present: false, TimeSpan.FromSeconds(2)) >= 0, "the removed file was still found 2 s after the delete");
        return $"gone_ms={watch.ElapsedMilliseconds}";
    }

    // 500 entries made outside the roots, then moved in by one rename: the core walks the folder that
    // appeared, so all of it is indexed, not just its name.
    private static string FolderMovedInIsIndexedWhole(Suite suite)
    {
        var app = suite.RequireMain();
        var outside = Path.Combine(FilesScratch, "flfxoutside48");
        for (var d = 0; d < 10; d++)
        {
            var folder = Path.Combine(outside, $"flfxmoved48d{d}");
            Directory.CreateDirectory(folder);
            for (var f = 0; f < 49; f++)
            {
                File.WriteAllBytes(Path.Combine(folder, $"flfxmoved48d{d}f{f:D2}.txt"), []);
            }
        }
        var before = CurrentEntries(app);
        var skip = app.Lines().Count;
        var watch = Stopwatch.StartNew();
        Directory.Move(outside, Path.Combine(Fixture, "flfxchild07", "flfxmoved48"));
        var done = WaitForEntries(app, before + 501, TimeSpan.FromSeconds(5), "files index ", skip);
        Assert.True(done is not null, $"the moved folder's 501 entries were not indexed within 5 s (before {before}, last: {LastFiles(app, "files index ")})");
        return $"indexed_ms={watch.ElapsedMilliseconds} entries={before + 501}";
    }

    private static string NewTopLevelFolderGetsWatched(Suite suite)
    {
        var app = suite.RequireMain();
        var started = WatchCount(app, "started");
        var top = Path.Combine(Fixture, "flfxtop49");
        Directory.CreateDirectory(top);
        Thread.Sleep(TimeSpan.FromSeconds(1));
        var watch = Stopwatch.StartNew();
        File.WriteAllBytes(Path.Combine(top, "flfxtop49file.txt"), []);
        Assert.True(UntilSearch(app, new UiaReader(), "flfxtop49file.txt", present: true, TimeSpan.FromSeconds(2)) >= 0, "a file in the new top-level folder was not found within 2 s");
        var after = WatchCount(app, "started");
        Assert.True(after == started + 1, $"files watch started went from {started} to {after}, not up by one");
        return $"found_ms={watch.ElapsedMilliseconds} started={after}";
    }

    // A helper with a 16 KB buffer and 50 000 files written into its one watched child.
    private static string OverflowRescansTheChild(Suite suite)
    {
        var scratch = Path.Combine(_scratchRoot!, $"{_runStamp}-burst");
        var root = Path.Combine(scratch, "flfx-burst");
        var child = Path.Combine(root, "flfxburstchild");
        Directory.CreateDirectory(child);
        foreach (var file in Directory.EnumerateFiles(Path.Combine(Fixture, "flfxchild09"), "*", SearchOption.AllDirectories).Take(1000))
        {
            File.WriteAllBytes(Path.Combine(child, Path.GetFileName(file)), []);
        }
        suite.QuitHelper();
        suite.HelperScratch = scratch;
        suite.Helper = SecondInstance.Start(suite.Aumid, scratch, BurstCombo, watchers: false, snippet: false, extra: "--probe-files-buffer 16384", roots: [root]);
        var helper = suite.Helper;
        // The child folder is an entry of its own.
        var first = WaitForEntries(helper, 1001, TimeSpan.FromSeconds(30), "files status ");
        Assert.True(first is not null, $"the burst helper did not index its child and 1000 files ({LastFiles(helper, "files status ")})");
        var skip = helper.Lines().Count;
        for (var f = 0; f < 50; f++)
        {
            var folder = Path.Combine(child, $"flfxburst{f:D2}");
            Directory.CreateDirectory(folder);
            for (var i = 0; i < 999; i++)
            {
                File.WriteAllBytes(Path.Combine(folder, $"flfxb{f:D2}x{i:D3}.txt"), []);
            }
        }
        var wrote = Stopwatch.StartNew();
        var expected = 1001 + 50 * 1000;
        var done = WaitForEntries(helper, expected, TimeSpan.FromSeconds(60), "files index ", skip)
            ?? WaitForEntries(helper, expected, TimeSpan.FromSeconds(1), "files status ", skip);
        var watchLine = LastFiles(helper, "files watch ");
        var overflow = watchLine is null ? 0 : long.Parse(AppUnderTest.Field(watchLine, "overflow") ?? "0", CultureInfo.InvariantCulture);
        Assert.True(done is not null, $"the index did not reach {expected} entries within 60 s of the last write (last: {LastFiles(helper, "files index ")})");
        Assert.True(overflow >= 1, $"no overflow was seen at a 16 KB buffer ({watchLine})");
        return $"consistent_ms={wrote.ElapsedMilliseconds} overflow={overflow} batches={helper.Lines().Skip(skip).Count(l => l.StartsWith("files batch ", StringComparison.Ordinal))}";
    }

    private static string JunctionAndSkippedFoldersStayOut(Suite suite)
    {
        suite.QuitHelper();
        var app = suite.RequireMain();
        var uia = new UiaReader();
        ShowFocused(app, uia);
        KeySender.Type("flfxjunction");
        var window = app.PanelWindow;
        var rows = WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r.Any(x => x.Name == "flfxjunction") ? r : null);
        HideWithEscape(app);
        Assert.True(rows is not null, "the junction is not a row");
        Assert.Equal(1, rows!.Count(r => r.Name == "flfxjunction"));
        Assert.False(Searchable(app, uia, "flfxskippedhidden042.txt"), "a name in the dot-folder was found");
        var skip = app.Lines().Count;
        File.WriteAllBytes(Path.Combine(Fixture, "flfxchild00", "node_modules", "flfxnew51q.txt"), []);
        var dropped = WaitFor(() => app.Lines().Skip(skip).LastOrDefault(l => l.StartsWith("files batch ", StringComparison.Ordinal) && AppUnderTest.Field(l, "dropped") != "0"), TimeSpan.FromSeconds(2));
        Assert.True(dropped is not null, "the file made inside node_modules reached no dropped count");
        Assert.False(Searchable(app, uia, "flfxnew51q.txt"), "the file made inside node_modules was found");
        return $"junction_rows=1 dropped={AppUnderTest.Field(dropped!, "dropped")}";
    }

    // Changes under the 260+ subtree are followed by name; one under the 4096+ subtree is never sent as
    // is, and the index still ends equal to the disk.
    private static string LongPathsFollowChanges(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        var deep260 = Deepest(Path.Combine(Fixture, "flfxlong260"));
        var deep4096 = Deepest(Path.Combine(Fixture, "flfxlong4096"));
        var a = Path.Combine(deep260, "flfxlong52a.txt");
        File.WriteAllBytes(a, []);
        Assert.True(UntilSearch(app, uia, "flfxlong52a.txt", present: true, TimeSpan.FromSeconds(2)) >= 0, "a file made past 260 characters was not found");
        var b = Path.Combine(deep260, "flfxlong52b.txt");
        File.Move(a, b);
        Assert.True(UntilSearch(app, uia, "flfxlong52b.txt", present: true, TimeSpan.FromSeconds(2)) >= 0, "the renamed long-path file was not found");
        Assert.True(UntilSearch(app, uia, "flfxlong52a.txt", present: false, TimeSpan.FromSeconds(2)) >= 0, "the old long-path name was still found");
        var before = CurrentEntries(app);
        var skip = app.Lines().Count;
        File.WriteAllBytes(Path.Combine(deep4096, "flfxlong52c.txt"), []);
        var done = WaitForEntries(app, before + 1, TimeSpan.FromSeconds(5), "files index ", skip);
        Assert.True(done is not null, $"the change past 4096 bytes did not reach the index ({LastFiles(app, "files index ")})");
        Assert.DoesNotContain(app.Lines().Skip(skip), l => l.StartsWith("files refused ", StringComparison.Ordinal));
        var revealed = OpenLongInExplorer(app, uia, "flfxlong52b.txt", ctrl: true, Path.GetFileName(deep260));
        var opened = OpenLongInExplorer(app, uia, Path.GetFileName(deep260), ctrl: false, Path.GetFileName(deep260));
        File.Delete(b);
        Assert.True(UntilSearch(app, uia, "flfxlong52b.txt", present: false, TimeSpan.FromSeconds(2)) >= 0, "the removed long-path file was still found");
        return $"over_long=rescan reveal_260={revealed} open_260={opened}";
    }

    // Changes made while Flash was closed are found after the relaunch's start scan.
    private static string RestartFindsChangesMadeWhileClosed(Suite suite)
    {
        suite.QuitMain();
        var child = Path.Combine(Fixture, "flfxchild11");
        File.WriteAllBytes(Path.Combine(child, "flfxclosed53new.txt"), []);
        var first = Directory.EnumerateFiles(child, "*", SearchOption.AllDirectories).First(f => !f.EndsWith("flfxclosed53new.txt", StringComparison.Ordinal));
        var renamedFrom = Path.GetFileName(first);
        File.Move(first, Path.Combine(Path.GetDirectoryName(first)!, "flfxclosed53moved.txt"));
        var removed = Directory.EnumerateFiles(Path.Combine(Fixture, "flfxchild12"), "*", SearchOption.AllDirectories).First();
        var removedName = Path.GetFileName(removed);
        File.Delete(removed);
        var app = suite.RelaunchMain(FilesScratch);
        var scan = app.WaitForLine("files scan reason=", TimeSpan.FromSeconds(30));
        Assert.True(scan is not null && AppUnderTest.Field(scan, "reason") == "start", $"the relaunch did not scan for its start ({scan})");
        Assert.True(WaitForEntries(app, -1, TimeSpan.FromSeconds(60), "files status ") is not null, "the start scan did not finish");
        var uia = new UiaReader();
        Assert.True(Searchable(app, uia, "flfxclosed53new.txt"), "a file made while closed was not found");
        Assert.True(Searchable(app, uia, "flfxclosed53moved.txt"), "a file renamed while closed was not found by its new name");
        Assert.False(Searchable(app, uia, renamedFrom), "a file renamed while closed was still found by its old name");
        Assert.False(Searchable(app, uia, removedName), "a file removed while closed was still found");
        return "reason=start";
    }

    private static string SettingsRootsChangeRescans(Suite suite)
    {
        var app = suite.RequireMain();
        var second = Path.Combine(FilesScratch, "flfx-second");
        Directory.CreateDirectory(second);
        File.WriteAllBytes(Path.Combine(second, "flfxsecond54q.txt"), []);
        var started = WatchCount(app, "started");
        var skip = app.Lines().Count;
        FileFixture.WriteRoots(FilesData, Fixture, second);
        var scan = app.WaitForLine("files scan reason=settings", TimeSpan.FromSeconds(10), skip);
        Assert.True(scan is not null, "adding a root by a hand edit asked for no scan");
        Assert.True(WaitForEntries(app, -1, TimeSpan.FromSeconds(60), "files status ", skip) is not null, "the settings scan did not finish");
        var uia = new UiaReader();
        Assert.True(Searchable(app, uia, "flfxsecond54q.txt"), "the added root's file was not found");
        var afterAdd = WatchCount(app, "started");
        Assert.True(afterAdd > started, "the new plan started no watch");
        skip = app.Lines().Count;
        FileFixture.WriteRoots(FilesData, Fixture);
        Assert.True(app.WaitForLine("files scan reason=settings", TimeSpan.FromSeconds(10), skip) is not null, "removing the root asked for no scan");
        Assert.True(WaitForEntries(app, -1, TimeSpan.FromSeconds(60), "files status ", skip) is not null, "the second settings scan did not finish");
        Assert.False(Searchable(app, uia, "flfxsecond54q.txt"), "the removed root's file was still found");
        return $"watch_started={started}->{afterAdd}->{WatchCount(app, "started")}";
    }

    // The Files page adds a skip name; that child's rows go after the rescan, and the core's file has it.
    private static string SkipListChangeApplies(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        Assert.True(Searchable(app, uia, "flfxc03d05f11"), "a name in the child about to be skipped was not found first");
        var settings = OpenSettings(app, uia);
        try
        {
            ShowPage(uia, settings, "Files");
            Assert.True(uia.SetValue(settings, "flash.settings.files.skip-field", "flfxchild03"), "the skip name could not be typed");
            var skip = app.Lines().Count;
            Assert.True(uia.Invoke(settings, "flash.settings.files.add-skip"), "Add could not be invoked");
            Assert.True(app.WaitForLine("files scan reason=settings", TimeSpan.FromSeconds(10), skip) is not null, "the new skip name asked for no scan");
            Assert.True(WaitForEntries(app, -1, TimeSpan.FromSeconds(60), "files status ", skip) is not null, "the scan after the skip change did not finish");
        }
        finally
        {
            CloseSettings(uia, settings);
        }
        Assert.False(Searchable(app, uia, "flfxc03d05f11"), "a name in the newly skipped child was still found");
        var config = File.ReadAllText(Path.Combine(FilesData, "config.toml"));
        Assert.Contains("flfxchild03", config, StringComparison.Ordinal);
        return "skip_added=1";
    }

    private static string DeletedAndRecreatedChildIsWatchedAgain(Suite suite)
    {
        var app = suite.RequireMain();
        var started = WatchCount(app, "started");
        var recreated = WatchCount(app, "recreated");
        var child = Path.Combine(Fixture, "flfxchild04");
        Directory.Delete(child, recursive: true);
        Thread.Sleep(TimeSpan.FromSeconds(1));
        Directory.CreateDirectory(child);
        Thread.Sleep(TimeSpan.FromSeconds(1));
        var watch = Stopwatch.StartNew();
        File.WriteAllBytes(Path.Combine(child, "flfxback56q.txt"), []);
        Assert.True(UntilSearch(app, new UiaReader(), "flfxback56q.txt", present: true, TimeSpan.FromSeconds(5)) >= 0, "a file in the recreated child was not found within 5 s");
        var nowStarted = WatchCount(app, "started");
        var nowRecreated = WatchCount(app, "recreated");
        Assert.True(nowStarted > started || nowRecreated > recreated, $"no watch started or was recreated for the child ({LastFiles(app, "files watch ")})");
        return $"found_ms={watch.ElapsedMilliseconds} started={started}->{nowStarted} recreated={recreated}->{nowRecreated}";
    }

    // One search: the panel shown, the name typed, the rows read once they answer this query, hidden.
    private static bool Searchable(AppUnderTest app, UiaReader uia, string name, bool rowZero = false)
    {
        ShowFocused(app, uia);
        var before = app.Lines().Count;
        KeySender.Type(name);
        var window = app.PanelWindow;
        // The rows of this query are drawn once its rows line arrives; a short settle covers the redraw.
        _ = app.WaitForLine("rows ", TimeSpan.FromSeconds(1), before);
        Thread.Sleep(50);
        var rows = uia.Rows(window, "flash.results");
        HideWithEscape(app);
        // A row title is the whole file name, so a typed stem matches the rows it begins.
        return rowZero ? rows.Count > 0 && rows[0].Name == name : rows.Any(r => r.Name.StartsWith(name, StringComparison.Ordinal));
    }

    // Searches again until the name is found (or gone); the milliseconds it took, or -1.
    private static long UntilSearch(AppUnderTest app, UiaReader uia, string name, bool present, TimeSpan limit, bool rowZero = false)
    {
        var watch = Stopwatch.StartNew();
        do
        {
            if (Searchable(app, uia, name, rowZero) == present)
            {
                return watch.ElapsedMilliseconds;
            }
        }
        while (watch.Elapsed < limit);
        return -1;
    }

    // The first status line after skip in state READY with the entry count (any count when negative).
    private static string? WaitForEntries(AppUnderTest app, long entries, TimeSpan limit, string prefix, int skip = 0) =>
        WaitFor(() => app.Lines().Skip(skip).FirstOrDefault(l => l.StartsWith(prefix, StringComparison.Ordinal)
            && AppUnderTest.Field(l, "state") == "3"
            && (entries < 0 || AppUnderTest.Field(l, "entries") == entries.ToString(CultureInfo.InvariantCulture))), limit);

    private static string? LastFiles(AppUnderTest app, string prefix) => app.Lines().LastOrDefault(l => l.StartsWith(prefix, StringComparison.Ordinal));

    private static long CurrentEntries(AppUnderTest app)
    {
        // App.Files logs "files index" 500 ms after each "files batch"; wait for any pending
        // snapshot so callers never read a pre-batch count.
        var lines = app.Lines();
        var lastBatch = -1;
        var lastIndex = -1;
        for (var i = lines.Count - 1; i >= 0 && (lastBatch < 0 || lastIndex < 0); i--)
        {
            if (lastBatch < 0 && lines[i].StartsWith("files batch ", StringComparison.Ordinal))
            {
                lastBatch = i;
            }
            if (lastIndex < 0 && lines[i].StartsWith("files index ", StringComparison.Ordinal))
            {
                lastIndex = i;
            }
        }
        if (lastBatch > lastIndex)
        {
            _ = WaitForEntries(app, -1, TimeSpan.FromSeconds(2), "files index ", lastBatch + 1);
        }
        var line = app.Lines().LastOrDefault(l => (l.StartsWith("files index ", StringComparison.Ordinal) || l.StartsWith("files status ", StringComparison.Ordinal)) && AppUnderTest.Field(l, "state") == "3");
        Assert.True(line is not null, "no index count yet");
        return long.Parse(AppUnderTest.Field(line!, "entries")!, CultureInfo.InvariantCulture);
    }

    private static long WatchCount(AppUnderTest app, string field) =>
        LastFiles(app, "files watch ") is { } line ? long.Parse(AppUnderTest.Field(line, field) ?? "0", CultureInfo.InvariantCulture) : 0;

    private static string Deepest(string folder)
    {
        var at = folder;
        while (Directory.EnumerateDirectories(at).FirstOrDefault() is { } next)
        {
            at = next;
        }
        return at;
    }

    // Ctrl+Enter reveals the row in File Explorer; a window (or tab) named for its folder must come.
    // The shell may not take a path past 260 characters: a failure is reported, not hidden.
    private static string OpenLongInExplorer(AppUnderTest app, UiaReader uia, string name, bool ctrl, string folderName) =>
        OpenInExplorer(app, uia, name, ctrl, folderName, null).Outcome;

    // Enter or Ctrl+Enter on the row titled name; the File Explorer window (or tab) named for
    // folderName that comes within 5 s is read by inspect, if given, and then closed: a tab by its own
    // close button, a window of its own by message. Outcome none, tab, tab_left_open or window.
    private static (string Outcome, long Ms, string? Read) OpenInExplorer(AppUnderTest app, UiaReader uia, string name, bool ctrl, string folderName, Func<HWND, string?>? inspect)
    {
        var known = ExplorerWindows().Select(w => w.Window).ToHashSet();
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, name, name);
        var watch = Stopwatch.StartNew();
        if (ctrl)
        {
            _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_RETURN);
        }
        else
        {
            KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        }
        var shown = WaitFor(() =>
        {
            foreach (var (window, title) in ExplorerWindows())
            {
                if (TitleNames(title, folderName))
                {
                    return (object)(window, known.Contains(window));
                }
            }
            return null;
        }, TimeSpan.FromSeconds(5));
        var ms = watch.ElapsedMilliseconds;
        if (shown is null)
        {
            HideWithEscape(app);
            return ("none", ms, null);
        }
        var (explorer, asTab) = ((HWND, bool))shown;
        string? read = null;
        try
        {
            read = inspect?.Invoke(explorer);
        }
        finally
        {
            if (!asTab)
            {
                _ = PInvoke.PostMessage(explorer, PInvoke.WM_CLOSE, default, default);
            }
        }
        if (asTab)
        {
            return (uia.CloseTab(explorer, folderName) ? "tab" : "tab_left_open", ms, read);
        }
        return ("window", ms, read);
    }
}
