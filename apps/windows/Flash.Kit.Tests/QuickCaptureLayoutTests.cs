using Flash.Design;
using Flash.Kit.Launcher;
using Flash.Kit.QuickCapture;
using static Flash.Kit.Tests.CaptureImages;

namespace Flash.Kit.Tests;

public sealed class QuickCaptureLayoutTests
{
    private static readonly CaptureSize _canvas = new(1920, 1080);
    private static readonly QuickCaptureBars _bars = new(new(44, 300), new(320, 40), null, 0);

    [Fact]
    public void AMonitorLeftOfThePrimaryAt150PercentMapsToItsOwnPixels()
    {
        var screen = QuickCaptureScreen.ForDpi(new PixelRect(-2880, -200, 2880, 1620), 144);
        Assert.Equal(1.5, screen.Scale);
        Assert.Equal(1920, screen.CanvasWidth);
        Assert.Equal(1080, screen.CanvasHeight);
        Assert.Equal(new PixelRect(15, 31, 151, 75), screen.ToImage(new CaptureRect(10.2, 20.7, 100.4, 50.3)));
    }

    [Fact]
    public void AFailedDpiQueryReadsAsScaleOne() =>
        Assert.Equal(1, QuickCaptureScreen.ForDpi(new PixelRect(0, 0, 800, 600), 0).Scale);

    [Fact]
    public void TheCropStaysInsideTheImage()
    {
        var screen = new QuickCaptureScreen(new PixelRect(0, 0, 2880, 1620), 1.5);
        Assert.Equal(new PixelRect(2850, 1605, 30, 15), screen.ToImage(new CaptureRect(1900, 1070, 100, 100)));
        Assert.Equal(new PixelRect(0, 0, 1, 1), screen.ToImage(new CaptureRect(0, 0, 0.1, 0.1)));
    }

    [Theory]
    [InlineData(1.25, 2400, 1350, 12, 25, 125, 63)]
    [InlineData(1.75, 3360, 1890, 18, 35, 175, 89)]
    public void FractionalScalesFloorTheCornerAndRoundTheSize(double scale, int width, int height, int x, int y, int w, int h)
    {
        var screen = new QuickCaptureScreen(new PixelRect(0, 0, width, height), scale);
        Assert.Equal(new PixelRect(x, y, w, h), screen.ToImage(new CaptureRect(10.3, 20.5, 100.2, 50.6)));
        Assert.Equal(new PixelRect(0, 0, width, height), screen.ToImage(new CaptureRect(0, 0, screen.CanvasWidth, screen.CanvasHeight)));
    }

    [Fact]
    public void ARedactionBoxCoversEveryPixelItTouches()
    {
        var screen = new QuickCaptureScreen(new PixelRect(0, 0, 2880, 1620), 1.5);
        Assert.Equal(new PixelRect(15, 31, 2, 2), screen.Covering(new CaptureRect(10.2, 20.7, 1, 1), new PixelRect(0, 0, 2880, 1620)));
        Assert.Equal(new PixelRect(2870, 0, 10, 3), screen.Covering(new CaptureRect(1913.4, -5, 50, 7), new PixelRect(0, 0, 2880, 1620)));
    }

    [Fact]
    public void BarsTakeTheirPreferredPlacesWhenThereIsRoom()
    {
        var placement = QuickCaptureLayout.Place(new CaptureRect(100, 100, 400, 300), _canvas, _bars with { Swatches = new(200, 40), ColorButtonCenterY = 150 });
        Assert.Equal(new CapturePoint(508, 100), placement.Tools);
        Assert.Equal(new CapturePoint(180, 408), placement.Actions);
        Assert.Equal(new CapturePoint(300, 230), placement.Swatches);
    }

    [Fact]
    public void ToolsFlipLeftAndActionsFlipAboveAtTheScreenEdge()
    {
        var placement = QuickCaptureLayout.Place(new CaptureRect(1500, 700, 420, 380), _canvas, _bars);
        Assert.Equal(1448, placement.Tools.X);
        Assert.Equal(652, placement.Actions.Y);
        Assert.Null(placement.Swatches);
    }

