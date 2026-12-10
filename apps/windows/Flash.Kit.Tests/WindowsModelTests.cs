using System.Globalization;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Settings;
using Flash.Kit.Shell;
using Flash.Kit.Support;
using Flash.Kit.Welcome;
using T = Flash.Design.FlashTokens;

namespace Flash.Kit.Tests;

/// <summary>The login switch, What's New, the welcome window and the actions panel.</summary>
public sealed class WindowsModelTests
{
    [Theory]
    [InlineData(LoginState.Enabled, true, true, null)]
    [InlineData(LoginState.Disabled, false, true, null)]
    [InlineData(LoginState.DisabledByUser, false, false, LoginSwitch.UserOffText)]
    [InlineData(LoginState.DisabledByPolicy, false, false, LoginSwitch.PolicyOffText)]
    [InlineData(LoginState.EnabledByPolicy, true, false, null)]
    public void LoginSwitchShowsEveryState(LoginState state, bool on, bool canToggle, string? note) =>
        Assert.Equal(new LoginSwitch(on, canToggle, note), LoginSwitch.For(state));

    [Fact]
    public async Task ToggleCallsEnableOrDisableOnly()
    {
        var fake = new FakeLoginItem();
        var toggle = new LoginToggle(fake);
        await toggle.ToggleAsync(true);
        await toggle.ToggleAsync(true);
        await toggle.ToggleAsync(false);
        Assert.Equal(["state", "enable", "state", "state", "disable"], fake.Calls);
        fake.State = LoginState.DisabledByUser;
        await toggle.ToggleAsync(true);
        Assert.DoesNotContain("enable", fake.Calls.Skip(5));
    }

    [Fact]
    public async Task FlashNeverEnablesItself()
    {
        var fake = new FakeLoginItem();
        var toggle = new LoginToggle(fake);
        await toggle.RefreshAsync();
        Assert.Equal(["state"], fake.Calls);
        Assert.False(toggle.Switch.IsOn);
    }

    [Fact]
    public async Task LoginStateIsReReadOnActivation()
    {
        var fake = new FakeLoginItem();
        var toggle = new LoginToggle(fake);
        await toggle.RefreshAsync();
        fake.State = LoginState.DisabledByUser;
        await toggle.RefreshAsync();
        Assert.Equal(LoginSwitch.UserOffText, toggle.Switch.Note);
    }

    [Fact]
    public void NoLoginItemSwitchUsesTheFake()
    {
        Assert.True(LaunchArguments.Parse("--timing-file t --no-login-item").NoLoginItem);
        Assert.False(LaunchArguments.Parse("--no-login-item").NoLoginItem);
    }

    [Fact]
    public void FreshInstallStoresVersionWithoutRow()
    {
        var store = new MemoryStore();
        var w = new WhatsNew(store, "0.1.0", "## 0.1.0\n- first");
        w.Start();
        Assert.False(w.RowWanted);
        Assert.Equal("0.1.0", store.Get(WhatsNew.LastSeenKey));
    }

    [Fact]
    public void DifferentVersionTurnsTheRowOn()
    {
        var store = new MemoryStore();
        store.Set(WhatsNew.LastSeenKey, "0.0.0");
        var w = new WhatsNew(store, "0.1.0", "## 0.1.0\n- first");
        w.Start();
        Assert.True(w.RowWanted);
    }

    [Fact]
    public void OpeningStoresTheVersion()
    {
        var store = new MemoryStore();
        store.Set(WhatsNew.LastSeenKey, "0.0.0");
        var w = new WhatsNew(store, "0.1.0", "## 0.1.0\n- first");
        w.Start();
        w.MarkSeen();
        Assert.False(w.RowWanted);
        Assert.Equal("0.1.0", store.Get(WhatsNew.LastSeenKey));
    }

    [Fact]
    public void PlaceholderNotesNeverRaiseTheRow()
    {
        var store = new MemoryStore();
        store.Set(WhatsNew.LastSeenKey, "0.0.0");
        var w = new WhatsNew(store, "0.1.0", WhatsNew.Placeholder);
        w.Start();
        Assert.False(w.RowWanted);
        Assert.Equal("0.1.0", store.Get(WhatsNew.LastSeenKey));
    }

    [Fact]
    public void NotesFileFallsBackToOneLine()
    {
        Assert.Equal(WhatsNew.Placeholder, WhatsNew.SectionFor(null, "0.1.0"));
        Assert.Equal(WhatsNew.Placeholder, WhatsNew.SectionFor("## 0.0.9\n- old", "0.1.0"));
        Assert.Equal(WhatsNew.Placeholder, new WhatsNew(new MemoryStore(), "0.1.0", null).Notes);
    }

