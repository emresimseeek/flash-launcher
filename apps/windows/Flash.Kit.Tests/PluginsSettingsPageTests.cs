using System.Globalization;
using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Plugins;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

public sealed class PluginsSettingsPageTests
{
    private static InstalledPlugin Plugin(string id, string name, PluginState state = PluginState.Ready, string detail = "",
        string author = "", string description = "") =>
        new(state, false, id, name, "", description, $@"C:\plugins\{id}", "", detail, Author: author);

    private static PluginListModel ListOf(params InstalledPlugin[] plugins)
    {
        var list = new PluginListModel();
        list.SetPlugins(plugins);
        return list;
    }

    private static string[] Shown(PluginListModel list) => [.. list.Visible.Select(i => list.Rows[i].Id)];

    [Fact]
    public void RowsTakeTheirTitleStatusToneAndSwitchFromThePluginState()
    {
        var list = ListOf(
            Plugin("a/ready", "Ready One"),
            Plugin("a/off", "", PluginState.Off),
            Plugin("a/setup", "Needs Key", PluginState.NeedsSetup, detail: "Add an API key"),
            Plugin("a/dupe", "Dupe", PluginState.Duplicate),
            Plugin("", "", PluginState.Loading) with { Folder = @"C:\plugins\loading" });

        var rows = list.Rows;
        Assert.Equal(("Ready One", "Ready", PluginRowTone.Ready, true, true), (rows[0].Title, rows[0].Status, rows[0].Tone, rows[0].HasSwitch, rows[0].IsOn));
        Assert.Equal(("a/off", "Disabled", PluginRowTone.Muted, true, false), (rows[1].Title, rows[1].Status, rows[1].Tone, rows[1].HasSwitch, rows[1].IsOn));
        Assert.Equal(("Add an API key", PluginRowTone.Attention), (rows[2].Status, rows[2].Tone));
        Assert.False(rows[3].HasSwitch);
        Assert.Equal((@"C:\plugins\loading", false), (rows[4].Title, rows[4].HasSwitch));
    }

    [Fact]
    public void EveryStateThatNeedsTheUserReadsAsAttentionAndDrawsTheWarningMark()
    {
        foreach (var state in new[] { PluginState.Crashed, PluginState.Changed, PluginState.NeedsSetup, PluginState.Invalid, PluginState.Revoked, PluginState.StartFailed })
        {
            Assert.Equal(PluginRowTone.Attention, PluginListModel.ToneOf(state));
        }
        Assert.Equal(PluginRowTone.Muted, PluginListModel.ToneOf(PluginState.Off));
        Assert.Equal(new RowIcon(RowIcons.ByName["warning"], MetricTone.Danger), PluginListModel.IconOf(PluginRowTone.Attention));
        Assert.Equal(new RowIcon(RowIcons.ByName["success"], MetricTone.Success), PluginListModel.IconOf(PluginRowTone.Ready));
        Assert.Null(PluginListModel.IconOf(PluginRowTone.Muted));
    }

    [Fact]
    public void SearchRanksTitleStartThenWordStartThenTitleThenOtherFieldsKeepingCoreOrderInsideARank()
    {
        var list = ListOf(
            Plugin("x/by-author", "Weather", author: "Notes Inc"),
            Plugin("x/middle", "Quicknotes"),
            Plugin("x/word", "Team Notes"),
            Plugin("x/start2", "Notes Two"),
            Plugin("x/start1", "Notes"),
            Plugin("x/none", "Clock"));

        Assert.True(list.SetQuery("notes"));

        Assert.Equal(["x/start2", "x/start1", "x/word", "x/middle", "x/by-author"], Shown(list));
    }

    [Fact]
    public void SearchNeedsEveryWordAndIgnoresCaseAndSpacing()
    {
        var list = ListOf(Plugin("a/gh", "GitHub Issues", description: "open pull requests"), Plugin("a/gl", "GitLab Issues"));

        _ = list.SetQuery("  issues   PULL ");

        Assert.Equal(["a/gh"], Shown(list));
    }

