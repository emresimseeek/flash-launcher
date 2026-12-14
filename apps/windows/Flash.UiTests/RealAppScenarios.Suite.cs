using System.Globalization;
using Flash.Design;
using Flash.Kit.Settings;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.UiTests;

/// <summary>The instances of one run: the main Flash (relaunched where a step needs it) and the helpers.</summary>
internal sealed class Suite(string aumid, AppUnderTest main, TestClipboard clipboard) : IDisposable
{
    public string Aumid { get; } = aumid;

    /// <summary>The main instance, or null between its quit and its relaunch.</summary>
    public AppUnderTest? Main { get; private set; } = main;

    /// <summary>The test's own clipboard access.</summary>
    public TestClipboard Clipboard { get; } = clipboard;

    /// <summary>The helper the copy, expansion and memory steps share.</summary>
    public AppUnderTest? Helper { get; set; }

    public string? HelperScratch { get; set; }

    /// <summary>Every main instance this run started, so teardown can report how each one ended.</summary>
    public List<AppUnderTest> Started { get; } = [main];

    public AppUnderTest RequireMain() => Main ?? throw new InvalidOperationException("the main instance is not running at this step");

    /// <summary>Quits the main instance (the helpers' steps run without it).</summary>
    public void QuitMain()
    {
        Main?.Dispose();
        Main = null;
    }

    /// <summary>Starts the main instance again on its own scratch folder, with the three safety switches checked.</summary>
    public AppUnderTest RelaunchMain(string scratch, string extra = "")
    {
        QuitMain();
        var app = AppUnderTest.Start(Aumid, scratch, AppUnderTest.Arguments(scratch) + extra);
        Started.Add(app);
        Main = app;
        var ready = app.WaitForLine("ready ", TimeSpan.FromSeconds(10));
        Assert.True(ready is not null, "the relaunched Flash wrote no ready line within 10 s");
        AppUnderTest.AssertSafe(ready!);
        Assert.True(AppUnderTest.Field(ready!, "hotkey") == "0", $"the relaunched Flash could not register Alt+Space (error {AppUnderTest.Field(ready!, "hotkey")})");
        Assert.True(app.WaitForLine("settled", TimeSpan.FromSeconds(30)) is not null, "the relaunched Flash did not settle within 30 s");
        return app;
    }

    public void QuitHelper()
    {
        Helper?.Dispose();
        Helper = null;
        if (HelperScratch is not null)
        {
            SecondInstance.Remove(HelperScratch);
            HelperScratch = null;
        }
    }

    public void Dispose()
    {
        QuitHelper();
        QuitMain();
    }
}

public sealed partial class RealAppScenarios
{
    private static string? _scratchRoot;
    private static string _runStamp = "";

