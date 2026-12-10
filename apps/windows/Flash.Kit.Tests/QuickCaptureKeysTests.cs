using Flash.Kit.QuickCapture;

namespace Flash.Kit.Tests;

public sealed class QuickCaptureKeysTests
{
    private static readonly QuickCaptureModifiers _none = default;
    private static readonly QuickCaptureModifiers _ctrl = new(IsCtrl: true, IsShift: false, IsAlt: false);
    private static readonly QuickCaptureModifiers _ctrlShift = new(IsCtrl: true, IsShift: true, IsAlt: false);
    private static readonly QuickCaptureModifiers _altGr = new(IsCtrl: true, IsShift: false, IsAlt: true);
    private static readonly QuickCaptureModifiers _shift = new(IsCtrl: false, IsShift: true, IsAlt: false);

    [Theory]
    [InlineData(0x1B, QuickCaptureAction.Close)]
    [InlineData(0x0D, QuickCaptureAction.Copy)]
    public void EscapeClosesAndEnterCopies(uint key, QuickCaptureAction action) =>
        Assert.Equal(new QuickCaptureIntent(QuickCaptureIntentKind.Action) { Action = action }, QuickCaptureKeys.ForKey(key, _none));

    [Theory]
    [InlineData(0x43, QuickCaptureAction.Copy)]
    [InlineData(0x53, QuickCaptureAction.Save)]
    [InlineData(0x50, QuickCaptureAction.Pin)]
    [InlineData(0x4F, QuickCaptureAction.Ocr)]
    public void CtrlLettersRunTheActions(uint key, QuickCaptureAction action) =>
        Assert.Equal(new QuickCaptureIntent(QuickCaptureIntentKind.Action) { Action = action }, QuickCaptureKeys.ForKey(key, _ctrl));

    [Fact]
    public void CtrlASelectsAllAndCtrlZUndoesWithShiftRedoing()
    {
        Assert.Equal(QuickCaptureIntentKind.SelectAll, QuickCaptureKeys.ForKey(0x41, _ctrl)?.Kind);
        Assert.Equal(QuickCaptureIntentKind.Undo, QuickCaptureKeys.ForKey(0x5A, _ctrl)?.Kind);
        Assert.Equal(QuickCaptureIntentKind.Redo, QuickCaptureKeys.ForKey(0x5A, _ctrlShift)?.Kind);
    }

    [Fact]
    public void AltGrAndPlainLettersAreLeftToTheTypedCharacter()
    {
        Assert.Null(QuickCaptureKeys.ForKey(0x43, _altGr));
        Assert.Null(QuickCaptureKeys.ForKey(0x43, _none));
        Assert.Null(QuickCaptureKeys.ForKey(0x25, _ctrl));
    }

    [Theory]
    [InlineData(0x25, false, -1, 0)]
    [InlineData(0x27, false, 1, 0)]
    [InlineData(0x26, false, 0, -1)]
    [InlineData(0x28, false, 0, 1)]
    [InlineData(0x25, true, -10, 0)]
    [InlineData(0x26, true, 0, -10)]
    public void ArrowsNudgeWithShiftForTen(uint key, bool isShift, double dx, double dy)
    {
        var intent = QuickCaptureKeys.ForKey(key, isShift ? _shift : _none);
        Assert.Equal(new QuickCaptureIntent(QuickCaptureIntentKind.Nudge) { Dx = dx, Dy = dy }, intent);
    }

    [Theory]
    [InlineData('1', QuickCaptureTool.Pen)]
    [InlineData('p', QuickCaptureTool.Pen)]
    [InlineData('2', QuickCaptureTool.Line)]
    [InlineData('L', QuickCaptureTool.Line)]
    [InlineData('3', QuickCaptureTool.Arrow)]
    [InlineData('4', QuickCaptureTool.Rectangle)]
    [InlineData('r', QuickCaptureTool.Rectangle)]
    [InlineData('5', QuickCaptureTool.Marker)]
    [InlineData('h', QuickCaptureTool.Marker)]
    [InlineData('6', QuickCaptureTool.Text)]
    [InlineData('t', QuickCaptureTool.Text)]
    [InlineData('7', QuickCaptureTool.Blur)]
    [InlineData('b', QuickCaptureTool.Blur)]
    [InlineData('v', QuickCaptureTool.Select)]
    public void ToolKeysAreTheMacs(char character, QuickCaptureTool tool) =>
        Assert.Equal(new QuickCaptureIntent(QuickCaptureIntentKind.Tool) { Tool = tool }, QuickCaptureKeys.ForCharacter(character));

    [Fact]
    public void OtherCharactersSelectAllCycleInkAndChangeThickness()
    {
        Assert.Equal(QuickCaptureIntentKind.SelectAll, QuickCaptureKeys.ForCharacter('a')?.Kind);
        Assert.Equal(QuickCaptureIntentKind.CycleInk, QuickCaptureKeys.ForCharacter('c')?.Kind);
        Assert.Equal(-QuickCaptureLimits.ThicknessStep, QuickCaptureKeys.ForCharacter('[')?.Amount);
        Assert.Equal(QuickCaptureLimits.ThicknessStep, QuickCaptureKeys.ForCharacter(']')?.Amount);
        Assert.Null(QuickCaptureKeys.ForCharacter('x'));
    }
}
