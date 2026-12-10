using System.Diagnostics;
using System.Globalization;
using Windows.Win32;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.UiTests;

/// <summary>
/// The steps that need a person at the PC: a UAC prompt, a real lock, an Explorer restart, a contrast
/// theme. None of them sleeps the PC, signs out, switches users, restarts or shuts down. Runs only
/// under the win-ui-attended recipe (FLASH_UI_ATTENDED names the folder the recipe and this test talk
/// through): before each step the test writes the step's name to "ask", the recipe prints what to do,
/// and the owner's Enter becomes the file "go-&lt;step&gt;".
/// Nothing here changes a system setting or answers a prompt; the owner does each of those.
/// </summary>
public sealed class AttendedScenarios
{
    private static readonly TimeSpan _ownerTime = TimeSpan.FromMinutes(10);

    [Fact]
    public void RunsTheAttendedStepsInOrder()
    {
        var talk = Environment.GetEnvironmentVariable("FLASH_UI_ATTENDED");
        var aumid = Environment.GetEnvironmentVariable("FLASH_UI_APP");
        if (string.IsNullOrEmpty(talk) || string.IsNullOrEmpty(aumid))
        {
            return;
        }
        var scratchRoot = Environment.GetEnvironmentVariable("FLASH_UI_SCRATCH");
        Assert.False(string.IsNullOrEmpty(scratchRoot), "FLASH_UI_SCRATCH is not set");
        var countFile = Environment.GetEnvironmentVariable("FLASH_UI_COUNT_FILE");
        // Working-only, as in the real-app suite: reruns one step without the owner redoing the rest.
        var only = Environment.GetEnvironmentVariable("FLASH_UI_STEPS_ONLY")?.Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        var problem = Preflight.Problem(scratchRoot!);
        Assert.True(problem is null, problem);
        var scratch = Path.Combine(scratchRoot!, "attended-" + DateTime.Now.ToString("yyyyMMdd-HHmmss", CultureInfo.InvariantCulture));
        var app = AppUnderTest.Start(aumid, scratch);
        var steps = new (string Name, Func<AppUnderTest, string> Run)[]
        {
            ("hotkey_over_elevated_window", HotkeyOverElevatedWindow),
            ("tray_click_opens_panel", TrayClickOpensPanel),
            ("tray_icon_returns_after_explorer_restart", TrayIconReturnsAfterExplorerRestart),
            ("lock_is_detected", LockIsDetected),
            ("look_in_high_contrast", LookInHighContrast),
            ("dead_keys_and_layout_switch", _notWritten),
            ("paste_follows_the_layout", _notWritten),
            ("paste_into_elevated_window_is_refused", _notWritten),
            ("password_manager_copies_are_skipped", _notWritten),
            ("flash_paste_stays_out_of_windows_history", _notWritten),
            ("system_commands_live", _notWritten),
            ("new_surfaces_in_high_contrast", _notWritten),
            ("mica_follows_theme_and_transparency", _notWritten),
            ("keys_behind_uac_and_elevated_windows", _notWritten),
            ("usb_root_eject_with_watch", _notWritten),
            ("cloud_folder_is_never_downloaded", _notWritten),
        };
        try
        {
            var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
            Assert.True(ready is not null, "no ready line within 10 s");
            AppUnderTest.AssertSafe(ready!);
            Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "no settled line within 30 s");
            // Checked for every step before the owner is asked anything, so nobody does the steps that
            // can be measured only to see the run fail at one that cannot.
            var missing = steps.Where(s => (only is null || only.Contains(s.Item1)) && ReferenceEquals(s.Item2, _notWritten)).Select(s => s.Item1).ToList();
            Assert.True(missing.Count == 0, $"attended steps not written yet: {string.Join(", ", missing)}");
            foreach (var (name, run) in steps)
            {
                if (only is not null && !only.Contains(name))
                {
                    continue;
                }
                Ask(talk!, name);
                var details = run(app);
                Console.WriteLine($"{name}: {details}");
                if (countFile is not null)
                {
                    File.AppendAllText(countFile, $"{name} {details}\n");
                }
            }
            File.WriteAllText(Path.Combine(talk!, "ask"), "done");
        }
        finally
        {
            app.Dispose();
        }
    }

    private static readonly Func<AppUnderTest, string> _notWritten = _ => throw new InvalidOperationException("not written");

    // The recipe prints the instruction for the step named in "ask" and creates "go-<step>" on Enter.
    private static void Ask(string talk, string step)
    {
        var go = Path.Combine(talk, "go-" + step);
        File.Delete(go);
        File.WriteAllText(Path.Combine(talk, "ask"), step);
        var watch = Stopwatch.StartNew();
        while (!File.Exists(go))
        {
            Assert.True(watch.Elapsed < _ownerTime, $"{step}: nobody answered within {_ownerTime.TotalMinutes} minutes");
            Thread.Sleep(200);
        }
        // The owner's Enter is often still down when the file appears, and a step that injects at once
        // would then refuse to send anything.
        watch.Restart();
        while (KeySender.HeldKey() is not null && watch.Elapsed < TimeSpan.FromSeconds(5))
        {
            Thread.Sleep(50);
        }
    }

    // Injected input into an elevated window in front is dropped, so the owner presses Alt+Space.
    // The elevated window is a console that closes itself after a minute: this process cannot end a
    // higher-integrity process, and it never has to.
    private static string HotkeyOverElevatedWindow(AppUnderTest app)
    {
        var before = app.Lines().Count;
        using (Process.Start(new ProcessStartInfo("cmd.exe", "/c title Flash elevated test window & timeout /t 60") { UseShellExecute = true, Verb = "runas" }))
        {
            // The owner answers the prompt, clicks the console, presses Alt+Space.
            var shown = app.WaitForLine("show t_handler", TimeSpan.FromMinutes(2), before) is not null;
            Thread.Sleep(300);
            var focused = shown && RealAppScenarios.ForegroundPid() == app.Pid;
            if (shown && app.PanelInFront())
            {
                RealAppScenarios.HideWithEscape(app);
            }
            return $"outcome={(focused ? "shown-focused" : shown ? "shown" : "neither")}";
        }
    }

    private static string TrayClickOpensPanel(AppUnderTest app)
    {
        var before = app.Lines().Count;
        var shown = app.WaitForLine("show t_handler", TimeSpan.FromMinutes(2), before);
        Assert.True(shown is not null, "no show within 2 minutes of the tray click");
        var focused = RealAppScenarios.WaitFor(() => app.PanelInFront() ? "yes" : null) is not null;
        if (focused)
        {
            RealAppScenarios.HideWithEscape(app);
        }
        return $"focused={(focused ? 1 : 0)}";
    }

    // A new "tray added=0" within 10 s of Explorer being back (its new process start).
    private static string TrayIconReturnsAfterExplorerRestart(AppUnderTest app)
    {
        var before = app.Lines().Count;
        var line = app.WaitForLine("tray added=", TimeSpan.FromMinutes(3), before);
        var seen = DateTime.Now;
        Assert.True(line is not null, "no tray line within 3 minutes");
        Assert.Equal("tray added=0", line);
        var explorer = Process.GetProcessesByName("explorer").Select(p =>
        {
            using (p)
            {
                return p.StartTime;
            }
        }).DefaultIfEmpty(seen).Max();
        var seconds = (seen - explorer).TotalSeconds;
        Assert.True(seconds <= 10, $"the icon came back {seconds:F1} s after Explorer started");
        return string.Create(CultureInfo.InvariantCulture, $"added=0 after_s={seconds:F1}");
    }

    // The owner presses Win+L and unlocks after 5 s; the preflight's reading saw the lock, and the
    // hotkey works afterwards.
    private static string LockIsDetected(AppUnderTest app)
    {
        var sawLock = false;
        var watch = Stopwatch.StartNew();
        while (watch.Elapsed < TimeSpan.FromMinutes(3))
        {
            var state = Preflight.SessionState();
            if (state is not null)
            {
                sawLock = true;
            }
            else if (sawLock)
            {
                break;
            }
            Thread.Sleep(500);
        }
        Assert.True(sawLock, "the session was never read as locked");
        Thread.Sleep(2000);
        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", TimeSpan.FromSeconds(2), before) is not null, "the hotkey did not show the panel after the unlock");
        _ = RealAppScenarios.WaitFor(() => app.PanelInFront() ? "yes" : null);
        RealAppScenarios.HideWithEscape(app);
        return "lock=seen hotkey=works";
    }

    // The owner has turned a contrast theme on: the bounds against the tokens and the screenshot set.
    private static string LookInHighContrast(AppUnderTest app)
    {
        var uia = new UiaReader();
        var shots = Environment.GetEnvironmentVariable("FLASH_UI_SHOTS");
        RealAppScenarios.ShowFocused(app, uia);
        var window = app.PanelWindow;
        Thread.Sleep(300);
        RealAppScenarios.Shot(shots, "high-contrast-empty", uia.Bounds(window, "flash.panel")!.Value);
        KeySender.Type("pai");
        Assert.True(RealAppScenarios.WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } ? "yes" : null) is not null, "no rows for pai");
        Thread.Sleep(300);
        var look = new RealAppScenarios.Look(PInvoke.GetDpiForWindow(window) / 96.0, uia.Bounds(window, "flash.panel")!.Value);
        RealAppScenarios.MeasureBounds(look, uia, window);
        RealAppScenarios.Shot(shots, "high-contrast-pai-selected", look.Panel);
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_A);
        KeySender.Type("zzzz");
        _ = RealAppScenarios.WaitFor(() => uia.NameOf(window, "flash.status") == "No results" ? "yes" : null);
        Thread.Sleep(300);
        RealAppScenarios.Shot(shots, "high-contrast-no-results", uia.Bounds(window, "flash.panel")!.Value);
        RealAppScenarios.HideWithEscape(app);
        Assert.True(look.Failures.Count == 0, "the high-contrast look differs from the tokens: " + string.Join("; ", look.Failures));
        return string.Create(CultureInfo.InvariantCulture, $"bounds=ok width={look.Px(L.Width)}");
    }
}
