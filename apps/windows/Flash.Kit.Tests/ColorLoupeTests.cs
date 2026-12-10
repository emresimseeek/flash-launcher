using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class ColorLoupeTests
{
    [Fact]
    public void ColorFormats_ConvertHexRgbHslCssVarAndColorRefAccurately()
    {
        var champagne = new RgbColor(214, 207, 194);
        Assert.Equal("#D6CFC2", champagne.FormatHex());
        Assert.Equal("rgb(214, 207, 194)", champagne.FormatRgb());
        Assert.Equal("--accent: #D6CFC2;", champagne.FormatCssVar("accent"));
        Assert.Equal(champagne, RgbColor.FromColorRef(champagne.ToColorRef()));

        var pureRed = new RgbColor(255, 0, 0);
        Assert.Equal("hsl(0, 100%, 50%)", pureRed.FormatHsl());

        var pureGreen = new RgbColor(0, 255, 0);
        Assert.Equal("hsl(120, 100%, 50%)", pureGreen.FormatHsl());

        var pureBlue = new RgbColor(0, 0, 255);
        Assert.Equal("hsl(240, 100%, 50%)", pureBlue.FormatHsl());

        var neutralGray = new RgbColor(128, 128, 128);
        Assert.Equal("hsl(0, 0%, 50%)", neutralGray.FormatHsl());
    }

    [Fact]
    public void WcagContrast_MatchesW3cSpecAcrossAllFourLevels()
    {
        var black = new RgbColor(0, 0, 0);
        var white = new RgbColor(255, 255, 255);

        var maxContrast = ColorLoupeModel.EvaluateWcag(black, white);
        Assert.Equal(21.0, maxContrast.Ratio, precision: 2);
        Assert.Equal(WcagLevel.Aaa, maxContrast.Level);
        Assert.Equal("21.00:1 AAA", maxContrast.FormatLine());

        var aa = ColorLoupeModel.EvaluateWcag(new RgbColor(118, 118, 118), white);
        Assert.Equal(WcagLevel.Aa, aa.Level);
        Assert.InRange(aa.Ratio, 4.5, 5.0);

        var aaLarge = ColorLoupeModel.EvaluateWcag(new RgbColor(148, 148, 148), white);
        Assert.Equal(WcagLevel.AaLarge, aaLarge.Level);
        Assert.InRange(aaLarge.Ratio, 3.0, 4.5);

        var fail = ColorLoupeModel.EvaluateWcag(new RgbColor(180, 180, 180), white);
        Assert.Equal(WcagLevel.Fail, fail.Level);
        Assert.True(fail.Ratio < 3.0);
    }

    [Fact]
    public void HistoryPinSwapAndFormatCycle_MaintainStateCorrectly()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();

        Assert.True(model.Toggle(driver));
        Assert.True(model.IsActive);
        Assert.Equal(1, driver.StartCalls);

        Assert.Equal(LoupeFormat.Rgb, model.CycleFormat(driver));
        Assert.Equal(LoupeFormat.Hsl, model.CycleFormat(driver));
        Assert.Equal(LoupeFormat.Hex, model.CycleFormat(driver));

        for (var i = 0; i < 10; i++)
        {
            model.UpdateSample(new RgbColor((byte)(i * 20), 10, 20));
            _ = model.PickActiveColor(driver);
        }

        Assert.Equal(ColorLoupeMetrics.MaxHistory, model.History.Count);
        Assert.Equal(new RgbColor(180, 10, 20), model.History[0]);

        // Re-picking an existing color deduplicates and promotes it to index 0.
        model.UpdateSample(new RgbColor(100, 10, 20));
        Assert.Equal("#640A14", model.PickActiveColor(driver));
        Assert.Equal(ColorLoupeMetrics.MaxHistory, model.History.Count);
        Assert.Equal(new RgbColor(100, 10, 20), model.History[0]);

        // Pin foreground and compare against live active color, then pin background and swap.
        model.UpdateSample(new RgbColor(0, 0, 0));
        model.PinActiveColor(driver);
        model.UpdateSample(new RgbColor(255, 255, 255));
        var liveWcag = model.CurrentContrast();
        Assert.NotNull(liveWcag);
        Assert.Equal(WcagLevel.Aaa, liveWcag.Value.Level);

        model.PinActiveColor(driver);
        Assert.Equal(new RgbColor(0, 0, 0), model.PinnedForeground);
        Assert.Equal(new RgbColor(255, 255, 255), model.PinnedBackground);

        model.SwapPinned(driver);
        Assert.Equal(new RgbColor(255, 255, 255), model.PinnedForeground);
        Assert.Equal(new RgbColor(0, 0, 0), model.PinnedBackground);

        model.Shutdown(driver);
        Assert.False(model.IsActive);
        Assert.True(driver.StopCalls > 0);
    }

    [Fact]
    public void BoundsAndActions_StayWithinWorkAreaAndMatchShortcuts()
    {
        var workArea = new ColorLoupeBounds(0, 0, 1920, 1080);
        var normal = ColorLoupeModel.ComputeLoupeBounds(400, 300, workArea);
        Assert.Equal(424, normal.X);
        Assert.Equal(324, normal.Y);

        var bottomRight = ColorLoupeModel.ComputeLoupeBounds(1900, 1060, workArea);
        Assert.True(bottomRight.X + bottomRight.Width <= 1920);
        Assert.True(bottomRight.Y + bottomRight.Height <= 1080);

        var actions = ColorLoupeAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(ColorLoupeActionKind.Toggle, ColorLoupeAction.Match(actions[0]));
        Assert.Equal('C', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(ColorLoupeActionKind.CycleFormat, ColorLoupeAction.Match(actions[1]));
        Assert.Equal(ColorLoupeActionKind.SwapPinned, ColorLoupeAction.Match(actions[2]));
    }

    [Fact]
    public void PrimaryClick_PicksTheColourUnderThePressOnRelease()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));
        model.UpdateSample(new RgbColor(1, 2, 3));

        Assert.Equal(ColorLoupeOutcome.HoldPointer, model.Handle(ColorLoupeInput.PrimaryPress, driver).Outcome);
        Assert.False(model.SamplesLive);
        // The hand drifts between press and release; the press position wins.
        model.UpdateSample(new RgbColor(9, 9, 9));
        Assert.Equal(0, driver.StopCalls);

        var released = model.Handle(ColorLoupeInput.PrimaryRelease, driver);
        Assert.Equal(ColorLoupeOutcome.Picked, released.Outcome);
        Assert.Equal("#010203", released.PickedText);
        Assert.False(model.IsActive);
        Assert.Equal(1, driver.StopCalls);
        Assert.Equal(new RgbColor(1, 2, 3), model.History[0]);
    }

    [Fact]
    public void ReleaseWithoutItsPress_IsIgnored()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));

        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.PrimaryRelease, driver).Outcome);
        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.SecondaryRelease, driver).Outcome);
        Assert.True(model.IsActive);
        Assert.True(model.SamplesLive);
        Assert.Empty(model.History);
    }

    [Fact]
    public void SecondaryClick_CancelsOnReleaseWithoutPicking()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));

        Assert.Equal(ColorLoupeOutcome.HoldPointer, model.Handle(ColorLoupeInput.SecondaryPress, driver).Outcome);
        Assert.True(model.IsActive);
        Assert.Equal(ColorLoupeOutcome.Cancelled, model.Handle(ColorLoupeInput.SecondaryRelease, driver).Outcome);
        Assert.False(model.IsActive);
        Assert.Empty(model.History);
        Assert.Equal(1, driver.StopCalls);
    }

    [Fact]
    public void CaptureLostDuringPress_EndsTheLoupe()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));
        _ = model.Handle(ColorLoupeInput.PrimaryPress, driver);

        Assert.Equal(ColorLoupeOutcome.Cancelled, model.Handle(ColorLoupeInput.CaptureLost, driver).Outcome);
        Assert.False(model.IsActive);
        Assert.Empty(model.History);
        Assert.Equal(1, driver.StopCalls);
    }

    [Fact]
    public void CaptureLostWithoutPress_KeepsTheLoupe()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));

        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.CaptureLost, driver).Outcome);
        Assert.True(model.IsActive);
        Assert.Equal(0, driver.StopCalls);
    }

    [Fact]
    public void Deactivation_EndsTheLoupe()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));

        Assert.Equal(ColorLoupeOutcome.Cancelled, model.Handle(ColorLoupeInput.Deactivated, driver).Outcome);
        Assert.False(model.IsActive);
        Assert.Equal(1, driver.StopCalls);
    }

    [Fact]
    public void TeardownEchoes_AfterAPick_StayOnePickAndOneStop()
    {
        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));
        _ = model.Handle(ColorLoupeInput.PrimaryPress, driver);
        Assert.Equal(ColorLoupeOutcome.Picked, model.Handle(ColorLoupeInput.PrimaryRelease, driver).Outcome);

        // Releasing capture and destroying the windows send these back into the same procedure.
        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.CaptureLost, driver).Outcome);
        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.Deactivated, driver).Outcome);
        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.PickKey, driver).Outcome);
        Assert.Single(model.History);
        Assert.Equal(1, driver.StopCalls);
    }

    [Fact]
    public void Keys_MapToPickPinFormatAndCancel()
    {
        Assert.Equal(ColorLoupeInput.PickKey, ColorLoupeModel.InputForKey(0x0D));
        Assert.Equal(ColorLoupeInput.PickKey, ColorLoupeModel.InputForKey(0x43));
        Assert.Equal(ColorLoupeInput.PinKey, ColorLoupeModel.InputForKey(0x50));
        Assert.Equal(ColorLoupeInput.FormatKey, ColorLoupeModel.InputForKey(0x09));
        Assert.Equal(ColorLoupeInput.CancelKey, ColorLoupeModel.InputForKey(0x1B));
        Assert.Null(ColorLoupeModel.InputForKey(0x41));

        var driver = new FakeDriver();
        var model = new ColorLoupeModel();
        Assert.True(model.Start(driver));
        Assert.Equal(ColorLoupeOutcome.FormatChanged, model.Handle(ColorLoupeInput.FormatKey, driver).Outcome);
        Assert.Equal(LoupeFormat.Rgb, model.Format);
        Assert.Equal(ColorLoupeOutcome.Pinned, model.Handle(ColorLoupeInput.PinKey, driver).Outcome);
        Assert.NotNull(model.PinnedForeground);
        Assert.Equal(ColorLoupeOutcome.Cancelled, model.Handle(ColorLoupeInput.CancelKey, driver).Outcome);
        Assert.False(model.IsActive);
    }

    [Fact]
    public void ActivationMovingToTheLoupesOwnWindows_IsNotALoss()
    {
        const nint surface = 100;
        const nint loupe = 200;
        Assert.False(ColorLoupeModel.IsLostActivation(surface, surface, loupe));
        Assert.False(ColorLoupeModel.IsLostActivation(loupe, surface, loupe));
        Assert.True(ColorLoupeModel.IsLostActivation(300, surface, loupe));
        Assert.True(ColorLoupeModel.IsLostActivation(0, surface, loupe));
    }

    [Fact]
    public void FailedStart_ReleasesWhatItCreatedAndStaysInactive()
    {
        // The driver refuses when its sampling timer cannot be created.
        var driver = new FakeDriver { StartSucceeds = false };
        var model = new ColorLoupeModel();

        Assert.False(model.Toggle(driver));
        Assert.False(model.IsActive);
        Assert.Equal(1, driver.StopCalls);
        Assert.Equal(ColorLoupeOutcome.None, model.Handle(ColorLoupeInput.PickKey, driver).Outcome);

        // The next toggle tries to start again instead of treating the loupe as open.
        driver.StartSucceeds = true;
        Assert.True(model.Toggle(driver));
        Assert.Equal(2, driver.StartCalls);
    }

    private sealed class FakeDriver : IColorLoupeDriver
    {
        public bool StartSucceeds { get; set; } = true;

        public int StartCalls { get; private set; }

        public int RefreshCalls { get; private set; }

        public int StopCalls { get; private set; }

        public bool StartLoupe()
        {
            StartCalls++;
            return StartSucceeds;
        }

        public void RefreshDisplay() => RefreshCalls++;

        public void StopLoupe() => StopCalls++;
    }
}
