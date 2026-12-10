using Flash.Core;
using Flash.Kit.Actions;

namespace Flash.Kit.Tests;

/// <summary>
/// A plugin studio's text copy keeps the launcher open and says so in the panel's toast; every other copy,
/// and every other action, still hides the panel first.
/// </summary>
public sealed class PluginCopyTests
{
    private readonly FakeActionHost _host = new();
    private readonly FakePerformers _performers = new();

    private ActionExecutor Executor() => new(_host, _performers, new RecordingRunner(_ => { }), new FakeTimers());

    [Fact]
    public void APluginCopyKeepsThePanelAndShowsTheCopiedToast()
    {
        _host.InPluginSurface = true;

        Executor().Perform(new FlashAction(FlashActionKind.CopyText, "#1E90FF"), ActionOrigin.Panel);

        Assert.Equal(["copy-text #1E90FF"], _performers.Calls);
        Assert.Equal([$"toast {ActionExecutor.CopiedText} failed=False"], _host.Calls);
    }

    [Fact]
    public void ARootCopyStillHidesThePanelFirst()
    {
        Executor().Perform(new FlashAction(FlashActionKind.CopyText, "42"), ActionOrigin.Panel);

        Assert.Equal(["hide"], _host.Calls);
        Assert.Equal(["copy-text 42"], _performers.Calls);
    }

    [Fact]
    public void APluginCopyFromACommandHotkeyHides()
    {
        _host.InPluginSurface = true;

        Executor().Perform(new FlashAction(FlashActionKind.CopyText, "x"), ActionOrigin.CommandHotkey);

        Assert.Equal(["hide"], _host.Calls);
    }

    [Fact]
    public void AFailedPluginCopyShowsItsLineInTheToastWithoutAReShow()
    {
        _host.InPluginSurface = true;
        _performers.Fail = "The clipboard is busy";

        Executor().Perform(new FlashAction(FlashActionKind.CopyText, "x"), ActionOrigin.Panel);

        Assert.Equal(["toast The clipboard is busy failed=True"], _host.Calls);
    }

    [Fact]
    public void APluginPasteStillHidesThePanelFirst()
    {
        _host.InPluginSurface = true;

        Executor().Perform(new FlashAction(FlashActionKind.PasteText, "x"), ActionOrigin.Panel);

        Assert.Equal(["hide"], _host.Calls);
        Assert.Equal(["paste-text x"], _performers.Calls);
    }

    [Fact]
    public void APluginImageCopyIsNotKeptWhileItHasNoRoute()
    {
        _host.InPluginSurface = true;

        Executor().Perform(new FlashAction(FlashActionKind.CopyImage, "png\nC:\\a.png"), ActionOrigin.Panel);

        Assert.Equal(["hide"], _host.Calls);
    }
}
