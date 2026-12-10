using System.Diagnostics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// The real-app suite: one test that runs the named steps in a fixed order against the registered
/// package. Without the app id in FLASH_UI_APP it starts nothing and returns, and the recipe's step
/// list check then fails, so a skipped run can never pass the gate.
/// </summary>
public sealed partial class RealAppScenarios
{
    // Tightened from the 50 ms ceiling after three full runs on this PC (warm medians 3.6, 3.3 and
    // 3.6 ms at 180 Hz): ceil(3.6 x 1.5). It only ever tightens.
    private const double WarmMedianBudgetMs = 6;
    private const double WarmMaxBudgetMs = 100;
    private const double FirstShowBudgetMs = 150;

    // The id Flash registers its launcher hotkey under.
    private const nuint LauncherHotkeyId = 1;

    private static readonly TimeSpan _visibleWithin = TimeSpan.FromSeconds(2);

    // Each wait is bounded, but their sum is not: the whole run stops here, as the Mac suite does.
    private static readonly TimeSpan _runLimit = TimeSpan.FromMinutes(20);

    // The 18 OS-only real-app steps (hooks, focus, DWM, tray, clipboard/SendInput, UIA, MSIX budgets)
    // run by `just win-ui-os`; pure in-app flows run headlessly in Flash.Kit.Tests.
    private static readonly string[] _osStepNames =
    [
        "shortcut_to_window_within_budget",
        "hotkey_opens_panel_with_focus",
        "escape_hides_and_focus_returns",
        "idle_cost_within_budget",
        "memory_stable_after_50_cycles",
        "machine_rescan_budget",
        "package_read_matches_apps_folder",
        "enter_opens_apps",
        "panel_shows_over_full_screen_app",
        "hotkey_conflict_outcome",
        "second_launch_brings_panel_forward",
        "tray_menu_items_and_order",
        "look_matches_tokens",
        "settings_window_opens_and_closes",
        "paste_into_test_window",
        "copy_enters_history_and_marked_copies_are_skipped",
        "password_field_never_expands",
        "files_first_scan_indexes_the_fixture",
    ];