    [Fact]
    public void SearchMatchesTheSameUnderATurkishCulture()
    {
        var before = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = new CultureInfo("tr-TR");
            var list = ListOf(Plugin("a/image", "Image Tools"), Plugin("a/info", "System Info"));

            _ = list.SetQuery("IMAGE");
            Assert.Equal(["a/image"], Shown(list));
            _ = list.SetQuery("info");
            Assert.Equal(["a/info"], Shown(list));
        }
        finally
        {
            CultureInfo.CurrentCulture = before;
        }
    }

    [Fact]
    public void AQueryThatShowsTheSameRowsReportsNoChangeAndAnEmptyQueryShowsAll()
    {
        var list = ListOf(Plugin("a/one", "One"), Plugin("a/two", "Two"));

        Assert.False(list.SetQuery("   "));
        Assert.True(list.SetQuery("one"));
        Assert.False(list.SetQuery("one "));
        Assert.False(list.SetQuery("On"));
        Assert.True(list.SetQuery(""));
        Assert.Equal(["a/one", "a/two"], Shown(list));
    }

    [Fact]
    public void ANewListKeepsTheSearchAndTheSelectionIsFoundAmongTheRowsShown()
    {
        var list = ListOf(Plugin("a/one", "One"), Plugin("a/two", "Two"));
        _ = list.SetQuery("tw");

        list.SetPlugins([Plugin("a/one", "One"), Plugin("a/three", "Twelve"), Plugin("a/two", "Two")]);

        Assert.Equal(["a/three", "a/two"], Shown(list));
        Assert.Equal(1, list.ShownIndexOf("a/two"));
        Assert.Equal(-1, list.ShownIndexOf("a/one"));
        Assert.Equal(-1, list.ShownIndexOf(null));
    }

    [Fact]
    public void TheEmptyStateSaysWhyTheListIsEmpty()
    {
        var empty = ListOf();
        Assert.Equal(PluginListModel.NoneText, empty.EmptyText(isDeveloperMode: false));
        Assert.Equal(PluginListModel.NoneDeveloperText, empty.EmptyText(isDeveloperMode: true));

        var list = ListOf(Plugin("a/one", "One"));
        Assert.Null(list.EmptyText(isDeveloperMode: false));
        _ = list.SetQuery("zzz");
        Assert.Equal("No plugins match \u201Czzz\u201D.", list.EmptyText(isDeveloperMode: false));
    }

    [Fact]
    public void ACombosOwnerOtherThanTheItemIsRedAndNamedTheLauncherTooAndTheItemsOwnComboIsFree()
    {
        var claims = new ShortcutClaims(
            [("ctrl+alt+KeyN", "commands:notes"), ("ctrl+alt+KeyP", "plugin:x")],
            new Combo(HotKeyModifiers.Alt, "Space"),
            key => key == "commands:notes" ? "Notes" : null);

        Assert.Equal("Already assigned to Notes",
            ShortcutCheck.Conflict(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyN"), "plugin:y", claims));
        Assert.Equal(ShortcutCheck.TakenText,
            ShortcutCheck.Conflict(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyP"), "plugin:y", claims));
        Assert.Equal(ShortcutCheck.LauncherText,
            ShortcutCheck.Conflict(new Combo(HotKeyModifiers.Alt, "Space"), "plugin:y", claims));
        Assert.Null(ShortcutCheck.Conflict(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyP"), "plugin:x", claims));
        Assert.Null(ShortcutCheck.Conflict(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyQ"), "plugin:y", claims));
    }

    [Fact]
    public void AComboWindowsAnswersItselfIsAmberAndAFailedTrialIsRed()
    {
        foreach (var combo in new[]
        {
            new Combo(HotKeyModifiers.Alt, "Space"),
            new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Tab"),
            new Combo(HotKeyModifiers.None, "F5"),
            new Combo(HotKeyModifiers.None, "F6"),
            new Combo(HotKeyModifiers.None, "F10"),
            new Combo(HotKeyModifiers.Shift, "F10"),
        })
        {
            Assert.Equal(ShortcutCheck.SystemText, ShortcutCheck.SystemOverlap(combo));
        }
        Assert.Null(ShortcutCheck.SystemOverlap(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyN")));
        Assert.Null(ShortcutCheck.SystemOverlap(new Combo(HotKeyModifiers.None, "F7")));
        Assert.Null(ShortcutCheck.SystemOverlap(new Combo(HotKeyModifiers.Control, "F10")));
        Assert.Null(ShortcutCheck.Trial(0));
        Assert.Equal(ShortcutCheck.AnotherAppText, ShortcutCheck.Trial(HotKeyCenter.ErrorHotkeyAlreadyRegistered));
        Assert.Equal("could not be registered (error 5)", ShortcutCheck.Trial(5));
    }

    private static (SettingsCore Core, PluginsPageModel Model) PageWithEntries()
    {
        var core = new SettingsCore();
        core.Installed.Add(Plugin("acme/notes", "Notes"));
        core.DeclaredEntries["acme/notes"] = [new PluginEntry("plugin:acme/notes:new", "New Note", "nn", ""), new PluginEntry("plugin:acme/notes:find", "", "", "")];
        core.AliasList.Add(("nn", "plugin:acme/notes:new"));
        core.HotkeyList.Add(("ctrl+alt+KeyF", "plugin:acme/notes:find"));
        core.HotkeyList.Add(("ctrl+alt+KeyC", "commands:clock"));
        var services = new SettingsServices
        {
            RecorderRefusal = c => ComboRules.RecorderRefusal(c, Flash.Kit.Actions.LauncherKeys.Reserved, null),
            TitleOf = key => key == "commands:clock" ? "Clock" : null,
        };
        var model = new PluginsPageModel(core, services: services);
        model.Reload();
        return (core, model);
    }

    [Fact]
    public void TheSelectedPluginsEntriesCarryTheirAliasesAndHotkeys()
    {
        var (_, model) = PageWithEntries();

        Assert.Equal("acme/notes", model.SelectedPluginId);
        Assert.Collection(model.Entries,
            e => Assert.Equal(("New Note", "nn", null), (e.Title, string.Join(',', e.Aliases), e.Hotkey)),
            e => Assert.Equal(("plugin:acme/notes:find", new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyF")), (e.Title, e.Hotkey)));
    }

    [Fact]
    public void AnEntryComboAnotherCommandHoldsIsRedAndNeverWritten()
    {
        var (core, model) = PageWithEntries();
        const string key = "plugin:acme/notes:new";

        var line = model.SetEntryHotkey(key, new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyC"));

        Assert.Equal("Already assigned to Clock", line);
        Assert.Equal(line, model.ErrorOf(PageModel.HotkeyControl(key)));
        Assert.DoesNotContain(core.Writes, w => w.StartsWith("hotkey ", StringComparison.Ordinal));
    }

    [Fact]
    public void AnEntryComboWindowsAlsoUsesIsWrittenWithAnAmberLineThatAClearTakesAway()
    {
        var (core, model) = PageWithEntries();
        const string key = "plugin:acme/notes:new";
        var control = PageModel.HotkeyControl(key);

        Assert.Null(model.SetEntryHotkey(key, new Combo(HotKeyModifiers.Alt, "Escape")));

        Assert.Contains("hotkey alt+Escape plugin:acme/notes:new", core.Writes);
        Assert.Equal(ShortcutCheck.SystemText, model.WarningOf(control));
        Assert.Equal(new Combo(HotKeyModifiers.Alt, "Escape"), model.Entries[0].Hotkey);

        Assert.True(model.ClearEntryHotkey(key));

        Assert.Contains("unhotkey plugin:acme/notes:new", core.Writes);
        Assert.Null(model.WarningOf(control));
        Assert.Null(model.Entries[0].Hotkey);
    }

    [Fact]
    public void ARecordingRefusedByTheRulesIsRedAndANewRecordingClearsTheOldAmberLine()
    {
        var (_, model) = PageWithEntries();
        const string key = "plugin:acme/notes:new";
        var control = PageModel.HotkeyControl(key);
        _ = model.SetEntryHotkey(key, new Combo(HotKeyModifiers.Alt, "Escape"));
        Assert.NotNull(model.WarningOf(control));

        var line = model.SetEntryHotkey(key, new Combo(HotKeyModifiers.Control, "KeyC"));

        Assert.Equal(ComboRules.ReservedText, line);
        Assert.Null(model.WarningOf(control));
    }

    [Fact]
    public void TheCoresOwnRefusalOfATakenComboReadsAsTheMacLine()
    {
        var (core, model) = PageWithEntries();
        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, SettingErrors.ComboTakenMessage, "");

        var line = model.SetEntryHotkey("plugin:acme/notes:new", new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyZ"));

        Assert.Equal(ShortcutCheck.TakenText, line);
    }

    [Fact]
    public void EntryAliasesAreAddedTrimmedAndRemoved()
    {
        var (core, model) = PageWithEntries();
        const string key = "plugin:acme/notes:find";

        Assert.False(model.AddAlias(key, "   "));
        Assert.True(model.AddAlias(key, " ff "));
        Assert.Equal(["ff"], model.Entries[1].Aliases);
        Assert.True(model.RemoveAlias(key, "ff"));

        Assert.Equal(["alias ff plugin:acme/notes:find", "unalias ff"], core.Writes);
    }

    [Fact]
    public void TheListFollowsTheCoreAndDeveloperModeFollowsTheSetting()
    {
        var (core, model) = PageWithEntries();
        Assert.False(model.IsDeveloperMode);
        _ = Assert.Single(model.List.Rows);

        core.Values["core.developer_mode"] = "true";
        core.Installed.Add(Plugin("acme/clock", "Clock"));
        model.Reload();

        Assert.True(model.IsDeveloperMode);
        Assert.Equal(["acme/notes", "acme/clock"], Shown(model.List));
    }

    [Fact]
    public void TheInputSwitchGoesToTheCore()
    {
        var (core, model) = PageWithEntries();

        Assert.True(model.SetInputAllowed("acme/notes", allowed: true));

        Assert.Contains("input acme/notes 1", core.Writes);
    }

    [Fact]
    public void ACommandComboWindowsAlsoUsesIsSetWithTheAmberLine()
    {
        var core = new SettingsCore();
        var model = new CommandsPageModel(core, new SettingsServices());
        model.Reload();

        Assert.Null(model.SetHotkey("commands:clock", new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Tab")));

        Assert.Equal(ShortcutCheck.SystemText, model.WarningOf(PageModel.HotkeyControl("commands:clock")));
        model.RemoveHotkey("commands:clock");
        Assert.Null(model.WarningOf(PageModel.HotkeyControl("commands:clock")));
    }

    private const string NotesUrl = "https://example.com/acme/notes.git";

    private static (SettingsCore Core, PluginsPageModel Model) GitPage()
    {
        var core = new SettingsCore();
        core.Installed.Add(Plugin("acme/notes", "Notes") with { IsGit = true, Source = NotesUrl });
        var model = new PluginsPageModel(core);
        model.Reload();
        return (core, model);
    }

    [Fact]
    public void SearchRanksALaterWordStartAsAWordStart()
    {
        var list = ListOf(Plugin("a/proto", "Prototype"), Plugin("a/photo", "Photo Tools"), Plugin("a/tox", "Toxic"));

        _ = list.SetQuery("to");

        Assert.Equal(["a/tox", "a/photo", "a/proto"], Shown(list));
    }

    [Fact]
    public async Task AFetchFromTheSheetTellsTheSheetWhetherItIsCurrentFailedOrBroughtAReview()
    {
        var (core, model) = GitPage();
        model.OpenGitFetch();

        Assert.True(await model.FetchFromSheet($" {NotesUrl} "));
        Assert.Equal(PluginsPageModel.UpToDateText, model.GitNote);
        Assert.Null(model.StatusLine);
        Assert.False(model.IsFetching);
        Assert.Contains($"git fetch {NotesUrl}", core.Writes);

        core.Fail = new FlashException(FlashErrorKind.Io, "offline", "");
        Assert.False(await model.FetchFromSheet(NotesUrl));
        Assert.Equal(SettingErrors.IoText, model.GitError);
        Assert.Null(model.GitNote);
        Assert.Null(model.ErrorLine);

        core.FetchedFolder = @"C:\staging\notes";
        Assert.True(await model.FetchFromSheet(NotesUrl));
        Assert.True(model.IsReviewOpen);
        Assert.Equal([@"C:\staging\notes"], core.Reviewed);
    }

    [Fact]
    public async Task AnUpdateTellsThePageAndAFetchAskedForMeanwhileIsRefusedOutLoud()
    {
        var (core, model) = GitPage();
        core.GitGate = new TaskCompletionSource();

        var update = model.UpdatePlugin("acme/notes");
        await core.GitStarted.Task;
        Assert.True(model.IsFetching);
        Assert.Equal("acme/notes", model.FetchingPluginId);

        model.OpenGitFetch();
        Assert.False(await model.FetchFromSheet("https://example.com/other.git"));
        Assert.Equal(PluginsPageModel.BusyText, model.GitError);
        Assert.False(await model.UpdatePlugin("acme/notes"));
        Assert.Equal(PluginsPageModel.BusyText, model.ErrorLine);

        core.GitGate.SetResult();
        Assert.True(await update);
        Assert.Equal(PluginsPageModel.UpToDateText, model.StatusLine);
        Assert.Null(model.ErrorLine);
        Assert.False(model.IsFetching);
        Assert.Null(model.FetchingPluginId);
    }

    [Fact]
    public async Task WhatArrivesAfterThePluginWasRemovedIsDroppedSoItCannotBeReinstalled()
    {
        var (core, model) = GitPage();
        core.FetchedFolder = @"C:\staging\notes";
        core.GitGate = new TaskCompletionSource();

        var update = model.UpdatePlugin("acme/notes");
        await core.GitStarted.Task;
        Assert.True(model.RemovePlugin("acme/notes"));
        core.GitGate.SetResult();

        Assert.False(await update);
        Assert.Empty(core.Reviewed);
        Assert.False(model.IsReviewOpen);
        Assert.False(model.IsFetching);
    }

    [Fact]
    public async Task WhatArrivesAfterTheSheetClosedIsDropped()
    {
        var (core, model) = GitPage();
        core.FetchedFolder = @"C:\staging\other";
        core.GitGate = new TaskCompletionSource();
        model.OpenGitFetch();

        var fetch = model.FetchFromSheet("https://example.com/other.git");
        await core.GitStarted.Task;
        model.CloseGitFetch();
        core.GitGate.SetResult();

        Assert.False(await fetch);
        Assert.Empty(core.Reviewed);
        Assert.Null(model.GitNote);
    }

    [Fact]
    public async Task WhatArrivesAfterThePageWasDroppedIsDropped()
    {
        var (core, model) = GitPage();
        core.FetchedFolder = @"C:\staging\notes";
        core.GitGate = new TaskCompletionSource();

        var update = model.UpdatePlugin("acme/notes");
        await core.GitStarted.Task;
        model.Dispose();
        core.GitGate.SetResult();

        Assert.False(await update);
        Assert.Empty(core.Reviewed);
    }

    [Fact]
    public async Task AFaultThatIsNoFlashErrorStillEndsTheFetchAndRedraws()
    {
        var (core, model) = GitPage();
        core.GitFault = new ObjectDisposedException("core");
        var changes = 0;
        model.Changed += () => changes++;

        _ = await Assert.ThrowsAsync<ObjectDisposedException>(() => model.UpdatePlugin("acme/notes"));

        Assert.False(model.IsFetching);
        Assert.Null(model.FetchingPluginId);
        // Once as it started and once as it ended, so the page gives the Update button back.
        Assert.Equal(2, changes);
    }

    [Fact]
    public void TheLauncherComboWindowsAlsoUsesGetsTheAmberLineButGoingBackToTheDefaultDoesNot()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices());
        general.Reload();

        Assert.Null(general.SetLauncherCombo(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Tab")));
        Assert.Equal(ShortcutCheck.SystemText, general.WarningOf(GeneralPageModel.ShortcutControl));

        Assert.Null(general.ClearLauncherCombo());
        Assert.Null(general.WarningOf(GeneralPageModel.ShortcutControl));

        Assert.Null(general.SetLauncherCombo(new Combo(HotKeyModifiers.Alt, "Space")));
        Assert.Equal(ShortcutCheck.SystemText, general.WarningOf(GeneralPageModel.ShortcutControl));
        Assert.Null(general.SetLauncherCombo(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyN")));
        Assert.Null(general.WarningOf(GeneralPageModel.ShortcutControl));
    }

    [Fact]
    public void ACommandAliasIsTrimmedAndABlankOneNeverReachesTheCore()
    {
        var core = new SettingsCore();
        var model = new CommandsPageModel(core, new SettingsServices());
        model.Reload();

        Assert.False(model.AddAlias("commands:clock", "  "));
        Assert.True(model.AddAlias("commands:clock", " cl "));

        Assert.Equal([("cl", "commands:clock")], core.AliasList);
    }

    [Fact]
    public void TheSheetGateTellsWhenASheetCloses()
    {
        var gate = new SheetGate();
        var closed = 0;
        gate.Closed += () => closed++;

        Assert.True(gate.TryOpen());
        Assert.False(gate.TryOpen());
        gate.Close();

        Assert.Equal(1, closed);
        Assert.True(gate.TryOpen());
    }
}
