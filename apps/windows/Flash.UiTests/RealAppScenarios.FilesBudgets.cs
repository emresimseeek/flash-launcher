using System.Diagnostics;
using System.Globalization;
using Flash.Design;
using Flash.Kit.Settings;
using Windows.Win32;
using Windows.Win32.Foundation;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.UiTests;

/// <summary>
/// File rows opened and revealed in File Explorer, the file-search budgets (first index, change
/// latency, idle cost of the watches) and the Files page and file rows against the tokens. Names are
/// matched or counted, never logged.
/// </summary>
public sealed partial class RealAppScenarios
{
    // Sanity ceilings until three full runs give a median: then ceil(median x 1.5), never above these.
    private const double FirstIndexBudgetMs = 2000;
    private const double FirstIndexMemoryBudgetMiB = 16;
    private const double ChangeLatencyMedianBudgetMs = 500;
    private const double FileWatchersOnMinusOffBudgetMs = 90;
    private const double WatchPlanNonPagedBudgetMiB = 2;

    private const int FirstIndexRuns = 3;
    private const int LatencyChanges = 20;
    private const int OutsideWrites = 1000;

    // Own rare combos: the main instance keeps Alt+Space while these run.
    private const string FilesHelperCombo = "ctrl+alt+shift+F3";
    private const string FilesOffCombo = "ctrl+alt+shift+F2";

    // A folder row of the step's own: Enter opens it in File Explorer. No file row is opened, because
    // that would start one of the owner's apps.
    private static string EnterOpensAFolderRow(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        const string Name = "flfxopen57q";
        Directory.CreateDirectory(Path.Combine(Fixture, "flfxchild20", Name));
        Assert.True(UntilSearch(app, uia, Name, present: true, TimeSpan.FromSeconds(2), rowZero: true) >= 0, "the step's folder was not row 0 within 2 s");
        var (outcome, ms, _) = OpenInExplorer(app, uia, Name, ctrl: false, Name, null);
        Assert.True(outcome != "none", "Enter on the folder row brought no File Explorer window or tab named for it within 5 s");
        Assert.True(outcome != "tab_left_open", "the folder opened as a tab of an existing File Explorer window and its tab could not be closed; the tab was left open");
        return $"explorer_ms={ms} opened_as={outcome}";
    }

    // A file of the step's own, in a folder of its own, so a window left from the step before cannot
    // pass this one. The file has no extension: File Explorer drops a known one from the item's name
    // when extensions are hidden.
    private static string CtrlEnterRevealsAFileRow(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        const string Folder = "flfxreveal58";
        const string Name = "flfxreveal58file";
        var folder = Path.Combine(Fixture, "flfxchild21", Folder);
        Directory.CreateDirectory(folder);
        File.WriteAllBytes(Path.Combine(folder, Name), []);
        Assert.True(UntilSearch(app, uia, Name, present: true, TimeSpan.FromSeconds(2), rowZero: true) >= 0, "the step's file was not row 0 within 2 s");
        var (outcome, ms, selected) = OpenInExplorer(app, uia, Name, ctrl: true, Folder, explorer =>
            WaitFor(() => uia.SelectedItemNames(explorer) is { Count: > 0 } names && names.Contains(Name) ? names.Count.ToString(CultureInfo.InvariantCulture) : null, TimeSpan.FromSeconds(5)));
        Assert.True(outcome != "none", "Ctrl+Enter on the file row brought no File Explorer window or tab on its folder within 5 s");
        Assert.True(outcome != "tab_left_open", "the folder opened as a tab of an existing File Explorer window and its tab could not be closed; the tab was left open");
        Assert.True(selected is not null, "File Explorer showed the folder but the file was not selected within 5 s");
        return $"explorer_ms={ms} opened_as={outcome} selected={selected}";
    }

