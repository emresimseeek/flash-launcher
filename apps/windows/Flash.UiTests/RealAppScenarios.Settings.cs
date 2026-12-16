using System.Globalization;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Diagnostics.ToolHelp;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// The settings window against the real app: its open and close cost, the recorder, a command hotkey,
/// the snippet editor and the key watcher it starts and stops, expansion into the test's own windows,
/// the welcome window and the login switch.
/// </summary>
public sealed partial class RealAppScenarios
{
    private const double SettingsCyclesGrowthBudgetMiB = 2;

    // The sidebar as the page registry orders it.
    private static readonly string[] _settingsPages = ["General", "Appearance", "Desktop Shell", "Commands", "Theme Studio", "Widgets", "AI", "MCP Hub", "Dictation", "Clipboard", "Snippets", "Quicklinks", "Files", "Calendar", "Plugins", "Advanced"];

    private const string SnippetKeyword = ";fl1";
    private const string SnippetFirstLine = "flash snippet";
    private const string SnippetSecondLine = "second line";
    private const string RecordedCombo = "ctrl+alt+shift+F10";
    private const string WelcomeCombo = "ctrl+alt+shift+F7";

    // The key thread the snippet editor's save started, so its end can be checked by id.
    private static uint _keyThread;

    // The first open is read through UI Automation: the focus, the sidebar's order and a page switch. Its
    // own method, so none of its automation elements outlives it. Returns the window's handle.
    private static HWND FirstSettingsOpen(AppUnderTest app, int mark)
    {
        var uia = new UiaReader();
        var settings = OpenSettings(app, uia);
        try
        {
            Assert.True(WaitFor(() => uia.Focused() is { } f && f.get_CurrentProcessId() == app.Pid ? "yes" : null) is not null, "the keyboard focus is not in the settings window");
            // Written once the window is in front, and only while it is still open.
            Assert.True(app.WaitForLine("settings key ms=", TimeSpan.FromSeconds(2), mark) is not null, "open 1: no settings key line within 2 s of Ctrl+,");
            var names = uia.Rows(settings, "flash.settings.sidebar").Select(r => r.Name).ToArray();
            Assert.True(names.SequenceEqual(_settingsPages), $"the sidebar lists {string.Join(", ", names)}");
            ShowPage(uia, settings, "advanced");
            CloseSettings(uia, settings);
            return settings;
        }
        catch
        {
            CloseIfOpen(settings);
            throw;
        }
    }

    // The launcher shown by its hotkey and in front, read from the timing file and the window state only.
    private static void ShowWithoutUia(AppUnderTest app)
    {
        var before = app.Lines().Count;
        _ = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the panel did not show");
        Assert.True(WaitFor(() => app.PanelInFront() ? "yes" : null) is not null, "the panel is not in front");
    }