    [Fact]
    public void RunsTheStepsInOrder()
    {
        var aumid = Environment.GetEnvironmentVariable("FLASH_UI_APP");
        // The load, attended, probe and system runs start the app themselves; this suite stays out of their way.
        if (string.IsNullOrEmpty(aumid) || Environment.GetEnvironmentVariable("FLASH_UI_LOAD_REPORT") is { Length: > 0 }
            || Environment.GetEnvironmentVariable("FLASH_UI_ATTENDED") is { Length: > 0 }
            || Environment.GetEnvironmentVariable("FLASH_UI_PROBE") is { Length: > 0 }
            || Environment.GetEnvironmentVariable("FLASH_UI_SYSTEM") is { Length: > 0 })
        {
            return;
        }
        var scratchRoot = Environment.GetEnvironmentVariable("FLASH_UI_SCRATCH");
        Assert.False(string.IsNullOrEmpty(scratchRoot), "FLASH_UI_SCRATCH is not set");
        var countFile = Environment.GetEnvironmentVariable("FLASH_UI_COUNT_FILE");
        var upTo = Environment.GetEnvironmentVariable("FLASH_UI_STEPS_UPTO");
        // Working-only, like the prefix variable: a gate run never sets it.
        var only = Environment.GetEnvironmentVariable("FLASH_UI_STEPS_ONLY")?.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        var osOnly = Environment.GetEnvironmentVariable("FLASH_UI_STEPS_OS") == "1";
        if (osOnly && only is null)
        {
            only = _osStepNames;
        }
        var problem = Preflight.Problem(scratchRoot!);
        Assert.True(problem is null, problem);

        _scratchRoot = scratchRoot;
        _runStamp = DateTime.Now.ToString("yyyyMMdd-HHmmss", System.Globalization.CultureInfo.InvariantCulture);
        var scratch = Path.Combine(scratchRoot!, _runStamp);
        // The owner's clipboard is saved before any step writes it and put back in teardown, after
        // every Flash process of the run is gone, so no watcher records the restore.
        using var clipboard = new TestClipboard();
        var guard = ClipboardGuard.Save(clipboard);
        SecondInstance.SeedCommandHotkeys(scratch);
        // Ended in the finally below, which also runs when a wait before the steps fails.
        var app = AppUnderTest.Start(aumid, scratch);
        using var suite = new Suite(aumid, app, clipboard);
        var failed = false;
        var steps = Steps();
        try
        {
            var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
            Assert.True(ready is not null, "no ready line within 10 s");
            Console.WriteLine("ready line: " + ready);
            // Before any step: a launch that dropped a safety switch never gets to run one.
            AppUnderTest.AssertSafe(ready!);
            Assert.Equal(app.Pid.ToString(System.Globalization.CultureInfo.InvariantCulture), AppUnderTest.Field(ready!, "pid"));
            var hotkey = AppUnderTest.Field(ready!, "hotkey");
            Assert.True(hotkey == "0", hotkey == "1409" ? "Alt+Space is taken by another app" : $"Alt+Space could not be registered (error {hotkey})");
            Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "no settled line within 30 s");
            var commandHotkeys = app.WaitForLine("command hotkeys registered=", TimeSpan.FromSeconds(5));
            Assert.True(commandHotkeys is not null && AppUnderTest.Field(commandHotkeys, "registered") == "2",
                $"the two command hotkeys of the scratch config are not both registered ({commandHotkeys})");

            var run = Stopwatch.StartNew();
            foreach (var (name, step) in steps)
            {
                if (only is not null && !only.Contains(name))
                {
                    continue;
                }
                Assert.True(run.Elapsed < _runLimit, $"suite over {_runLimit.TotalMinutes:F0} minutes before {name}");
                var watch = Stopwatch.StartNew();
                string details;
                try
                {
                    details = step(suite);
                }
                catch (Exception e)
                {
                    throw new InvalidOperationException($"step {name} failed: {e.Message}", e);
                }
                Console.WriteLine($"{name}: passed in {watch.ElapsedMilliseconds} ms {details}");
                if (countFile is not null)
                {
                    File.AppendAllText(countFile, $"{name} {details}\n");
                }
                if (name == upTo)
                {
                    break;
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
            var last = suite.Main ?? app;
            string restored;
            try
            {
                suite.Dispose();
            }
            finally
            {
                // The owner's clipboard comes back even when ending a Flash threw.
                restored = guard.Restore();
            }
            if (failed)
            {
                // The app's own record of the failing step, before the scratch folder goes.
                Console.WriteLine("last timing lines: " + string.Join(" | ", last.Lines().TakeLast(16)));
            }
            // A Flash that needed ending did not quit cleanly; the steps' own result is reported first.
            foreach (var started in suite.Started)
            {
                Console.WriteLine(started.Terminated ? $"teardown: Flash {started.Pid} did not quit within 5 s and was ended" : $"teardown: Flash {started.Pid} quit");
            }
            Console.WriteLine("teardown: " + restored);
            foreach (var folder in suite.Started.Select(s => s.Scratch).Distinct())
            {
                try
                {
                    FileFixture.DropJunctions(folder);
                    Directory.Delete(folder, recursive: true);
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    // A file still held by an exiting process; the next run uses a new folder.
                }
            }
            // A run that left the owner's clipboard changed is never green; a failing step is reported first.
            if (!failed && restored == "clipboard=not_restored")
            {
                throw new InvalidOperationException("the owner's clipboard could not be put back");
            }
        }
    }

    // The first show after start has its own budget: it may still pay for work the warm shows do not.
    private static string ShortcutToWindowWithinBudget(AppUnderTest app)
    {
        var times = new List<double>();
        // Where each warm show spent its time, so a miss names its part: input to handler, the handler's
        // own work, uncloak to the first Rendering, and Rendering to Rendered.
        var parts = new List<double[]>();
        for (var i = 0; i < 11; i++)
        {
            var before = app.Lines().Count;
            var t0 = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
            var show = app.WaitForLine("show t_handler", _visibleWithin, before);
            Assert.True(show is not null, $"show {i}: no frame within 2 s");
            var frame = Stamp(show!, "t_frame");
            times.Add(Ms(frame - t0));
            if (i > 0)
            {
                parts.Add([Ms(Stamp(show!, "t_handler") - t0), Ms(Stamp(show!, "t_shown") - Stamp(show!, "t_handler")),
                    Ms(Stamp(show!, "t_rendering") - Stamp(show!, "t_shown")), Ms(frame - Stamp(show!, "t_rendering")),
                    Ms(Stamp(show!, "t_vblank") - Stamp(show!, "t_shown")),
                    Ms(Stamp(show!, "t_focus") - Stamp(show!, "t_shown")),
                    Stamp(show!, "t_activated") == 0 ? -1 : Ms(Stamp(show!, "t_activated") - Stamp(show!, "t_shown"))]);
            }
            Thread.Sleep(300);
            HideWithEscape(app);
            Thread.Sleep(300);
        }
        var warm = times.Skip(1).Order().ToArray();
        var median = (warm[4] + warm[5]) / 2;
        var split = string.Join(" ", new[] { "input", "work", "to_rendering", "to_rendered" }.Select((name, k) => $"{name}={Median(parts.Select(p => p[k])):F1}"))
            + " warm=" + string.Join(",", times.Skip(1).Select(t => t.ToString("F1", System.Globalization.CultureInfo.InvariantCulture)))
            + " to_rendering_each=" + string.Join(",", parts.Select(p => p[2].ToString("F1", System.Globalization.CultureInfo.InvariantCulture)))
            + " to_vblank_each=" + string.Join(",", parts.Select(p => p[4].ToString("F1", System.Globalization.CultureInfo.InvariantCulture)))
            + " to_focus_each=" + string.Join(",", parts.Select(p => p[5].ToString("F1", System.Globalization.CultureInfo.InvariantCulture)))
            + " to_activated_each=" + string.Join(",", parts.Select(p => p[6].ToString("F1", System.Globalization.CultureInfo.InvariantCulture)));
        Assert.True(times[0] <= FirstShowBudgetMs, $"first show {times[0]:F1} ms > {FirstShowBudgetMs} ms");
        Assert.True(median <= WarmMedianBudgetMs, $"warm median {median:F1} ms > {WarmMedianBudgetMs} ms ({split})");
        Assert.True(warm[^1] <= WarmMaxBudgetMs, $"warm max {warm[^1]:F1} ms > {WarmMaxBudgetMs} ms");
        return $"first={times[0]:F1} median={median:F1} max={warm[^1]:F1} {split}";
    }

    private static long Stamp(string line, string key) =>
        long.Parse(AppUnderTest.Field(line, key)!, System.Globalization.CultureInfo.InvariantCulture);

    private static double Ms(long ticks) => ticks * 1000.0 / Stopwatch.Frequency;

    private static double Median(IEnumerable<double> values)
    {
        var sorted = values.Order().ToArray();
        return sorted.Length == 0 ? 0 : (sorted[(sorted.Length - 1) / 2] + sorted[sorted.Length / 2]) / 2;
    }

    // Focus needs two readings: Flash's window in front is not enough, the field must hold the focus too.
    private static string HotkeyOpensPanelWithFocus(AppUnderTest app)
    {
        var uia = new UiaReader();
        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the panel did not show");
        var watch = Stopwatch.StartNew();
        string? focused = null;
        var foreground = false;
        while (watch.Elapsed < _visibleWithin)
        {
            foreground = ForegroundPid() == app.Pid;
            focused = uia.FocusedAutomationId();
            if (foreground && focused == "flash.query")
            {
                break;
            }
            Thread.Sleep(5);
        }
        Assert.True(foreground, "Flash is not the foreground window");
        Assert.Equal("flash.query", focused);
        var window = PInvoke.GetForegroundWindow();
        Assert.True(uia.Exists(window, "flash.panel"), "flash.panel not found in Flash's window");
        Assert.True(uia.Exists(window, "flash.query"), "flash.query not found in Flash's window");
        var ms = watch.ElapsedMilliseconds;
        // The shape the window asked for, as the presenter reports it back.
        var shape = app.WaitForLine("window ", TimeSpan.FromSeconds(1));
        Assert.True(shape is not null, "no window line in the timing file");
        foreach (var flag in new[] { "switchers", "resizable", "maximizable", "minimizable" })
        {
            Assert.True(AppUnderTest.Field(shape!, flag) == "0", $"the panel reports {flag}={AppUnderTest.Field(shape!, flag)}");
        }
        Assert.False(uia.TaskbarHasButton(app.Aumid), "the panel has a taskbar button");
        // The shown panel's window carries the topmost extended style the presenter asked for.
        var exStyle = (long)PInvoke.GetWindowLong(window, Windows.Win32.UI.WindowsAndMessaging.WINDOW_LONG_PTR_INDEX.GWL_EXSTYLE);
        var topmost = (exStyle & (long)Windows.Win32.UI.WindowsAndMessaging.WINDOW_EX_STYLE.WS_EX_TOPMOST) != 0 ? 1 : 0;
        Assert.True(topmost == 1, "the panel window is not topmost");
        HideWithEscape(app);
        return $"focused_ms={ms} taskbar=none ws_ex_topmost={topmost}";
    }

    // The window and the element that had the focus before the panel get it back when Esc hides it.
    private static string EscapeHidesAndFocusReturns(AppUnderTest app)
    {
        var uia = new UiaReader();
        using var window = TestWindow.Edit();
        Assert.True(window.BringToFront(), "the test window did not come to the front");
        var focusedBefore = WaitFor(() => uia.Focused() is { } f && f.get_CurrentNativeWindowHandle() == window.Handle ? f : null);
        Assert.True(focusedBefore is not null, "the test window's edit control did not take the focus");

        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the panel did not show");
        Assert.True(WaitFor(() => app.PanelInFront() && uia.FocusedAutomationId() == "flash.query" ? "yes" : null) is not null, "flash.query did not take the focus");
        KeySender.Type("x");
        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        var watch = Stopwatch.StartNew();
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "Esc did not hide the panel within 2 s");
        var back = WaitFor(() => PInvoke.GetForegroundWindow() == window.Handle && uia.Focused() is { } f && uia.Same(f, focusedBefore!) ? "yes" : null);
        var ms = watch.ElapsedMilliseconds;
        Assert.True(PInvoke.GetForegroundWindow() == window.Handle, "the test window is not in front after the hide");
        Assert.True(back is not null, "the focused element after the hide is not the one before the show");
        return $"returned_ms={ms}";
    }

