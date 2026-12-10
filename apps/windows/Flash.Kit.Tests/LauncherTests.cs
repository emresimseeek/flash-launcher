using Flash.Design;
using Flash.Kit.Launcher;
using L = Flash.Design.FlashTokens.Launcher;

namespace Flash.Kit.Tests;

public sealed class LauncherTests
{
    private static readonly MonitorArea _primary = new(new PixelRect(0, 0, 1920, 1040), 1.0);
    private static readonly MonitorArea _right = new(new PixelRect(1920, -200, 2880, 1560), 1.5);

    [Fact]
    public void PanelFrameUsesTheMonitorUnderTheCursor()
    {
        Assert.Equal(_primary, PanelFrame.MonitorFor([_primary, _right], 100, 100));
        Assert.Equal(_right, PanelFrame.MonitorFor([_primary, _right], 2500, 0));
        Assert.Equal(_right, PanelFrame.MonitorFor([_primary, _right], 6000, 0));
    }

    [Fact]
    public void PanelFrameUsesSecondaryMonitorOffsets()
    {
        var frame = PanelFrame.Compute([_primary, _right], 2500, 0, new PanelContent.SearchOnly());
        var width = (int)Math.Round(L.Width * _right.Scale);
        Assert.Equal(_right.WorkArea.X + ((_right.WorkArea.Width - width) / 2), frame.X);
        Assert.Equal(_right.WorkArea.Y + (int)Math.Round(L.TopFraction * _right.WorkArea.Height), frame.Y);
    }

    [Fact]
    public void PanelFrameKeepsTheTopEdgeAsRowsChange()
    {
        var a = PanelFrame.Compute(_primary, new PanelContent.SearchOnly());
        var b = PanelFrame.Compute(_primary, new PanelContent.Rows(3));
        var c = PanelFrame.Compute(_primary, new PanelContent.Rows(30));
        Assert.Equal(a.Y, b.Y);
        Assert.Equal(a.Y, c.Y);
        Assert.True(a.Height < b.Height && b.Height < c.Height);
        Assert.Equal(PanelFrame.Compute(_primary, new PanelContent.Rows((int)L.MaxVisibleRows)), c);
    }

    [Fact]
    public void PanelFrameClampsToSmallWorkAreas()
    {
        var small = new MonitorArea(new PixelRect(0, 0, 600, 300), 1.0);
        var frame = PanelFrame.Compute(small, new PanelContent.Rows(8));
        Assert.Equal((int)(600 - (2 * L.ContentInset)), frame.Width);
        Assert.Equal(300 - frame.Y, frame.Height);
    }

    [Theory]
    [InlineData(1.0)]
    [InlineData(1.5)]
    [InlineData(2.0)]
    public void PanelFrameScalesTokensByTheMonitorScale(double scale)
    {
        var monitor = new MonitorArea(new PixelRect(0, 0, 3840, 2160), scale);
        var frame = PanelFrame.Compute(monitor, new PanelContent.SearchOnly());
        Assert.Equal((int)Math.Round(L.Width * scale), frame.Width);
        Assert.Equal((int)Math.Round(L.SearchHeight * scale), frame.Height);
    }

    [Fact]
    public void PanelHeightsComeFromTokens()
    {
        Assert.Equal(L.SearchHeight, PanelFrame.Height(new PanelContent.SearchOnly()));
        var list = L.SearchHeight + L.DividerWidth + L.ListTopPadding + L.SectionHeaderHeight
            + FlashTokens.Space.S + L.DividerWidth + L.FooterHeight;
        Assert.Equal(list + (2 * L.RowHeight), PanelFrame.Height(new PanelContent.Rows(2)));
        Assert.Equal(list + (L.MaxVisibleRows * L.RowHeight), PanelFrame.Height(new PanelContent.Rows(50)));
        Assert.Equal(list - L.SectionHeaderHeight + L.RowHeight, PanelFrame.Height(new PanelContent.Message()));
    }

    [Fact]
    public void WindowRadiusTokenIsWhatWindowsDraws()
    {
        // The panel asks for DWMWCP_ROUND, which draws top-level windows with an 8 px radius.
        Assert.Equal(8, FlashTokens.Radius.Window);
    }

    [Fact]
    public void DerivedOffsetsAreTokenExpressions()
    {
        Assert.Equal(L.ContentInset - L.RowInset, LauncherLayout.RowIconLeft);
        Assert.Equal(L.TitleInset - L.RowInset, LauncherLayout.RowTitleLeft);
        Assert.Equal(L.ContentInset - L.RowInset, LauncherLayout.RowKindRight);
        Assert.Equal(L.TitleInset, LauncherLayout.SearchFieldLeft);
        Assert.Equal(L.TitleInset - L.ContentInset - L.SearchIconSize, LauncherLayout.SearchMarkToField);
        Assert.Equal(FlashTokens.Space.S, LauncherLayout.ListBottomPadding);
        Assert.Equal(FlashTokens.Space.Xs, LauncherLayout.KeycapGap);
        Assert.Equal(FlashTokens.Space.S, LauncherLayout.FooterButtonPadding);
    }

    [Theory]
    [InlineData(HideReason.Deactivated)]
    [InlineData(HideReason.SessionLock)]
    [InlineData(HideReason.Suspend)]
    [InlineData(HideReason.DisplayChange)]
    public void EachHideRuleHides(HideReason reason)
    {
        var panel = new FakePanel();
        var controller = new LauncherController(panel);
        controller.Show(ShowSource.Tray);
        controller.Hide(reason);
        Assert.Equal(["show Tray", $"hide {reason}", "reset"], panel.Calls);
    }

    [Fact]
    public void DeactivationHides() => EachHideRuleHides(HideReason.Deactivated);

    [Fact]
    public void SessionLockHides() => EachHideRuleHides(HideReason.SessionLock);

    [Fact]
    public void SuspendHides() => EachHideRuleHides(HideReason.Suspend);

    [Fact]
    public void DisplayChangeHides() => EachHideRuleHides(HideReason.DisplayChange);

    [Fact]
    public void HotkeyWhileVisibleHides()
    {
        var panel = new FakePanel();
        var controller = new LauncherController(panel);
        controller.Toggle(ShowSource.Hotkey);
        controller.Toggle(ShowSource.Hotkey);
        Assert.Equal(["show Hotkey", "hide Toggle", "reset"], panel.Calls);
    }

    [Fact]
    public void ActivationBeforeTheControllerIsReplayedOnce()
    {
        var panel = new FakePanel();
        var replay = new ActivationReplay();
        replay.Request();
        replay.Request();
        var controller = new LauncherController(panel);
        replay.Attach(controller);
        Assert.Equal(["show Redirect"], panel.Calls);
        replay.Request();
        Assert.Equal(["show Redirect", "show Redirect"], panel.Calls);
    }
}