    [Fact]
    public void AFullScreenSelectionTucksEveryBarInside()
    {
        var placement = QuickCaptureLayout.Place(new CaptureRect(0, 0, 1920, 1080), _canvas, _bars with { Swatches = new(200, 40), ColorButtonCenterY = 150 });
        // The tools strip stands on the actions strip (1030 - gap 8 - height 300) instead of covering its end.
        Assert.Equal(new CapturePoint(1866, 722), placement.Tools);
        Assert.Equal(new CapturePoint(1590, 1030), placement.Actions);
        var swatches = Assert.NotNull(placement.Swatches);
        Assert.InRange(swatches.X, QuickCaptureLayout.ScreenMargin, _canvas.Width - QuickCaptureLayout.ScreenMargin - 200);
        Assert.InRange(swatches.Y, QuickCaptureLayout.ScreenMargin, _canvas.Height - QuickCaptureLayout.ScreenMargin - 40);
    }

    [Fact]
    public void TheBadgeSitsAboveTheSelectionOrInsideAtTheTop()
    {
        var badge = new CaptureSize(150, 24);
        Assert.Equal(new CapturePoint(100, 68), QuickCaptureLayout.PlaceBadge(new CaptureRect(100, 100, 300, 200), _canvas, badge));
        Assert.Equal(new CapturePoint(100, QuickCaptureLayout.ScreenMargin), QuickCaptureLayout.PlaceBadge(new CaptureRect(100, 0, 300, 200), _canvas, badge));
    }

    [Fact]
    public void TheBadgeNamesTheSizeAndWhatHappensNext()
    {
        var model = new QuickCaptureModel();
        model.Start(1920, 1080, isInstantCopy: false);
        var pixels = new PixelRect(0, 0, 800, 600);
        Assert.Equal("800 × 600 px", QuickCaptureLayout.BadgeText(model.Snapshot(), pixels, isSelecting: true));
        Assert.Equal("800 × 600 px  ·  Double-click or Enter Copy", QuickCaptureLayout.BadgeText(model.Snapshot(), pixels, isSelecting: false));
        model.SelectTool(QuickCaptureTool.Arrow);
        Assert.Equal("800 × 600 px  ·  Arrow (3)  ·  4 pt", QuickCaptureLayout.BadgeText(model.Snapshot(), pixels, isSelecting: false));
        model.Start(1920, 1080, isInstantCopy: true);
        Assert.Equal("800 × 600 px  ·  Release to Copy", QuickCaptureLayout.BadgeText(model.Snapshot(), pixels, isSelecting: true));
    }

    [Fact]
    public void ComposePixelatesBlurBoxesAndLeavesTheFrozenFrameAlone()
    {
        var frozen = Numbered(8, 6);
        var screen = new QuickCaptureScreen(frozen.Bounds, 2);
        var blur = new QuickCaptureAnnotation(QuickCaptureMark.Blur, new[] { new CapturePoint(0, 0), new CapturePoint(2, 1) }, new(QuickCaptureInk.Crimson, 3.5));
        var pen = new QuickCaptureAnnotation(QuickCaptureMark.Pen, new[] { new CapturePoint(3, 2) }, new(QuickCaptureInk.Crimson, 3.5));
        var composed = QuickCaptureRaster.Compose(frozen, screen, new[] { blur, pen });
        var average = (byte)((0 + 1 + 2 + 3 + 8 + 9 + 10 + 11) / 8);
        Assert.Equal(average, At(composed, 0, 0)[0]);
        Assert.Equal(average, At(composed, 3, 1)[0]);
        Assert.Equal(4, At(composed, 4, 0)[0]);
        Assert.Equal(16, At(composed, 0, 2)[0]);
        Assert.Equal(0, At(frozen, 0, 0)[0]);
    }

