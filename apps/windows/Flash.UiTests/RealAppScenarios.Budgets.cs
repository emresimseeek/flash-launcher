using System.Diagnostics;
using System.Globalization;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>The cost steps: idle CPU, memory over many shows, the rescan, the package reader, and a full-screen window.</summary>
public sealed partial class RealAppScenarios
{
    private const double IdleCpuBudgetMs = 50;

    // The settled private bytes this PC measured for the packaged build (96.8 MiB) times 1.5, rounded
    // up; budgets only tighten, so a later, larger baseline never raises it.
    private const double FootprintCeilingMiB = 146;

    private const double CycleGrowthBudgetMiB = 2;
    private const int MemoryCycles = 50;
    private const double RescanCpuBudgetMs = 50;

    // The owner's 100 ms app-list budget, applied to one package update: the read and the patch, wall
    // time. The CPU limit is the rescan's, over the worker's read plus the UI thread's patch. Both only
    // tighten, after three runs on this PC.
    internal const double PackageUpdateWallBudgetMs = 100;
    internal const double PackageUpdateCpuBudgetMs = 50;

    // One family the reader cannot place is reported, not failed, and the step names its problem: a
    // package caught mid-servicing by a gate run should not turn the gate red, a later rise should.
    private const int PackageCheckUnreadableLimit = 1;

    private const double MiB = 1024 * 1024;

    // Hidden 5 s first, so the hide's own work is over before the 10 s window starts.
    private static string IdleCostWithinBudget(AppUnderTest app)
    {
        Assert.True(app.PanelCloaked() || app.PanelWindow.IsNull, "the panel is shown before the idle step");
        Thread.Sleep(TimeSpan.FromSeconds(5));
        var a = ProcessMetrics.Read(app.Pid);
        Thread.Sleep(TimeSpan.FromSeconds(10));
        var b = ProcessMetrics.Read(app.Pid);
        var cpuMs = (b.CpuTicks100ns - a.CpuTicks100ns) / 10_000.0;
        var privateMiB = b.PrivateUsage / MiB;
        Assert.True(cpuMs <= IdleCpuBudgetMs, $"idle CPU {cpuMs:F1} ms over 10 s > {IdleCpuBudgetMs} ms");
        Assert.True(privateMiB <= FootprintCeilingMiB, $"private bytes {privateMiB:F1} MiB > the {FootprintCeilingMiB} MiB ceiling");
        return string.Create(CultureInfo.InvariantCulture, $"cpu_ms={cpuMs:F1} cycles={b.Cycles - a.Cycles} private_mib={privateMiB:F1} ws_mib={b.PrivateWorkingSet / MiB:F1}");
    }

    // Each cycle is what a person does many times a day: open, type, see rows, close. It reads only
    // the timing file and window state, never UI Automation: a UIA client makes the app build peers
    // and caches of its own, which would be counted as the app's growth.
    private static string MemoryStableAfter50Cycles(AppUnderTest app)
    {
        var before = ProcessMetrics.Read(app.Pid);
        var watch = Stopwatch.StartNew();
        for (var i = 0; i < MemoryCycles; i++)
        {
            var lines = app.Lines().Count;
            _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
            Assert.True(app.WaitForLine("show t_handler", _visibleWithin, lines) is not null, $"cycle {i}: the panel did not show");
            // Keys go only to Flash's panel in front, which step 2 showed holds the focus in the field.
            Assert.True(WaitFor(() => app.PanelInFront() ? "yes" : null) is not null, $"cycle {i}: the panel is not in front");
            KeySender.Type(PaintQuery[..^1]);
            var lastKey = Stopwatch.GetTimestamp();
            KeySender.Type(PaintQuery[^1..]);
            // The block for the last keystroke has drawn its rows.
            Assert.True(WaitFor(() => app.Lines().Skip(lines).Any(l => l.StartsWith("rows ", StringComparison.Ordinal)
                && long.Parse(AppUnderTest.Field(l, "t_text")!, CultureInfo.InvariantCulture) >= lastKey) ? "yes" : null) is not null,
                $"cycle {i}: no rows for \"{PaintQuery}\"");
            // Window state only, as above: the Esc goes to the panel or not at all.
            HideWithEscape(app);
        }
        var cycleMs = watch.ElapsedMilliseconds / (double)MemoryCycles;
        Thread.Sleep(TimeSpan.FromSeconds(5));
        var after = ProcessMetrics.Read(app.Pid);
        var growth = ((double)after.PrivateUsage - before.PrivateUsage) / MiB;
        var mem = app.Lines().Where(l => l.StartsWith("mem ", StringComparison.Ordinal)).ToList();
        if (mem.Count > MemoryCycles)
        {
            var first = mem[^(MemoryCycles + 1)];
            var last = mem[^1];
            Console.WriteLine($"managed heap over the cycles: [{first}] -> [{last}]");
        }
        Assert.True(growth <= CycleGrowthBudgetMiB, string.Create(CultureInfo.InvariantCulture, $"private bytes grew {growth:F2} MiB over {MemoryCycles} cycles > {CycleGrowthBudgetMiB} MiB ({before.PrivateUsage / MiB:F1} -> {after.PrivateUsage / MiB:F1} MiB)"));
        return string.Create(CultureInfo.InvariantCulture, $"growth_mib={growth:F2} before_mib={before.PrivateUsage / MiB:F1} after_mib={after.PrivateUsage / MiB:F1} ws_after_mib={after.PrivateWorkingSet / MiB:F1} cycle_ms={cycleMs:F0}");
    }

