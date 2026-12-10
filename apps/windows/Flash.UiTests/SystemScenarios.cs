using System.Diagnostics;
using System.Globalization;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// The steps that need a system state other than the one Flash starts with: the light/dark mode
/// switched while Flash runs, and a test package registered, updated and removed. Runs only under the
/// win-ui-system recipe (FLASH_UI_SYSTEM names the folder the recipe and this test talk through). The
/// test never changes the state itself: it writes what it needs to "ask", and the recipe makes the
/// change and creates "go-&lt;ask&gt;".
/// </summary>
public sealed class SystemScenarios
{
    private static readonly TimeSpan _recipeTime = TimeSpan.FromMinutes(2);

    // What the step types to find the test package's app; the recipe names it "Flash Test One", then
    // "Flash Test Two".
    private const string TestQuery = "flash test";
    private const string TestOne = "Flash Test One";
    private const string TestTwo = "Flash Test Two";

    [Fact]
    public void RunsTheSystemStepsInOrder()
    {
        var talk = Environment.GetEnvironmentVariable("FLASH_UI_SYSTEM");
        var aumid = Environment.GetEnvironmentVariable("FLASH_UI_APP");
        if (string.IsNullOrEmpty(talk) || string.IsNullOrEmpty(aumid))
        {
            return;
        }
        var scratchRoot = Environment.GetEnvironmentVariable("FLASH_UI_SCRATCH");
        Assert.False(string.IsNullOrEmpty(scratchRoot), "FLASH_UI_SCRATCH is not set");
        var countFile = Environment.GetEnvironmentVariable("FLASH_UI_COUNT_FILE");
        var only = Environment.GetEnvironmentVariable("FLASH_UI_STEPS_ONLY")?.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        var problem = Preflight.Problem(scratchRoot!);
        Assert.True(problem is null, problem);
        var scratch = Path.Combine(scratchRoot!, "system-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture));
        var app = AppUnderTest.Start(aumid, scratch);
        var steps = new (string Name, Func<AppUnderTest, string, string> Run)[]
        {
            ("theme_follows_a_live_switch", ThemeFollowsALiveSwitch),
            ("package_update_within_budget", PackageUpdateWithinBudget),
        };
        var failed = false;
        try
        {
            Assert.True(app.WaitForLine("ready ", TimeSpan.FromSeconds(10)) is not null, "no ready line within 10 s");
            Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "no settled line within 30 s");
            foreach (var (name, run) in steps)
            {
                if (only is not null && !only.Contains(name))
                {
                    continue;
                }
                var watch = Stopwatch.StartNew();
                var details = run(app, talk!);
                Console.WriteLine($"{name}: passed in {watch.ElapsedMilliseconds} ms {details}");
                if (countFile is not null)
                {
                    File.AppendAllText(countFile, $"{name} {details}\n");
                }
            }
        }
        catch
        {
            failed = true;
            throw;
        }
        finally
        {
            File.WriteAllText(Path.Combine(talk!, "ask"), "done");
            app.Dispose();
            if (failed)
            {
                Console.WriteLine("last timing lines: " + string.Join(" | ", app.Lines().TakeLast(24)));
            }
        }
    }

    // The recipe acts on what "ask" names and answers with "go-<ask>".
    private static void Ask(string talk, string what)
    {
        var go = Path.Combine(talk, "go-" + what);
        File.Delete(go);
        File.WriteAllText(Path.Combine(talk, "ask"), what);
        var watch = Stopwatch.StartNew();
        while (!File.Exists(go))
        {
            Assert.True(watch.Elapsed < _recipeTime, $"{what}: the recipe did not answer within {_recipeTime.TotalMinutes} minutes");
            Thread.Sleep(100);
        }
    }