    [Fact]
    public void SameReleaseVersionPicksItsNotes()
    {
        var log = "# Changelog\n\n## 0.1.0 (2026-11-27)\n### Added\n- Settings\n\n## 0.0.9\n- older";
        var section = WhatsNew.SectionFor(log, "0.1.0");
        Assert.StartsWith("## 0.1.0", section);
        Assert.DoesNotContain("older", section);
        Assert.False(WhatsNew.IsPlaceholder(section));
    }

    [Fact]
    public void MarkdownLinesClassify()
    {
        var lines = WhatsNew.Lines("## 0.1.0\n### Added\n- a **bold** thing\n\nplain");
        Assert.Equal([NotesLineKind.Heading, NotesLineKind.Subheading, NotesLineKind.Bullet, NotesLineKind.Blank, NotesLineKind.Text], lines.Select(l => l.Kind));
        Assert.Equal("a **bold** thing", lines[2].Text);
    }

    [Fact]
    public void WelcomeShowsOnlyWithoutTheStoredFlag()
    {
        var store = new MemoryStore();
        Assert.True(WelcomeModel.ShouldShow(store, true, false, false, false));
        new WelcomeModel(store).Finish();
        Assert.False(WelcomeModel.ShouldShow(store, true, false, false, false));
    }

    [Fact]
    public void DoneSkipAndOpenSettingsStoreTheFlag()
    {
        var store = new MemoryStore();
        new WelcomeModel(store).Finish();
        Assert.Equal("1", store.Get(WelcomeModel.DoneKey));
    }

    [Fact]
    public void TimingModeShowsWelcomeOnlyWithTheSwitch()
    {
        Assert.False(WelcomeModel.ShouldShow(new MemoryStore(), true, timingMode: true, welcomeSwitch: false, false));
        Assert.True(WelcomeModel.ShouldShow(new MemoryStore(), true, timingMode: true, welcomeSwitch: true, false));
    }

    [Fact]
    public void StartupActivationNeverShowsWelcome() =>
        Assert.False(WelcomeModel.ShouldShow(new MemoryStore(), true, false, false, startupActivation: true));

    [Fact]
    public void UnwritableStoreDoesNotRepeatTheWelcome() =>
        Assert.False(WelcomeModel.ShouldShow(new MemoryStore(), storeWritable: false, false, false, false));

    [Fact]
    public void WelcomeNamesTheRegisteredComboOrTheConflict()
    {
        Assert.Equal("Press Alt+Space to open Flash from anywhere.", WelcomeModel.ShortcutLine(new Combo(HotKeyModifiers.Alt, "Space"), null));
        Assert.Equal("Alt+Space is used by another app. Choose another shortcut.", WelcomeModel.ShortcutLine(null, "Alt+Space is used by another app. Choose another shortcut."));
    }

    [Fact]
    public void SettingsItemOpensTheWindow()
    {
        var item = TrayMenuModel.Items("Alt+Space", null, null).Single(i => i.Title == "Settings…");
        Assert.True(item.Enabled);
        Assert.Equal(TrayCommand.Settings, item.Command);
    }

    [Fact]
    public void WelcomeItemReopensWelcome()
    {
        var items = TrayMenuModel.Items("Alt+Space", null, null);
        Assert.Equal(TrayCommand.Welcome, items[1].Command);
        Assert.Equal("Welcome to Flash…", items[1].Title);
    }

    [Fact]
    public void PanelListsTheCoresEntriesInOrder()
    {
        var model = new ActionPanelModel();
        Assert.True(model.Open("Paint", Entries.App, null));
        Assert.Equal(Entries.App.Select(e => e.Title), model.Items.Select(i => i.Title));
        Assert.Equal([RowActionText.EnterCap], model.Items[0].Keycaps);
        Assert.Equal(["Ctrl", RowActionText.EnterCap], model.Items[1].Keycaps);
        Assert.Equal(["Ctrl", "Shift", "P"], model.Items[2].Keycaps);
        Assert.Empty(model.Items[3].Keycaps);
        Assert.Equal("Add Alias…", model.Items[3].AccessibleName);
        Assert.Equal("Pin, Control Shift P", model.Items[2].AccessibleName);
        Assert.All(model.Items, i => Assert.False(i.IsDestructive));

        Assert.True(model.Open("hello", Entries.Clip, null));
        Assert.Equal(["Ctrl", "Backspace"], model.Items[2].Keycaps);
        Assert.True(model.Items[2].IsDestructive);
        Assert.Equal(RowActionKind.DeleteClip, model.Items[2].Kind);
    }

    [Fact]
    public void PanelNamesTheFrontAppWhereTheCoreAllows()
    {
        var model = new ActionPanelModel();
        Assert.True(model.Open("hello", Entries.Clip, "Notepad"));
        Assert.Equal(["Paste to Notepad", "Copy", "Delete"], model.Items.Select(i => i.Title));
        // Without a name the core's own word stays.
        Assert.True(model.Open("hello", Entries.Clip, null));
        Assert.Equal("Paste", model.Items[0].Title);
        // An entry without the flag never names it.
        Assert.True(model.Open("5", Entries.Calculator, "Notepad"));
        Assert.Equal(["Copy Answer", "Paste"], model.Items.Select(i => i.Title));
    }

