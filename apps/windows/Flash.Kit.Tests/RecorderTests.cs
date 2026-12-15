using Flash.Kit.Actions;
using Flash.Kit.HotKey;
using Flash.Kit.Settings;
using Flash.Kit.Settings.Pages;

namespace Flash.Kit.Tests;

public sealed class RecorderTests
{
    private const uint VkF10 = 0x79, VkEscape = 0x1B, VkBack = 0x08, VkDelete = 0x2E, VkCtrl = 0x11, VkQ = 0x51;
    private static readonly HotKeyModifiers _cas = HotKeyModifiers.Control | HotKeyModifiers.Alt | HotKeyModifiers.Shift;
    private readonly List<string> _calls = [];
    private readonly FakeAnnouncer _announcer = new();

    private ShortcutRecorder Recorder() => new(() => _calls.Add("pause"), () => _calls.Add("resume"), _announcer);

    private static string? Refuse(Combo combo) => ComboRules.RecorderRefusal(combo, LauncherKeys.Reserved, new AltGrQ());

    [Fact]
    public void KeyEventBecomesTheCanonicalCombo()
    {
        var r = Recorder();
        r.Start();
        Assert.Equal(RecorderStep.Waiting, r.Key(VkCtrl, 0x1D, HotKeyModifiers.Control));
        Assert.Equal(RecorderStep.Taken, r.Key(VkF10, 0x44, _cas));
        Assert.Equal("ctrl+alt+shift+F10", r.Taken!.Canonical);
        Assert.Equal(new Combo(HotKeyModifiers.Alt, "KeyQ"), Start(r).Key(VkQ, 0x10, HotKeyModifiers.Alt) == RecorderStep.Taken ? r.Taken : null);
        Assert.Equal("ctrl+shift+KeyK", Start(r).Key(0x4B, 0x25, HotKeyModifiers.Control | HotKeyModifiers.Shift) == RecorderStep.Taken ? r.Taken!.Canonical : null);
        Assert.Equal("F18", Start(r).Key(0x81, 0x69, HotKeyModifiers.None) == RecorderStep.Taken ? r.Taken!.Canonical : null);
    }

    private static ShortcutRecorder Start(ShortcutRecorder r)
    {
        r.Start();
        return r;
    }

