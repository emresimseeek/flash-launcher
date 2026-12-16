using Flash.Core;
using Flash.Kit.Launcher;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Tests;

public sealed class ResponsiveAndInstantTests
{
    [Theory]
    [InlineData(1512, 944, 750, 475)]
    [InlineData(1920, 1040, 750, 475)]
    [InlineData(2560, 1400, 750, 475)]
    [InlineData(2048, 1112, 750, 475)]
    [InlineData(800, 500, 720, 450)]
    public void BaseSizeMatchesDisplayFixtures(double workW, double workH, double expectedW, double expectedH)
    {
        var size = PanelFrame.BaseSize(workW, workH, LauncherWindowSize.Default);
        Assert.Equal(expectedW, size.Width);
        Assert.Equal(expectedH, size.Height);
    }

    [Fact]
    public void WindowSizeMultipliersAndPresetsExpandAndCapAtNinetyPercent()
    {
        var compact = PanelFrame.PresetSize(1920, 1040, LauncherWindowSize.Compact, WindowPreset.Default);
        var standard = PanelFrame.PresetSize(1920, 1040, LauncherWindowSize.Default, WindowPreset.Default);
        var large = PanelFrame.PresetSize(1920, 1040, LauncherWindowSize.Large, WindowPreset.Default);
        Assert.True(compact.Width < standard.Width && standard.Width < large.Width);
        Assert.True(compact.Height < standard.Height && standard.Height < large.Height);

        var studio = PanelFrame.PresetSize(1920, 1040, LauncherWindowSize.Default, WindowPreset.Studio);
        var browser = PanelFrame.PresetSize(1920, 1040, LauncherWindowSize.Default, WindowPreset.Browser);
        Assert.True(studio.Width > standard.Width && studio.Height > standard.Height);
        Assert.True(browser.Width > studio.Width && browser.Height > studio.Height);

        var capped = PanelFrame.PresetSize(1000, 650, LauncherWindowSize.Large, WindowPreset.Browser);
        Assert.True(capped.Width <= 900);
        Assert.True(capped.Height <= 585);
    }

    [Fact]
    public void ComputeResponsiveUsesLogicalDipsAndKeepsSearchOnlySlim()
    {
        // 2K at 125% scaling -> logical 2048 x 1112 -> standard 750 x 475 DIPs -> 938 x 594 physical px
        var qhd125 = new MonitorArea(new PixelRect(0, 0, 2560, 1390), 1.25);
        var rows = PanelFrame.ComputeResponsive(qhd125, new PanelContent.Rows(5));
        Assert.Equal((int)Math.Round(750 * 1.25), rows.Width);
        Assert.Equal((int)Math.Round(475 * 1.25), rows.Height);

        var bare = PanelFrame.ComputeResponsive(qhd125, new PanelContent.SearchOnly());
        Assert.Equal(rows.Width, bare.Width);
        Assert.Equal((int)Math.Round(L.SearchHeight * 1.25), bare.Height);
        Assert.Equal(rows.Y, bare.Y);
        Assert.True(PanelFrame.VisibleRows(660) > PanelFrame.VisibleRows(453));
    }

    [Fact]
    public void ZeroEnterActivatesInstantPluginAndBackspaceRestoresKeyword()
    {
        var symbols = new InstalledPlugin(
            PluginState.Ready, false, "flash/symbols", "Unicode Symbols", "sym", "", "", "", "",
            IsInstant: true, WindowPreset: WindowPreset.Studio);
        var speedTest = new InstalledPlugin(
            PluginState.Ready, false, "flash/speed-test", "Speed Test", "speedtest", "", "", "", "",
            IsInstant: false, WindowPreset: WindowPreset.Default);
        var core = new FakeCore { Installed = { symbols, speedTest } };
        var session = new SearchSession(core, new FakeTimers(), _ => { });

        // Non-instant plugin stays in root on space.
        session.TextChanged("speedtest ");
        Assert.False(session.InScope);

        // Instant plugin enters plugin scope immediately with remainder and studio preset.
        session.TextChanged("sym arrow");
        Assert.True(session.InPluginScope);
        Assert.Equal("flash/symbols", session.PluginId);
        Assert.Equal("arrow", session.Text);
        Assert.Equal(WindowPreset.Studio, session.ActiveWindowPreset);

        // Empty field + Backspace returns to root restoring "sym" (no trailing space) and default preset.
        session.TextChanged("");
        Assert.True(session.BackspaceOnEmpty());
        Assert.False(session.InScope);
        Assert.Equal("sym", session.Text);
        Assert.Equal(WindowPreset.Default, session.ActiveWindowPreset);
    }

    [Fact]
    public void ClosingTheWebPanelLeavesTheBrowserSizeEvenAtTheSameHeight()
    {
        var rows = new PanelContent.Rows(3);
        var applied = PanelFrame.PresetFor(isWebPanelShown: true, WindowPreset.Default);
        Assert.Equal(WindowPreset.Browser, applied);
        var wanted = PanelFrame.PresetFor(isWebPanelShown: false, WindowPreset.Default);
        Assert.True(PanelFrame.NeedsReframe(rows, new PanelContent.Rows(3), applied, wanted));
        Assert.False(PanelFrame.NeedsReframe(rows, new PanelContent.Rows(3), wanted, wanted));
        Assert.True(PanelFrame.NeedsReframe(rows, new PanelContent.Rows(4), wanted, wanted));
        Assert.Equal(WindowPreset.Studio, PanelFrame.PresetFor(isWebPanelShown: false, WindowPreset.Studio));
    }
}