    private static ActionPanelModel Opened()
    {
        var model = new ActionPanelModel();
        Assert.True(model.Open("5", Entries.Calculator, null));
        return model;
    }

    [Fact]
    public void FilterNarrowsCaseAndAccentInsensitive()
    {
        var model = Opened();
        model.Type("PASTE");
        Assert.Equal(["Paste"], model.Items.Select(i => i.Title));
        model.ClearFilter();
        model.Type("cöpy");
        Assert.Equal(["Copy Answer"], model.Items.Select(i => i.Title));
        model.Backspace();
        model.Backspace();
        model.Backspace();
        model.Backspace();
        Assert.Equal("", model.Filter);
        model.Backspace();
        Assert.Equal(2, model.Items.Count);
    }

    [Fact]
    public void FilterMatchesCapitalIUnderTurkishCulture()
    {
        var saved = CultureInfo.CurrentCulture;
        try
        {
            CultureInfo.CurrentCulture = new CultureInfo("tr-TR");
            var model = new ActionPanelModel();
            IReadOnlyList<RowAction> entries =
            [
                Entries.Other(RowActionKind.Pin, "Pin", Entries.CtrlShiftP),
                Entries.Other(RowActionKind.CopyName, "Copy Link"),
                Entries.Other(RowActionKind.AddAlias, "Add Alias…"),
            ];
            Assert.True(model.Open("Paint", entries, null));

            model.Type("PIN");
            Assert.Equal(["Pin"], model.Items.Select(i => i.Title));
            model.ClearFilter();
            model.Type("LINK");
            Assert.Equal(["Copy Link"], model.Items.Select(i => i.Title));
        }
        finally
        {
            CultureInfo.CurrentCulture = saved;
        }
    }

    [Fact]
    public void EscapeClosesThePanelNotTheLauncher()
    {
        var model = Opened();
        Assert.Equal(PanelKey.Close, model.Key(PanelKeyName.Escape));
        model.Close();
        Assert.Equal(PanelKey.NotHandled, model.Key(PanelKeyName.Escape));
    }

    [Fact]
    public void CtrlKWithNoRowDoesNothing()
    {
        var model = new ActionPanelModel();
        Assert.False(model.Open(null, null, null));
        Assert.False(model.IsOpen);
        // A row the core no longer resolves has no list: nothing opens either.
        Assert.False(model.Open("Paint", [], null));
        Assert.False(model.IsOpen);
    }

    [Fact]
    public void FilterTextComesFromCharacterInputAndQueryKeepsItsText()
    {
        var model = Opened();
        model.Type("é");
        Assert.Equal("é", model.Filter);
        model.Type("P");
        Assert.Equal("éP", model.Filter);
        Assert.Equal(PanelKey.Handled, model.Key(PanelKeyName.Down));
        Assert.Equal(PanelKey.NotHandled, model.Key(PanelKeyName.Other));
    }

    [Fact]
    public void ItemRunsWithItsPick()
    {
        var model = Opened();
        model.Move(1);
        Assert.Equal(PanelKey.Run, model.Key(PanelKeyName.Enter));
        Assert.Equal(Pick.Alternate, model.SelectedItem!.Action.Pick);
    }

    [Fact]
    public void ReservedShortcutsAreTheLaunchersOwnKeys()
    {
        foreach (var combo in new[] { new Combo(HotKeyModifiers.None, "Enter"), new Combo(HotKeyModifiers.Control, "Enter"), new Combo(HotKeyModifiers.Control, "KeyK") })
        {
            Assert.Equal(ComboRules.ReservedText, ComboRules.Refusal(combo, LauncherKeys.Reserved, null));
        }
        Assert.Null(ComboRules.Refusal(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Shift, "F9"), LauncherKeys.Reserved, null));
    }

    [Fact]
    public void PanelFrameIsTokenExpressions()
    {
        var place = ActionsPanelFrame.Place(T.Launcher.Width, 400, 2);
        Assert.Equal(T.Actions.Width, place.Width);
        Assert.Equal(T.Launcher.Width - T.Actions.Offset, place.X + place.Width);
        Assert.Equal(400 - T.Launcher.FooterHeight - T.Actions.Offset, place.Y + place.Height);
        var expected = T.Launcher.DividerWidth + T.Space.S + T.Launcher.SectionHeaderHeight + (2 * T.Actions.ItemHeight) + T.Launcher.RowInset + T.Launcher.DividerWidth + T.Actions.FilterHeight + T.Launcher.DividerWidth;
        Assert.Equal(expected, place.Height);
        // A short launcher: the panel extends above it.
        Assert.True(ActionsPanelFrame.Place(T.Launcher.Width, T.Launcher.FooterHeight, 2).Y < 0);
    }
}