    // The look in the mode Flash started in, then in the other mode switched while it runs, then back:
    // every token colour the look step reads must follow each switch without a restart, and so must the
    // tray glyph.
    private static string ThemeFollowsALiveSwitch(AppUnderTest app, string talk)
    {
        var shape = app.Lines().FirstOrDefault(l => l.StartsWith("window ", StringComparison.Ordinal));
        Assert.True(shape is not null, "no window line in the timing file");
        Assert.True(AppUnderTest.Field(shape!, "hc") == "0", "high contrast is on; switch it off first");
        var start = AppUnderTest.Field(shape!, "theme");
        Assert.True(start is "dark" or "light", $"unknown start theme {start}");
        var other = start == "dark" ? "light" : "dark";
        var failures = new List<string>();
        var notes = new List<string>();
        void Measure(string theme)
        {
            var look = MeasureLook(app, theme == "dark", $"live-{theme}");
            failures.AddRange(look.Failures.Select(f => $"{theme}: {f}"));
            notes.Add($"{theme}[{string.Join(' ', look.Notes)}]");
        }

        Measure(start!);
        foreach (var theme in new[] { other, start! })
        {
            var before = app.Lines().Count;
            Ask(talk, "theme-" + theme);
            var now = app.WaitForLine("theme now=", TimeSpan.FromSeconds(10), before);
            Assert.True(now == "theme now=" + theme, $"the panel did not switch to {theme} within 10 s ({now ?? "no theme line"})");
            var glyph = app.WaitForLine("tray glyph=", TimeSpan.FromSeconds(10), before);
            var want = theme == "dark" ? "tray glyph=dark-taskbar" : "tray glyph=light-taskbar";
            Assert.True(glyph == want, $"the tray glyph did not follow the switch to {theme} ({glyph ?? "no glyph line"})");
            // The backdrop and brushes settle on the next frames after the theme event.
            Thread.Sleep(500);
            Measure(theme);
        }
        Assert.True(failures.Count == 0, "after a live switch the look differs from the tokens: " + string.Join("; ", failures) + " | " + string.Join(' ', notes));
        return $"start={start} switched={other},{start} {string.Join(' ', notes)}";
    }

    // A real package event, three times: the recipe registers the test package, updates it to a new
    // name and version, and removes it. Each must reach the list through the per-family patch, not the
    // full scan, inside the budget, and the core must have taken it: the search shows the new name and
    // never the old one. The wait covers the 5 s quiet window and the deployment itself.
    private static string PackageUpdateWithinBudget(AppUnderTest app, string talk)
    {
        var walls = new List<string>();
        var cpus = new List<string>();
        foreach (var (ask, apps, sent, removed, listed, gone) in new[]
        {
            ("package-v1", 1, 1, 0, (string?)TestOne, new[] { TestTwo }),
            ("package-v2", 1, 1, 0, TestTwo, [TestOne]),
            ("package-remove", 0, 0, 1, null, [TestOne, TestTwo]),
        })
        {
            var before = app.Lines().Count;
            Ask(talk, ask);
            var line = app.WaitForLine("package-update ", TimeSpan.FromSeconds(20), before);
            Assert.True(line is not null, $"{ask}: no package-update line within 20 s");
            int Count(string key) => int.Parse(AppUnderTest.Field(line!, key)!, CultureInfo.InvariantCulture);
            Assert.True(AppUnderTest.Field(line!, "result") != "core-failed", $"{ask}: the core did not take the patch ({line})");
            Assert.True(AppUnderTest.Field(line!, "fallback") == "0" && AppUnderTest.Field(line!, "result") == "0", $"{ask}: the patch fell back to the full scan ({line})");
            // The hidden app (AppListEntry="none") is never listed.
            Assert.True(Count("families") == 1 && Count("apps") == apps && Count("sent") == sent && Count("removed") == removed,
                $"{ask}: expected families=1 apps={apps} sent={sent} removed={removed} ({line})");
            var lines = app.Lines();
            var at = lines.Skip(before).ToList().IndexOf(line!);
            Assert.True(!lines.Skip(before).Take(at).Any(l => l.StartsWith("scan kind=change", StringComparison.Ordinal)),
                $"{ask}: a full scan ran before the patch");
            var wallMs = long.Parse(AppUnderTest.Field(line!, "wall_ns")!, CultureInfo.InvariantCulture) / 1e6;
            // The update runs on two threads, so one thread's clock would miss half of it.
            var cpuMs = (long.Parse(AppUnderTest.Field(line!, "cpu_ns")!, CultureInfo.InvariantCulture)
                + long.Parse(AppUnderTest.Field(line!, "patch_cpu_ns")!, CultureInfo.InvariantCulture)) / 1e6;
            Assert.True(wallMs <= RealAppScenarios.PackageUpdateWallBudgetMs, $"{ask}: package update {wallMs:F1} ms wall > {RealAppScenarios.PackageUpdateWallBudgetMs} ms");
            Assert.True(cpuMs <= RealAppScenarios.PackageUpdateCpuBudgetMs, $"{ask}: package update {cpuMs:F1} ms CPU (read and patch) > {RealAppScenarios.PackageUpdateCpuBudgetMs} ms");
            walls.Add(wallMs.ToString("F1", CultureInfo.InvariantCulture));
            cpus.Add(cpuMs.ToString("F1", CultureInfo.InvariantCulture));
            SearchShows(app, ask, listed, gone);
        }
        return $"wall_ms={string.Join('/', walls)} cpu_ms={string.Join('/', cpus)}";
    }

