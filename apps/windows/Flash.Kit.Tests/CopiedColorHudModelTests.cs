using Flash.Design;
using Flash.Kit.Display;
using Flash.Kit.Launcher;

namespace Flash.Kit.Tests;

/// <summary>The floating HUD that confirms a colour the loupe copied.</summary>
public sealed class CopiedColorHudModelTests
{
    private readonly FakeTimers _timers = new();
    private readonly CopiedColorHudModel _hud;
    private int _changes;

    public CopiedColorHudModelTests()
    {
        _hud = new CopiedColorHudModel(_timers);
        _hud.Changed += () => _changes++;
    }

    [Fact]
    public void ACopiedColourShowsItsSwatchAndTheCopiedText()
    {
        _hud.Show(new RgbColor(0x12, 0xAB, 0xEF), "#12ABEF");

        Assert.True(_hud.IsShown);
        Assert.Equal(new RgbColor(0x12, 0xAB, 0xEF), _hud.Color);
        Assert.Equal("Copied #12ABEF", _hud.Line);
        Assert.Equal(1, _changes);
        Assert.Equal(CopiedColorHudModel.DismissDelay, Assert.Single(_timers.Live).Delay);
    }

    [Fact]
    public void ItDismissesItselfAfterTheDelay()
    {
        _hud.Show(new RgbColor(1, 2, 3), "#010203");

        _timers.FireAll();

        Assert.False(_hud.IsShown);
        Assert.Equal(2, _changes);
    }

    [Fact]
    public void ASecondCopyRestartsTheDelay()
    {
        _hud.Show(new RgbColor(1, 2, 3), "#010203");
        var first = Assert.Single(_timers.Live);

        _hud.Show(new RgbColor(4, 5, 6), "#040506");

        Assert.True(first.Cancelled);
        Assert.Single(_timers.Live);
        Assert.Equal("Copied #040506", _hud.Line);
    }

    [Fact]
    public void DismissHidesAndCancelsTheTimer()
    {
        _hud.Show(new RgbColor(1, 2, 3), "#010203");

        _hud.Dismiss();

        Assert.False(_hud.IsShown);
        Assert.Empty(_timers.Live);
        _hud.Dismiss();
        Assert.Equal(2, _changes);
    }

    [Fact]
    public void TheHudSitsTopCentreOnTheWorkAreaInTokenSizes()
    {
        var bounds = CopiedColorHudModel.Bounds(new PixelRect(100, 50, 1000, 800), 1.5);

        var width = (int)Math.Round(FlashTokens.RichUi.HudMaxWidth * 1.5);
        var height = (int)Math.Round(((2 * FlashTokens.RichUi.HudPaddingV) + FlashTokens.RichUi.BadgeHeight) * 1.5);
        Assert.Equal(new PixelRect(100 + ((1000 - width) / 2), 50 + (int)Math.Round(FlashTokens.Space.L * 1.5), width, height), bounds);
    }
}