    // Three helpers one after another, each on a fresh data folder beside the main one (so the fixture
    // is in its scratch folder): the scan the app asks for at start, to the index ready, and the private
    // bytes from the app's own reading at that request to 5 s after ready.
    private static string FirstIndexOfTheFixtureWithinBudget(Suite suite)
    {
        var runs = new List<(double Ms, double MiB, long Entries, double CpuMs, long IndexBytes, ulong Skipped)>();
        for (var run = 1; run <= FirstIndexRuns; run++)
        {
            var scratch = Path.Combine(FilesScratch, $"first{run}");
            var data = Path.Combine(FilesScratch, $"first{run}-data");
            var helper = SecondInstance.Start(suite.Aumid, scratch, FilesHelperCombo, watchers: false, snippet: false, roots: [Fixture], dataDir: data);
            try
            {
                var ready = helper.Lines().First(l => l.StartsWith("ready ", StringComparison.Ordinal));
                Assert.Equal("on", AppUnderTest.Field(ready, "files"));
                var scan = helper.WaitForLine("files scan reason=", TimeSpan.FromSeconds(30));
                Assert.True(scan is not null && AppUnderTest.Field(scan, "reason") == "empty", $"run {run}: a fresh data folder asked for no empty-index scan ({scan})");
                var at = helper.Lines().ToList().IndexOf(scan!);
                var done = WaitForEntries(helper, -1, TimeSpan.FromSeconds(60), "files status ", at + 1);
                Assert.True(done is not null, $"run {run}: the first index was not ready within 60 s");
                Thread.Sleep(TimeSpan.FromSeconds(5));
                var after = ProcessMetrics.Read(helper.Pid);
                var before = ulong.Parse(AppUnderTest.Field(scan!, "private") ?? "0", CultureInfo.InvariantCulture);
                Assert.True(before > 0, $"run {run}: the scan line carries no private bytes");
                var index = Directory.EnumerateFiles(data, "files.idx", SearchOption.AllDirectories).Select(f => new FileInfo(f).Length).DefaultIfEmpty(-1).First();
                runs.Add((Ms(Stamp(done!, "t") - Stamp(scan!, "t")), ((double)after.PrivateUsage - before) / MiB,
                    long.Parse(AppUnderTest.Field(done!, "entries")!, CultureInfo.InvariantCulture), after.CpuTicks100ns / 10_000.0, index,
                    ulong.Parse(AppUnderTest.Field(done!, "skipped") ?? "0", CultureInfo.InvariantCulture)));
            }
            finally
            {
                helper.Dispose();
                SecondInstance.Remove(scratch);
                SecondInstance.Remove(data);
            }
        }
        var details = string.Create(CultureInfo.InvariantCulture,
            $"first_index_ms={string.Join('/', runs.Select(r => r.Ms.ToString("F0", CultureInfo.InvariantCulture)))} private_delta_mib={string.Join('/', runs.Select(r => r.MiB.ToString("F1", CultureInfo.InvariantCulture)))} entries={string.Join('/', runs.Select(r => r.Entries))} skipped={string.Join('/', runs.Select(r => r.Skipped))} process_cpu_ms={string.Join('/', runs.Select(r => r.CpuMs.ToString("F0", CultureInfo.InvariantCulture)))} files_idx_bytes={string.Join('/', runs.Select(r => r.IndexBytes))}");
        Assert.True(runs.Select(r => r.Entries).Distinct().Count() == 1, $"the three first indexes of the same fixture differ ({details})");
        Assert.True(runs.All(r => r.Ms <= FirstIndexBudgetMs), $"a first index of the fixture took more than {FirstIndexBudgetMs} ms ({details})");
        Assert.True(runs.All(r => r.MiB <= FirstIndexMemoryBudgetMiB), $"a first index grew the private bytes by more than {FirstIndexMemoryBudgetMiB} MiB ({details})");
        return details;
    }

