using Flash.Kit.SnapZones;

namespace Flash.Kit.Tests;

public sealed class SnapZonesTests
{
    private sealed class FakeApplier : ISnapZoneApplier
    {
        public bool ShouldFail { get; set; }
        public nint LastHwnd { get; private set; }
        public SnapZoneRect LastRect { get; private set; }

        public bool ApplyZone(nint hwnd, SnapZoneRect targetRect)
        {
            if (ShouldFail || hwnd == 0)
            {
                return false;
            }
            LastHwnd = hwnd;
            LastRect = targetRect;
            return true;
        }
    }

    [Fact]
    public void BuiltInZones_IncludeAllSevenProPresets()
    {
        var model = new SnapZonesModel();
        Assert.Equal(7, SnapZonesModel.BuiltInZones.Count);
        Assert.Equal(7, model.Zones.Count);
        Assert.Equal("Left 60%", model.Zones[0].Name);
        Assert.Equal("Right 40%", model.Zones[1].Name);
        Assert.Equal("Ultrawide Center 50%", model.Zones[2].Name);
        Assert.Equal("Ultrawide Left 25%", model.Zones[3].Name);
        Assert.Equal("Ultrawide Right 25%", model.Zones[4].Name);
        Assert.Equal("Top-Right PiP 30%", model.Zones[5].Name);
        Assert.Equal("Focus Center 70%", model.Zones[6].Name);
    }

    [Fact]
    public void NormalizeAndProjectRect_ClampBoundsAndGapsSafely()
    {
        var clamped = SnapZone.Normalize("z1", "  Wide  ", -0.5, 0.95, 2.0, 0.01, isBuiltIn: false);
        Assert.Equal("Wide", clamped.Name);
        Assert.Equal(0.0, clamped.X);
        Assert.Equal(0.90, clamped.Y);
        Assert.Equal(1.0, clamped.Width);
        Assert.Equal(0.10, clamped.Height);

        var work = new SnapZoneRect(100, 50, 3440, 1400);
        var center = SnapZonesModel.BuiltInZones[2];
        var projected = center.ProjectRect(work, gapPx: 10);

        Assert.Equal(100 + 860 + 10, projected.X);
        Assert.Equal(50 + 10, projected.Y);
        Assert.Equal(1720 - 20, projected.Width);
        Assert.Equal(1400 - 20, projected.Height);
        Assert.True(projected.X >= work.X && projected.X + projected.Width <= work.X + work.Width);
        Assert.True(projected.Y >= work.Y && projected.Y + projected.Height <= work.Y + work.Height);

        // Extreme gap on tiny monitor never produces zero or negative dimensions.
        var tiny = new SnapZoneRect(0, 0, 20, 20);
        var tinyProj = center.ProjectRect(tiny, gapPx: 100);
        Assert.True(tinyProj.Width >= 1 && tinyProj.Height >= 1);
    }

    [Fact]
    public void CustomCrud_CapAt24_AndNativeAotJsonRoundTrip()
    {
        var storage = new MemorySnapZonesStorage();
        var model = new SnapZonesModel(storage);

        var added = model.AddCustom("Top Half", 0.0, 0.0, 1.0, 0.5, id: "top-half");
        Assert.NotNull(added);
        Assert.Equal(1, model.CustomCount);
        Assert.NotNull(storage.Json);

        var updated = model.UpdateCustom("top-half", "Bottom Half", 0.0, 0.5, 1.0, 0.5);
        Assert.NotNull(updated);
        Assert.Equal("Bottom Half", updated.Name);
        Assert.Equal(0.5, updated.Y);

        // Built-ins cannot be removed.
        Assert.False(model.RemoveCustom("left-60"));

        // Reload from persisted JSON.
        var reloaded = new SnapZonesModel(storage);
        Assert.Equal(1, reloaded.CustomCount);
        Assert.Equal("Bottom Half", reloaded.Zones[^1].Name);

        // Enforce MaxCustomZones = 24.
        for (var i = 0; i < 30; i++)
        {
            _ = reloaded.AddCustom($"Zone {i}", 0.0, 0.0, 0.5, 0.5);
        }
        Assert.Equal(SnapZonesMetrics.MaxCustomZones, reloaded.CustomCount);

        Assert.True(reloaded.RemoveCustom("top-half"));
        Assert.Equal(SnapZonesMetrics.MaxCustomZones - 1, reloaded.CustomCount);

        Assert.Equal(SnapZonesMetrics.MaxCustomZones - 1, reloaded.ResetCustom());
        Assert.Equal(0, reloaded.CustomCount);

        // Corrupt JSON recovers cleanly.
        storage.Json = "{ invalid json";
        var recovered = new SnapZonesModel(storage);
        Assert.Equal(0, recovered.CustomCount);
        Assert.Equal(7, recovered.Zones.Count);
    }

    [Fact]
    public void SlotMappingAndApplierLifecycle_WorkAndFailSafely()
    {
        var model = new SnapZonesModel();
        var applier = new FakeApplier();
        var work = new SnapZoneRect(0, 0, 1920, 1040);

        Assert.Equal("Left 60%", model.ZoneForSlot(1)?.Name);
        Assert.Null(model.ZoneForSlot(0));
        Assert.Null(model.ZoneForSlot(10));

        Assert.True(model.ApplySlot(1, hwnd: 0x1234, work, applier, gapPx: 8));
        Assert.Equal((nint)0x1234, applier.LastHwnd);
        Assert.Equal(8, applier.LastRect.X);

        applier.ShouldFail = true;
        Assert.False(model.ApplySlot(1, hwnd: 0x1234, work, applier));
        Assert.False(model.ApplyZone("left-60", hwnd: 0, work, applier));

        var action = SnapZonesAction.CreateRowAction();
        Assert.True(SnapZonesAction.IsMatch(action));
        Assert.Equal("Custom Snap Zones", action.Title);
    }
}