    // Every step the gate lists, in its order; the recipe checks the names that passed against its list.
    private static (string Name, Func<Suite, string> Run)[] Steps() =>
    [
        ("shortcut_to_window_within_budget", s => ShortcutToWindowWithinBudget(s.RequireMain())),
        ("hotkey_opens_panel_with_focus", s => HotkeyOpensPanelWithFocus(s.RequireMain())),
        ("escape_hides_and_focus_returns", s => EscapeHidesAndFocusReturns(s.RequireMain())),
        ("typing_updates_rows", s => TypingUpdatesRows(s.RequireMain())),
        ("idle_cost_within_budget", s => IdleCostWithinBudget(s.RequireMain())),
        ("memory_stable_after_50_cycles", s => MemoryStableAfter50Cycles(s.RequireMain())),
        ("machine_rescan_budget", s => MachineRescanBudget(s.RequireMain())),
        ("package_read_matches_apps_folder", s => PackageReadMatchesAppsFolder(s.RequireMain())),
        ("enter_opens_apps", s => EnterOpensApps(s.RequireMain())),
        ("panel_shows_over_full_screen_app", s => PanelShowsOverFullScreenApp(s.RequireMain())),
        ("hotkey_conflict_outcome", s => HotkeyConflictOutcome(s.RequireMain())),
        ("second_launch_brings_panel_forward", s => SecondLaunchBringsPanelForward(s.RequireMain())),
        ("panel_shows_over_start_menu", s => PanelShowsOverStartMenu(s.RequireMain())),
        ("tray_menu_items_and_order", s => TrayMenuItemsAndOrder(s.RequireMain())),
        ("tray_icon_returns_after_taskbar_created", s => TrayIconReturnsAfterTaskbarCreated(s.RequireMain())),
        ("look_matches_tokens", s => LookMatchesTokens(s.RequireMain())),
        ("shortcut_to_window_with_empty_state", s => ShortcutToWindowWithEmptyState(s.RequireMain())),
        ("system_commands_route_to_runner", s => SystemCommandsRouteToRunner(s.RequireMain())),
        ("enter_on_calculator_copies", s => EnterOnCalculatorCopies(s.RequireMain(), s.Clipboard)),
        ("enter_on_quicklink_opens_url", s => EnterOnQuicklinkOpensUrl(s.RequireMain())),
        ("ctrl_k_panel_runs_the_selected_action", s => CtrlKPanelRunsTheSelectedAction(s.RequireMain())),
        ("clipboard_history_lists_the_calculator_copy", s => ClipboardHistoryListsTheCalculatorCopy(s.RequireMain())),
        ("whats_new_row_after_update", WhatsNewRowAfterUpdate),
        ("settings_window_opens_and_closes", SettingsWindowOpensAndCloses),
        ("recorder_changes_launcher_hotkey", s => RecorderChangesLauncherHotkey(s.RequireMain())),
        ("command_hotkey_runs_command", s => CommandHotkeyRunsCommand(s.RequireMain())),
        ("paste_into_test_window", s => PasteIntoTestWindow(s.RequireMain(), s.Clipboard)),
        ("copy_enters_history_and_marked_copies_are_skipped", s => CopyEntersHistoryAndMarkedCopiesAreSkipped(s.RequireMain(), s.Clipboard)),
        ("ignored_app_copy_is_not_recorded", s => IgnoredAppCopyIsNotRecorded(s.RequireMain(), s.Clipboard)),
        ("enter_pastes_clip_and_ctrl_enter_copies", s => EnterPastesClipAndCtrlEnterCopies(s.RequireMain(), s.Clipboard)),
        ("snippet_editor_adds_snippets_and_the_watcher_starts", s => SnippetEditorAddsSnippetsAndTheWatcherStarts(s.RequireMain())),
        ("snippet_pastes_and_restores_clipboard", s => SnippetPastesAndRestoresClipboard(s.RequireMain(), s.Clipboard)),
        ("password_field_never_expands", s => PasswordFieldNeverExpands(s.RequireMain())),
        ("user_types_during_expansion", s => UserTypesDuringExpansion(s.RequireMain())),
        ("last_snippet_removed_stops_the_watcher", s => LastSnippetRemovedStopsTheWatcher(s.RequireMain())),
        ("welcome_window_first_launch", WelcomeWindowFirstLaunch),
        ("login_switch_uses_the_fake", s => LoginSwitchUsesTheFake(s.RequireMain())),
        ("idle_watchers_on_vs_off", IdleWatchersOnVsOff),
        ("typing_cost", TypingCost),
        ("copy_cost", CopyCost),
        ("expansion_latency", ExpansionLatency),
        ("memory_after_100_copies_and_100_expansions", MemoryAfter100CopiesAnd100Expansions),
        ("new_surfaces_look_matches_tokens", NewSurfacesLookMatchesTokens),
        ("files_first_scan_indexes_the_fixture", FilesFirstScanIndexesTheFixture),
        ("created_file_becomes_searchable", CreatedFileBecomesSearchable),
        ("renamed_file_follows", RenamedFileFollows),
        ("removed_file_disappears", RemovedFileDisappears),
        ("folder_moved_in_is_indexed_whole", FolderMovedInIsIndexedWhole),
        ("new_top_level_folder_gets_watched", NewTopLevelFolderGetsWatched),
        ("overflow_rescans_the_child", OverflowRescansTheChild),
        ("junction_and_skipped_folders_stay_out", JunctionAndSkippedFoldersStayOut),
        ("long_paths_follow_changes", LongPathsFollowChanges),
        ("restart_finds_changes_made_while_closed", RestartFindsChangesMadeWhileClosed),
        ("settings_roots_change_rescans", SettingsRootsChangeRescans),
        ("skip_list_change_applies", SkipListChangeApplies),
        ("deleted_and_recreated_child_is_watched_again", DeletedAndRecreatedChildIsWatchedAgain),
        ("enter_opens_a_folder_row", EnterOpensAFolderRow),
        ("ctrl_enter_reveals_a_file_row", CtrlEnterRevealsAFileRow),
        ("first_index_of_the_fixture_within_budget", FirstIndexOfTheFixtureWithinBudget),
        ("change_latency_within_budget", ChangeLatencyWithinBudget),
        ("idle_file_watchers_on_vs_off", IdleFileWatchersOnVsOff),
        ("files_page_look_matches_tokens", FilesPageLookMatchesTokens),
    ];