    // The rare combo: Ctrl+Alt+Shift+F11, as the core writes it and as Flash names it.
    private const string RareSetting = "ctrl+alt+shift+F11";
    private const string RareDisplay = "Ctrl+Alt+Shift+F11";
    private const int TestHotkeyId = 7;

    // (a) Flash after a holder: asserted. (b) a holder after Flash and (c) a swallowing keyboard hook:
    // recorded. The launcher shortcut is restored to Alt+Space at the end, whatever happened.
    private static unsafe string HotkeyConflictOutcome(AppUnderTest app)
    {
        var uia = new UiaReader();
        var config = Path.Combine(app.Scratch, "data", "config.toml");
        var details = new List<string>();
        var held = false;
        try
        {
            held = PInvoke.RegisterHotKey(HWND.Null, TestHotkeyId, HOT_KEY_MODIFIERS.MOD_CONTROL | HOT_KEY_MODIFIERS.MOD_ALT | HOT_KEY_MODIFIERS.MOD_SHIFT | HOT_KEY_MODIFIERS.MOD_NOREPEAT, (uint)VIRTUAL_KEY.VK_F11);
            Assert.True(held, $"{RareDisplay} is held by another process on this PC");
            var before = app.Lines().Count;
            SetLauncherHotkey(config, RareSetting);
            var status = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), before);
            Assert.True(status == "hotkey status=1409", $"Flash's registration after the test's: [{status}]");
            // The panel opened another way names the conflict.
            before = app.Lines().Count;
            var second = AppUnderTest.Activate(app.Aumid, AppUnderTest.Arguments(app.Scratch));
            Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the second launch did not show the panel");
            _ = AppUnderTest.WaitForExit(second, TimeSpan.FromSeconds(5));
            var expected = $"{RareDisplay} is used by another app. Choose another shortcut.";
            var shown = WaitFor(() => app.PanelInFront() && uia.NameOf(app.PanelWindow, "flash.status") == expected ? "yes" : null);
            Assert.True(shown is not null, $"flash.status reads [{uia.NameOf(app.PanelWindow, "flash.status")}], not the taken text");
            if (uia.Bounds(app.PanelWindow, "flash.panel") is { } takenPanel)
            {
                Shot(Environment.GetEnvironmentVariable("FLASH_UI_SHOTS"), $"{ThemeOf(app)}-hotkey-taken", takenPanel);
            }
            HideWithEscape(app);
            details.Add("a=taken-shown");

