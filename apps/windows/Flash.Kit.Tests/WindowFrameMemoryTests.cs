using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

public sealed class WindowFrameMemoryTests
{
    private static readonly PixelRect _screen = new(0, 0, 1920, 1040);
    private static readonly LogicalSize _minimum = new(600, 400);

    [Fact]
    public void AStoredFrameComesBackUnderItsWindowsName()
    {
        var store = new MemoryStore();
        Assert.Null(WindowFrameMemory.Load(store, "FlashNotesWindow"));
        WindowFrameMemory.Save(store, "FlashNotesWindow", new PixelRect(-1200, 40, 900, 640), 1.25);
        Assert.Equal("-1200,40,900,640,1.25", store.Get("window.frame.FlashNotesWindow"));
        Assert.Equal(new SavedFrame(new PixelRect(-1200, 40, 900, 640), 1.25), WindowFrameMemory.Load(store, "FlashNotesWindow"));
        Assert.Null(WindowFrameMemory.Load(store, "OtherWindow"));
    }

    [Fact]
    public void AnEmptyFrameIsNotStored()
    {
        var store = new MemoryStore();
        WindowFrameMemory.Save(store, "FlashNotesWindow", new PixelRect(10, 10, 0, 300), 1);
        WindowFrameMemory.Save(store, "FlashNotesWindow", new PixelRect(10, 10, 300, 300), 0);
        Assert.Null(store.Get("window.frame.FlashNotesWindow"));
    }

    [Theory]
    [InlineData("")]
    [InlineData("1,2,3,4")]
    [InlineData("1,2,3,4,1,5")]
    [InlineData("a,2,3,4,1")]
    [InlineData("1,2,0,4,1")]
    [InlineData("1,2,300,-4,1")]
    [InlineData("1.5,2,300,400,1")]
    [InlineData("1,2,300,400,0")]
    [InlineData("1,2,300,400,-1")]
    public void AnUnreadableFrameIsIgnored(string value) => Assert.Null(WindowFrameMemory.Parse(value));

    [Fact]
    public void AFrameThatFitsStaysWhereTheUserLeftIt()
    {
        var frame = new PixelRect(300, 120, 900, 640);
        Assert.Equal(frame, WindowFrameMemory.Fit(frame, _screen, 600, 400));
        Assert.Equal(frame, WindowFrameMemory.Place(new SavedFrame(frame, 1), new MonitorArea(_screen, 1), _minimum));
    }

    [Theory]
    // Off the right and bottom edges: moved back in, size kept.
    [InlineData("1500,900,900,640,1", "1020,400,900,640")]
    // From a monitor that is gone, far to the left and above.
    [InlineData("-2500,-800,900,640,1", "0,0,900,640")]
    // Larger than the screen: shrunk to the work area.
    [InlineData("-10,-10,2500,1400,1", "0,0,1920,1040")]
    // Smaller than the window allows: grown to the minimum.
    [InlineData("100,100,200,100,1", "100,100,600,400")]
    public void AFrameOffTheScreenIsPulledInsideTheWorkArea(string saved, string shown)
    {
        var placed = WindowFrameMemory.Place(WindowFrameMemory.Parse(saved)!.Value, new MonitorArea(_screen, 1), _minimum);
        Assert.Equal(shown, $"{placed.X},{placed.Y},{placed.Width},{placed.Height}");
    }

    [Fact]
    public void ASecondMonitorsWorkAreaIsHonoured()
    {
        var right = new MonitorArea(new PixelRect(1920, 0, 2560, 1400), 1);
        Assert.Equal(new PixelRect(3580, 760, 900, 640), WindowFrameMemory.Place(new SavedFrame(new PixelRect(4000, 900, 900, 640), 1), right, _minimum));
    }

    // A frame saved at 100% shows at the same size in device-independent units on a 150% monitor, and back.
    [Fact]
    public void AFrameKeepsItsSizeAcrossMonitorScales()
    {
        var hiDpi = new MonitorArea(new PixelRect(0, 0, 3840, 2100), 1.5);
        Assert.Equal(new PixelRect(100, 100, 1350, 960), WindowFrameMemory.Place(new SavedFrame(new PixelRect(100, 100, 900, 640), 1), hiDpi, _minimum));
        Assert.Equal(new PixelRect(100, 100, 900, 640), WindowFrameMemory.Place(new SavedFrame(new PixelRect(100, 100, 1350, 960), 1.5), new MonitorArea(_screen, 1), _minimum));
    }

    // The minimum is the window's in device-independent units, so on a 200% monitor it is twice the pixels.
    [Fact]
    public void TheMinimumUsesTheTargetMonitorsScale()
    {
        var doubled = new MonitorArea(new PixelRect(0, 0, 3840, 2100), 2);
        Assert.Equal(new PixelRect(0, 0, 1200, 800), WindowFrameMemory.Place(new SavedFrame(new PixelRect(0, 0, 500, 300), 2), doubled, _minimum));
    }
}