    // The catalog thread's CPU for the rescan the app runs once in timing mode, with nothing changed.
    private static string MachineRescanBudget(AppUnderTest app)
    {
        var line = app.Lines().FirstOrDefault(l => l.StartsWith("rescan cpu_ns=", StringComparison.Ordinal));
        Assert.True(line is not null, "no rescan line in the timing file");
        var cpuMs = long.Parse(AppUnderTest.Field(line!, "cpu_ns")!, CultureInfo.InvariantCulture) / 1e6;
        var wallMs = long.Parse(AppUnderTest.Field(line!, "wall_ns")!, CultureInfo.InvariantCulture) / 1e6;
        Assert.True(cpuMs <= RescanCpuBudgetMs, $"rescan CPU {cpuMs:F1} ms > {RescanCpuBudgetMs} ms");
        return string.Create(CultureInfo.InvariantCulture, $"cpu_ms={cpuMs:F1} wall_ms={wallMs:F1} apps={AppUnderTest.Field(line!, "apps")}");
    }

    // The per-family reader against the AppsFolder scan, from the line the app writes on every timing
    // start: a package update patches the list with what this reader says, so the two must agree.
    private static string PackageReadMatchesAppsFolder(AppUnderTest app)
    {
        var line = app.Lines().FirstOrDefault(l => l.StartsWith("package-check ", StringComparison.Ordinal));
        Assert.True(line is not null, "no package-check line in the timing file");
        int Count(string key) => int.Parse(AppUnderTest.Field(line!, key)!, CultureInfo.InvariantCulture);
        Assert.True(AppUnderTest.Field(line!, "result") != "no-scan", $"the timing rescan did not finish, so the reader was not compared ({line})");
        Assert.True(AppUnderTest.Field(line!, "result") == "0", $"the package reader did not read the package list ({line})");
        Assert.True(Count("apps") > 0, $"the package reader listed no apps ({line})");
        Assert.True(Count("differing") == 0 && Count("only_shell") == 0 && Count("only_manifest") == 0,
            $"the package reader and the AppsFolder disagree ({line})");
        Assert.True(Count("unreadable") <= PackageCheckUnreadableLimit, $"more than {PackageCheckUnreadableLimit} family could not be read ({line})");
        return $"families={Count("families")} apps={Count("apps")} unreadable={Count("unreadable")} problem={AppUnderTest.Field(line!, "problem")} ms={AppUnderTest.Field(line!, "ms")}";
    }

    // The test's own borderless window covers the monitor under the cursor, as a full-screen app does.
    private static unsafe string PanelShowsOverFullScreenApp(AppUnderTest app)
    {
        var uia = new UiaReader();
        System.Drawing.Point cursor;
        Assert.True(PInvoke.GetCursorPos(&cursor), "the cursor position was not read");
        var spot = new RECT { left = cursor.X, top = cursor.Y, right = cursor.X + 1, bottom = cursor.Y + 1 };
        var monitor = PInvoke.MonitorFromRect(&spot, MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        var info = new MONITORINFO { cbSize = (uint)sizeof(MONITORINFO) };
        Assert.True(PInvoke.GetMonitorInfo(monitor, &info), "the monitor under the cursor was not read");
        var area = info.rcMonitor;
        using var cover = TestWindow.Covering(area.left, area.top, area.right - area.left, area.bottom - area.top);
        Assert.True(cover.BringToFront(), "the covering window did not come to the front");

        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the panel did not show over the full-screen window");
        var watch = Stopwatch.StartNew();
        Assert.True(WaitFor(() => app.PanelInFront() && uia.FocusedAutomationId() == "flash.query" ? "yes" : null) is not null, "the panel did not take the focus over the full-screen window");
        var focusedMs = watch.ElapsedMilliseconds;
        var panel = uia.Bounds(app.PanelWindow, "flash.panel");
        Assert.True(panel is not null, "flash.panel has no bounds");
        var p = panel!.Value;
        Assert.True(p.left >= area.left && p.top >= area.top && p.right <= area.right && p.bottom <= area.bottom,
            $"the panel ({p.left},{p.top})-({p.right},{p.bottom}) is not inside the monitor ({area.left},{area.top})-({area.right},{area.bottom})");
        Assert.True(!app.PanelCloaked(), "the panel is cloaked over the full-screen window");
        HideWithEscape(app);
        return $"focused_ms={focusedMs}";
    }
}