    [Fact]
    public void ComposeTintsUnderAMarkerAtTheScreenScale()
    {
        var frozen = Solid(40, 40, 255, 255, 255);
        var screen = new QuickCaptureScreen(frozen.Bounds, 2);
        var marker = new QuickCaptureAnnotation(QuickCaptureMark.Marker, new[] { new CapturePoint(2, 10), new CapturePoint(18, 10) }, new(QuickCaptureInk.Sky, 2));
        var composed = QuickCaptureRaster.Compose(frozen, screen, new[] { marker });
        var sky = QuickCaptureInks.Rgb(QuickCaptureInk.Sky);
        var tinted = (int)Math.Round((255 * (1 - FlashTokens.QuickCapture.MarkerOpacity)) + ((sky & 0xFF) * FlashTokens.QuickCapture.MarkerOpacity));
        Assert.InRange(At(composed, 20, 20)[0], tinted - 1, tinted + 1);
        Assert.InRange(At(composed, 20, 27)[0], tinted - 1, tinted + 1);
        Assert.Equal(255, At(composed, 20, 30)[0]);
    }

    [Fact]
    public void ExportCropsAtTheScaleAndDrawsAHalfSizeLayerWhereItWasDrawn()
    {
        var frozen = Numbered(8, 6);
        var screen = new QuickCaptureScreen(frozen.Bounds, 2);
        var layer = Solid(4, 3, 0, 0, 0, 0);
        layer.Pixels[((1 * 4) + 1) * CaptureImage.BytesPerPixel] = 255;
        layer.Pixels[(((1 * 4) + 1) * CaptureImage.BytesPerPixel) + 3] = 255;
        var image = QuickCaptureRaster.Export(frozen, screen, new CaptureRect(1, 1, 2, 1), layer);
        Assert.NotNull(image);
        Assert.Equal(4, image.Width);
        Assert.Equal(2, image.Height);
        Assert.Equal(255, At(image, 0, 0)[0]);
        Assert.Equal(255, At(image, 1, 1)[0]);
        Assert.Equal(20, At(image, 2, 0)[0]);
        Assert.Null(QuickCaptureRaster.Export(frozen, screen, null, layer));
    }

    [Fact]
    public void ExportScalesALayerLargerThanTheFrameDownOntoIt()
    {
        var frozen = Numbered(8, 6);
        var screen = new QuickCaptureScreen(frozen.Bounds, 2);
        var layer = Solid(16, 12, 0, 0, 0, 0);
        var mark = ((2 * 16) + 2) * CaptureImage.BytesPerPixel;
        layer.Pixels[mark] = 255;
        layer.Pixels[mark + 3] = 255;
        var image = QuickCaptureRaster.Export(frozen, screen, new CaptureRect(0, 0, 4, 3), layer);
        Assert.NotNull(image);
        Assert.Equal(8, image.Width);
        Assert.Equal(6, image.Height);
        Assert.Equal(255, At(image, 1, 1)[0]);
        Assert.Equal(At(frozen, 2, 1), At(image, 2, 1));
        Assert.Equal(At(frozen, 7, 5), At(image, 7, 5));
    }

