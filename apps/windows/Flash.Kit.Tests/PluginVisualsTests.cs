using Flash.Core;
using Flash.Kit.App;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

public sealed class PluginVisualsTests
{
    [Fact]
    public void CoreStartEnablesPluginVisualsFlag()
    {
        Assert.True(CoreStart.DefaultFeatures2.HasFlag(CoreFeatures2.PluginVisuals));
    }

    [Fact]
    public void PluginVisualsStateDecodesAllApi114LayoutRecords()
    {
        var records = new LayoutRecord[]
        {
            new(LayoutRecordKind.Gauge, 1u | (1u << 8), 0, (1200u << 16) | 500u, "100 Mbps", "Download"),
            new(LayoutRecordKind.RangeBar, 6, 1, (200u << 16) | 800u, "12°", "21°"),
            new(LayoutRecordKind.Compass, 1, 2, 225, "SW", "18 km/h"),
            new(LayoutRecordKind.ArcGauge, 3, 3, 650, "UV 6", ""),
            new(LayoutRecordKind.Strip, 3, 4, 0, "Now\t19°", "sun"),
            new(LayoutRecordKind.Strip, 3, 4, 1, "14:00\t21°", "cloud"),
            new(LayoutRecordKind.Contrast, 15, 5, 2100, "#000000\t#FFFFFF", "Flash"),
            new(LayoutRecordKind.ImagePreview, 1, 6, 0, "Icon", "<svg></svg>"),
            new(LayoutRecordKind.Placement, (0u << 8) | 0u, 0, (4u << 8) | 5u, "", ""),
            new(LayoutRecordKind.Backdrop, 1, 0, 0, "clear-day", ""),
            new(LayoutRecordKind.Progress, 1, 0, 750, "Downloading", ""),
            new(LayoutRecordKind.Timeline, 2, 7, 400, "09:00", "17:00"),
            new(LayoutRecordKind.Countdown, 1, 8, 300, "1700000300000", "Tea"),
            new(LayoutRecordKind.DocumentPage, 12, 9, 3, "Page 3", "C:\\doc.pdf"),
            new(LayoutRecordKind.RowHierarchy, 2, 10, 3, "", ""),
        };
        var info = new BlockLayoutInfo(
            BlockLayoutKind.Dashboard, 6, 0, 0, false, FilterTabs: true, MultilineInput: true);
        var state = PluginRichUiState.From(info, records);
        var visuals = state.Visuals;

        Assert.False(visuals.IsEmpty);
        Assert.True(state.Info.FilterTabs);
        Assert.True(state.Info.MultilineInput);
        Assert.Equal("100 Mbps", visuals.GaugesByRow[0].Display);
        Assert.True(visuals.GaugesByRow[0].IsSpeedMbps);
        Assert.Equal((ushort)1200, visuals.GaugesByRow[0].AngleDecideg);
        Assert.Equal((ushort)200, visuals.RangesByRow[1].StartPermille);
        Assert.Equal((ushort)800, visuals.RangesByRow[1].EndPermille);
        Assert.Equal((ushort)225, visuals.CompassesByRow[2].Degrees);
        Assert.Equal((ushort)650, visuals.ArcsByRow[3].Permille);
        Assert.Equal(2, visuals.StripsByRow[4].Count);
        Assert.Equal("21.00:1", visuals.ContrastsByRow[5].FormattedRatio);
        Assert.True(visuals.ContrastsByRow[5].PassesAAANormal);
        Assert.True(visuals.ImagesByRow[6].Checkerboard);
        Assert.Equal(new PluginPlacement(0, 0, 4, 5), visuals.PlacementsByRow[0]);
        Assert.Equal("clear-day", visuals.Backdrop?.Name);
        Assert.Equal((ushort)750, visuals.Progress?.Permille);
        Assert.Equal((ushort)400, visuals.TimelinesByRow[7].Permille);
        Assert.Equal("05:00", visuals.CountdownsByRow[8].FormattedRemaining(1_700_000_000_000L));
        Assert.Equal(3u, visuals.DocumentPagesByRow[9].Page);
        Assert.Equal(12u, visuals.DocumentPagesByRow[9].TotalPages);
        Assert.Equal(new PluginRowHierarchy(3, 2), visuals.HierarchyByRow[10]);
    }
}
