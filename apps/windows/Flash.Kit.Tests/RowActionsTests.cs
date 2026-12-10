using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.App;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Secrets;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

/// <summary>Action lists shaped like the core's, with words of the tests' own: the app draws whatever the
/// core sends, so no test depends on the core's wording.</summary>
internal static class Entries
{
    public static readonly Shortcut Enter = new(RowActionText.EnterKey, false, false, false);
    public static readonly Shortcut CtrlEnter = new(RowActionText.EnterKey, true, false, false);
    public static readonly Shortcut CtrlShiftP = new('P', true, true, false);
    public static readonly Shortcut CtrlShiftC = new('C', true, true, false);
    public static readonly Shortcut CtrlBackspace = new(RowActionText.BackspaceKey, true, false, false);
    public static readonly Shortcut CtrlAltUp = new(RowActionText.UpKey, true, false, true);
    public static readonly Shortcut CtrlAltDown = new(RowActionText.DownKey, true, false, true);

    public static RowAction Activate(Pick pick, string title, string footer, Shortcut shortcut, bool namesFrontApp = false) =>
        new(RowActionKind.Activate, pick, shortcut, title, footer, namesFrontApp);

    public static RowAction Other(RowActionKind kind, string title, Shortcut? shortcut = null) =>
        new(kind, Pick.Primary, shortcut, title, "", false);

    public static readonly IReadOnlyList<RowAction> App =
    [
        Activate(Pick.Primary, "Open", "Open Application", Enter),
        Activate(Pick.Alternate, "Show in File Explorer", "Show in File Explorer", CtrlEnter),
        Other(RowActionKind.Pin, "Pin", CtrlShiftP),
        Other(RowActionKind.AddAlias, "Add Alias…"),
        Other(RowActionKind.SetHotkey, "Set Hotkey…"),
        Other(RowActionKind.CopyName, "Copy Name", CtrlShiftC),
    ];

    public static readonly IReadOnlyList<RowAction> Calculator =
    [
        Activate(Pick.Primary, "Copy Answer", "Copy Answer", Enter),
        Activate(Pick.Alternate, "Paste", "Paste", CtrlEnter),
    ];

    public static readonly IReadOnlyList<RowAction> Clip =
    [
        Activate(Pick.Primary, "Paste", "Paste", Enter, namesFrontApp: true),
        Activate(Pick.Alternate, "Copy", "Copy", CtrlEnter),
        Other(RowActionKind.DeleteClip, "Delete", CtrlBackspace),
    ];

    public static readonly IReadOnlyList<RowAction> Pinned =
    [
        Activate(Pick.Primary, "Open", "Open Application", Enter),
        Other(RowActionKind.Unpin, "Unpin", CtrlShiftP),
        Other(RowActionKind.MoveUp, "Move Up", CtrlAltUp),
        Other(RowActionKind.MoveDown, "Move Down", CtrlAltDown),
    ];

    // A command row: Enter's words only, no Ctrl+Enter.
    public static readonly IReadOnlyList<RowAction> Command =
    [
        Activate(Pick.Primary, "Run", "Run Command", Enter),
        Other(RowActionKind.Pin, "Pin", CtrlShiftP),
    ];
}

