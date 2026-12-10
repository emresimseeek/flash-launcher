using Flash.Kit.Actions;
using Flash.Kit.PinOverlay;

namespace Flash.Kit.Tests;

public sealed class PinOverlayTests
{
    [Fact]
    public void PinImageEnforcesMaxEightFifoEviction()
    {
        var model = new PinOverlayModel();
        Assert.Equal(PinOverlayMetrics.MaxCount, model.MaxCount);

        var ids = new List<Guid>();
        for (var i = 0; i < 8; i++)
        {
            var (added, evicted) = model.PinImage($"C:\\img\\pic{i}.png", 800, 600);
            Assert.Null(evicted);
            ids.Add(added.Id);
        }

        Assert.Equal(8, model.Count);

        var (ninth, evictedId) = model.PinImage("C:\\img\\pic8.png", 800, 600);
        Assert.Equal(8, model.Count);
        Assert.Equal(ids[0], evictedId);
        Assert.Null(model.Get(ids[0]));
        Assert.NotNull(model.Get(ninth.Id));
    }

    [Fact]
    public void ZoomAndResetClampWithinQuarterToFourX()
    {
        var model = new PinOverlayModel();
        var (item, _) = model.PinImage("C:\\img\\shot.png", 400, 300);
        Assert.Equal(1.0, item.Scale);
        Assert.Equal("100%", item.ScaleText);

        var zoomedOut = model.Zoom(item.Id, -10.0)!;
        Assert.Equal(PinOverlayMetrics.MinScale, zoomedOut.Scale);
        Assert.Equal("25%", zoomedOut.ScaleText);
        Assert.True(zoomedOut.ScaledWidth >= PinOverlayMetrics.MinEdge);
        Assert.True(zoomedOut.ScaledHeight >= PinOverlayMetrics.MinEdge);

        var zoomedIn = model.Zoom(item.Id, 20.0)!;
        Assert.Equal(PinOverlayMetrics.MaxScale, zoomedIn.Scale);
        Assert.Equal("400%", zoomedIn.ScaleText);

        var reset = model.ResetZoom(item.Id)!;
        Assert.Equal(1.0, reset.Scale);
        Assert.Equal("100%", reset.ScaleText);
    }

    [Fact]
    public void OpacityStepsClampAndFormatHudBadge()
    {
        var model = new PinOverlayModel();
        var (item, _) = model.PinImage("C:\\img\\shot.png", 400, 300);
        Assert.Equal("100%", item.HudBadgeText);

        var dimmed = model.StepOpacity(item.Id, -PinOverlayMetrics.OpacityStep)!;
        Assert.Equal(0.85, dimmed.Opacity, precision: 6);
        Assert.Equal("85%", dimmed.OpacityText);
        Assert.Equal("100% · 85%", dimmed.HudBadgeText);

        var floor = model.StepOpacity(item.Id, -5.0)!;
        Assert.Equal(PinOverlayMetrics.MinOpacity, floor.Opacity);

        var ceil = model.StepOpacity(item.Id, 5.0)!;
        Assert.Equal(PinOverlayMetrics.MaxOpacity, ceil.Opacity);
        Assert.Equal("100%", ceil.HudBadgeText);
    }

    [Fact]
    public void UnpinAndUnpinAllClearTrackedOverlays()
    {
        var model = new PinOverlayModel();
        var (first, _) = model.PinImage("C:\\img\\a.png", 300, 300);
        var (second, _) = model.PinImage("C:\\img\\b.png", 300, 300);
        Assert.Equal(2, model.Count);

        Assert.True(model.Unpin(first.Id));
        Assert.False(model.Unpin(first.Id));
        Assert.Equal(1, model.Count);

        var removed = model.UnpinAll();
        Assert.Equal([second.Id], removed);
        Assert.Equal(0, model.Count);
    }

    [Fact]
    public void CascadedAndResizedBoundsStayInsideWorkArea()
    {
        var work = new OverlayBounds(0, 0, 1920, 1080);
        var first = PinOverlayItem.CascadedBounds(480, 360, slotIndex: 0, work);
        var second = PinOverlayItem.CascadedBounds(480, 360, slotIndex: 1, work);
        Assert.True(second.X > first.X);
        Assert.True(second.Y > first.Y);
        Assert.True(first.X >= work.X && first.X + first.Width <= work.Width);

        var huge = PinOverlayItem.ResizedBounds(first, 4000, 3000, work);
        Assert.True(huge.X >= work.X);
        Assert.True(huge.Y >= work.Y);
        Assert.True(huge.X + huge.Width <= work.Width);
        Assert.True(huge.Y + huge.Height <= work.Height);
    }

    [Fact]
    public async Task PinOverlayActionMatchesEligibleRowsAndSyntheticEntry()
    {
        await Task.Yield();
        Assert.False(TestContext.Current.CancellationToken.IsCancellationRequested);

        var rowAction = PinOverlayAction.CreateRowAction();
        Assert.True(PinOverlayAction.IsMatch(rowAction));
        Assert.Equal("Pin to Screen", rowAction.Title);

        var validThumb = $"images/{new string('a', 64)}.png";
        Assert.True(PinOverlayAction.IsEligibleImageRow(RecordKinds.Clip, validThumb, "abc"));
        Assert.False(PinOverlayAction.IsEligibleImageRow(RecordKinds.Clip, "notepad.exe", "abc"));
        Assert.True(PinOverlayAction.IsEligibleImageRow(RecordKinds.Screenshot, "C:\\shots\\1.png", "C:\\shots\\1.png"));
        Assert.False(PinOverlayAction.IsEligibleImageRow(RecordKinds.Command, "files.search", "files.search"));
    }
}