            // (b) The test lets go; Flash takes the combo on the next change; the test then tries it.
            _ = PInvoke.UnregisterHotKey(HWND.Null, TestHotkeyId);
            held = false;
            before = app.Lines().Count;
            SetLauncherHotkey(config, "alt+Space");
            _ = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), before);
            before = app.Lines().Count;
            SetLauncherHotkey(config, RareSetting);
            status = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), before);
            Assert.True(status == "hotkey status=0", $"Flash did not take the released combo: [{status}]");
            var after = PInvoke.RegisterHotKey(HWND.Null, TestHotkeyId, HOT_KEY_MODIFIERS.MOD_CONTROL | HOT_KEY_MODIFIERS.MOD_ALT | HOT_KEY_MODIFIERS.MOD_SHIFT | HOT_KEY_MODIFIERS.MOD_NOREPEAT, (uint)VIRTUAL_KEY.VK_F11)
                ? 0 : System.Runtime.InteropServices.Marshal.GetLastPInvokeError();
            held = after == 0;
            details.Add($"after={after}");
            before = app.Lines().Count;
            KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_F11);
            var fired = app.WaitForLine("show t_handler", _visibleWithin, before) is not null;
            details.Add($"b={(fired ? "flash-shows" : "flash-silent")}");
            if (fired)
            {
                HideWithEscape(app);
            }
            if (held)
            {
                _ = PInvoke.UnregisterHotKey(HWND.Null, TestHotkeyId);
                held = false;
            }

            // (c) A low-level hook swallows F11 while Flash holds the combo.
            using (new F11Swallower())
            {
                var swallowedBefore = F11Swallower.Swallowed;
                before = app.Lines().Count;
                KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_F11);
                var hookFired = app.WaitForLine("show t_handler", _visibleWithin, before) is not null;
                details.Add($"hook={(hookFired ? "fired" : "starved")} swallowed={F11Swallower.Swallowed - swallowedBefore}");
                if (hookFired)
                {
                    HideWithEscape(app);
                }
            }
        }
        finally
        {
            if (held)
            {
                _ = PInvoke.UnregisterHotKey(HWND.Null, TestHotkeyId);
            }
            var before = app.Lines().Count;
            SetLauncherHotkey(config, "alt+Space");
            _ = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), before);
        }
        return string.Join(' ', details);
    }

    // Writes the launcher shortcut into the scratch config; the core applies a saved edit live.
    private static void SetLauncherHotkey(string config, string combo)
    {
        var lines = File.ReadAllLines(config).ToList();
        var index = lines.FindIndex(l => l.TrimStart('#', ' ').StartsWith("launcher_hotkey", StringComparison.Ordinal));
        Assert.True(index >= 0, "config.toml has no launcher_hotkey line");
        lines[index] = $"launcher_hotkey = \"{combo}\"";
        File.WriteAllLines(config, lines);
    }

    // A second launch on the same data folder hands its activation to the running Flash and exits.
    private static string SecondLaunchBringsPanelForward(AppUnderTest app)
    {
        var uia = new UiaReader();
        var before = app.Lines().Count;
        var watch = Stopwatch.StartNew();
        var second = AppUnderTest.Activate(app.Aumid, AppUnderTest.Arguments(app.Scratch));
        Assert.True(second != app.Pid, "the second launch returned the running Flash's process");
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the running Flash did not show its panel within 2 s");
        var visibleMs = watch.ElapsedMilliseconds;
        var focused = WaitFor(() => ForegroundPid() == app.Pid && uia.FocusedAutomationId() == "flash.query" ? "yes" : null);
        var focusedMs = watch.ElapsedMilliseconds;
        Assert.True(focused is not null, "the panel did not take the focus within 2 s");
        Assert.True(AppUnderTest.WaitForExit(second, TimeSpan.FromSeconds(5)), "the second process did not exit within 5 s");
        var running = AppUnderTest.FlashProcessesInThisSession();
        Assert.True(running == 1, $"{running} Flash processes run in this session");
        _ = app.PanelInFront();
        HideWithEscape(app);
        return $"visible_ms={visibleMs} focused_ms={focusedMs}";
    }

    // The query this PC's catalog answers with Paint first (pinned from a run on this PC).
    private const string PaintQuery = "pai";

    // Unicode typing reaches the field; the four keys reach the field's own key handler.
    private static string TypingUpdatesRows(AppUnderTest app)
    {
        var uia = new UiaReader();
        ShowFocused(app, uia);
        var window = app.PanelWindow;
        var before = app.Lines().Count;
        foreach (var c in PaintQuery)
        {
            KeySender.Type(c.ToString());
        }
        var rows = WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == "Paint" && r[0].Selected ? r : null);
        Assert.True(rows is not null, $"row 0 is not a selected \"Paint\" (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))}; results={uia.Find(window, "flash.results") is not null} header={uia.Find(window, "flash.header") is not null} footer={uia.Find(window, "flash.footer.primary") is not null} cloaked={app.PanelCloaked()})");
        var query = uia.NameOf(window, "flash.query");
        KeySender.Press(VIRTUAL_KEY.VK_DOWN);
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 1 } r && r[1].Selected && !r[0].Selected ? "yes" : null) is not null, "Down did not select row 1");
        KeySender.Press(VIRTUAL_KEY.VK_UP);
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Selected ? "yes" : null) is not null, "Up did not select row 0");
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
        KeySender.Press(VIRTUAL_KEY.VK_BACK);
        // An empty query shows the home again: on this fresh folder the cold start's settings row.
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == "Flash Settings" ? "yes" : null) is not null,
            $"the home is not shown after the field was cleared (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
        // Enter runs the home's settings row, which hides the panel first. The settings window it opens
        // is closed by message, never by keys, so the later steps measure the launcher alone; the panel
        // is shown again so Esc is proved on it too.
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "Enter on the settings row did not hide the panel");
        var settings = WaitForWindowWith(app, uia, "flash.settings");
        Assert.False(settings.IsNull, "Enter on the settings row did not open the settings window");
        CloseByMessage(settings);
        ShowFocused(app, uia);
        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "Esc did not hide the panel");
        var lines = app.Lines().Skip(before).ToList();
        foreach (var key in new[] { "down", "up", "enter", "esc" })
        {
            Assert.True(lines.Any(l => l == $"key name={key}"), $"{key} did not reach the field's key handler");
        }
        var typing = lines.Where(l => l.StartsWith("rows ", StringComparison.Ordinal))
            .Select(l => (long.Parse(AppUnderTest.Field(l, "t_frame")!, System.Globalization.CultureInfo.InvariantCulture) - long.Parse(AppUnderTest.Field(l, "t_text")!, System.Globalization.CultureInfo.InvariantCulture)) * 1000.0 / Stopwatch.Frequency)
            .ToList();
        return $"rows={rows!.Count} typing_to_rows_ms={string.Join('/', typing.Select(t => t.ToString("F1", System.Globalization.CultureInfo.InvariantCulture)))} query_name_read={(query is not null ? 1 : 0)}";
    }

    // Paint (packaged) and Character Map (classic) open in front; Paint again comes forward. Only processes
    // this step started are closed afterwards.
    private static string EnterOpensApps(AppUnderTest app)
    {
        var uia = new UiaReader();
        var paintBefore = Pids("mspaint");
        var charmapBefore = Pids("charmap");
        var started = new HashSet<int>();
        var details = new List<string>();
        try
        {
            details.Add("paint=" + OpenByName(app, uia, "paint", "Paint", "mspaint", paintBefore, started));
            details.Add("charmap=" + OpenByName(app, uia, "character map", "Character Map", "charmap", charmapBefore, started));
            details.Add("paint_again=" + OpenByName(app, uia, "paint", "Paint", "mspaint", paintBefore, started));
        }
        finally
        {
            Console.WriteLine("enter_opens_apps: " + CloseStarted(started, "mspaint", "charmap"));
        }
        details.Add(paintBefore.Count > 0 ? "paint_was_running=1" : "paint_was_running=0");
        return string.Join(' ', details);
    }

    // The app's process is the one that came to the front for this Enter; it counts as started by the
    // step only when it was not in the running set taken before the step, so an app the owner had open
    // is never closed.
    private static string OpenByName(AppUnderTest app, UiaReader uia, string query, string title, string process, HashSet<int> running, HashSet<int> started)
    {
        ShowFocused(app, uia);
        var window = app.PanelWindow;
        KeySender.Type(query);
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == title && r[0].Selected ? "yes" : null) is not null,
            $"\"{query}\" did not put {title} first (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
        var before = app.Lines().Count;
        var watch = Stopwatch.StartNew();
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        string? name = null;
        while (watch.Elapsed < TimeSpan.FromSeconds(5))
        {
            var pid = ForegroundPid();
            name = ForegroundProcessName();
            if (name == process)
            {
                if (!running.Contains((int)pid))
                {
                    _ = started.Add((int)pid);
                }
                break;
            }
            Thread.Sleep(20);
        }
        var ms = watch.ElapsedMilliseconds;
        Assert.True(name == process, $"{title} is not in front 5 s after Enter (in front: {name})");
        Assert.True(app.PanelCloaked(), "the panel is still shown after the launch");
        var launch = app.WaitForLine("launch ", TimeSpan.FromSeconds(1), before);
        var com = AppUnderTest.Field(launch ?? "", "apartment") is { } apartment ? $"/{apartment}/{AppUnderTest.Field(launch!, "com")}" : "";
        return $"{ms}ms/{AppUnderTest.Field(launch ?? "", "kind")}/{AppUnderTest.Field(launch ?? "", "ms")}{com}";
    }

    // Shows the panel and waits until the field has the focus; the panel's window is then known.
    internal static void ShowFocused(AppUnderTest app, UiaReader uia)
    {
        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the panel did not show");
        Assert.True(WaitFor(() => app.PanelInFront() && uia.FocusedAutomationId() == "flash.query" ? "yes" : null) is not null, "flash.query did not take the focus");
    }

    private static HashSet<int> Pids(string name)
    {
        var pids = new HashSet<int>();
        foreach (var p in Process.GetProcessesByName(name))
        {
            using (p)
            {
                pids.Add(p.Id);
            }
        }
        return pids;
    }

    // Only the processes a step saw itself start: asked to close, then ended if still there. Never one
    // found by name, which could be an app the owner opened meanwhile.
    internal static string CloseStarted(IEnumerable<int> started, params string[] names)
    {
        var closed = 0;
        var ended = 0;
        foreach (var pid in started)
        {
            Process process;
            try
            {
                process = Process.GetProcessById(pid);
            }
            catch (ArgumentException)
            {
                // Already gone.
                continue;
            }
            using (process)
            {
                // An id that now names another program was reused after the app exited.
                if (!names.Contains(process.ProcessName))
                {
                    continue;
                }
                _ = process.CloseMainWindow();
                if (process.WaitForExit(3000))
                {
                    closed++;
                    continue;
                }
                process.Kill();
                ended++;
            }
        }
        return $"closed={closed} ended={ended}";
    }

    // Flash's private tray callback message and the shell events it carries in the low word.
    private const uint TrayCallbackMessage = PInvoke.WM_USER + 100;

    // The menu Flash shows for its own posted callback, read through UIA, closed by a posted cancel:
    // never an injected key, which could reach another app.
    private static unsafe string TrayMenuItemsAndOrder(AppUnderTest app)
    {
        var uia = new UiaReader();
        var owner = app.OwnerWindow();
        Assert.False(owner.IsNull, "Flash's owner window was not found");
        var watch = Stopwatch.StartNew();
        _ = PInvoke.PostMessage(owner, TrayCallbackMessage, default, (LPARAM)(nint)PInvoke.WM_CONTEXTMENU);
        var menu = WaitFor(() => MenuOf(app.Pid) is { IsNull: false } m ? (object)m : null);
        Assert.True(menu is not null, "the tray menu did not appear within 2 s");
        var shownMs = watch.ElapsedMilliseconds;
        var hwnd = (HWND)menu!;
        var names = WaitFor(() => uia.MenuItems(hwnd) is { Count: > 0 } n ? n : null) ?? [];
        if (uia.WindowBounds(hwnd) is { } menuArea)
        {
            Shot(Environment.GetEnvironmentVariable("FLASH_UI_SHOTS"), $"{ThemeOf(app)}-tray-menu", menuArea);
        }
        // The run's core keeps snippet expansion at its default, on, so the menu carries its checkable item.
        var expected = Flash.Kit.Shell.TrayMenuModel.Items("Alt+Space", null, null, expandOn: true).Where(i => !i.IsSeparator).Select(i => i.Title!).ToList();
        watch.Restart();
        _ = PInvoke.PostMessage(owner, PInvoke.WM_CANCELMODE, default, default);
        var closed = WaitFor(() => MenuOf(app.Pid).IsNull || !PInvoke.IsWindowVisible(hwnd) ? "yes" : null) is not null;
        var closedMs = watch.ElapsedMilliseconds;
        Assert.Equal(expected, names);
        Assert.True(closed && closedMs <= 1000, $"the posted cancel did not close the menu within 1 s ({closedMs} ms)");
        return $"shown_ms={shownMs} closed_ms={closedMs} items={names.Count}";
    }

    // A posted TaskbarCreated (never an Explorer restart) re-adds the icon.
    private static string TrayIconReturnsAfterTaskbarCreated(AppUnderTest app)
    {
        var owner = app.OwnerWindow();
        Assert.False(owner.IsNull, "Flash's owner window was not found");
        var message = PInvoke.RegisterWindowMessage("TaskbarCreated");
        var before = app.Lines().Count;
        _ = PInvoke.PostMessage(owner, message, default, default);
        var line = app.WaitForLine("tray added=", TimeSpan.FromSeconds(2), before);
        Assert.True(line == "tray added=0", $"no \"tray added=0\" within 2 s after TaskbarCreated: [{line}]");
        return "added=0";
    }

    private static unsafe HWND MenuOf(uint pid)
    {
        var after = HWND.Null;
        while (true)
        {
            fixed (char* cls = "#32768")
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, cls, (PCWSTR)null);
            }
            if (after.IsNull)
            {
                return after;
            }
            uint owner;
            _ = PInvoke.GetWindowThreadProcessId(after, &owner);
            if (owner == pid && PInvoke.IsWindowVisible(after))
            {
                return after;
            }
        }
    }

    // Recorded, not asserted beyond detection and the hide: whether Windows lets the panel over Start.
    private static string PanelShowsOverStartMenu(AppUnderTest app)
    {
        var uia = new UiaReader();
        KeySender.Press(VIRTUAL_KEY.VK_LWIN);
        var start = WaitFor(() => StartIsOpen(uia) ? "yes" : null);
        var host = ForegroundProcessName();
        if (start is null)
        {
            var seen = $"{uia.Describe(PInvoke.GetForegroundWindow())} {ForegroundProcessName()}";
            // Closed only when the shell's Start host is what is in front; nothing else gets the key.
            if (StartIsOpen(uia))
            {
                KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
            }
            Assert.Fail($"Start did not open within 2 s of the Windows key (in front: {seen})");
        }
        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        var shown = app.WaitForLine("show t_handler", _visibleWithin, before) is not null;
        Thread.Sleep(300);
        var focused = shown && ForegroundPid() == app.Pid && uia.FocusedAutomationId() == "flash.query";
        var outcome = !shown ? "hidden" : focused ? "shown-focused" : app.PanelCloaked() ? "hidden" : "shown";
        if (focused)
        {
            _ = app.PanelInFront();
            HideWithEscape(app);
        }
        // Start is closed again the way it was opened, and only while it is the window in front.
        if (StartIsOpen(uia))
        {
            KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        }
        Assert.True(WaitFor(() => !StartIsOpen(uia) ? "yes" : null) is not null, "Start is still open after the step");
        if (!app.PanelCloaked())
        {
            // Shown but never activated, so neither Esc nor light dismiss can reach it: the hotkey's own
            // message, posted to Flash's owner window, toggles it hidden without any injected key.
            _ = PInvoke.PostMessage(app.OwnerWindow(), PInvoke.WM_HOTKEY, LauncherHotkeyId, default);
        }
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "the panel is still shown after the step");
        return $"start={outcome} host={host}";
    }

    // Start is the shell's own core window in front. On this PC's build the Windows key opens it inside
    // the search host, named "Search"; older builds host it in its own process, named "Start" (both read
    // from the UIA tree and the process list here).
    // The host keeps the foreground after Start closes when no other window takes it back; closed, its
    // window is cloaked, so only an uncloaked one counts as open.
    private static bool StartIsOpen(UiaReader uia)
    {
        var window = PInvoke.GetForegroundWindow();
        var (_, className) = uia.Describe(window);
        return className == "Windows.UI.Core.CoreWindow" && ForegroundProcessName() is "StartMenuExperienceHost" or "SearchHost" && !Cloaked(window);
    }

    internal static T? WaitFor<T>(Func<T?> probe) where T : class => WaitFor(probe, _visibleWithin);

    internal static T? WaitFor<T>(Func<T?> probe, TimeSpan limit) where T : class
    {
        var watch = Stopwatch.StartNew();
        while (watch.Elapsed < limit)
        {
            if (probe() is { } value)
            {
                return value;
            }
            Thread.Sleep(5);
        }
        return null;
    }

    // Esc goes only to Flash, never to whatever else is in front. The hotkey is never sent to hide:
    // it toggles, and would show a panel that light dismiss had already hidden.
    internal static void HideWithEscape(AppUnderTest app)
    {
        if (app.PanelCloaked())
        {
            return;
        }
        Assert.True(app.PanelInFront(), "Flash is not in front and its panel is still shown");
        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        var watch = Stopwatch.StartNew();
        while (!app.PanelCloaked())
        {
            Assert.True(watch.Elapsed < _visibleWithin, "Esc did not hide the panel within 2 s");
            Thread.Sleep(5);
        }
    }

    private static string ForegroundProcessName()
    {
        try
        {
            using var process = Process.GetProcessById((int)ForegroundPid());
            return process.ProcessName;
        }
        catch (ArgumentException)
        {
            return "";
        }
    }

    internal static unsafe uint ForegroundPid()
    {
        HWND fg = PInvoke.GetForegroundWindow();
        uint pid;
        _ = PInvoke.GetWindowThreadProcessId(fg, &pid);
        return pid;
    }
}