public sealed class RowActionsTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly List<PickedAction> _performed = [];
    private readonly Host _host = new();

    private sealed class Host : IRowActionHost
    {
        public List<string> Calls { get; } = [];

        public List<SettingsTarget> Targets { get; } = [];

        public string? Status { get; private set; } = "old";

        public void ClosePanel() => Calls.Add("close panel");

        public void CopyName(string title) => Calls.Add($"copy {title}");

        public void OpenSettingsAt(SettingsTarget target) => Targets.Add(target);

        public void DismissWhatsNew() => Calls.Add("dismiss");

        public void SetActionStatus(string? line) => Status = line;
    }

    private SearchSession Searched(IReadOnlyList<RowAction> actions, params (string, ushort)[] rows)
    {
        _core.RowActionsAnswer = (_, _, _) => actions;
        var s = new SearchSession(_core, _timers, _performed.Add);
        s.TextChanged("x");
        s.OnResults(new FakeBlock(1, 1, rows));
        return s;
    }

    [Fact]
    public void FooterReadsTheRowsListOncePerRow()
    {
        var s = Searched(Entries.App, ("Paint", RecordKinds.App), ("Paint 3D", RecordKinds.App));
        Assert.Equal(Entries.App, s.SelectedActions());
        _ = s.SelectedActions();
        _ = s.SelectedActions();
        Assert.Equal([(1UL, 1UL, 0U)], _core.RowActionsAsked);
        s.MoveDown();
        _ = s.SelectedActions();
        Assert.Equal((1UL, 1UL, 1U), _core.RowActionsAsked[^1]);
        // The panel and the shortcuts read the list again: a pin turns Pin into Unpin.
        _ = s.SelectedActions(fresh: true);
        Assert.Equal(3, _core.RowActionsAsked.Count);
        Assert.Equal(3, s.RowActionCalls);
    }

    [Fact]
    public void PrefetchedHomeShowsWithoutAskingTheCore()
    {
        _core.RowActionsAnswer = (_, _, _) => Entries.Command;
        var s = new SearchSession(_core, _timers, _performed.Add);
        s.LoadHome(keepSelection: false);
        Assert.Single(_core.RowActionsAsked);
        s.BeforeShow();
        Assert.Equal("Run Command", FooterWords.From(s.SelectedActions(), null).Enter);
        Assert.Single(_core.RowActionsAsked);
    }

    [Fact]
    public void RowTheCoreNoLongerResolvesNamesNothing()
    {
        var s = Searched([], ("Paint", RecordKinds.App));
        _core.RowActionsAnswer = (_, _, _) => throw new FlashException(FlashErrorKind.NotFound, "stale", "");
        Assert.Empty(s.SelectedActions(fresh: true));
        var none = FooterWords.From(s.SelectedActions(), null);
        Assert.Null(none.Enter);
        Assert.Null(none.Alternate);
        // A block that is not the latest query's has no row the core resolves, so it is not asked.
        s.TextChanged("xy");
        var asked = _core.RowActionsAsked.Count;
        Assert.Null(s.SelectedRef);
        Assert.Empty(s.SelectedActions());
        Assert.Equal(asked, _core.RowActionsAsked.Count);
    }

    [Fact]
    public void FooterWordsComeFromTheCoresList()
    {
        var app = FooterWords.From(Entries.App, "Notepad");
        Assert.Equal("Open Application", app.Enter);
        Assert.Equal("Show in File Explorer", app.Alternate);
        Assert.Equal(["Ctrl", RowActionText.EnterCap], app.AlternateKeycaps);
        Assert.Equal("Control Enter", app.AlternateSpoken);

        var command = FooterWords.From(Entries.Command, null);
        Assert.Equal("Run Command", command.Enter);
        Assert.Null(command.Alternate);
        Assert.Empty(command.AlternateKeycaps);

        Assert.Equal("Paste to Notepad", FooterWords.From(Entries.Clip, "Notepad").Enter);
        Assert.Equal("Paste", FooterWords.From(Entries.Clip, null).Enter);
        Assert.Equal("Paste", FooterWords.From(Entries.Clip, " ").Enter);
        // An entry without footer words is never what the footer names.
        Assert.Null(FooterWords.From([Entries.Other(RowActionKind.Pin, "Pin")], null).Enter);
    }

    [Fact]
    public void ShortcutTextFollowsTheCoresKeysAndRoles()
    {
        Assert.Equal(["Ctrl", "Shift", "P"], RowActionText.Keycaps(Entries.CtrlShiftP));
        Assert.Equal(["Ctrl", "Alt", "↑"], RowActionText.Keycaps(Entries.CtrlAltUp));
        Assert.Equal(["Ctrl", "Alt", "↓"], RowActionText.Keycaps(Entries.CtrlAltDown));
        Assert.Equal(["Ctrl", "Backspace"], RowActionText.Keycaps(Entries.CtrlBackspace));
        Assert.Equal([RowActionText.EnterCap], RowActionText.Keycaps(Entries.Enter));
        Assert.Empty(RowActionText.Keycaps(null));
        Assert.Equal("Control Alt Up", RowActionText.Spoken(Entries.CtrlAltUp));
        Assert.Equal("", RowActionText.Spoken(null));

        Assert.Equal(Entries.CtrlShiftP, RowActionText.FromKey('P', control: true, shift: true, alt: false));
        Assert.Equal(Entries.CtrlAltUp, RowActionText.FromKey(0x26, control: true, shift: false, alt: true));
        Assert.Equal(Entries.CtrlBackspace, RowActionText.FromKey(0x08, control: true, shift: false, alt: false));
        // M6a rich actions support F1..F12 and digits 0..9; Escape and Caps Lock are never shortcut keys.
        Assert.Equal(new Shortcut(RowActionText.F1Key, true, false, false), RowActionText.FromKey(0x70, control: true, shift: false, alt: false));
        Assert.Equal(new Shortcut('1', true, false, false), RowActionText.FromKey('1', control: true, shift: false, alt: false));
        Assert.Null(RowActionText.FromKey(0x1B, control: true, shift: false, alt: false));
        Assert.Null(RowActionText.FromKey(0x14, control: true, shift: false, alt: false));
    }

    [Fact]
    public void EntryShortcutRunsTheMatchingEntryOnly()
    {
        var s = Searched(Entries.App, ("Paint", RecordKinds.App));
        var runner = new RowActionRunner(_core, s, _host);
        Assert.True(runner.RunShortcut(Entries.CtrlShiftP));
        Assert.Contains($"pin key:0 {uint.MaxValue}", _core.Calls);
        Assert.Null(_host.Status);
        Assert.False(runner.RunShortcut(Entries.CtrlBackspace));
        Assert.True(runner.RunShortcut(Entries.CtrlShiftC));
        Assert.Equal("copy Paint", _host.Calls[^1]);
        // Nothing was an activation, so nothing counts as a use.
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void ActivationEntryRunsAsItsPickWould()
    {
        var s = Searched(Entries.Calculator, ("5", RecordKinds.Calculator));
        var runner = new RowActionRunner(_core, s, _host);
        runner.Run(Entries.Calculator[1]);
        Assert.Equal(["close panel"], _host.Calls);
        Assert.Equal([Pick.Alternate], _core.Picks);
        Assert.Single(_performed);
    }

    [Fact]
    public void PinPastTheCapShowsTheLine()
    {
        var s = Searched(Entries.App, ("Paint", RecordKinds.App));
        _core.FailPin = new FlashException(FlashErrorKind.InvalidArgument, "too many pins", "");
        new RowActionRunner(_core, s, _host).Run(Entries.App[2]);
        Assert.Equal(SettingErrors.PinCapText, _host.Status);
    }

    [Fact]
    public void DeleteClipUsesTheItemKeysIdAndNeverActivates()
    {
        _core.RowKeys = _ => "clipboard:0a1b";
        var s = Searched(Entries.Clip, ("hello", RecordKinds.Clip));
        var runner = new RowActionRunner(_core, s, _host);
        runner.Run(Entries.Clip[2]);
        Assert.Contains("delete clip 0a1b", _core.Calls);
        Assert.Empty(_core.Activated);
        Assert.Null(RowActionRunner.ClipId("apps:x"));
        Assert.Null(RowActionRunner.ClipId("clipboard:"));
    }

    [Fact]
    public void CalendarEntriesRunTheCoresEventActionOnTheRowsKey()
    {
        _core.RowKeys = _ => "calendar:7:abc";
        var s = Searched(Entries.App, ("Standup", RecordKinds.App));
        var runner = new RowActionRunner(_core, s, _host);
        foreach (var kind in new[]
        {
            RowActionKind.CalendarEditEvent, RowActionKind.CalendarEditAll, RowActionKind.CalendarDeleteEvent,
            RowActionKind.CalendarDeleteAll, RowActionKind.CalendarRespondAccept, RowActionKind.CalendarRespondTentative,
            RowActionKind.CalendarRespondDecline,
        })
        {
            runner.Run(Entries.Other(kind, "Calendar entry"));
        }
        Assert.Equal(["edit", "edit-all", "delete", "delete-all", "accept", "tentative", "decline"], _core.CalendarActions.Select(a => a.Op));
        Assert.All(_core.CalendarActions, a => Assert.Equal("calendar:7:abc", a.ItemKey));
        Assert.Empty(_core.Activated);
    }

    [Fact]
    public void EditEntriesOpenSettingsAtTheItem()
    {
        _core.RowKeys = _ => "apps:paint";
        var s = Searched(Entries.App, ("Paint", RecordKinds.App));
        var runner = new RowActionRunner(_core, s, _host);
        runner.Run(Entries.App[3]);
        runner.Run(Entries.App[4]);
        runner.Run(Entries.Other(RowActionKind.EditQuicklink, "Edit…"));
        Assert.Equal(
            [
                new SettingsTarget(SettingsTarget.CommandsPage, "apps:paint", SettingsFocus.Alias),
                new SettingsTarget(SettingsTarget.CommandsPage, "apps:paint", SettingsFocus.Hotkey),
                new SettingsTarget(SettingsTarget.QuicklinksPage, "apps:paint", SettingsFocus.Quicklink),
            ],
            _host.Targets);
        Assert.Equal(7L, new SettingsTarget(SettingsTarget.QuicklinksPage, "quicklinks:7", SettingsFocus.Quicklink).QuicklinkId);
        Assert.Null(new SettingsTarget(SettingsTarget.QuicklinksPage, "quicklinks:x", SettingsFocus.Quicklink).QuicklinkId);
    }

    [Fact]
    public void DismissEntryDropsTheReleaseNotesRow()
    {
        var s = Searched([Entries.Other(RowActionKind.DismissWhatsNew, "Dismiss")], ("What's new", RecordKinds.Command));
        new RowActionRunner(_core, s, _host).Run(Entries.Other(RowActionKind.DismissWhatsNew, "Dismiss"));
        Assert.Equal(["close panel", "dismiss"], _host.Calls);
    }

    // Three pinned rows shown (a, c, d); b is pinned but missing, so the home does not show it.
    private SearchSession PinnedHome()
    {
        _core.PinList.AddRange(["a", "b", "c", "d"]);
        string[] shown = ["a", "c", "d"];
        _core.RowKeys = row => shown[row];
        _core.RowActionsAnswer = (_, _, _) => Entries.Pinned;
        _core.HomeAnswer = q => (new FakeBlock(q, 1, ("A", RecordKinds.App), ("C", RecordKinds.App), ("D", RecordKinds.App)), new HomeSections(0, 3, 0));
        var s = new SearchSession(_core, _timers, _performed.Add);
        s.LoadHome(keepSelection: false);
        return s;
    }

    [Fact]
    public void PinMoveSkipsPinsTheHomeDoesNotShow()
    {
        var s = PinnedHome();
        var runner = new RowActionRunner(_core, s, _host);
        s.Select(1);
        Assert.True(runner.RunShortcut(Entries.CtrlAltUp));
        Assert.Equal("pin c 0", _core.Calls[^1]);
        Assert.True(runner.RunShortcut(Entries.CtrlAltDown));
        Assert.Equal("pin c 3", _core.Calls[^1]);
    }

    [Fact]
    public void PinMoveAtTheEdgeDoesNothing()
    {
        var s = PinnedHome();
        var runner = new RowActionRunner(_core, s, _host);
        var writes = _core.Calls.Count;
        Assert.True(runner.RunShortcut(Entries.CtrlAltUp));
        s.Select(2);
        Assert.True(runner.RunShortcut(Entries.CtrlAltDown));
        Assert.Equal(writes, _core.Calls.Count);
    }

    [Fact]
    public void CommandsPageListsTheCoresCommandsUnderItsTitles()
    {
        var core = new SettingsCore();
        core.CommandEntries.Add(new CommandEntry("commands:a.one", "First Command", "a.one", ""));
        core.CommandEntries.Add(new CommandEntry("commands:a.two", "Second Command", "a.two", ""));
        core.AliasList.Add(("ff", "apps:firefox"));
        var model = new CommandsPageModel(core, new SettingsServices { TitleOf = k => k == "apps:firefox" ? "Firefox" : null });
        model.Reload();
        Assert.Equal(["First Command", "Second Command", "Firefox"], model.Rows.Select(r => r.Title));
        Assert.Equal(["ff"], model.Rows[2].Aliases);

        // A row action for an item with no alias yet gives it a row, once.
        model.Focus(new SettingsTarget(SettingsTarget.CommandsPage, "apps:paint", SettingsFocus.Alias));
        Assert.Equal("apps:paint", model.Rows[^1].ItemKey);
        Assert.True(model.Rows[^1].Missing);
        Assert.Equal(SettingsFocus.Alias, model.TakeFocus()!.Focus);
        Assert.Null(model.TakeFocus());
    }

    [Fact]
    public void QuicklinksPageOpensTheEditorOfTheAskedLink()
    {
        var core = new SettingsCore();
        core.Links.Add(new Quicklink(7, "Docs", "https://example.com/{query}"));
        var model = new QuicklinksPageModel(core);
        model.Reload();
        model.Focus(new SettingsTarget(SettingsTarget.QuicklinksPage, "quicklinks:7", SettingsFocus.Quicklink));
        Assert.Equal(7, model.TakeEdit()!.Id);
        Assert.Null(model.TakeEdit());
        Assert.Null(model.TakeDraft());
    }

    // Save as Quicklink from a web page opens a new link's editor with the page's title and address.
    [Fact]
    public void QuicklinksPageOpensANewLinkFilledInWithTheDraft()
    {
        var model = new QuicklinksPageModel(new SettingsCore());
        model.Reload();
        model.Focus(new SettingsTarget(SettingsTarget.QuicklinksPage, "", SettingsFocus.Quicklink)
        {
            Draft = new QuicklinkDraft("Example Docs", "https://example.com/docs"),
        });
        Assert.Null(model.TakeEdit());
        Assert.Equal(new QuicklinkDraft("Example Docs", "https://example.com/docs"), model.TakeDraft());
        Assert.Null(model.TakeDraft());
    }

    // The symbols are the app's, keyed by the icon keys the core sends: every command the core lists has
    // its own, and no symbol is kept for a command the core no longer has.
    [Fact]
    public void CommandSymbolsMatchTheCoresCommandList()
    {
        using var scratch = new Scratch("command-symbols");
        var start = CoreStart.Open(scratch.Path, _ => { }, null, SecretVault.InMemory());
        using var real = start.Core!;
        var keys = real.CommandList().Select(c => c.IconKey).ToList();
        Assert.NotEmpty(keys);
        Assert.All(keys, k => Assert.True(RowGlyphs.ByIconKey.ContainsKey(k), $"missing RowGlyphs entry for {k}"));
    }
}