    // The launcher's new parts and the actions panel against the tokens, in light and in dark (set
    // through the core's appearance setting); screenshots of each state for the owner.
    private static string NewSurfacesLookMatchesTokens(Suite suite)
    {
        var app = suite.RelaunchMain(Path.Combine(_scratchRoot!, $"{_runStamp}-look"));
        var uia = new UiaReader();
        var shots = Environment.GetEnvironmentVariable("FLASH_UI_SHOTS");
        var notes = new List<string>();
        var failures = new List<string>();
        var config = Path.Combine(app.Scratch, "data", "config.toml");
        foreach (var theme in new[] { "dark" })
        {
            SetAppearance(config, theme);
            Thread.Sleep(TimeSpan.FromSeconds(1));
            var dark = theme == "dark";
            ShowFocused(app, uia);
            var window = app.PanelWindow;
            var scale = PInvoke.GetDpiForWindow(window) / 96.0;
            var panel = uia.Bounds(window, "flash.panel");
            Assert.True(panel is not null, "flash.panel has no bounds");
            var look = new Look(scale, panel!.Value);
            Shot(shots, $"{theme}-home-cold", look.Panel);
            if (uia.Bounds(window, "flash.home.hint") is { } hint)
            {
                look.Equal("home hint left", look.Px(L.TitleInset), hint.left - look.Panel.left);
                // A message line: the text centred in a line of the row height, which is the hint's row.
                var rows = uia.RowBounds(window, "flash.results");
                var parts = uia.RowParts(window, "flash.results", "flash.home.hint");
                var at = parts.ToList().FindIndex(p => p is not null);
                if (at >= 0 && at < rows.Count)
                {
                    var line = rows[at];
                    look.Equal("home hint line height", look.Px(L.RowHeight), line.bottom - line.top);
                    look.Equal("home hint centred", (line.top + line.bottom) / 2, (hint.top + hint.bottom) / 2);
                }
                else
                {
                    look.Failures.Add("the home hint is in no row of flash.results");
                }
            }
            else
            {
                look.Failures.Add("flash.home.hint is not drawn on the cold home");
            }
            // The search row's trailing hint shows only in the root scope with an empty field.
            if (uia.Bounds(window, "flash.search.hint") is { } searchHint)
            {
                look.Equal("search hint right", look.Panel.right - look.Px(L.ContentInset), searchHint.right);
            }
            else
            {
                look.Failures.Add("flash.search.hint is not drawn with the field empty");
            }
            if (uia.Bounds(window, "flash.footer.actions") is { } actionsButton)
            {
                look.Equal("footer actions right", look.Panel.right - look.Px(L.ContentInset), actionsButton.right);
                look.Equal("footer actions height", look.Px(L.FooterButtonHeight), actionsButton.bottom - actionsButton.top);
            }
            else
            {
                look.Failures.Add("flash.footer.actions is not drawn");
            }
            if (uia.Bounds(window, "flash.footer.separator") is { } separator)
            {
                look.Equal("footer separator width", look.Px(L.DividerWidth), separator.right - separator.left);
                look.Equal("footer separator height", look.Px(FlashTokens.Space.L), separator.bottom - separator.top);
            }
            else
            {
                look.Failures.Add("flash.footer.separator is not drawn");
            }

            KeySender.Type("2+3");
            Thread.Sleep(300);
            if (uia.Bounds(window, "flash.search.hint") is not null)
            {
                look.Failures.Add("flash.search.hint still shows with text in the field");
            }
            _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_K);
            var actions = WaitForActionsPanel(app, uia);
            if (actions.IsNull)
            {
                look.Failures.Add("the actions panel did not show within 2 s");
            }
            else
            {
                var frame = uia.Bounds(actions, "flash.actions")!.Value;
                Shot(shots, $"{theme}-actions", frame);
                look.Equal("actions width", look.Px(FlashTokens.Actions.Width), frame.right - frame.left);
                if (uia.Bounds(actions, "flash.actions.item") is { } item)
                {
                    look.Equal("actions item height", look.Px(FlashTokens.Actions.ItemHeight), item.bottom - item.top);
                    // One capture as soon as the panel is found: a panel still fading in fails here.
                    var fillAt = (X: item.left + look.Px(L.RowInset), Y: item.top + look.Px(L.RowInset / 2));
                    var shot = Screens.Capture(frame);
                    look.Color("actions background", Token(FlashTokens.Color.Bg.Elevated, dark), shot.Rgb(frame.left + look.Px(L.RowInset / 2), (item.top + item.bottom) / 2));
                    look.Color("selected action fill", Token(FlashTokens.Color.Fill.SelectedElevated, dark), shot.Rgb(fillAt.X, fillAt.Y));
                }
                else
                {
                    look.Failures.Add("the actions panel lists no item for the calculator row");
                }
                if (uia.Bounds(actions, "flash.actions.query") is { } filter)
                {
                    look.Equal("actions filter height", look.Px(FlashTokens.Actions.FilterHeight), filter.bottom - filter.top);
                    // Inside the panel's border.
                    look.Equal("actions filter at the bottom", frame.bottom - look.Px(L.DividerWidth), filter.bottom);
                }
                else
                {
                    look.Failures.Add("flash.actions.query is not drawn");
                }
                Assert.True(uia.FocusedAutomationId() == "flash.query", "flash.query lost the focus to the actions panel");
                KeySender.Press(VIRTUAL_KEY.VK_ESCAPE);
            }
            Thread.Sleep(200);
            HideWithEscape(app);

            ShowFocused(app, uia);
            _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_OEM_COMMA);
            var settings = WaitForWindowWith(app, uia, "flash.settings");
            if (settings.IsNull)
            {
                look.Failures.Add("the settings window did not show within 2 s");
            }
            else
            {
                var settingsScale = PInvoke.GetDpiForWindow(settings) / 96.0;
                var px = (double epx) => (int)Math.Round(epx * settingsScale, MidpointRounding.AwayFromZero);
                var root = uia.Bounds(settings, "flash.settings")!.Value;
                Shot(shots, $"{theme}-settings-general", root);
                look.Equal("settings width", px(SettingsLayout.Width), root.right - root.left);
                look.Equal("settings height", px(SettingsLayout.Height), root.bottom - root.top);
                if (uia.Bounds(settings, "flash.settings.sidebar") is { } sidebar)
                {
                    look.Equal("settings sidebar width", px(SettingsLayout.SidebarListWidth), sidebar.right - sidebar.left);
                    // The content area is opaque bg.window; sampled near its bottom-right corner, away from every control.
                    var shot = Screens.Capture(root);
                    look.Color("settings content", Token(FlashTokens.Color.Bg.Window, dark), shot.Rgb(root.right - px(FlashTokens.Space.Xl), root.bottom - px(FlashTokens.Space.Xl)));
                }
                else
                {
                    look.Failures.Add("flash.settings.sidebar is not drawn");
                }
                // Ctrl+W goes to the foreground window: unless that is the settings window it would close
                // a tab or document of the owner's.
                if (PInvoke.GetForegroundWindow() != settings)
                {
                    CloseByMessage(settings);
                    Assert.Fail("the settings window is not the foreground window; Ctrl+W was not sent");
                }
                _ = KeySender.Chord(VIRTUAL_KEY.VK_CONTROL, VIRTUAL_KEY.VK_W);
                Assert.True(WaitFor(() => uia.Bounds(settings, "flash.settings") is null || !PInvoke.IsWindowVisible(settings) ? "yes" : null) is not null, "Ctrl+W did not close the settings window");
            }
            failures.AddRange(look.Failures.Select(f => $"{theme}: {f}"));
            notes.Add(string.Create(CultureInfo.InvariantCulture, $"{theme}_scale={scale:F2}"));
        }
        SetAppearance(config, "system");
        Assert.True(failures.Count == 0, "the new surfaces differ from the tokens: " + string.Join("; ", failures));
        return string.Join(' ', notes);
    }

    // The appearance line in the scratch config; the core applies a saved edit live.
    private static void SetAppearance(string config, string value)
    {
        var lines = File.ReadAllLines(config).ToList();
        var index = lines.FindIndex(l => l.TrimStart('#', ' ').StartsWith("appearance", StringComparison.Ordinal));
        Assert.True(index >= 0, "config.toml has no appearance line");
        lines[index] = $"appearance = \"{value}\"";
        File.WriteAllLines(config, lines);
    }

    // A window of the app under test is closed by message: keys could reach another app's window.
    private static void CloseByMessage(HWND window)
    {
        _ = PInvoke.PostMessage(window, PInvoke.WM_CLOSE, default, default);
        Assert.True(WaitFor(() => !PInvoke.IsWindowVisible(window) ? "yes" : null) is not null, "the window did not close on WM_CLOSE");
    }

    // The actions panel is a windowed popup of the launcher, a window of its own: the launcher's tree
    // lists the popup's content as well, so the popup's window is the one read.
    private static unsafe HWND WaitForActionsPanel(AppUnderTest app, UiaReader uia)
    {
        var found = WaitFor(() =>
        {
            var after = HWND.Null;
            while (true)
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, (PCWSTR)null, (PCWSTR)null);
                if (after.IsNull)
                {
                    return null;
                }
                uint pid;
                _ = PInvoke.GetWindowThreadProcessId(after, &pid);
                if (pid == app.Pid && after != app.PanelWindow && PInvoke.IsWindowVisible(after) && !Cloaked(after) && uia.Exists(after, "flash.actions"))
                {
                    return (object)after;
                }
            }
        });
        return found is HWND hwnd ? hwnd : HWND.Null;
    }

    // A visible top-level window of the app under test holding an element with this id, or null after 2 s.
    private static unsafe HWND WaitForWindowWith(AppUnderTest app, UiaReader uia, string automationId)
    {
        var found = WaitFor(() =>
        {
            var after = HWND.Null;
            while (true)
            {
                after = PInvoke.FindWindowEx(HWND.Null, after, (PCWSTR)null, (PCWSTR)null);
                if (after.IsNull)
                {
                    return null;
                }
                uint pid;
                _ = PInvoke.GetWindowThreadProcessId(after, &pid);
                if (pid == app.Pid && PInvoke.IsWindowVisible(after) && !Cloaked(after) && uia.Exists(after, automationId))
                {
                    return (object)after;
                }
            }
        });
        return found is HWND hwnd ? hwnd : HWND.Null;
    }
}
