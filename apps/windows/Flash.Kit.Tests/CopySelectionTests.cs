using Flash.Kit.Paste;

namespace Flash.Kit.Tests;

/// <summary>The selection copy fallback: Ctrl+C into a saved clipboard, the text read, the clipboard given back,
/// and nothing kept by the history while the copy is in flight.</summary>
public sealed class CopySelectionTests
{
    private static (PasteService Paste, FakeClipboard Io, FakeInjector Input, ClockedTimers Clock) Service()
    {
        var clock = new ClockedTimers();
        var io = new FakeClipboard();
        var input = new FakeInjector(clock);
        var front = new FakeFront(clock) { Before = FrontKind.App, AppAt = TimeSpan.Zero };
        return (new PasteService(io, input, front, clock, () => clock.Now, () => { }, _ => { }), io, input, clock);
    }

    [Fact]
    public void TheSelectionIsReadAndTheClipboardGivenBack()
    {
        var (paste, io, input, clock) = Service();
        io.UserCopies("mine");
        string? copied = "unset";
        paste.CopySelection(text => copied = text);

        var keys = Assert.Single(input.Sent).Strokes;
        Assert.Equal([VirtualKeys.Control, 0x43, 0x43, VirtualKeys.Control], keys.Select(k => k.VirtualKey));
        Assert.True(paste.Own.Guarding);
        Assert.True(paste.Own.IsOwn(io.Sequence() + 1));

        // The app answers the Ctrl+C a moment later.
        io.UserCopies("the selected words");
        clock.AdvanceMs(20);

        Assert.Equal("the selected words", copied);
        Assert.Equal("mine", io.Text());
        Assert.False(paste.Own.Guarding);
        Assert.True(paste.Own.IsOwn(io.Sequence()));
    }

    [Fact]
    public void NothingSelectedLeavesTheClipboardAlone()
    {
        var (paste, io, _, clock) = Service();
        io.UserCopies("mine");
        string? copied = "unset";
        paste.CopySelection(text => copied = text);
        clock.Advance(PasteService.CopyLimit + TimeSpan.FromMilliseconds(20));

        Assert.Null(copied);
        Assert.Equal("mine", io.Text());
        Assert.False(paste.Own.Guarding);
    }

    [Fact]
    public void HeldModifiersAreReleasedBeforeTheCopy()
    {
        var (paste, io, input, clock) = Service();
        input.Held.Add(VirtualKeys.Alt);
        input.ReleaseAt = TimeSpan.MaxValue;
        paste.CopySelection(_ => { });
        clock.Advance(PasteService.ModifierLimit + TimeSpan.FromMilliseconds(20));

        var keys = Assert.Single(input.Sent).Strokes;
        Assert.Equal(new KeyStroke(VirtualKeys.Alt, Up: true), keys[0]);
        _ = io;
    }
}
