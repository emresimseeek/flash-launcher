using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class DisplayInspectorTests
{
    [Fact]
    public void AspectRatioAndDpiScale_ComputeExpectedValues()
    {
        Assert.Equal("16:9", DisplayInspectorModel.ComputeAspectRatio(2560, 1440));
        Assert.Equal("16:10", DisplayInspectorModel.ComputeAspectRatio(2560, 1600));
        Assert.Equal("21:9", DisplayInspectorModel.ComputeAspectRatio(3440, 1440));
        Assert.Equal("3:2", DisplayInspectorModel.ComputeAspectRatio(3000, 2000));

        Assert.Equal(100, DisplayInspectorModel.ComputeDpiScalePercent(96));
        Assert.Equal(125, DisplayInspectorModel.ComputeDpiScalePercent(120));
        Assert.Equal(150, DisplayInspectorModel.ComputeDpiScalePercent(144));
        Assert.Equal(200, DisplayInspectorModel.ComputeDpiScalePercent(192));
    }

    [Fact]
    public void SortFormatAndReport_PlacePrimaryFirstAndIncludeFullSpecs()
    {
        var secondaryLeft = new DisplayInfo(
            0, @"\\.\DISPLAY2", "Left", 1920, 1080,
            new DisplayRect(-1920, 0, 1920, 1040),
            new DisplayRect(-1920, 0, 1920, 1080),
            60, 100, IsPrimary: false, DisplayOrientation.Landscape);
        var primary = new DisplayInfo(
            0, @"\\.\DISPLAY1", "Main", 2560, 1440,
            new DisplayRect(0, 0, 2560, 1400),
            new DisplayRect(0, 0, 2560, 1440),
            144, 125, IsPrimary: true, DisplayOrientation.Landscape);

        var sorted = DisplayInspectorModel.SortDisplays(new[] { secondaryLeft, primary });
        Assert.Equal(2, sorted.Count);
        Assert.True(sorted[0].IsPrimary);
        Assert.Equal(1, sorted[0].Index);
        Assert.Equal(2, sorted[1].Index);

        var line = DisplayInspectorModel.FormatDisplayLine(sorted[0]);
        Assert.Equal("Display 1 (Primary) \u00B7 2560x1440 \u00B7 16:9 \u00B7 144 Hz \u00B7 125%", line);

        var report = DisplayInspectorModel.FormatTechnicalReport(sorted);
        Assert.Contains("Flash Display Inspector Report (2 display(s))", report);
        Assert.Contains(@"\\.\DISPLAY1", report);
        Assert.Contains(@"\\.\DISPLAY2", report);
    }

    [Fact]
    public void TeleportAndCenter_WrapAroundAndClampSafelyOnNegativeCoordinates()
    {
        var primary = new DisplayInfo(
            1, @"\\.\DISPLAY1", "Main", 2560, 1440,
            new DisplayRect(0, 0, 2560, 1400),
            new DisplayRect(0, 0, 2560, 1440),
            144, 125, IsPrimary: true, DisplayOrientation.Landscape);
        var leftSecondary = new DisplayInfo(
            2, @"\\.\DISPLAY2", "Left", 1920, 1080,
            new DisplayRect(-1920, 0, 1920, 1040),
            new DisplayRect(-1920, 0, 1920, 1080),
            60, 100, IsPrimary: false, DisplayOrientation.Landscape);

        var driver = new FakeDriver(
            new[] { primary, leftSecondary },
            activeWindow: (new nint(42), new DisplayRect(100, 100, 2400, 1300)));
        var model = new DisplayInspectorModel();

        // Active window on Display 1 (2400x1300) teleports to Display 2 (-1920..0, 1920x1040) and clamps inside work area.
        var msg1 = model.TeleportActiveToNext(driver);
        Assert.Equal("Moved window to Display 2", msg1);
        Assert.Equal(-1920, driver.LastTarget.X);
        Assert.Equal(0, driver.LastTarget.Y);
        Assert.Equal(1920, driver.LastTarget.Width);
        Assert.Equal(1040, driver.LastTarget.Height);

        // Wrap around from Display 2 back to Display 1.
        driver.ActiveWindow = (new nint(42), new DisplayRect(-1400, 100, 800, 600));
        var msg2 = model.TeleportActiveToNext(driver);
        Assert.Equal("Moved window to Display 1", msg2);
        Assert.Equal(880, driver.LastTarget.X);
        Assert.Equal(400, driver.LastTarget.Y);

        var centerMsg = model.CenterActiveOnDisplay(2, driver);
        Assert.Equal("Centered window on Display 2", centerMsg);
        Assert.Equal(-1360, driver.LastTarget.X);
        Assert.Equal(220, driver.LastTarget.Y);
    }

    [Fact]
    public void Actions_ExposeShortcutAndMatches()
    {
        var actions = DisplayInspectorAction.CreateRowActions();
        Assert.Equal(3, actions.Count);
        Assert.Equal(DisplayInspectorActionKind.ToggleHud, DisplayInspectorAction.Match(actions[0]));
        Assert.Equal('D', actions[0].Shortcut?.Key);
        Assert.True(actions[0].Shortcut?.Primary);
        Assert.True(actions[0].Shortcut?.Alt);
        Assert.Equal(DisplayInspectorActionKind.SendToNextDisplay, DisplayInspectorAction.Match(actions[1]));
        Assert.Equal(DisplayInspectorActionKind.CopySpecs, DisplayInspectorAction.Match(actions[2]));
    }

    private sealed class FakeDriver : IDisplayInspectorDriver
    {
        private readonly IReadOnlyList<DisplayInfo> _displays;

        public FakeDriver(IReadOnlyList<DisplayInfo> displays, (nint Hwnd, DisplayRect Bounds)? activeWindow)
        {
            _displays = displays;
            ActiveWindow = activeWindow;
        }

        public (nint Hwnd, DisplayRect Bounds)? ActiveWindow { get; set; }

        public DisplayRect LastTarget { get; private set; }

        public IReadOnlyList<DisplayInfo> EnumerateDisplays() => _displays;

        public (nint Hwnd, DisplayRect Bounds)? GetActiveWindow() => ActiveWindow;

        public bool MoveWindow(nint hwnd, DisplayRect target)
        {
            LastTarget = target;
            return true;
        }
    }
}
