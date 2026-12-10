using Flash.Core;

namespace Flash.Bridge.Tests;

public sealed class WindowsTests
{
    [Fact]
    public void WindowPlaceCommandsAndLayoutsRoundTrip()
    {
        using var scratch = new Scratch("csharp-windows");
        using var core = new Flash.Core.Core(new CoreConfig { DataDir = scratch.Path, OnEvent = _ => { }, Features = CoreFeatures.Windows | CoreFeatures.WindowLayouts });
        var screen = new WindowScreen(
            new WindowRect(0, 0, 1440, 900),
            new WindowRect(0, 25, 1440, 875),
            1.0);

        var commands = core.WindowCommands();
        Assert.Equal(18, commands.Count);
        Assert.Equal("windows:left_half", commands[0].ItemKey);

        var placed = core.WindowPlace(new WindowRequest([screen], new WindowRect(100, 100, 400, 300), 1, "left_half"));
        Assert.Equal(new WindowRect(0, 25, 720, 875), placed.Frame);

        var customId = core.AddWindowCommand(new WindowCommandSpec(
            "Left 60",
            WindowAnchor.Left,
            new WindowLength(60, WindowUnit.Percent),
            new WindowLength(100, WindowUnit.Percent)));
        Assert.Equal(19, core.WindowCommands().Count);
        core.RemoveWindowCommand(customId);
        Assert.Equal(18, core.WindowCommands().Count);

        var saved = core.SaveWindowLayout(new WindowLayoutDraft(
            "Coding",
            [screen],
            [new WindowLayoutDraftWindow("com.apple.Terminal", placed.Frame)]));
        Assert.Equal(0u, saved.Dropped);
        Assert.Equal(["Coding"], core.WindowLayouts().Select(l => l.Name));
        core.RenameWindowLayout(saved.Id, "Dev");
        Assert.Equal(["Dev"], core.WindowLayouts().Select(l => l.Name));
        core.RemoveWindowLayout(saved.Id);
        Assert.Empty(core.WindowLayouts());
    }
}