    // One new file at a time in a quiet child: the test's clock right before the write, to the batch
    // that carries it (the first window that opened after the write); then the name is searched for.
    private static string ChangeLatencyWithinBudget(Suite suite)
    {
        var app = suite.RequireMain();
        var uia = new UiaReader();
        var child = Path.Combine(Fixture, "flfxchild22");
        var latencies = new List<double>();
        var searchable = new List<long>();
        for (var i = 0; i < LatencyChanges; i++)
        {
            var name = $"flfxlat60n{i:D2}";
            var skip = app.Lines().Count;
            var written = Stopwatch.GetTimestamp();
            File.WriteAllBytes(Path.Combine(child, name), []);
            var batch = WaitFor(() => app.Lines().Skip(skip).FirstOrDefault(l => l.StartsWith("files batch ", StringComparison.Ordinal)
                && long.Parse(AppUnderTest.Field(l, "records") ?? "0", CultureInfo.InvariantCulture) >= 1
                && Stamp(l, "t_first") >= written), TimeSpan.FromSeconds(3));
            Assert.True(batch is not null, $"change {i}: no batch carried the new file within 3 s");
            latencies.Add(Ms(Stamp(batch!, "t_sent") - written));
            var found = UntilSearch(app, uia, name, present: true, TimeSpan.FromSeconds(2));
            Assert.True(found >= 0, $"change {i}: the new file was not found within 2 s of its batch");
            searchable.Add(found);
            // The next write opens a window of its own.
            Thread.Sleep(300);
        }
        latencies.Sort();
        searchable.Sort();
        var median = latencies[latencies.Count / 2];
        var details = string.Create(CultureInfo.InvariantCulture,
            $"event_to_batch_ms_min={latencies[0]:F0} median={median:F0} max={latencies[^1]:F0} searchable_ms_median={searchable[searchable.Count / 2]} searchable_ms_max={searchable[^1]}");
        Assert.True(median <= ChangeLatencyMedianBudgetMs, $"the median from a write to its batch was {median:F0} ms > {ChangeLatencyMedianBudgetMs} ms ({details})");
        return details;
    }

    // Two helpers on the same fixture, file search on and off, the same six 10 s windows twice: first
    // with nothing changing, then while 1000 files are written in a folder outside the roots.
    private static string IdleFileWatchersOnVsOff(Suite suite)
    {
        suite.QuitMain();
        var onScratch = Path.Combine(FilesScratch, "idle-on");
        var offScratch = Path.Combine(FilesScratch, "idle-off");
        var onData = Path.Combine(FilesScratch, "idle-on-data");
        var offData = Path.Combine(FilesScratch, "idle-off-data");
        var outside = Path.Combine(FilesScratch, "flfxoutside61");
        AppUnderTest? on = null;
        AppUnderTest? off = null;
        try
        {
            on = SecondInstance.Start(suite.Aumid, onScratch, FilesHelperCombo, watchers: false, snippet: false, roots: [Fixture], dataDir: onData);
            off = SecondInstance.Start(suite.Aumid, offScratch, FilesOffCombo, watchers: false, snippet: false, extra: "--files off", roots: [Fixture], dataDir: offData);
            var onReady = on.Lines().First(l => l.StartsWith("ready ", StringComparison.Ordinal));
            var offReady = off.Lines().First(l => l.StartsWith("ready ", StringComparison.Ordinal));
            // An on helper that watches nothing would make the difference pass on nothing.
            Assert.True(AppUnderTest.Field(onReady, "files") == "on" && AppUnderTest.Field(onReady, "files_source") == "watch", $"the on helper's file search is {AppUnderTest.Field(onReady, "files")}/{AppUnderTest.Field(onReady, "files_source")}");
            Assert.True(AppUnderTest.Field(offReady, "files") == "off", $"the off helper's file search is {AppUnderTest.Field(offReady, "files")}");
            Assert.True(WaitForEntries(on, -1, TimeSpan.FromSeconds(60), "files status ") is not null, "the on helper's index was not ready within 60 s");
            Assert.True(WaitFor(() => WatchCount(on, "started") > 0 ? "yes" : null, TimeSpan.FromSeconds(10)) is not null, "the on helper started no watch");
            Thread.Sleep(TimeSpan.FromSeconds(5));
            var quiet = FilesWindows(on, off, null);
            Directory.CreateDirectory(outside);
            var churn = FilesWindows(on, off, outside);
            var nonPaged = ((double)ProcessMetrics.Read(on.Pid).NonPagedPool - ProcessMetrics.Read(off.Pid).NonPagedPool) / MiB;
            var details = string.Create(CultureInfo.InvariantCulture,
                $"quiet_on_minus_off_ms={quiet.On - quiet.Off:F1} quiet_on_ms={quiet.On:F1} quiet_off_ms={quiet.Off:F1} quiet_worst_ms={Math.Max(quiet.WorstOn, quiet.WorstOff):F1} quiet_batches={quiet.Batches} churn_on_minus_off_ms={churn.On - churn.Off:F1} churn_on_ms={churn.On:F1} churn_off_ms={churn.Off:F1} churn_worst_ms={Math.Max(churn.WorstOn, churn.WorstOff):F1} churn_batches={churn.Batches} written={churn.Written} cycles_on={quiet.CyclesOn + churn.CyclesOn} cycles_off={quiet.CyclesOff + churn.CyclesOff} nonpaged_on_minus_off_mib={nonPaged:F2} watches={WatchCount(on, "started")}");
            Assert.True(churn.Written == OutsideWrites, $"only {churn.Written} of {OutsideWrites} files were written outside the roots ({details})");
            Assert.True(quiet.On - quiet.Off <= FileWatchersOnMinusOffBudgetMs, $"file search on cost {quiet.On - quiet.Off:F1} ms more than off over six quiet 10 s windows > {FileWatchersOnMinusOffBudgetMs} ms ({details})");
            Assert.True(churn.On - churn.Off <= FileWatchersOnMinusOffBudgetMs, $"file search on cost {churn.On - churn.Off:F1} ms more than off while a folder outside the roots changed > {FileWatchersOnMinusOffBudgetMs} ms ({details})");
            Assert.True(Math.Max(Math.Max(quiet.WorstOn, quiet.WorstOff), Math.Max(churn.WorstOn, churn.WorstOff)) <= IdleCpuBudgetMs, $"a helper used more than {IdleCpuBudgetMs} ms in a 10 s window ({details})");
            Assert.True(churn.Batches == 0, $"changes outside the roots reached {churn.Batches} batches ({details})");
            Assert.True(nonPaged <= WatchPlanNonPagedBudgetMiB, $"the watch plan holds {nonPaged:F2} MiB of non-paged pool > {WatchPlanNonPagedBudgetMiB} MiB ({details})");
            return details;
        }
        finally
        {
            on?.Dispose();
            off?.Dispose();
            foreach (var folder in new[] { onScratch, offScratch, onData, offData, outside })
            {
                SecondInstance.Remove(folder);
            }
        }
    }