    // The app's visible settings window, found by its title and process, or null.
    private static unsafe HWND SettingsWindowOf(AppUnderTest app)
    {
        var after = HWND.Null;
        while (true)
        {
            fixed (char* title = "Flash Settings")
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, (PCWSTR)null, title);
            }
            if (after.IsNull)
            {
                return HWND.Null;
            }
            uint pid;
            _ = PInvoke.GetWindowThreadProcessId(after, &pid);
            if (pid == app.Pid && PInvoke.IsWindowVisible(after))
            {
                return after;
            }
        }
    }

    // Opens the settings window from the launcher with Ctrl+, and waits until it is in front.
    private static HWND OpenSettings(AppUnderTest app, UiaReader uia)
    {
        ShowFocused(app, uia);
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_OEM_COMMA);
        var settings = WaitForWindowWith(app, uia, "flash.settings");
        Assert.False(settings.IsNull, "the settings window did not show within 2 s");
        Assert.True(WaitFor(() => PInvoke.GetForegroundWindow() == settings ? "yes" : null) is not null, "the settings window is not the foreground window");
        return settings;
    }

    // Ctrl+W only to a settings window in front: in any other window it would close the owner's tab.
    private static void CloseSettings(UiaReader uia, HWND settings)
    {
        if (PInvoke.GetForegroundWindow() != settings)
        {
            CloseIfOpen(settings);
            Assert.Fail("the settings window is not the foreground window; Ctrl+W was not sent");
        }
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_W);
        Assert.True(WaitFor(() => !PInvoke.IsWindow(settings) || !PInvoke.IsWindowVisible(settings) || uia.Bounds(settings, "flash.settings") is null ? "yes" : null) is not null,
            "Ctrl+W did not close the settings window");
    }

    // After a failed step a window of the app is closed by message, never by a key.
    private static void CloseIfOpen(HWND window)
    {
        if (PInvoke.IsWindow(window) && PInvoke.IsWindowVisible(window))
        {
            _ = PInvoke.PostMessage(window, PInvoke.WM_CLOSE, default, default);
        }
    }

    private static void ShowPage(UiaReader uia, HWND settings, string id)
    {
        Assert.True(WaitFor(() => uia.Select(settings, "flash.settings.sidebar." + id) ? "yes" : null) is not null, $"the {id} page could not be selected");
        // The page's own root is a user control, which has no automation peer: its title says which page shows.
        var title = _settingsPages.Single(p => string.Equals(p, id, StringComparison.OrdinalIgnoreCase));
        Assert.True(WaitFor(() => uia.NameOf(settings, "flash.settings.title") == title ? "yes" : null) is not null,
            $"the {id} page did not show (the page title reads \"{uia.NameOf(settings, "flash.settings.title")}\")");
    }

    // Five opens and closes: the sidebar order, a page switch, the foreground on each open, the same window
    // shown again on every open after the first (a close hides it), and the footprint after the fifth
    // close against the first.
    private static string SettingsWindowOpensAndCloses(Suite suite)
    {
        var app = suite.RelaunchMain(suite.RequireMain().Scratch);
        var commandHotkeys = app.WaitForLine("command hotkeys registered=", TimeSpan.FromSeconds(5));
        Assert.True(commandHotkeys is not null && AppUnderTest.Field(commandHotkeys, "registered") == "2", $"the relaunch did not register both command hotkeys ({commandHotkeys})");
        ulong afterFirst = 0, afterLast = 0;
        var first = HWND.Null;
        var keyMs = new List<string>();
        var closes = new List<string>();
        for (var i = 0; i < 5; i++)
        {
            var mark = app.Lines().Count;
            if (i == 0)
            {
                first = FirstSettingsOpen(app, mark);
                // A UI Automation client's element references keep the app's peers for that window alive
                // until the client lets them go; they are released here, before the baseline is read, as
                // the memory step reads no UI Automation at all.
                GC.Collect();
                GC.WaitForPendingFinalizers();
                GC.Collect();
            }
            else
            {
                // Window handles and keys only: nothing the app builds for a UI Automation client is counted.
                ShowWithoutUia(app);
                _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_OEM_COMMA);
                var settings = WaitFor(() => SettingsWindowOf(app) is { IsNull: false } w && PInvoke.GetForegroundWindow() == w ? (object)w : null) is HWND found ? found : HWND.Null;
                Assert.False(settings.IsNull, $"open {i + 1}: the settings window is not the foreground window within 2 s");
                Assert.True(settings == first, $"open {i + 1}: a new settings window was created; the first one was not shown again");
                Assert.True(app.WaitForLine("settings key ms=", TimeSpan.FromSeconds(2), mark) is not null, $"open {i + 1}: no settings key line within 2 s of Ctrl+,");
                // Ctrl+W only to the settings window in front.
                Assert.True(PInvoke.GetForegroundWindow() == settings, $"open {i + 1}: the settings window is not in front; Ctrl+W was not sent");
                _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_W);
                Assert.True(WaitFor(() => !PInvoke.IsWindow(settings) || !PInvoke.IsWindowVisible(settings) ? "yes" : null) is not null, $"open {i + 1}: Ctrl+W did not close the settings window");
            }
            keyMs.Add(AppUnderTest.Field(app.Lines().Skip(mark).First(l => l.StartsWith("settings key ms=", StringComparison.Ordinal)), "ms") ?? "?");
            Thread.Sleep(500);
            if (i == 0)
            {
                afterFirst = ProcessMetrics.Read(app.Pid).PrivateUsage;
            }
            afterLast = ProcessMetrics.Read(app.Pid).PrivateUsage;
            closes.Add((afterLast / MiB).ToString("F1", CultureInfo.InvariantCulture));
        }
        var growth = ((double)afterLast - afterFirst) / MiB;
        var details = string.Create(CultureInfo.InvariantCulture, $"same_window=1 growth_mib={growth:F2} after_first_mib={afterFirst / MiB:F1} after_each_close_mib={string.Join(',', closes)} key_ms={string.Join(',', keyMs)}");
        Assert.True(growth <= SettingsCyclesGrowthBudgetMiB, $"private bytes grew {growth:F2} MiB from the first to the fifth close > {SettingsCyclesGrowthBudgetMiB} MiB ({details})");
        return details;
    }

    // The recorder takes a combo the user presses, the core writes it, and it opens the launcher; the
    // launcher shortcut is Alt+Space again at the end, whatever happened.
    private static string RecorderChangesLauncherHotkey(AppUnderTest app)
    {
        var uia = new UiaReader();
        var config = Config(app);
        var settings = HWND.Null;
        try
        {
            settings = OpenSettings(app, uia);
            ShowPage(uia, settings, "general");
            var face = WaitFor(() => uia.Bounds(settings, "flash.settings.launcher-shortcut") is { } r ? (object)r : null);
            Assert.True(face is not null, "the launcher shortcut recorder is not on the General page");
            // A click as the user's: it focuses the recorder, so the keys that follow reach it.
            ClickCenter((RECT)face!);
            Thread.Sleep(200);
            var mark = app.Lines().Count;
            KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_F10);
            Assert.True(WaitFor(() => LauncherHotkeyIn(config) == RecordedCombo ? "yes" : null, TimeSpan.FromSeconds(5)) is not null,
                $"config.toml reads launcher_hotkey = {LauncherHotkeyIn(config)} after the recorder, not {RecordedCombo}");
            var status = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), mark);
            Assert.True(status is not null && AppUnderTest.Field(status, "status") == "0", $"the recorded combo was not registered ({status})");
            CloseSettings(uia, settings);
            var before = app.Lines().Count;
            KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_F10);
            Assert.True(app.WaitForLine("show t_handler", _visibleWithin, before) is not null, "the recorded combo did not show the launcher");
            Assert.True(WaitFor(() => app.PanelInFront() ? "yes" : null) is not null, "the launcher the recorded combo showed is not in front");
            HideWithEscape(app);
            return "recorded=ctrl+alt+shift+F10 status=0 shown=1";
        }
        finally
        {
            if (!settings.IsNull)
            {
                CloseIfOpen(settings);
            }
            var mark = app.Lines().Count;
            SetLauncherHotkey(config, "alt+Space");
            _ = app.WaitForLine("hotkey status=", TimeSpan.FromSeconds(5), mark);
        }
    }

    private static string? LauncherHotkeyIn(string config)
    {
        try
        {
            var line = File.ReadAllLines(config).FirstOrDefault(l => l.TrimStart().StartsWith("launcher_hotkey", StringComparison.Ordinal));
            return line?[(line.IndexOf('=', StringComparison.Ordinal) + 1)..].Trim().Trim('"');
        }
        catch (IOException)
        {
            // The core is writing it; the caller polls again.
            return null;
        }
    }

    // One of the two seeded command hotkeys; the recording runner writes the command's name.
    private static string CommandHotkeyRunsCommand(AppUnderTest app)
    {
        var mark = app.Lines().Count;
        var watch = System.Diagnostics.Stopwatch.StartNew();
        KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_F9);
        var line = app.WaitForLine("system screen_saver", TimeSpan.FromSeconds(2), mark);
        Assert.True(line is not null, "Ctrl+Alt+Shift+F9 did not run Start Screen Saver within 2 s");
        return $"ran_ms={watch.ElapsedMilliseconds}";
    }

    // The editor saves a two-line snippet and the key watcher starts for it; a second snippet with the
    // same keyword is refused with the core's message.
    private static string SnippetEditorAddsSnippetsAndTheWatcherStarts(AppUnderTest app)
    {
        var uia = new UiaReader();
        var settings = OpenSettings(app, uia);
        try
        {
            ShowPage(uia, settings, "snippets");
            var mark = app.Lines().Count;
            var watch = System.Diagnostics.Stopwatch.StartNew();
            FillSnippet(uia, settings, "fltest", SnippetKeyword, SnippetFirstLine + "\r" + SnippetSecondLine);
            Assert.True(WaitFor(() => !uia.Exists(settings, "flash.settings.snippet.name") ? "yes" : null) is not null,
                $"the snippet was not saved ({uia.NameOf(settings, "flash.settings.snippet.error")})");
            var keys = WaitFor(() => app.Lines().Skip(mark).FirstOrDefault(l => l.StartsWith("keys watcher=", StringComparison.Ordinal) && AppUnderTest.Field(l, "watcher") != "none"));
            Assert.True(keys is not null, "the key watcher did not start within 2 s of the save");
            var ms = watch.ElapsedMilliseconds;
            Assert.True(uint.TryParse(AppUnderTest.Field(keys!, "thread"), NumberStyles.None, CultureInfo.InvariantCulture, out _keyThread), $"the keys line names no thread ({keys})");

            FillSnippet(uia, settings, "fltest2", SnippetKeyword, "other");
            var refused = WaitFor(() => uia.NameOf(settings, "flash.settings.snippet.error") is { Length: > 0 } e ? e : null);
            Assert.True(refused is not null, "a second snippet with the same keyword was not refused with a message");
            Assert.True(uia.Exists(settings, "flash.settings.snippet.name"), "the refused snippet's sheet closed");
            CloseSettings(uia, settings);
            return $"watcher={AppUnderTest.Field(keys!, "watcher")} started_ms={ms} refused=1";
        }
        catch
        {
            CloseIfOpen(settings);
            throw;
        }
    }

    private static void FillSnippet(UiaReader uia, HWND settings, string name, string keyword, string text)
    {
        Assert.True(uia.Invoke(settings, "flash.settings.snippets.add"), "Add… on the Snippets page could not be pressed");
        Assert.True(WaitFor(() => uia.Exists(settings, "flash.settings.snippet.name") ? "yes" : null) is not null, "the snippet sheet did not open");
        Assert.True(uia.SetValue(settings, "flash.settings.snippet.name", name), "the snippet name could not be set");
        Assert.True(uia.SetValue(settings, "flash.settings.snippet.keyword", keyword), "the snippet keyword could not be set");
        Assert.True(uia.SetValue(settings, "flash.settings.snippet.text", text), "the snippet text could not be set");
        Assert.True(uia.Invoke(settings, "flash.settings.snippet.save"), "Save could not be pressed");
    }

    // The keyword typed into a multiline edit: erased and replaced by both lines, the clipboard the
    // marker again after the restore, and every key Flash injected seen as its own.
    private static string SnippetPastesAndRestoresClipboard(AppUnderTest app, TestClipboard clipboard)
    {
        using var edit = TestWindow.MultiLine();
        // An edit window starts with its window title as its text.
        edit.Clear();
        FocusEdit(edit);
        var marker = $"flash-ui-marker-{Random8()}";
        clipboard.WriteTestText(marker);
        var mark = app.Lines().Count;
        KeySender.TypeKeys(SnippetKeyword, edit.Handle);
        var expected = SnippetFirstLine + "\n" + SnippetSecondLine;
        Assert.True(WaitFor(() => edit.Text().Replace("\r\n", "\n", StringComparison.Ordinal) == expected ? "yes" : null) is not null,
            $"the edit reads \"{edit.Text().Replace("\r", "\\r", StringComparison.Ordinal).Replace("\n", "\\n", StringComparison.Ordinal)}\" after the keyword ({app.Lines().Skip(mark).Count(l => l.StartsWith("keys t_input=", StringComparison.Ordinal))} key lines since the keyword)");
        var line = app.WaitForLine("expand erase=", TimeSpan.FromSeconds(2), mark);
        Assert.True(line is not null, "no expand line within 2 s");
        Thread.Sleep(600);
        Assert.True(clipboard.ReadText() == marker, "the clipboard was not restored to the marker 600 ms after the expansion");
        var erase = int.Parse(AppUnderTest.Field(line!, "erase")!, CultureInfo.InvariantCulture);
        var dropped = int.Parse(AppUnderTest.Field(line!, "own_dropped")!, CultureInfo.InvariantCulture);
        Assert.True(dropped == (2 * erase) + 4, $"own_dropped={dropped}, expected {(2 * erase) + 4} for erase={erase}");
        var by = AppUnderTest.Field(line!, "by");
        Assert.True(by is "tag" or "window", $"the expand line names by={by}");
        return $"erase={erase} own_dropped={dropped} by={by}";
    }

    // A password field never expands: nothing is erased or pasted.
    private static string PasswordFieldNeverExpands(AppUnderTest app)
    {
        using var edit = TestWindow.Password();
        // An edit window starts with its window title as its text.
        edit.Clear();
        FocusEdit(edit);
        var mark = app.Lines().Count;
        KeySender.TypeKeys(SnippetKeyword, edit.Handle);
        var line = app.WaitForLine("expand erase=", TimeSpan.FromSeconds(2), mark);
        Assert.True(line is not null, "no expand line within 2 s for the password field");
        Assert.True(AppUnderTest.Field(line!, "dropped") == "password", $"the expansion was not dropped as a password field (dropped={AppUnderTest.Field(line!, "dropped")})");
        Thread.Sleep(300);
        Assert.True(edit.Text().Length == SnippetKeyword.Length, $"the password field holds {edit.Text().Length} characters, {SnippetKeyword.Length} typed");
        return "dropped=password length=4";
    }

    // Report only: a key typed right after the keyword may cancel the expansion or land after it.
    private static string UserTypesDuringExpansion(AppUnderTest app)
    {
        using var edit = TestWindow.MultiLine();
        // An edit window starts with its window title as its text.
        edit.Clear();
        FocusEdit(edit);
        var mark = app.Lines().Count;
        KeySender.TypeKeys(SnippetKeyword, edit.Handle);
        KeySender.TypeKeys("x", edit.Handle);
        var line = app.WaitForLine("expand erase=", TimeSpan.FromSeconds(2), mark);
        Thread.Sleep(600);
        var text = edit.Text().Replace("\r", "\\r", StringComparison.Ordinal).Replace("\n", "\\n", StringComparison.Ordinal);
        return $"cancelled={(line is null ? "none" : AppUnderTest.Field(line, "cancelled"))} dropped={(line is null ? "none" : AppUnderTest.Field(line, "dropped"))} text=\"{text}\"";
    }

    // Removing the last snippet stops the key watcher and its thread ends.
    private static string LastSnippetRemovedStopsTheWatcher(AppUnderTest app)
    {
        Assert.True(_keyThread != 0, "the snippet editor step did not record the key thread");
        var uia = new UiaReader();
        var settings = OpenSettings(app, uia);
        var mark = app.Lines().Count;
        var removed = 0;
        try
        {
            ShowPage(uia, settings, "snippets");
            for (var guard = 0; guard < 5 && uia.Rows(settings, "flash.settings.snippets").Count > 0; guard++)
            {
                var count = uia.Rows(settings, "flash.settings.snippets").Count;
                Assert.True(WaitFor(() => uia.SelectRow(settings, "flash.settings.snippets", 0) ? "yes" : null) is not null, "the first snippet could not be selected");
                Assert.True(uia.Invoke(settings, "flash.settings.snippets.remove"), "Remove could not be pressed");
                Assert.True(WaitFor(() => uia.Invoke(settings, "flash.settings.snippet.delete") ? "yes" : null) is not null, "the delete question did not show");
                Assert.True(WaitFor(() => uia.Rows(settings, "flash.settings.snippets").Count < count ? "yes" : null) is not null, "the snippet was not removed");
                removed++;
            }
            Assert.True(removed > 0, "the Snippets page listed no snippet to remove");
            var watch = System.Diagnostics.Stopwatch.StartNew();
            var none = app.WaitForLine("keys watcher=none", TimeSpan.FromSeconds(2), mark);
            Assert.True(none is not null, "the key watcher did not stop within 2 s of the last removal");
            var gone = WaitFor(() => ThreadAlive(app.Pid, _keyThread) ? null : "yes");
            Assert.True(gone is not null, $"the key thread {_keyThread} is still running in Flash");
            var ms = watch.ElapsedMilliseconds;
            CloseSettings(uia, settings);
            return $"removed={removed} stopped_ms={ms} thread_gone=1";
        }
        catch
        {
            CloseIfOpen(settings);
            throw;
        }
    }

    // Whether the process still has the thread, from a Toolhelp snapshot of every thread.
    private static unsafe bool ThreadAlive(uint pid, uint thread)
    {
        using var snapshot = PInvoke.CreateToolhelp32Snapshot_SafeHandle(CREATE_TOOLHELP_SNAPSHOT_FLAGS.TH32CS_SNAPTHREAD, 0);
        Assert.False(snapshot.IsInvalid, "the thread snapshot could not be taken");
        var entry = new THREADENTRY32 { dwSize = (uint)sizeof(THREADENTRY32) };
        for (var more = PInvoke.Thread32First(snapshot, ref entry); more; more = PInvoke.Thread32Next(snapshot, ref entry))
        {
            if (entry.th32OwnerProcessID == pid && entry.th32ThreadID == thread)
            {
                return true;
            }
        }
        return false;
    }

    // The welcome window on a first launch names the registered combo on its first page and closes on Skip; a launch
    // whose data folder holds the done flag shows none.
    private static string WelcomeWindowFirstLaunch(Suite suite)
    {
        var scratch = HelperScratch("welcome");
        var data = Path.Combine(scratch, "data");
        var uia = new UiaReader();
        try
        {
            // The core writes its config.toml first, so the combo goes into the file it made.
            Directory.CreateDirectory(data);
            using (new Flash.Core.Core(new Flash.Core.CoreConfig { DataDir = data, OnEvent = _ => { } }))
            {
            }
            SecondInstance.WriteLauncherCombo(data, WelcomeCombo);
            string named;
            using (var first = SecondInstance.Start(suite.Aumid, scratch, WelcomeCombo, watchers: false, snippet: false, extra: "--welcome show"))
            {
                var welcome = WaitForWindowWith(first, uia, "flash.welcome");
                Assert.False(welcome.IsNull, "the welcome window did not show within 2 s of settled");
                var display = Flash.Kit.HotKey.Combo.Parse(WelcomeCombo)!.Display;
                Assert.True(WaitFor(() => uia.AllNames(welcome).Any(n => n.Contains(display, StringComparison.Ordinal)) ? "yes" : null) is not null,
                    $"the welcome window does not name {display}");
                named = display;
                Assert.True(uia.Invoke(welcome, "flash.welcome.skip"), "Skip setup could not be pressed");
                Assert.True(WaitFor(() => !PInvoke.IsWindow(welcome) || !PInvoke.IsWindowVisible(welcome) ? "yes" : null) is not null, "Skip setup did not close the welcome window");
            }
            // What Done stores on a normal run; a test run's store only reads it.
            File.WriteAllText(Path.Combine(data, "app-state.json"), "{\"welcomeDone\":\"1\"}");
            using (var second = SecondInstance.Start(suite.Aumid, scratch, WelcomeCombo, watchers: false, snippet: false, extra: "--welcome show"))
            {
                Assert.True(WaitForWindowWith(second, uia, "flash.welcome").IsNull, "the welcome window showed again with the done flag stored");
                Assert.DoesNotContain(second.Lines(), l => l.StartsWith("welcome shown", StringComparison.Ordinal));
            }
            return $"named={named.Replace(' ', '_')} second=none";
        }
        finally
        {
            SecondInstance.Remove(scratch);
        }
    }

    // The login switch reaches the fake login item, never the startup task.
    private static string LoginSwitchUsesTheFake(AppUnderTest app)
    {
        Assert.Contains(app.Lines(), l => l == "login fake=1");
        var uia = new UiaReader();
        var settings = OpenSettings(app, uia);
        try
        {
            ShowPage(uia, settings, "general");
            var mark = app.Lines().Count;
            var toggle = WaitFor(() => uia.Bounds(settings, "flash.settings.login") is { } r ? (object)r : null);
            Assert.True(toggle is not null, "the login switch is not on the General page");
            ClickCenter((RECT)toggle!);
            var on = app.WaitForLine("login calls enable=1", TimeSpan.FromSeconds(2), mark);
            Assert.True(on is not null, "switching it on did not reach the fake");
            ClickCenter((RECT)toggle!);
            var off = app.WaitForLine("login calls enable=1 disable=1", TimeSpan.FromSeconds(2), mark);
            Assert.True(off is not null, "switching it off did not reach the fake");
            Assert.True(AppUnderTest.Field(off!, "state") == AppUnderTest.Field(app.Lines().First(l => l.StartsWith("ready ", StringComparison.Ordinal)), "login"),
                $"the fake ends in state {AppUnderTest.Field(off!, "state")}, not the one it started in");
            CloseSettings(uia, settings);
            return "enable=1 disable=1 fake=1";
        }
        catch
        {
            CloseIfOpen(settings);
            throw;
        }
    }
}
