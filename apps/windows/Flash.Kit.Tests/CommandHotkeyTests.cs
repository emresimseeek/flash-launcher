using Flash.Kit.HotKey;

namespace Flash.Kit.Tests;

public sealed class CommandHotkeyTests
{
    private readonly IdRegistrars _ids = new();

    private CommandHotKeys Hotkeys() => new(_ids.For, new FakeLayout());

    private static readonly (string, string)[] _two = [("ctrl+alt+shift+F9", "commands:system.screen_saver"), ("ctrl+alt+shift+F8", "commands:system.sleep_displays")];

    [Fact]
    public void EachRegistrationGetsItsOwnId()
    {
        var h = Hotkeys();
        h.Apply(_two);
        Assert.Equal(["register 2 78", "register 3 77"], _ids.Calls);
        Assert.Equal([2, 3], h.Ids.Order());
    }

    [Fact]
    public void DispatchIsById()
    {
        var h = Hotkeys();
        h.Apply(_two);
        Assert.Equal("ctrl+alt+shift+F9", h.Dispatch(2));
        Assert.Equal("ctrl+alt+shift+F8", h.Dispatch(3));
        Assert.Null(h.Dispatch(1));
        Assert.Null(h.Dispatch(99));
    }

    [Fact]
    public void CommandHotkeysReRegisterAsADiff()
    {
        var h = Hotkeys();
        h.Apply(_two);
        _ids.Calls.Clear();
        h.Apply([("ctrl+alt+shift+F9", "commands:system.screen_saver"), ("ctrl+alt+shift+F7", "commands:system.lock")]);
        Assert.Equal(["unregister 3", "register 4 76"], _ids.Calls);
    }

    [Fact]
    public void TakenMarksTheRowAndCountsInTheTray()
    {
        _ids.ErrorByVk["78"] = HotKeyCenter.ErrorHotkeyAlreadyRegistered;
        var h = Hotkeys();
        h.Apply(_two);
        Assert.Equal(1, h.TakenCount);
        Assert.Equal("Used by another app", h.StateOf("commands:system.screen_saver")!.StatusText);
        _ids.ErrorByVk["78"] = 5;
        h.ReRegisterAll();
        Assert.Equal("could not be registered (error 5)", h.StateOf("commands:system.screen_saver")!.StatusText);
    }

    [Fact]
    public void ResumeReRegisters()
    {
        var h = Hotkeys();
        h.Apply(_two);
        h.Pause();
        Assert.Empty(h.Ids);
        h.Apply(_two);
        Assert.Empty(h.Ids);
        h.Resume();
        Assert.Equal(2, h.Ids.Count);
    }

    [Fact]
    public void PauseAndResumeRestoreOnFailure()
    {
        var h = Hotkeys();
        h.Apply(_two);
        h.Pause();
        _ids.Errors.Enqueue(HotKeyCenter.ErrorHotkeyAlreadyRegistered);
        h.Resume();
        Assert.Equal(HotKeyOutcome.Taken, h.StateOf("commands:system.screen_saver")!.Outcome);
        Assert.Equal(HotKeyOutcome.Registered, h.StateOf("commands:system.sleep_displays")!.Outcome);
    }

    [Fact]
    public void FailedCommandComboChangeKeepsThePrevious()
    {
        var h = Hotkeys();
        h.Apply([("ctrl+alt+shift+F9", "commands:system.screen_saver")]);
        _ids.ErrorByVk["79"] = HotKeyCenter.ErrorHotkeyAlreadyRegistered;
        h.Apply([("ctrl+alt+shift+F10", "commands:system.screen_saver")]);
        var state = h.StateOf("commands:system.screen_saver")!;
        Assert.Equal("ctrl+alt+shift+F9", state.Held!.Canonical);
        Assert.Equal("Used by another app; Flash kept Ctrl+Alt+Shift+F9", state.StatusText);
        Assert.Equal("ctrl+alt+shift+F10", h.Dispatch(h.Ids.Single()));

        var fresh = Hotkeys();
        fresh.Apply([("ctrl+alt+shift+F10", "commands:system.lock")]);
        Assert.Empty(fresh.Ids);
    }

    [Fact]
    public void KeptComboFiresTheItemThroughTheCombosTheCoreHolds()
    {
        var h = Hotkeys();
        h.Apply([("ctrl+alt+shift+F9", "commands:system.screen_saver")]);
        _ids.ErrorByVk["79"] = HotKeyCenter.ErrorHotkeyAlreadyRegistered;
        h.Apply([("ctrl+alt+shift+F10", "commands:system.screen_saver")]);
        Assert.Equal("ctrl+alt+shift+F10", h.Dispatch(h.Ids.Single()));

        h.Apply([("alt+ctrl+F10", "commands:system.screen_saver")]);
        Assert.Equal(HotKeyOutcome.Invalid, h.StateOf("commands:system.screen_saver")!.Outcome);
        Assert.Equal("alt+ctrl+F10", h.Dispatch(h.Ids.Single()));
    }

    [Fact]
    public void LayoutChangeReRegistersCommandHotkeys()
    {
        var layout = new FakeLayout();
        var h = new CommandHotKeys(_ids.For, layout);
        h.Apply([("ctrl+alt+KeyA", "apps:paint")]);
        Assert.Equal("register 2 41", _ids.Calls[^1]);
        layout.Map[0x1E] = 0x51;
        h.ReRegisterAll();
        Assert.Equal("register 3 51", _ids.Calls[^1]);
    }

    [Fact]
    public void IdsStayInTheDocumentedRange()
    {
        var h = Hotkeys();
        for (var i = 0; i < 200; i++)
        {
            h.Apply([("ctrl+alt+shift+F9", "commands:a"), (i % 2 == 0 ? "ctrl+alt+shift+F8" : "ctrl+alt+shift+F7", "commands:b")]);
        }
        Assert.All(h.Ids, id => Assert.InRange(id, CommandHotKeys.FirstId, CommandHotKeys.LastId));
        Assert.Equal(0xBFFE, CommandHotKeys.LastId);
        Assert.DoesNotContain(1, h.Ids);
    }
}