    [Fact]
    public void TheArrowHeadGrowsWithTheStrokeButNeverSwallowsTheShaft()
    {
        var parts = Assert.NotNull(QuickCaptureArrow.Parts(new(0, 0), new(100, 0), 3.5));
        var head = 3.5 * QuickCaptureArrow.HeadLengthPerWidth;
        Assert.Equal(new CapturePoint(100, 0), parts.Tip);
        Assert.Equal(100 - (head * QuickCaptureArrow.ShaftInset), parts.ShaftEnd.X, 6);
        Assert.Equal(head * Math.Sin(QuickCaptureArrow.WingAngle), parts.LeftWing.Y, 6);
        Assert.Equal(-head * Math.Sin(QuickCaptureArrow.WingAngle), parts.RightWing.Y, 6);

        var thin = Assert.NotNull(QuickCaptureArrow.Parts(new(0, 0), new(0, 100), 2));
        Assert.Equal(100 - (QuickCaptureArrow.MinHeadLength * QuickCaptureArrow.ShaftInset), thin.ShaftEnd.Y, 6);

        var shortArrow = Assert.NotNull(QuickCaptureArrow.Parts(new(0, 0), new(10, 0), 3.5));
        Assert.Equal(10 - (10 * QuickCaptureArrow.MaxHeadShare * QuickCaptureArrow.ShaftInset), shortArrow.ShaftEnd.X, 6);
        Assert.Null(QuickCaptureArrow.Parts(new(0, 0), new(0.3, 0), 3.5));
    }

    [Fact]
    public void TheWorkAreaIsTheMonitorWithoutTheTaskbarOnTheCanvas()
    {
        // A 2560 × 1440 monitor right of the primary at scale 1.25, its taskbar 60 physical pixels tall.
        var screen = new QuickCaptureScreen(new PixelRect(1920, 0, 2560, 1440), 1.25) { WorkArea = new PixelRect(1920, 0, 2560, 1380) };
        Assert.Equal(new CaptureRect(0, 0, 2048, 1104), screen.CanvasWorkArea);
        Assert.Equal(new CaptureRect(0, 0, 2048, 1152), (screen with { WorkArea = default }).CanvasWorkArea);
    }

    [Fact]
    public void BarsUnderASelectionAtTheBottomStayAboveTheTaskbar()
    {
        var area = new CaptureRect(0, 0, 1920, 1032);
        var bars = new QuickCaptureBars(new CaptureSize(44, 300), new CaptureSize(260, 44), null, 0);
        // The selection ends 20 px above the taskbar: the actions strip has no room below and goes above it.
        var selection = new CaptureRect(800, 600, 400, 412);
        var placement = QuickCaptureLayout.Place(selection, area, bars);
        Assert.True(placement.Actions.Y + 44 <= area.Bottom - QuickCaptureLayout.ScreenMargin);
        Assert.True(placement.Tools.Y + 300 <= area.Bottom - QuickCaptureLayout.ScreenMargin);
        Assert.Equal(selection.Y - QuickCaptureLayout.Gap - 44, placement.Actions.Y);
    }

    [Fact]
    public void BarsForAFullMonitorSelectionTuckInsideTheWorkArea()
    {
        var area = new CaptureRect(0, 40, 1920, 1000);
        var bars = new QuickCaptureBars(new CaptureSize(44, 300), new CaptureSize(260, 44), new CaptureSize(44, 200), 150);
        var placement = QuickCaptureLayout.Place(new CaptureRect(0, 0, 1920, 1080), area, bars);
        foreach (var (at, size) in new[] { (placement.Tools, new CaptureSize(44, 300)), (placement.Actions, new CaptureSize(260, 44)), (placement.Swatches!.Value, new CaptureSize(44, 200)) })
        {
            Assert.InRange(at.X, area.X + QuickCaptureLayout.ScreenMargin, area.Right - QuickCaptureLayout.ScreenMargin - size.Width);
            Assert.InRange(at.Y, area.Y + QuickCaptureLayout.ScreenMargin, area.Bottom - QuickCaptureLayout.ScreenMargin - size.Height);
        }
        // Tucked into the same corner, the tools strip stands above the actions strip, so no button is covered.
        Assert.True(placement.Tools.Y + 300 <= placement.Actions.Y - QuickCaptureLayout.Gap + 1);
    }

    [Fact]
    public void TheHintIsCentredOnTheWorkArea()
    {
        var at = QuickCaptureLayout.PlaceHint(new CaptureRect(100, 50, 1000, 600), new CaptureSize(200, 30));
        Assert.Equal(new CapturePoint(500, 50 + QuickCaptureLayout.HintTop), at);
    }
}
