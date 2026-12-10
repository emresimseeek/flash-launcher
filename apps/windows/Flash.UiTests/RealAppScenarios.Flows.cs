using System.Diagnostics;
using System.Globalization;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Flash.UiTests;

/// <summary>
/// The launcher's flows against the real app: the calculator copy, a quicklink, the actions panel,
/// the clipboard scope, What's New after an update, the paste into the front app and the clipboard
/// watcher's skip rules.
/// </summary>
public sealed partial class RealAppScenarios
{
    // The core's What's New row title starts with this; the version after it is the workspace's.
    private const string WhatsNewTitlePrefix = "What's New in Flash";

    // The clipboard scope's header, as the core names the command that opens it.
    private const string ClipboardHistoryTitle = "Clipboard History";

    // Shared by the copy steps: the plain copy the skip-rule step lists and the paste step pastes.
    private static string _plainCopy = "";

    private static readonly TimeSpan _clipboardPoll = TimeSpan.FromMilliseconds(50);

    private static string Config(AppUnderTest app) => Path.Combine(app.Scratch, "data", "config.toml");

    private static string Random8() => Random.Shared.Next().ToString("x8", CultureInfo.InvariantCulture);

    // Types into the shown launcher and waits until row 0 carries this title and is selected: the
    // owner's apps could outrank the row the step means.
    private static void TypeUntilRow0(AppUnderTest app, UiaReader uia, string text, string title)
    {
        KeySender.Type(text);
        var window = app.PanelWindow;
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == title && r[0].Selected ? "yes" : null) is not null,
            $"\"{title}\" is not row 0 after typing (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
    }

    // The clipboard is polled slowly: every read opens it, and Flash's own writer must get its turn.
    private static string? WaitForClipboard(TestClipboard clipboard, Func<string?, bool> wanted, TimeSpan limit)
    {
        var watch = Stopwatch.StartNew();
        string? text = null;
        while (watch.Elapsed < limit)
        {
            text = clipboard.ReadText();
            if (wanted(text))
            {
                return text;
            }
            Thread.Sleep(_clipboardPoll);
        }
        return wanted(text) ? text : null;
    }

    // A real click, as the user's mouse would send it; the pointer goes back where it was.
    private static unsafe void ClickCenter(RECT area)
    {
        System.Drawing.Point back;
        _ = PInvoke.GetCursorPos(&back);
        KeySender.PointerTo((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        KeySender.LeftButton(true);
        KeySender.LeftButton(false);
        Thread.Sleep(50);
        KeySender.PointerTo(back.X, back.Y);
    }

    // Copies the calculator's answer; the copy is Flash's own, unmarked, as a user's copy is.
    private static string EnterOnCalculatorCopies(AppUnderTest app, TestClipboard clipboard)
    {
        var uia = new UiaReader();
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, "2+3", "5");
        var watch = Stopwatch.StartNew();
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        var text = WaitForClipboard(clipboard, t => t == "5", _visibleWithin);
        Assert.True(text is not null, $"the clipboard reads \"{clipboard.ReadText()}\" after Enter, not 5");
        var ms = watch.ElapsedMilliseconds;
        Assert.True(WaitFor(() => app.PanelCloaked() ? "yes" : null) is not null, "the panel did not hide after Enter");
        return $"copied_ms={ms}";
    }

    // A quicklink added in settings opens its URL; a file URL of a scratch folder opens File Explorer,
    // not a browser, and only what it opened is closed again.
    private static unsafe string EnterOnQuicklinkOpensUrl(AppUnderTest app)
    {
        var uia = new UiaReader();
        var folderName = $"flash-ql-{Random8()}";
        var folder = Path.Combine(app.Scratch, folderName);
        Directory.CreateDirectory(folder);
        var url = new Uri(folder + Path.DirectorySeparatorChar).AbsoluteUri;
        var before = ProcessMetrics.Read(app.Pid).PrivateUsage;
        var settings = OpenSettings(app, uia);
        Thread.Sleep(1000);
        var opened = ProcessMetrics.Read(app.Pid).PrivateUsage;
        try
        {
            ShowPage(uia, settings, "quicklinks");
            Assert.True(uia.Invoke(settings, "flash.settings.quicklinks.add"), "Add… on the Quicklinks page could not be pressed");
            Assert.True(WaitFor(() => uia.Exists(settings, "flash.settings.quicklink.name") ? "yes" : null) is not null, "the quicklink sheet did not open");
            Assert.True(uia.SetValue(settings, "flash.settings.quicklink.name", "flqltest"), "the quicklink name could not be set");
            Assert.True(uia.SetValue(settings, "flash.settings.quicklink.url", url), "the quicklink URL could not be set");
            Assert.True(uia.Invoke(settings, "flash.settings.quicklink.save"), "Save could not be pressed");
            var saved = WaitFor(() => !uia.Exists(settings, "flash.settings.quicklink.name")
                && uia.Rows(settings, "flash.settings.quicklinks").Any(r => r.Name.StartsWith("flqltest", StringComparison.Ordinal)) ? "yes" : null, TimeSpan.FromSeconds(5));
            // The page with its list, for the owner's eye, once its last frame is on screen.
            Thread.Sleep(300);
            if (uia.Bounds(settings, "flash.settings") is { } page)
            {
                Shot(Environment.GetEnvironmentVariable("FLASH_UI_SHOTS"), "settings-quicklinks", page);
            }
            Assert.True(saved is not null,
                $"the quicklink was not saved (sheet open: {uia.Exists(settings, "flash.settings.quicklink.name")}; its line: \"{uia.NameOf(settings, "flash.settings.quicklink.error")}\"; rows: {string.Join(", ", uia.Rows(settings, "flash.settings.quicklinks").Select(r => r.Name))}; window: {string.Join(" | ", uia.AllNames(settings).Where(n => n.Length > 0).Take(40))})");
            CloseSettings(uia, settings);
        }
        catch
        {
            CloseIfOpen(settings);
            throw;
        }

        var known = ExplorerWindows().Select(w => w.Window).ToHashSet();
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, "flqltest", "flqltest");
        var watch = Stopwatch.StartNew();
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        // File Explorer may open the folder in a new window, or as a new tab of a window the owner already
        // had: that window then carries the folder's name, and only the tab is closed, by its own button.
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
        Assert.True(shown is not null, "no File Explorer window named the quicklink's folder within 5 s");
        var (explorer, asTab) = ((HWND, bool))shown!;
        var growth = string.Create(CultureInfo.InvariantCulture, $"first_settings_open_growth_mib={((double)opened - before) / MiB:F1}");
        if (asTab)
        {
            Assert.True(uia.CloseTab(explorer, folderName), "the folder opened as a tab of an existing File Explorer window and its tab could not be closed; the tab was left open");
            Assert.True(WaitFor(() => !TitleNames(WindowTitle(explorer), folderName) ? "yes" : null, TimeSpan.FromSeconds(5)) is not null, "the quicklink's tab did not close");
            return $"explorer_ms={ms} opened_as=tab {growth}";
        }
        _ = PInvoke.PostMessage(explorer, PInvoke.WM_CLOSE, default, default);
        var closed = WaitFor(() => !PInvoke.IsWindow(explorer) || !PInvoke.IsWindowVisible(explorer) ? "yes" : null, TimeSpan.FromSeconds(5)) is not null;
        Assert.True(closed, "the File Explorer window the quicklink opened did not close on WM_CLOSE");
        return $"explorer_ms={ms} opened_as=window {growth}";
    }

    private static bool TitleNames(string title, string folder) =>
        title == folder || title.StartsWith(folder + " ", StringComparison.Ordinal) || title.EndsWith(Path.DirectorySeparatorChar + folder, StringComparison.Ordinal);

    private static unsafe string WindowTitle(HWND window)
    {
        var buffer = new char[Math.Max(PInvoke.GetWindowTextLength(window), 0) + 1];
        fixed (char* p = buffer)
        {
            return new string(p, 0, Math.Max(0, PInvoke.GetWindowText(window, p, buffer.Length)));
        }
    }

    // File Explorer's folder windows, with their titles.
    private static unsafe List<(HWND Window, string Title)> ExplorerWindows()
    {
        var found = new List<(HWND, string)>();
        var after = HWND.Null;
        while (true)
        {
            fixed (char* cls = "CabinetWClass")
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, cls, (PCWSTR)null);
            }
            if (after.IsNull)
            {
                return found;
            }
            found.Add((after, WindowTitle(after)));
        }
    }

    // Ctrl+K to the panel's first drawn frame.
    private const double ActionsPanelBudgetMs = 50;

    // The two core entries of the calculator row, the filter fed by character input, Esc closing the
    // panel only, a click that runs an entry without the launcher losing the foreground, and the keyboard route.
    private static unsafe string CtrlKPanelRunsTheSelectedAction(AppUnderTest app)
    {
        var uia = new UiaReader();
        // The launcher opens on the monitor under the pointer: the primary one, whatever the owner's
        // pointer was over, so the click lands on a known monitor.
        System.Drawing.Point start;
        _ = PInvoke.GetCursorPos(&start);
        KeySender.PointerTo(10, 10);
        using var edit = TestWindow.Edit();
        FocusEdit(edit);
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, "2+3", "5");
        var shownMark = app.Lines().Count;
        var t0 = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_K);
        var actions = WaitForActionsPanel(app, uia);
        Assert.False(actions.IsNull, "the actions panel did not show within 2 s");
        // Ctrl+K to the panel's first drawn frame; the window is found later than that.
        var shownLine = app.WaitForLine("actions shown ", _visibleWithin, shownMark);
        Assert.True(shownLine is not null, "no actions shown line");
        var shownMs = Ms(Stamp(shownLine!, "t_frame") - t0);
        Assert.True(shownMs <= ActionsPanelBudgetMs, $"Ctrl+K to the actions panel's first frame {shownMs:F1} ms > {ActionsPanelBudgetMs} ms");
        Assert.True(uia.FocusedAutomationId() == "flash.query", $"the focus moved to {uia.FocusedAutomationId()} when the actions panel showed");
        var items = uia.NamesOf(actions, "flash.actions.item");
        Assert.True(items.Count == 2, $"the calculator row's panel lists {items.Count} entries, two expected ({string.Join(", ", items)})");

        KeySender.Type("paste");
        Assert.True(WaitFor(() => uia.NamesOf(actions, "flash.actions.item").Count == 1 ? "yes" : null) is not null,
            $"the filter \"paste\" leaves {uia.NamesOf(actions, "flash.actions.item").Count} entries, one expected");
        for (var i = 0; i < "paste".Length; i++)
        {
            KeySender.Press(VIRTUAL_KEY.VK_BACK);
        }
        Assert.True(WaitFor(() => uia.NamesOf(actions, "flash.actions.item").Count == 2 ? "yes" : null) is not null, "clearing the filter did not bring both entries back");
        KeySender.Type("é");
        KeySender.Down(VIRTUAL_KEY.VK_SHIFT);
        KeySender.Press(VIRTUAL_KEY.VK_A);
        KeySender.Up(VIRTUAL_KEY.VK_SHIFT);
        // The filter is drawn text, not a field: its name is what it shows.
        Assert.True(WaitFor(() => uia.NameOf(actions, "flash.actions.query") == "éA" ? "yes" : null) is not null,
            $"the filter reads \"{uia.NameOf(actions, "flash.actions.query")}\", not \"éA\"");
        Assert.True(uia.ValueOf(app.PanelWindow, "flash.query") == "2+3", $"flash.query reads \"{uia.ValueOf(app.PanelWindow, "flash.query")}\" while the panel filters");

        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        // The window is the popup's own, never the launcher's, and a closed popup hides it.
        Assert.True(WaitFor(() => !PInvoke.IsWindowVisible(actions) || Cloaked(actions) ? "yes" : null) is not null, "Esc did not close the actions panel");
        Thread.Sleep(200);
        Assert.True(!app.PanelCloaked() && app.PanelInFront(), "Esc in the actions panel also hid the launcher");

        // A click on the Ctrl+Enter entry (the paste): the panel never takes the foreground, so the
        // launcher hides for the entry's action, never for a lost foreground.
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_K);
        actions = WaitForActionsPanel(app, uia);
        Assert.False(actions.IsNull, "the actions panel did not show the second time");
        var paste = WaitFor(() => uia.BoundsOfAll(actions, "flash.actions.item") is { Count: 2 } rows ? (object)rows[1] : null);
        Assert.True(paste is not null, "the actions panel's second entry has no bounds");
        var area = (RECT)paste!;
        System.Drawing.Point back;
        _ = PInvoke.GetCursorPos(&back);
        var clickMark = app.Lines().Count;
        KeySender.PointerTo((area.left + area.right) / 2, (area.top + area.bottom) / 2);
        System.Drawing.Point at;
        _ = PInvoke.GetCursorPos(&at);
        var launcherBounds = uia.WindowBounds(app.PanelWindow);
        var panelBounds = uia.WindowBounds(actions);
        KeySender.LeftButton(true);
        Thread.Sleep(50);
        var onPress = app.Lines().Skip(clickMark).ToList();
        var pressFront = PInvoke.GetForegroundWindow();
        var pressClass = new char[64];
        var pressClassLength = PInvoke.GetClassName(pressFront, pressClass);
        var pressedOn = $"front_is_actions={pressFront == actions} front_pid_is_flash={ForegroundPid() == app.Pid} front_pid_is_test={ForegroundPid() == (uint)Environment.ProcessId} front_class={new string(pressClass, 0, Math.Max(0, pressClassLength))} item=({area.left},{area.top})-({area.right},{area.bottom}) cursor=({at.X},{at.Y}) launcher=({launcherBounds?.left},{launcherBounds?.top})-({launcherBounds?.right},{launcherBounds?.bottom}) panel=({panelBounds?.left},{panelBounds?.top})-({panelBounds?.right},{panelBounds?.bottom})";
        KeySender.LeftButton(false);
        Thread.Sleep(50);
        KeySender.PointerTo(back.X, back.Y);
        // The launcher's hide reason after the click: an action's hide is the entry running, a lost
        // foreground would be the panel taking the activation.
        var hide = app.WaitForLine("hide reason=", _visibleWithin, clickMark);
        var deactivated = ((int)Flash.Kit.Launcher.HideReason.Deactivated).ToString(CultureInfo.InvariantCulture);
        Assert.True(hide is not null && AppUnderTest.Field(hide, "reason") != deactivated,
            $"the click on the actions panel took the foreground from the launcher ({hide}; on the press: {pressedOn}; {string.Join(" | ", onPress)})");
        Assert.True(WaitFor(() => edit.Text().Contains('5', StringComparison.Ordinal) ? "yes" : null) is not null, $"the clicked paste did not reach the test window (it reads \"{edit.Text()}\")");

        edit.Clear();
        FocusEdit(edit);
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, "2+3", "5");
        _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_K);
        Assert.False(WaitForActionsPanel(app, uia).IsNull, "the actions panel did not show the third time");
        KeySender.Press(VIRTUAL_KEY.VK_DOWN);
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitFor(() => edit.Text().Contains('5', StringComparison.Ordinal) ? "yes" : null) is not null, $"Down and Enter did not paste into the test window (it reads \"{edit.Text()}\")");
        KeySender.PointerTo(start.X, start.Y);
        return string.Create(CultureInfo.InvariantCulture, $"panel_ms={shownMs:F1} items={items.Count}");
    }

    // The history command opens the scope with the calculator copy on top; Esc goes back, then hides.
    private static string ClipboardHistoryListsTheCalculatorCopy(AppUnderTest app)
    {
        var uia = new UiaReader();
        ShowFocused(app, uia);
        var window = app.PanelWindow;
        TypeUntilRow0(app, uia, "clipboard history", ClipboardHistoryTitle);
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitFor(() => uia.NameOf(window, "flash.header") == ClipboardHistoryTitle ? "yes" : null) is not null,
            $"the header reads \"{uia.NameOf(window, "flash.header")}\", not \"{ClipboardHistoryTitle}\" (status: \"{uia.NameOf(window, "flash.status")}\"; query: \"{uia.ValueOf(window, "flash.query")}\"; cloaked={app.PanelCloaked()}; rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
        Assert.True(WaitFor(() => uia.Rows(window, "flash.results") is { Count: > 0 } r && r[0].Name == "5" ? "yes" : null) is not null,
            $"row 0 of the history is not the calculator copy (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        Assert.True(WaitFor(() => uia.NameOf(window, "flash.header") != ClipboardHistoryTitle && !app.PanelCloaked() ? "yes" : null) is not null, "the first Esc did not go back to the root");
        HideWithEscape(app);
        return "row0=calculator_copy";
    }

    // A relaunch that has just been updated: the cold first show with pins, the row on top, its window,
    // and the row gone once it was opened.
    private static string WhatsNewRowAfterUpdate(Suite suite)
    {
        var scratch = suite.RequireMain().Scratch;
        var notes = Path.Combine(scratch, "release-notes.md");
        File.WriteAllText(notes, "## Test notes\n\n- A line the suite wrote.\n");
        var app = suite.RelaunchMain(scratch, $" --last-seen-version 0.0.0 --release-notes \"{notes}\"");
        var uia = new UiaReader();
        var lines = app.Lines().Count;
        var t0 = KeySender.Chord(VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_SPACE);
        var show = app.WaitForLine("show t_handler", _visibleWithin, lines);
        Assert.True(show is not null, "the first show after the relaunch drew no frame within 2 s");
        var first = Ms(Stamp(show!, "t_frame") - t0);
        Assert.True(WaitFor(() => app.PanelInFront() && uia.FocusedAutomationId() == "flash.query" ? "yes" : null) is not null, "flash.query did not take the focus");
        var window = app.PanelWindow;
        var row = WaitFor(() => FirstRecordRow(uia.Rows(window, "flash.results")) is { } r && r.Name.StartsWith(WhatsNewTitlePrefix, StringComparison.Ordinal) ? r.Name : null);
        Assert.True(row is not null, $"the first row is not What's New (rows: {string.Join(", ", uia.Rows(window, "flash.results").Select(r => r.Name))})");
        Assert.True(first <= FirstShowBudgetMs, $"cold first show with pins {first:F1} ms > {FirstShowBudgetMs} ms");
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        var whatsNew = WaitForWindowWith(app, uia, "flash.whats-new");
        Assert.False(whatsNew.IsNull, "the What's New window did not show within 2 s");
        CloseByMessage(whatsNew);
        ShowFocused(app, uia);
        window = app.PanelWindow;
        Thread.Sleep(300);
        var names = uia.Rows(window, "flash.results").Select(r => r.Name).ToList();
        Assert.False(names.Any(n => n.StartsWith(WhatsNewTitlePrefix, StringComparison.Ordinal)), $"the What's New row is still listed after it was opened ({string.Join(", ", names)})");
        HideWithEscape(app);
        return string.Create(CultureInfo.InvariantCulture, $"cold_first_with_pins_ms={first:F1}");
    }

    // The first list item that is a record, not a section header or the hint line.
    private static (string Name, bool Selected)? FirstRecordRow(IReadOnlyList<(string Name, bool Selected)> rows)
    {
        foreach (var row in rows)
        {
            if (row.Name is not ("Pinned" or "Suggested" or Flash.Kit.Launcher.HomeLayout.ColdStartHint))
            {
                return row;
            }
        }
        return null;
    }

    // The calculator's Ctrl+Enter pastes into the window that was in front, and the clipboard is the
    // marker again once the restore ran.
    private static string PasteIntoTestWindow(AppUnderTest app, TestClipboard clipboard)
    {
        var uia = new UiaReader();
        using var edit = TestWindow.Edit();
        FocusEdit(edit);
        var marker = $"flash-ui-marker-{Random8()}";
        var beforeClip = app.Lines().Count;
        clipboard.WriteTestText(marker);
        // Wait for Flash's clipboard watcher to finish capturing the marker before opening the launcher,
        // so its RESULTS_STALE never fires mid-search or during Ctrl+Enter paste.
        _ = app.WaitForLine("clip t_update=", TimeSpan.FromSeconds(2), beforeClip);
        ShowFocused(app, uia);
        TypeUntilRow0(app, uia, "6*7", "42");
        var mark = app.Lines().Count;
        var watch = Stopwatch.StartNew();
        KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitFor(() => edit.Text().Contains("42", StringComparison.Ordinal) ? "yes" : null) is not null, $"the test window reads \"{edit.Text()}\" after Ctrl+Enter, not 42");
        var ms = watch.ElapsedMilliseconds;
        Thread.Sleep(600);
        var after = clipboard.ReadText();
        Assert.True(after == marker, "the clipboard was not restored to the marker 600 ms after the paste");
        var line = app.WaitForLine("paste t_enter=", TimeSpan.FromSeconds(2), mark);
        Assert.True(line is not null, "no paste line in the timing file");
        Assert.True(AppUnderTest.Field(line!, "restored") == "1", $"the paste line reads restored={AppUnderTest.Field(line!, "restored")}");
        return $"pasted_ms={ms} restored=1";
    }

    // One plain test copy is kept; three of the four marked copies are skipped by their marker, and the
    // cloud marker alone keeps the copy (it only stops the sync).
    private static string CopyEntersHistoryAndMarkedCopiesAreSkipped(AppUnderTest app, TestClipboard clipboard)
    {
        var id = Random8();
        _plainCopy = $"flcopy-{id}";
        var ids = clipboard.Ids;
        var copies = new (string Text, uint[] Markers, string Expected)[]
        {
            (_plainCopy, [ids.Cloud], "-"),
            ($"flexclude-{id}", [ids.Exclude], "marker"),
            ($"flviewer-{id}", [ids.ViewerIgnore], "marker"),
            ($"flhistory-{id}", [ids.History], "history0"),
            ($"flcloud-{id}", [ids.Cloud], "-"),
        };
        var seen = new List<string>();
        foreach (var (text, markers, expected) in copies)
        {
            var mark = app.Lines().Count;
            clipboard.WriteText(text, markers);
            var line = app.WaitForLine("clip t_update=", TimeSpan.FromSeconds(5), mark);
            Assert.True(line is not null, $"{text[..text.IndexOf('-', StringComparison.Ordinal)]}: no clip line within 5 s");
            var skipped = AppUnderTest.Field(line!, "skipped");
            seen.Add($"{text[..text.IndexOf('-', StringComparison.Ordinal)]}={skipped}");
            Assert.True(skipped == expected, $"{text[..text.IndexOf('-', StringComparison.Ordinal)]}: skipped={skipped}, expected {expected}");
        }
        var names = ScopeRows(app);
        Assert.Contains(_plainCopy, names);
        Assert.Contains($"flcloud-{id}", names);
        foreach (var gone in new[] { $"flexclude-{id}", $"flviewer-{id}", $"flhistory-{id}", "42" })
        {
            Assert.DoesNotContain(gone, names);
        }
        return string.Join(' ', seen);
    }

    // The history's rows, read in the scope that Tab opens from the empty root query; hidden again after.
    private static List<string> ScopeRows(AppUnderTest app)
    {
        var uia = new UiaReader();
        ShowFocused(app, uia);
        var window = app.PanelWindow;
        KeySender.Press(VIRTUAL_KEY.VK_TAB);
        Assert.True(WaitFor(() => uia.NameOf(window, "flash.header") == ClipboardHistoryTitle ? "yes" : null) is not null, "Tab did not open the clipboard history");
        Thread.Sleep(300);
        var names = uia.Rows(window, "flash.results").Select(r => r.Name).ToList();
        KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
        Thread.Sleep(200);
        HideWithEscape(app);
        return names;
    }

    // The test's own exe joins the ignored apps by a hand edit of config.toml; its next copy is skipped.
    private static string IgnoredAppCopyIsNotRecorded(AppUnderTest app, TestClipboard clipboard)
    {
        var exe = Path.GetFileName(Environment.ProcessPath ?? "").ToLowerInvariant();
        Assert.False(string.IsNullOrEmpty(exe), "the test's own exe name is not known");
        SetTomlKey(Config(app), "clipboard", "ignored_apps", $"[\"{exe}\"]");
        // The core reloads the saved edit on its own; until it has, a copy is still kept.
        string? ignored = null;
        string? skipped = null;
        var tries = 0;
        var watch = Stopwatch.StartNew();
        while (watch.Elapsed < TimeSpan.FromSeconds(5))
        {
            tries++;
            var text = $"flignored-{Random8()}";
            var mark = app.Lines().Count;
            clipboard.WriteTestText(text);
            var line = app.WaitForLine("clip t_update=", TimeSpan.FromSeconds(5), mark);
            Assert.True(line is not null, "no clip line within 5 s");
            skipped = AppUnderTest.Field(line!, "skipped");
            if (skipped == "ignored")
            {
                ignored = text;
                break;
            }
            Thread.Sleep(250);
        }
        Assert.True(ignored is not null, $"no copy was skipped as ignored within 5 s of the edit (last skipped={skipped})");
        Assert.DoesNotContain(ignored!, ScopeRows(app));
        return $"skipped=ignored tries={tries}";
    }

    // Enter on a clip pastes it into the window in front; Ctrl+Enter copies it and sends no key.
    private static string EnterPastesClipAndCtrlEnterCopies(AppUnderTest app, TestClipboard clipboard)
    {
        Assert.False(string.IsNullOrEmpty(_plainCopy), "the copy step did not run first");
        var uia = new UiaReader();
        using var edit = TestWindow.Edit();
        FocusEdit(edit);
        OpenScopeAt(app, uia, _plainCopy);
        KeySender.Press(VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitFor(() => edit.Text().Contains(_plainCopy, StringComparison.Ordinal) ? "yes" : null) is not null, $"Enter on the clip did not paste it (the test window reads \"{edit.Text()}\")");

        edit.Clear();
        // The paste left the clip on the clipboard: another copy goes there first, so only the copy
        // itself can bring the clip back.
        var cover = $"flcover-{Random8()}";
        clipboard.WriteTestText(cover);
        Assert.True(WaitForClipboard(clipboard, t => t == cover, _visibleWithin) is not null, "the cover copy did not land");
        FocusEdit(edit);
        OpenScopeAt(app, uia, _plainCopy);
        _ = edit.TakeKeyDowns();
        KeySender.Combo(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_RETURN);
        Assert.True(WaitForClipboard(clipboard, t => t == _plainCopy, _visibleWithin) is not null, "Ctrl+Enter on the clip did not put it on the clipboard");
        Thread.Sleep(300);
        Assert.True(edit.Text().Length == 0, $"Ctrl+Enter also typed into the test window (it reads \"{edit.Text()}\")");
        Assert.True(edit.KeyDownCount == 0, $"{edit.KeyDownCount} keys reached the test window after Ctrl+Enter");
        return "pasted=1 copied=1 keys_to_target=0";
    }

    // The scope, filtered down to one clip, with that clip as the selected row 0.
    private static void OpenScopeAt(AppUnderTest app, UiaReader uia, string clip)
    {
        ShowFocused(app, uia);
        var window = app.PanelWindow;
        KeySender.Press(VIRTUAL_KEY.VK_TAB);
        Assert.True(WaitFor(() => uia.NameOf(window, "flash.header") == ClipboardHistoryTitle ? "yes" : null) is not null, "Tab did not open the clipboard history");
        TypeUntilRow0(app, uia, clip, clip);
    }

    // One key of a section: its line (commented or not) is replaced, else added under the section header.
    private static void SetTomlKey(string config, string section, string key, string value)
    {
        var lines = File.ReadAllLines(config).ToList();
        var header = lines.FindIndex(l => l.Trim() == $"[{section}]");
        if (header < 0)
        {
            lines.Add("");
            lines.Add($"[{section}]");
            lines.Add($"{key} = {value}");
            File.WriteAllLines(config, lines);
            return;
        }
        var end = lines.FindIndex(header + 1, l => l.TrimStart().StartsWith('['));
        end = end < 0 ? lines.Count : end;
        var at = lines.FindIndex(header + 1, end - header - 1, l => l.TrimStart('#', ' ').StartsWith(key + " ", StringComparison.Ordinal) || l.TrimStart('#', ' ').StartsWith(key + "=", StringComparison.Ordinal));
        if (at >= 0)
        {
            lines[at] = $"{key} = {value}";
        }
        else
        {
            lines.Insert(header + 1, $"{key} = {value}");
        }
        File.WriteAllLines(config, lines);
    }
}