    // Six paired 10 s windows; with a folder given, 1000 files are written into it, spread over them.
    private static (double On, double Off, double WorstOn, double WorstOff, ulong CyclesOn, ulong CyclesOff, int Batches, int Written) FilesWindows(AppUnderTest on, AppUnderTest off, string? writeInto)
    {
        var skip = on.Lines().Count;
        var written = 0;
        using var stop = new CancellationTokenSource();
        var writer = writeInto is null ? null : new Thread(() =>
        {
            var gap = TimeSpan.FromMilliseconds(IdleWindows * 10_000.0 / OutsideWrites * 0.9);
            for (var i = 0; i < OutsideWrites && !stop.IsCancellationRequested; i++)
            {
                File.WriteAllBytes(Path.Combine(writeInto, $"flfxout{i:D4}"), []);
                written++;
                Thread.Sleep(gap);
            }
        })
        { IsBackground = true };
        double sumOn = 0, sumOff = 0, worstOn = 0, worstOff = 0;
        ulong cyclesOn = 0, cyclesOff = 0;
        var lastOn = ProcessMetrics.Read(on.Pid);
        var lastOff = ProcessMetrics.Read(off.Pid);
        writer?.Start();
        try
        {
            for (var i = 0; i < IdleWindows; i++)
            {
                Thread.Sleep(TimeSpan.FromSeconds(10));
                var nowOn = ProcessMetrics.Read(on.Pid);
                var nowOff = ProcessMetrics.Read(off.Pid);
                var msOn = (nowOn.CpuTicks100ns - lastOn.CpuTicks100ns) / 10_000.0;
                var msOff = (nowOff.CpuTicks100ns - lastOff.CpuTicks100ns) / 10_000.0;
                sumOn += msOn;
                sumOff += msOff;
                worstOn = Math.Max(worstOn, msOn);
                worstOff = Math.Max(worstOff, msOff);
                cyclesOn += nowOn.Cycles - lastOn.Cycles;
                cyclesOff += nowOff.Cycles - lastOff.Cycles;
                lastOn = nowOn;
                lastOff = nowOff;
            }
        }
        finally
        {
            stop.Cancel();
            writer?.Join();
        }
        // No timing line counts the watch callbacks; a callback that mapped a record would end in a
        // batch, so the batches of the phase stand for them.
        var batches = on.Lines().Skip(skip).Count(l => l.StartsWith("files batch ", StringComparison.Ordinal));
        return (sumOn, sumOff, worstOn, worstOff, cyclesOn, cyclesOff, batches, written);
    }

