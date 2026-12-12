using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.HotKey;
using Flash.Kit.Icons;
using Flash.Kit.Launcher;
using Flash.Kit.Paste;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Windowing;

namespace Flash.Kit.Tests;

/// <summary>v0.1.4 ergonomics parity: Hyper key chords, per-app paste, Esc behaviour, layout naming, the
/// ergonomics settings, the new Flash commands and the reviewable changed-plugin scope.</summary>
public sealed class ErgonomicsTests
{
    private const int VkK = 'K';
    private const int VkF5 = 0x74;

    private static HyperKeyMapper Hyper(HyperTapAction tap = HyperTapAction.Escape, bool shift = true) =>
        new() { IsEnabled = true, TapAction = tap, IncludeShift = shift };

    [Theory]
    [InlineData(HyperTapAction.Escape, HyperKeyOutcome.EmitEscapeTap)]
    [InlineData(HyperTapAction.CapsLock, HyperKeyOutcome.EmitCapsLockTap)]
    [InlineData(HyperTapAction.None, HyperKeyOutcome.Suppress)]
    public void HyperTapRunsItsActionWithinTheWindow(HyperTapAction tap, HyperKeyOutcome expected)
    {
        var mapper = Hyper(tap);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0).Outcome);
        Assert.Equal(expected, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, HyperKeyMapper.DefaultTapThresholdMs).Outcome);
        Assert.False(mapper.IsCapsHeld);
    }

    [Fact]
    public void HyperHoldPastTheWindowRunsNothing()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 401).Outcome);
    }

    [Fact]
    public void HyperRepeatKeepsTheFirstPressTime()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 380);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 420).Outcome);
    }

    [Fact]
    public void HyperChordsAnyNonModifierKeyAndLeavesModifiersAlone()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        var f5 = mapper.ProcessKey(VkF5, true, 10);
        Assert.Equal(HyperKeyOutcome.TriggerChord, f5.Outcome);
        Assert.Equal(VkF5, f5.VirtualKey);
        Assert.Null(f5.ChordKey);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(VirtualKeys.LeftShift, true, 20).Outcome);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(VkF5, false, 30).Outcome);
        // A chord was used: the release is no tap even inside the window.
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 40).Outcome);
    }

    [Fact]
    public void HyperChordFiresOncePerPressNotPerAutoRepeat()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        Assert.Equal(HyperKeyOutcome.TriggerChord, mapper.ProcessKey(VkK, true, 10).Outcome);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(VkK, true, 40).Outcome);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(VkK, true, 70).Outcome);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(VkK, false, 80).Outcome);
        Assert.Equal(HyperKeyOutcome.TriggerChord, mapper.ProcessKey(VkK, true, 90).Outcome);
    }

    [Fact]
    public void HyperChordReleaseAfterCapsUpIsStillSwallowedOnce()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        mapper.ProcessKey(VkK, true, 10);
        mapper.ProcessKey(HyperKeyMapper.VkCapital, false, 20);
        Assert.Equal(HyperKeyOutcome.Suppress, mapper.ProcessKey(VkK, false, 30).Outcome);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(VkK, true, 40).Outcome);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(VkK, false, 50).Outcome);
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public void HyperChordStrokesLeaveNothingPressed(bool includeShift)
    {
        var strokes = HyperKeyMapper.ChordStrokes(VkK, includeShift);
        var mods = HyperKeyMapper.ModifierKeys(includeShift);
        Assert.Equal(includeShift ? 4 : 3, mods.Count);
        Assert.Equal(includeShift, mods.Contains(VirtualKeys.LeftShift));
        Assert.Equal(mods, strokes.Take(mods.Count).Select(s => s.VirtualKey));
        Assert.All(strokes.Take(mods.Count), s => Assert.False(s.Up));
        var down = new HashSet<ushort>();
        foreach (var s in strokes)
        {
            if (s.Up)
            {
                Assert.True(down.Remove(s.VirtualKey));
            }
            else
            {
                Assert.True(down.Add(s.VirtualKey));
            }
        }
        Assert.Empty(down);
        Assert.Contains(strokes, s => s.VirtualKey == VkK && !s.Up);
    }

    [Fact]
    public void HyperDisabledPassesEverythingAndResetsOnApply()
    {
        var mapper = Hyper();
        mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 0);
        mapper.Apply(new HyperKeySettings(IsEnabled: false));
        Assert.False(mapper.IsCapsHeld);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(VkK, true, 1).Outcome);
        Assert.Equal(HyperKeyOutcome.PassThrough, mapper.ProcessKey(HyperKeyMapper.VkCapital, true, 2).Outcome);
    }

    [Fact]
    public void HyperSettingsParseAndTapStrokes()
    {
        Assert.Equal(HyperTapAction.Escape, HyperKeySettings.ParseTapAction(null));
        Assert.Equal(HyperTapAction.Escape, HyperKeySettings.ParseTapAction("junk"));
        Assert.Equal(HyperTapAction.CapsLock, HyperKeySettings.ParseTapAction("caps_lock"));
        Assert.Equal(HyperTapAction.None, HyperKeySettings.ParseTapAction("none"));
        Assert.Equal("caps_lock", HyperKeySettings.TapActionValue(HyperTapAction.CapsLock));
        Assert.Equal(HyperKeyMapper.VkEscape, HyperKeyMapper.TapStrokes(HyperKeyOutcome.EmitEscapeTap)[0].VirtualKey);
        Assert.Equal(HyperKeyMapper.VkCapital, HyperKeyMapper.TapStrokes(HyperKeyOutcome.EmitCapsLockTap)[1].VirtualKey);
        Assert.Empty(HyperKeyMapper.TapStrokes(HyperKeyOutcome.Suppress));
    }

    [Fact]
    public void HyperKeycapAndRecorderAllowTheHyperSetOnly()
    {
        var mask = HyperKeyMapper.Mask(includeShift: true);
        var hyperK = new Combo(mask, "KeyK");
        Assert.Equal("✦+K", hyperK.DisplayWithHyper(mask));
        Assert.Equal("Ctrl+Alt+Shift+Win+K", hyperK.DisplayWithHyper(null));
        Assert.Equal("Ctrl+Alt+K", new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyK").DisplayWithHyper(mask));
        Assert.Null(ComboRules.RecorderRefusal(hyperK, [], null, mask));
        Assert.Equal(ComboRules.WinText, ComboRules.RecorderRefusal(hyperK, [], null));
        Assert.Equal(ComboRules.WinText, ComboRules.RecorderRefusal(new Combo(HotKeyModifiers.Win, "KeyK"), [], null, mask));
    }

    [Fact]
    public void TomlMapRoundTripsQuotedBareAndDottedKeys()
    {
        var map = Toml.StringMap("{ \"WindowsTerminal.exe\" = \"ctrl_shift_v\", notepad = 'type', a.b = \"x\" }");
        Assert.NotNull(map);
        Assert.Equal("ctrl_shift_v", map!["WindowsTerminal.exe"]);
        Assert.Equal("type", map["notepad"]);
        Assert.Equal("x", map["a.b"]);
        Assert.Equal(map, Toml.StringMap(Toml.Map(map)));
        Assert.Equal("{}", Toml.Map(new Dictionary<string, string>()));
        Assert.Empty(Toml.StringMap("{}")!);
        Assert.Null(Toml.StringMap("[\"a\"]"));
        Assert.Null(Toml.StringMap("{ a = 1 }"));
    }

    [Theory]
    [InlineData("cmd_v", AppPasteMode.CtrlV)]
    [InlineData("ctrl_v", AppPasteMode.CtrlV)]
    [InlineData("cmd_shift_v", AppPasteMode.CtrlShiftVMatchStyle)]
    [InlineData("ctrl_shift_v", AppPasteMode.CtrlShiftV)]
    [InlineData("shift_insert", AppPasteMode.ShiftInsert)]
    [InlineData("type", AppPasteMode.Type)]
    [InlineData("bogus", AppPasteMode.CtrlV)]
    public void PasteModeResolvesPerAppIgnoringCase(string value, AppPasteMode expected)
    {
        var rules = new Dictionary<string, string> { ["WindowsTerminal.exe"] = value };
        Assert.Equal(expected, AppPasteModes.Resolve(rules, null, "windowsterminal.exe"));
        Assert.Equal(AppPasteMode.CtrlV, AppPasteModes.Resolve(rules, "notepad.exe"));
    }

    [Fact]
    public void PasteModeWritesOnlyCoreSpellingsAndBuildsTheirKeys()
    {
        Assert.All(AppPasteModes.Choices, m => Assert.Contains(AppPasteModes.Value(m), new[] { "cmd_v", "ctrl_v", "cmd_shift_v", "ctrl_shift_v", "shift_insert", "type" }));
        Assert.Equal([VirtualKeys.Control, VirtualKeys.V, VirtualKeys.V, VirtualKeys.Control], AppPasteModes.PasteKeys(AppPasteMode.CtrlV).Select(s => s.VirtualKey));
        Assert.Equal(6, AppPasteModes.PasteKeys(AppPasteMode.CtrlShiftV).Count);
        Assert.Contains(AppPasteModes.PasteKeys(AppPasteMode.ShiftInsert), s => s.VirtualKey == AppPasteModes.VkInsert);
        Assert.True(AppPasteModes.CanType(new string('a', AppPasteModes.TypeCharLimit)));
        Assert.False(AppPasteModes.CanType(new string('a', AppPasteModes.TypeCharLimit + 1)));
        Assert.False(AppPasteModes.CanType(""));
        var typed = AppPasteModes.TypeKeys("a\r\nb");
        Assert.Equal(6, typed.Count);
        Assert.Equal('a', typed[0].Unicode);
        Assert.Equal(0, typed[0].VirtualKey);
        Assert.Equal(0x0D, typed[2].VirtualKey);
    }

    [Fact]
    public void TypeModeTypesShortTextWithoutTouchingTheClipboard()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock);
        var paste = new PasteService(io, input, new FakeFront(clock), clock, () => clock.Now, () => { }, _ => { })
        {
            ModeResolver = () => AppPasteMode.Type,
        };
        io.UserCopies("mine");
        io.Calls.Clear();
        string? result = "pending";
        paste.PasteTemporary("hi", line => result = line);
        clock.AdvanceMs(200);
        Assert.Null(result);
        Assert.Empty(io.Calls);
        var sent = Assert.Single(input.Sent).Strokes;
        Assert.Equal("hhii", new string(sent.Select(s => s.Unicode).ToArray()));
    }

    [Fact]
    public void TypeModeFallsBackToCtrlVForLongTextAndOtherModesUseTheirKeys()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock);
        var mode = AppPasteMode.Type;
        var paste = new PasteService(io, input, new FakeFront(clock), clock, () => clock.Now, () => { }, _ => { }) { ModeResolver = () => mode };
        paste.PasteTemporary(new string('x', AppPasteModes.TypeCharLimit + 1), _ => { });
        clock.AdvanceMs(200);
        Assert.Equal(AppPasteModes.PasteKeys(AppPasteMode.CtrlV), input.Sent[^1].Strokes);
        Assert.Contains(io.Calls, c => c == "empty");
        clock.AdvanceMs(1000);
        mode = AppPasteMode.CtrlShiftV;
        paste.PasteTemporary("y", _ => { });
        clock.AdvanceMs(200);
        Assert.Equal(AppPasteModes.PasteKeys(AppPasteMode.CtrlShiftV), input.Sent[^1].Strokes);
    }

    [Theory]
    [InlineData(EscapeBehavior.Back, false, false, true, true, EscapeStep.ClearText)]
    [InlineData(EscapeBehavior.Back, false, false, true, false, EscapeStep.LeaveScope)]
    [InlineData(EscapeBehavior.Back, false, true, true, false, EscapeStep.CloseOverlay)]
    [InlineData(EscapeBehavior.Back, false, false, false, true, EscapeStep.Hide)]
    [InlineData(EscapeBehavior.Close, false, true, true, true, EscapeStep.Hide)]
    [InlineData(EscapeBehavior.Close, false, false, true, false, EscapeStep.Hide)]
    [InlineData(EscapeBehavior.Close, true, false, true, false, EscapeStep.CloseOverlay)]
    public void EscapeBehaviorPicksTheStep(EscapeBehavior behavior, bool actions, bool page, bool scope, bool text, EscapeStep expected) =>
        Assert.Equal(expected, EscapeRules.Decide(behavior, actions, page, scope, text));

    [Fact]
    public void EscapeBehaviorParses()
    {
        Assert.Equal(EscapeBehavior.Back, EscapeRules.Parse(null));
        Assert.Equal(EscapeBehavior.Close, EscapeRules.Parse("close"));
        Assert.Equal("back", EscapeRules.Value(EscapeBehavior.Back));
    }

    [Fact]
    public void LayoutNamingCountsPastTheHighestNumber()
    {
        Assert.Equal("Saved Layout 1", WindowLayoutNaming.NextName([]));
        Assert.Equal("Saved Layout 8", WindowLayoutNaming.NextName(["Saved Layout 2", "Saved Layout 7", "Work", "Saved Layout x", "Saved Layout -3"]));
        Assert.Equal("Saved layout with 1 window", WindowLayoutNaming.SavedMessage(1));
        Assert.Equal("Saved layout with 3 windows", WindowLayoutNaming.SavedMessage(3));
    }

    [Fact]
    public void LayoutCaptureDropsMinimizedEmptyAndOwnWindows()
    {
        var screen = new WindowScreen(new WindowRect(0, 0, 1920, 1080), new WindowRect(0, 0, 1920, 1040));
        var draft = WindowLayoutCapture.Draft("Saved Layout 1", [screen],
        [
            new("code.exe", new WindowRect(0, 0, 960, 1040)),
            new("notepad.exe", new WindowRect(10, 10, 100, 100), IsMinimized: true),
            new("flash.exe", new WindowRect(10, 10, 100, 100)),
            new("calc.exe", new WindowRect(10, 10, 0, 100)),
        ], ownAppId: "Flash.exe");
        Assert.NotNull(draft);
        Assert.Equal("code.exe", Assert.Single(draft!.Windows).App);
        Assert.Null(WindowLayoutCapture.Draft("x", [screen], [], null));
        Assert.Null(WindowLayoutCapture.Draft("x", [], [new("a", new WindowRect(0, 0, 1, 1))], null));
    }

    [Fact]
    public void ScreenGapInsetsPlacementsButNotMaximize()
    {
        var work = new WorkRect(0, 0, 1000, 800);
        var current = new WorkRect(100, 100, 300, 200);
        Assert.Equal(new WorkRect(16, 16, 484, 768), Flash.Kit.Actions.WindowPlacement.Compute("left_half", work, current, 16)!.Value.Bounds);
        Assert.Equal(Flash.Kit.Actions.WindowPlacement.Compute("left_half", work, current)!.Value.Bounds, Flash.Kit.Actions.WindowPlacement.Compute("left_half", work, current, 0)!.Value.Bounds);
        Assert.Equal(work, Flash.Kit.Actions.WindowPlacement.Compute("maximize", work, current, 16)!.Value.Bounds);
        Assert.Equal(work, Flash.Kit.Actions.WindowPlacement.Inset(work, 250));
    }

    [Fact]
    public void ErgonomicsPageReadsDefaultsAndWritesThroughTheCore()
    {
        var core = new SettingsCore();
        using var model = new ErgonomicsPageModel(core, new SettingsServices { HyperKeyStatus = () => "Running" });
        model.Reload();
        Assert.False(model.HyperEnabled);
        Assert.Null(model.HyperMask);
        Assert.True(model.HyperIncludeShift);
        Assert.Equal(HyperTapAction.Escape, model.HyperTapAction);
        Assert.Equal(30, model.AutoQuitMinutes);
        Assert.Equal(FaviconProvider.Off, model.FaviconProvider);
        Assert.True(model.PassSelectedText);
        Assert.Equal(EscapeBehavior.Back, model.EscapeBehavior);
        Assert.True(model.NotesShowPinnedInRoot);
        Assert.Equal("Running", model.HyperStatus);

        model.SetHyperEnabled(true);
        model.SetHyperTapAction(HyperTapAction.CapsLock);
        model.SetHyperIncludeShift(false);
        Assert.Equal(HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Win, model.HyperMask);
        Assert.Equal("\"caps_lock\"", core.Values["hyperkey.tap_action"]);

        Assert.True(model.AddExcludedApp(" notepad.exe "));
        Assert.False(model.AddExcludedApp("NOTEPAD.EXE"));
        Assert.Equal(["notepad.exe"], model.ExcludedApps);
        Assert.True(model.SetAppTimeout("code.exe", 15));
        Assert.Equal("{ \"code.exe\" = \"15\" }", core.Values["auto_quit.app_timeouts"]);
        model.RemoveAppTimeout("code.exe");
        Assert.Equal("{}", core.Values["auto_quit.app_timeouts"]);

        Assert.True(model.SetPasteRule("WindowsTerminal.exe", AppPasteMode.CtrlShiftV));
        Assert.Equal(new AppRule("WindowsTerminal.exe", "ctrl_shift_v"), Assert.Single(model.PasteRules));
        model.SetFaviconProvider(FaviconProvider.DuckDuckGo);
        Assert.Equal("\"duckduckgo\"", core.Values["quicklinks.favicon_provider"]);
        model.SetEscapeBehavior(EscapeBehavior.Close);
        Assert.Equal(EscapeBehavior.Close, model.EscapeBehavior);
        model.SetScreenGap(200);
        Assert.Equal("64", core.Values["windows.screen_gap"]);
        Assert.Equal(64, model.ScreenGap);
        model.SetNotesShowPinnedInRoot(false);
        Assert.False(model.NotesShowPinnedInRoot);
    }

    [Fact]
    public void ErgonomicsSettingsRoundTripThroughTheRealCore()
    {
        using var scratch = new Scratch("ergonomics-core");
        var start = Flash.Kit.App.CoreStart.Open(scratch.Path, _ => { }, null, Flash.Kit.Secrets.SecretVault.InMemory());
        using var real = start.Core!;
        using var model = new ErgonomicsPageModel(new Flash.Kit.Support.CoreClient(real), new SettingsServices());
        model.Reload();
        Assert.False(model.HyperEnabled);
        Assert.Equal(HyperTapAction.Escape, model.HyperTapAction);
        Assert.True(model.HyperIncludeShift);
        Assert.False(model.AutoQuitEnabled);
        Assert.Equal(AutoQuit.DefaultMinutes, model.AutoQuitMinutes);
        Assert.Equal(FaviconProvider.Off, model.FaviconProvider);
        Assert.True(model.PassSelectedText);
        Assert.Equal(EscapeBehavior.Back, model.EscapeBehavior);
        Assert.Equal(0, model.ScreenGap);
        Assert.True(model.NotesShowPinnedInRoot);
        Assert.Empty(model.PasteRules);

        Assert.True(model.SetPasteRule("WindowsTerminal.exe", AppPasteMode.CtrlShiftV));
        Assert.True(model.SetPasteRule("notepad.exe", AppPasteMode.Type));
        Assert.True(model.SetAppTimeout("code.exe", 15));
        Assert.True(model.AddExcludedApp("spotify.exe"));
        model.SetHyperTapAction(HyperTapAction.None);
        model.SetScreenGap(12);
        model.Reload();
        Assert.Equal([new AppRule("notepad.exe", "type"), new AppRule("WindowsTerminal.exe", "ctrl_shift_v")], model.PasteRules);
        Assert.Equal([new AppRule("code.exe", "15")], model.AppTimeouts);
        Assert.Equal(["spotify.exe"], model.ExcludedApps);
        Assert.Equal(HyperTapAction.None, model.HyperTapAction);
        Assert.Equal(12, model.ScreenGap);
        Assert.Null(model.ErrorOf("paste"));

        // The core keeps its own check: an idle timeout outside 1 to 1440 is refused with its line.
        model.SetAutoQuitMinutes(5000);
        Assert.NotNull(model.ErrorOf("autoquit"));
        Assert.Equal(AutoQuit.DefaultMinutes, model.AutoQuitMinutes);
    }

    private static class AutoQuit
    {
        public const int DefaultMinutes = Flash.Kit.Apps.AutoQuitSettings.DefaultIdleMinutes;
    }

    [Fact]
    public void ErgonomicsPageKeepsTheOldValueAndShowsTheCoreLineOnARefusal()
    {
        var core = new SettingsCore();
        using var model = new ErgonomicsPageModel(core, new SettingsServices());
        model.Reload();
        core.Fail = new FlashException(FlashErrorKind.InvalidArgument, "must be 1 to 1440", "");
        model.SetAutoQuitMinutes(5000);
        Assert.Equal(30, model.AutoQuitMinutes);
        Assert.NotNull(model.ErrorOf("autoquit"));
    }

    [Theory]
    [InlineData("notes_daily", "daily-note")]
    [InlineData("windows_save_layout", "save-layout")]
    [InlineData("auto_quit_settings", "auto-quit-settings")]
    public void NewFlashCommandsReachTheirPerformers(string name, string call)
    {
        var performers = new ErgonomicPerformers();
        new ActionExecutor(new FakeActionHost(), performers, new RecordingRunner(_ => { }), new FakeTimers())
            .Perform(new FlashAction(FlashActionKind.FlashCommand, name), ActionOrigin.Panel);
        Assert.Equal([call], performers.Calls);
    }

    [Fact]
    public void ChangedPluginScopeRendersTheCoreRowAndEnterOpensPluginSettings()
    {
        var core = new FakeCore();
        core.Installed.Add(new InstalledPlugin(PluginState.Changed, false, "uuid", "Uuid", "uuid", "", "", "", "Changed since it was installed"));
        core.Activations.Enqueue((_, _, _) => new FlashAction(FlashActionKind.OpenPluginSettings, "uuid"));
        var performed = new List<PickedAction>();
        var session = new SearchSession(core, new FakeTimers(), performed.Add);
        session.EnterPluginScope("uuid");
        Assert.Equal(["uuid"], core.PluginSearches);
        session.OnResults(new FakeBlock(core.LastQueryNo, 1, ("Review Changes for Uuid…", RecordKinds.Plugin)));
        Assert.Equal(SessionView.Rows, session.View);
        session.Activate(Pick.Primary);
        var picked = Assert.Single(performed);
        Assert.Equal(FlashActionKind.OpenPluginSettings, picked.Action.Kind);

        var performers = new ErgonomicPerformers();
        new ActionExecutor(new FakeActionHost(), performers, new RecordingRunner(_ => { }), new FakeTimers())
            .Perform(picked.Action, ActionOrigin.Panel);
        Assert.Equal(["plugin-settings uuid"], performers.Calls);
    }

    [Fact]
    public void NewCommandsHaveGlyphs()
    {
        foreach (var key in new[] { "notes.daily", "windows.save_layout", "apps.auto_quit" })
        {
            Assert.True(RowGlyphs.ByIconKey.ContainsKey(key), key);
        }
    }

    private sealed class ErgonomicPerformers : IActionPerformers
    {
        public List<string> Calls { get; } = [];

        public void OpenApp(string id) => Calls.Add("open-app");

        public string? OpenFile(string path) => null;

        public string? RevealFile(string path) => null;

        public bool OpenUrl(Uri url) => true;

        public void CopyText(string text, Action<string?> done) => done(null);

        public void CopyConcealed(string text, Action<string?> done) => done(null);

        public void PasteText(string text, Action<string?> done) => done(null);

        public void PasteCalcResult(string text, Action<string?> done) => done(null);

        public void PasteClip(string id, Action<string?> done) => done(null);

        public void CopyClip(string id, Action<string?> done) => done(null);

        public void OpenSettings() => Calls.Add("settings");

        public void OpenPluginSettings(string pluginId) => Calls.Add($"plugin-settings {pluginId}");

        public void ShowWhatsNew() => Calls.Add("whats-new");

        public void Quit() => Calls.Add("quit");

        public void ReloadApps() => Calls.Add("reload");

        public void OpenDailyNote() => Calls.Add("daily-note");

        public void SaveWindowLayout() => Calls.Add("save-layout");

        public void OpenAutoQuitSettings() => Calls.Add("auto-quit-settings");
    }
}