    [Fact]
    public void TakenComboIsCheckedAndWrittenBeforeTheHotkeysComeBack()
    {
        var launcher = new FakeRegistrar();
        var center = new HotKeyCenter(launcher, new FakeLayout());
        _ = center.Apply("\"alt+Space\"");
        var order = new List<string>();
        var r = new ShortcutRecorder(() => { center.Pause(); order.Add("pause"); }, () => { _ = center.Resume(); order.Add("resume"); }, _announcer);
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices
        {
            TrialRegister = _ => { order.Add(center.Registered is null ? "trial (hotkeys off)" : "trial (hotkeys on)"); return 0; },
        });
        general.Reload();
        r.Start();
        Assert.Equal(RecorderStep.Taken, r.Key(VkF10, 0x44, _cas));
        Assert.Null(general.SetLauncherCombo(r.Taken!));
        order.Add(core.Writes.Count == 1 ? "written" : "not written");
        r.Finish(true);
        Assert.Equal(["pause", "trial (hotkeys off)", "written", "resume"], order);
        Assert.NotNull(center.Registered);
    }

    [Fact]
    public void ComboWithoutModifierIsRefusedUnlessFKey()
    {
        Assert.Equal(ComboRules.NeedsModifierText, Refuse(new Combo(HotKeyModifiers.None, "KeyA")));
        Assert.Null(Refuse(new Combo(HotKeyModifiers.None, "F18")));
    }

    [Fact]
    public void PrintScreenAloneIsAShortcutWithAWarningAboutWindowsOwnCapture()
    {
        var bare = new Combo(HotKeyModifiers.None, ComboRules.PrintScreenCode);
        Assert.Null(Refuse(bare));
        Assert.Equal("PrtSc", bare.Display);
        Assert.Equal("PrintScreen", bare.Canonical);
        Assert.Equal(new KeyTarget.Virtual(KeyCodes.Vk.Snapshot), KeyCodes.For("PrintScreen"));
        Assert.Equal("PrintScreen", KeyCodes.CodeFor(KeyCodes.Vk.Snapshot, 0x37));
        Assert.Equal(ShortcutCheck.PrintScreenText, ShortcutCheck.SystemOverlap(bare));
        Assert.Null(ShortcutCheck.SystemOverlap(new Combo(HotKeyModifiers.Control, ComboRules.PrintScreenCode)));
    }

    [Fact]
    public void WinKeyCombosAreRefused() => Assert.Equal(ComboRules.WinText, Refuse(new Combo(HotKeyModifiers.Win, "KeyE")));

    [Fact]
    public void F12IsRefused()
    {
        Assert.Equal(ComboRules.F12Text, Refuse(new Combo(HotKeyModifiers.None, "F12")));
        Assert.Equal(ComboRules.F12Text, Refuse(new Combo(_cas, "F12")));
    }

    [Theory]
    [InlineData(HotKeyModifiers.Control, "KeyC")]
    [InlineData(HotKeyModifiers.Control, "KeyV")]
    [InlineData(HotKeyModifiers.Control, "KeyK")]
    [InlineData(HotKeyModifiers.Control, "Comma")]
    [InlineData(HotKeyModifiers.Control, "Enter")]
    [InlineData(HotKeyModifiers.Alt, "F4")]
    [InlineData(HotKeyModifiers.Alt, "Tab")]
    [InlineData(HotKeyModifiers.Control | HotKeyModifiers.Shift, "Escape")]
    [InlineData(HotKeyModifiers.Control | HotKeyModifiers.Alt, "Delete")]
    public void ReservedCombosAreRefused(HotKeyModifiers mods, string code) => Assert.Equal(ComboRules.ReservedText, Refuse(new Combo(mods, code)));

    [Fact]
    public void AltGrCharacterComboIsRefused()
    {
        Assert.Equal(ComboRules.CharacterText, Refuse(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyQ")));
        Assert.Null(Refuse(new Combo(HotKeyModifiers.Control | HotKeyModifiers.Alt, "KeyW")));
    }

    [Fact]
    public void ReservedShortcutsComeFromTheActiveSource()
    {
        var extra = new[] { new Combo(HotKeyModifiers.Control | HotKeyModifiers.Shift, "KeyP") };
        Assert.Null(ComboRules.Refusal(extra[0], LauncherKeys.Reserved, null));
        Assert.Equal(ComboRules.ReservedText, ComboRules.Refusal(extra[0], extra, null));
    }

    [Fact]
    public void ChecksRunBeforeTheCoreWrite()
    {
        var core = new SettingsCore();
        var order = new List<string>();
        var services = new SettingsServices
        {
            RecorderRefusal = c => { order.Add("rules"); return Refuse(c); },
            TrialRegister = _ => { order.Add("trial"); return 0; },
        };
        var general = new GeneralPageModel(core, services);
        general.Reload();
        Assert.Null(general.SetLauncherCombo(new Combo(_cas, "F10")));
        Assert.Equal(["rules", "trial"], order);
        Assert.Single(core.Writes);
        Assert.Equal(ComboRules.ReservedText, general.SetLauncherCombo(new Combo(HotKeyModifiers.Control, "KeyV")));
        Assert.Single(core.Writes);
    }

    [Fact]
    public void TakenComboSavesNothing()
    {
        var core = new SettingsCore();
        var general = new GeneralPageModel(core, new SettingsServices { TrialRegister = _ => HotKeyCenter.ErrorHotkeyAlreadyRegistered });
        general.Reload();
        Assert.Equal("Used by another app", general.SetLauncherCombo(new Combo(_cas, "F10")));
        Assert.Empty(core.Writes);
        var commands = new CommandsPageModel(core, new SettingsServices { TrialRegister = _ => HotKeyCenter.ErrorHotkeyAlreadyRegistered });
        Assert.Equal("Used by another app", commands.SetHotkey("apps:paint", new Combo(_cas, "F9")));
        Assert.Empty(core.Writes);
    }

    [Fact]
    public void FailedRegistrationAfterTheWriteKeepsThePrevious()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout());
        Assert.Equal(HotKeyOutcome.Registered, center.Apply("\"alt+Space\""));
        registrar.Errors.Enqueue(HotKeyCenter.ErrorHotkeyAlreadyRegistered);
        Assert.Equal(HotKeyOutcome.Taken, center.Apply("\"ctrl+alt+shift+F10\""));
        Assert.Equal(new Combo(HotKeyModifiers.Alt, "Space"), center.Registered);
    }

    [Fact]
    public void EscCancelsDeleteClears()
    {
        var r = Recorder();
        r.Start();
        Assert.Equal(RecorderStep.Cancelled, r.Key(VkEscape, 0x01, HotKeyModifiers.None));
        Assert.False(r.Recording);
        r.Start();
        Assert.Equal(RecorderStep.Cleared, r.Key(VkBack, 0x0E, HotKeyModifiers.None));
        r.Finish(true);
        r.Start();
        Assert.Equal(RecorderStep.Cleared, r.Key(VkDelete, 0x53, HotKeyModifiers.None));
        r.Finish(true);
        Assert.Equal(["pause", "resume", "pause", "resume", "pause", "resume"], _calls);
    }

    [Fact]
    public void CloseDeactivateOrPageChangeCancels()
    {
        var r = Recorder();
        r.Start();
        r.Cancel();
        r.Cancel();
        Assert.False(r.Recording);
        Assert.Equal(["pause", "resume"], _calls);
        Assert.Equal(RecorderStep.Waiting, r.Key(VkF10, 0x44, _cas));
    }

    [Fact]
    public void QuitCancelsTheRecordingWithoutResumingTheHotkeys()
    {
        var r = Recorder();
        r.Start();
        r.CancelForQuit();
        r.Cancel();
        Assert.False(r.Recording);
        Assert.Equal(["pause"], _calls);
        Assert.Equal(["Recording shortcut"], _announcer.Said);
    }

    [Fact]
    public void RecordingPausesAndResumesAllHotkeys()
    {
        var launcher = new FakeRegistrar();
        var center = new HotKeyCenter(launcher, new FakeLayout());
        _ = center.Apply("\"alt+Space\"");
        var ids = new IdRegistrars();
        var commands = new CommandHotKeys(ids.For, new FakeLayout());
        commands.Apply([("ctrl+alt+shift+F9", "commands:system.screen_saver")]);
        var r = new ShortcutRecorder(() => { center.Pause(); commands.Pause(); }, () => { center.Resume(); commands.Resume(); }, _announcer);
        r.Start();
        Assert.Null(center.Registered);
        Assert.Empty(commands.Ids);
        _ = r.Key(VkEscape, 0x01, HotKeyModifiers.None);
        Assert.NotNull(center.Registered);
        Assert.Single(commands.Ids);
        Assert.Equal(["Recording shortcut", "Recording cancelled"], _announcer.Said);
    }

    [Fact]
    public void NoReRegistrationWhilePaused()
    {
        var launcher = new FakeRegistrar();
        var center = new HotKeyCenter(launcher, new FakeLayout());
        _ = center.Apply("\"alt+Space\"");
        center.Pause();
        launcher.Calls.Clear();
        _ = center.Apply("\"ctrl+alt+shift+F10\"");
        _ = center.Apply("\"ctrl+alt+shift+F11\"");
        Assert.Empty(launcher.Calls);
        _ = center.Resume();
        Assert.Equal(["register 4007 7A"], launcher.Calls);
    }

    [Fact]
    public void HandEditedReservedComboIsNotRegistered()
    {
        var registrar = new FakeRegistrar();
        var center = new HotKeyCenter(registrar, new FakeLayout(), c => ComboRules.Refusal(c, LauncherKeys.Reserved, null));
        Assert.Equal(HotKeyOutcome.Refused, center.Apply("\"ctrl+KeyV\""));
        Assert.Empty(registrar.Calls);
        Assert.Equal(ComboRules.ReservedText, center.StatusText);
        var ids = new IdRegistrars();
        var commands = new CommandHotKeys(ids.For, new FakeLayout(), c => ComboRules.Refusal(c, [], null));
        commands.Apply([("ctrl+KeyC", "apps:paint")]);
        Assert.Empty(ids.Calls);
        Assert.Equal(ComboRules.ReservedText, commands.StateOf("apps:paint")!.StatusText);
    }

    [Fact]
    public void ScreenReaderLabelsAndAnnouncements()
    {
        var r = Recorder();
        r.Start();
        _ = r.Key(VkF10, 0x44, _cas);
        Assert.Equal(["Recording shortcut"], _announcer.Said);
        r.Finish(true);
        Assert.Equal(["Recording shortcut", "Shortcut set"], _announcer.Said);
        Assert.DoesNotContain(_announcer.Said, s => s.Contains("F10", StringComparison.Ordinal));
        var items = Entries.Calculator.Select(e => PanelAction.From(e, null)).ToList();
        Assert.Equal("Paste, Control Enter", items[1].AccessibleName);
    }
}