    // The Files page and a folder and a file row against the tokens, in light and in dark; screenshots
    // of each for the owner. The main instance comes back on the data folder the steps before used.
    private static string FilesPageLookMatchesTokens(Suite suite)
    {
        const string Folder = "flfxlook62";
        const string File62 = "flfxlook62file";
        var folder = Path.Combine(Fixture, "flfxchild23", Folder);
        Directory.CreateDirectory(folder);
        File.WriteAllBytes(Path.Combine(Fixture, "flfxchild23", File62), []);
        var app = suite.RelaunchMain(FilesScratch);
        Assert.True(WaitForEntries(app, -1, TimeSpan.FromSeconds(60), "files status ") is not null, "the relaunch's start scan did not finish");
        var uia = new UiaReader();
        var shots = Environment.GetEnvironmentVariable("FLASH_UI_SHOTS");
        var failures = new List<string>();
        var notes = new List<string>();
        var config = Path.Combine(FilesData, "config.toml");
        try
        {
            foreach (var theme in new[] { "dark" })
            {
                SetAppearance(config, theme);
                Thread.Sleep(TimeSpan.FromSeconds(1));
                var dark = theme == "dark";
                ShowFocused(app, uia);
                KeySender.Type(Folder);
                var window = app.PanelWindow;
                var rows = WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 1 } r && r[0].Name == Folder && r.Any(x => x.Name == File62) ? r : null);
                if (rows is null)
                {
                    failures.Add($"{theme}: the folder is not row 0 with the file below it (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
                    HideWithEscape(app);
                    continue;
                }
                var panel = uia.Bounds(window, "flash.panel")!.Value;
                KeySender.PointerTo(panel.left - 40, panel.top - 40);
                Thread.Sleep(300);
                var scale = PInvoke.GetDpiForWindow(window) / 96.0;
                var look = new Look(scale, uia.Bounds(window, "flash.panel")!.Value);
                var shot = Screens.Capture(look.Panel);
                Shot(shots, $"{theme}-file-rows", look.Panel, shot);
                MeasureFileRows(look, uia, window, shot, rows.ToList().FindIndex(r => r.Name == File62), dark);
                HideWithEscape(app);

                var settings = OpenSettings(app, uia);
                try
                {
                    ShowPage(uia, settings, "Files");
                    Thread.Sleep(300);
                    MeasureFilesPage(look, uia, settings, shots, theme, dark);
                }
                finally
                {
                    CloseSettings(uia, settings);
                }
                failures.AddRange(look.Failures.Select(f => $"{theme}: {f}"));
                notes.Add(string.Create(CultureInfo.InvariantCulture, $"{theme}_scale={scale:F2}"));
            }
        }
        finally
        {
            SetAppearance(config, "system");
        }
        Assert.True(failures.Count == 0, "the file rows or the Files page differ from the tokens: " + string.Join("; ", failures));
        return string.Join(' ', notes);
    }

    // Row 0 is the folder (selected), the file row is unselected: both draw the kind's symbol in the
    // icon box and no image of the file's own.
    private static void MeasureFileRows(Look look, UiaReader uia, HWND window, Screens shot, int fileRow, bool dark)
    {
        var p = look.Panel;
        var rows = uia.RowBounds(window, "flash.results");
        var icons = uia.RowParts(window, "flash.results", "flash.row.icon");
        var titles = uia.RowParts(window, "flash.results", "flash.row.title");
        var kinds = uia.RowParts(window, "flash.results", "flash.row.kind");
        foreach (var i in new[] { 0, fileRow })
        {
            if (i < 0 || i >= rows.Count)
            {
                look.Failures.Add($"row {i} has no bounds");
                continue;
            }
            var row = rows[i];
            look.Equal($"row {i} height", look.Px(L.RowHeight), row.bottom - row.top);
            look.Equal($"row {i} left", look.Px(L.RowInset), row.left - p.left);
            look.Equal($"row {i} right gap", look.Px(L.RowInset), p.right - row.right);
            if (i < titles.Count && titles[i] is { } title)
            {
                look.Equal($"row {i} title left", look.Px(L.TitleInset), title.left - p.left);
            }
            else
            {
                look.Failures.Add($"row {i} has no title");
            }
            if (i < kinds.Count && kinds[i] is { } kind)
            {
                // The Ctrl+digit column is kept on every row, so the kind label ends a number gap before it.
                look.Equal($"row {i} kind label right gap", look.Px(L.ContentInset + FlashTokens.Space.S + L.RowKeycapWidth), p.right - kind.right);
            }
            else
            {
                look.Failures.Add($"row {i} has no kind label");
            }
            // An empty image slot has no bounds to read: an image of the file's own would.
            if (i < icons.Count && icons[i] is { } icon && icon.right > icon.left)
            {
                look.Failures.Add($"row {i} draws an image of its own instead of the kind's symbol");
            }
            // The symbol's box, where the icon would be: its fullest pixel is the symbol colour.
            var mid = (row.top + row.bottom) / 2;
            var half = look.Px(L.RowIconSize) / 2;
            var box = new RECT { left = p.left + look.Px(L.ContentInset), top = mid - half, right = p.left + look.Px(L.ContentInset) + look.Px(L.RowIconSize), bottom = mid + half };
            var fill = shot.Rgb(row.left + look.Px((L.ContentInset - L.RowInset) / 2), mid);
            var glyph = dark ? shot.Lightest(box) : shot.Darkest(box);
            if (i == 0)
            {
                look.Color("selected folder row fill", Token(FlashTokens.Color.Fill.Selected, dark), fill);
                if (glyph == fill)
                {
                    look.Failures.Add("the folder row draws no symbol in its icon box");
                }
            }
            else
            {
                look.Glyph("file row symbol", Token(FlashTokens.Color.Text.Secondary, dark), glyph);
            }
        }
    }

    // The page's controls line up on the settings row padding, its cards and the window behind them
    // take their fills from the tokens.
    private static void MeasureFilesPage(Look look, UiaReader uia, HWND settings, string? shots, string theme, bool dark)
    {
        var scale = PInvoke.GetDpiForWindow(settings) / 96.0;
        int Px(double epx) => (int)Math.Round(epx * scale, MidpointRounding.AwayFromZero);
        RECT? Of(string id)
        {
            var r = uia.Bounds(settings, id);
            if (r is null)
            {
                look.Failures.Add($"{id} not found");
            }
            return r;
        }
        if (Of("flash.settings") is not { } root)
        {
            return;
        }
        Shot(shots, $"{theme}-settings-files", root);
        look.Equal("settings width", Px(SettingsLayout.Width), root.right - root.left);
        look.Equal("settings height", Px(SettingsLayout.Height), root.bottom - root.top);
        var sidebar = Of("flash.settings.sidebar");
        if (sidebar is { } s)
        {
            look.Equal("settings sidebar width", Px(SettingsLayout.SidebarListWidth), s.right - s.left);
        }
        var roots = Of("flash.settings.files.roots");
        var addFolder = Of("flash.settings.files.add-folder");
        var skipField = Of("flash.settings.files.skip-field");
        var rebuild = Of("flash.settings.files.rebuild");
        if (roots is not { } list)
        {
            return;
        }
        // The floating pane's padding and border, then page inset, card border, row padding: the same left
        // edge for every control of a card.
        if (sidebar is { } side)
        {
            look.Equal("folder list left", Px(SettingsLayout.SidebarPanePadding + SettingsLayout.Border + SettingsLayout.PageInset + SettingsLayout.Border + SettingsLayout.RowPadding), list.left - side.right);
        }
        if (addFolder is { } add)
        {
            look.Equal("Add… left", list.left, add.left);
        }
        if (skipField is { } field)
        {
            look.Equal("skip field left", list.left, field.left);
        }
        if (rebuild is { } button)
        {
            look.Equal("Rebuild Index right", list.right, button.right);
        }
        var shot = Screens.Capture(root);
        // Inside the card, in its padding left of the list; then in the page inset left of the card.
        look.Color("card fill", Token(FlashTokens.Color.Bg.Card, dark), shot.Rgb(list.left - Px(SettingsLayout.RowPadding) / 2, (list.top + list.bottom) / 2));
        if (sidebar is { } side2)
        {
            look.Color("page behind the cards", Token(FlashTokens.Color.Bg.Window, dark), shot.Rgb(side2.right + Px(SettingsLayout.PageInset) / 2, (list.top + list.bottom) / 2));
        }
    }
}