    // The app's own counts say what it sent, not what the core holds: the search rows come from the
    // core, so they show whether the change reached the list. The field is cleared and the panel hidden
    // again, so the next step starts from an empty query.
    private static void SearchShows(AppUnderTest app, string ask, string? listed, string[] gone)
    {
        var uia = new UiaReader();
        RealAppScenarios.ShowFocused(app, uia);
        var window = app.PanelWindow;
        var lines = app.Lines().Count;
        KeySender.Type(TestQuery[..^1]);
        var lastKey = Stopwatch.GetTimestamp();
        KeySender.Type(TestQuery[^1..]);
        // Settled on the whole query: its rows drawn, or "No results" (a prefix with no match means the
        // whole query has none either).
        Assert.True(RealAppScenarios.WaitFor(() => uia.NameOf(window, "flash.status") == "No results"
            || app.Lines().Skip(lines).Any(l => l.StartsWith("rows ", StringComparison.Ordinal)
                && long.Parse(AppUnderTest.Field(l, "t_text")!, CultureInfo.InvariantCulture) >= lastKey) ? "yes" : null) is not null,
            $"{ask}: \"{TestQuery}\" gave neither rows nor \"No results\"");
        string Names() => string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name));
        if (listed is not null)
        {
            Assert.True(RealAppScenarios.WaitFor(() => uia.Rows(window, "flash.results").Any(r => r.Name == listed) ? "yes" : null) is not null,
                $"{ask}: \"{TestQuery}\" does not list {listed} (rows: {Names()})");
        }
        var stale = uia.Rows(window, "flash.results").Where(r => gone.Contains(r.Name)).Select(r => r.Name).ToList();
        Assert.True(stale.Count == 0, $"{ask}: \"{TestQuery}\" still lists {string.Join(", ", stale)} (rows: {Names()})");
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
        KeySender.Press(VIRTUAL_KEY.VK_BACK);
        Assert.True(RealAppScenarios.WaitFor(() => uia.Rows(window, "flash.results").Count == 0 && uia.Find(window, "flash.results") is null ? "yes" : null) is not null,
            $"{ask}: the field did not clear");
        RealAppScenarios.HideWithEscape(app);
    }

    // The panel over the test's black backdrop on the primary monitor, "pai" typed, measured against
    // the tokens of the given mode. The caller collects the failures.
    private static RealAppScenarios.Look MeasureLook(AppUnderTest app, bool dark, string shotPrefix)
    {
        var uia = new UiaReader();
        var shots = Environment.GetEnvironmentVariable("FLASH_UI_SHOTS");
        System.Drawing.Point home;
        unsafe
        {
            _ = PInvoke.GetCursorPos(&home);
        }
        var info = PrimaryWorkArea();
        KeySender.PointerTo(info.left + 10, info.top + 10);
        try
        {
            using var backdrop = TestWindow.Covering(info.left, info.top, info.right - info.left, info.bottom - info.top);
            Assert.True(backdrop.BringToFront(), "the test's backdrop window did not come to the front");
            RealAppScenarios.ShowFocused(app, uia);
            var window = app.PanelWindow;
            KeySender.Type("pai");
            Assert.True(RealAppScenarios.WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 1 } r && r[0].Name == "Paint" && r[0].Selected ? "yes" : null) is not null, "no selected Paint row");
            var panel = uia.Bounds(window, "flash.panel")!.Value;
            KeySender.PointerTo(panel.left - 40, panel.top - 40);
            Thread.Sleep(300);
            var look = new RealAppScenarios.Look(PInvoke.GetDpiForWindow(window) / 96.0, uia.Bounds(window, "flash.panel")!.Value);
            RealAppScenarios.MeasureBounds(look, uia, window);
            var rows = uia.RowBounds(window, "flash.results");
            var shot = Screens.Capture(look.Panel);
            RealAppScenarios.Shot(shots, shotPrefix + "-pai-selected", look.Panel, shot);
            RealAppScenarios.MeasureColors(look, uia, window, rows, shot, dark);
            RealAppScenarios.HideWithEscape(app);
            return look;
        }
        finally
        {
            _ = PInvoke.SetCursorPos(home.X, home.Y);
        }
    }

    private static unsafe RECT PrimaryWorkArea()
    {
        var spot = new RECT { left = 0, top = 0, right = 1, bottom = 1 };
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        Assert.True(PInvoke.GetMonitorInfo(PInvoke.MonitorFromRect(&spot, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTOPRIMARY), &info), "the primary monitor was not read");
        return info.rcWork;
    }
}
