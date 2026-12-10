using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Windowing;

namespace Flash.Kit.Tests;

public sealed class WindowPinOpacityTests
{
    private sealed class FakeDriver : IWindowPinOpacityDriver
    {
        public HashSet<nint> ValidWindows { get; } = [];
        public HashSet<nint> ElevatedWindows { get; } = [];
        public Dictionary<nint, nint> ExStyles { get; } = [];
        public Dictionary<nint, bool> TopMostState { get; } = [];
        public Dictionary<nint, byte> AlphaBytes { get; } = [];
        public List<(nint Handle, bool Restored)> StyleRestorations { get; } = [];

        public bool IsWindowValid(nint hwnd) => ValidWindows.Contains(hwnd);

        public bool TryGetExStyle(nint hwnd, out nint exStyle)
        {
            if (!ValidWindows.Contains(hwnd) || ElevatedWindows.Contains(hwnd))
            {
                exStyle = 0;
                return false;
            }
            exStyle = ExStyles.TryGetValue(hwnd, out var s) ? s : 0;
            return true;
        }

        public bool TrySetAlwaysOnTop(nint hwnd, bool alwaysOnTop)
        {
            if (!ValidWindows.Contains(hwnd) || ElevatedWindows.Contains(hwnd))
            {
                return false;
            }
            TopMostState[hwnd] = alwaysOnTop;
            return true;
        }

        public bool TrySetOpacity(
            nint hwnd,
            nint originalExStyle,
            bool hadLayeredStyle,
            byte alphaByte,
            bool restoreOriginalStyle)
        {
            if (!ValidWindows.Contains(hwnd) || ElevatedWindows.Contains(hwnd))
            {
                return false;
            }
            AlphaBytes[hwnd] = alphaByte;
            if (restoreOriginalStyle)
            {
                StyleRestorations.Add((hwnd, !hadLayeredStyle));
                ExStyles[hwnd] = originalExStyle;
            }
            else
            {
                ExStyles[hwnd] = (nint)((long)originalExStyle | WindowPinOpacityMetrics.WsExLayered);
            }
            return true;
        }
    }

    [Fact]
    public void ClampOpacityAndToAlphaByte_StayWithinConfiguredBounds()
    {
        Assert.Equal(0.30, WindowPinOpacityModel.ClampOpacity(0.10));
        Assert.Equal(0.30, WindowPinOpacityModel.ClampOpacity(-1.0));
        Assert.Equal(1.00, WindowPinOpacityModel.ClampOpacity(1.50));
        Assert.Equal(1.00, WindowPinOpacityModel.ClampOpacity(double.NaN));
        Assert.Equal(1.00, WindowPinOpacityModel.ClampOpacity(double.PositiveInfinity));
        Assert.Equal(0.80, WindowPinOpacityModel.ClampOpacity(0.80000001));

        Assert.Equal((byte)77, WindowPinOpacityModel.ToAlphaByte(0.30));
        Assert.Equal((byte)77, WindowPinOpacityModel.ToAlphaByte(0.0));
        Assert.Equal((byte)128, WindowPinOpacityModel.ToAlphaByte(0.50));
        Assert.Equal((byte)204, WindowPinOpacityModel.ToAlphaByte(0.80));
        Assert.Equal((byte)255, WindowPinOpacityModel.ToAlphaByte(1.00));
    }

    [Fact]
    public void ToggleAlwaysOnTop_TogglesAndCleansUpTrackingWhenDefault()
    {
        var driver = new FakeDriver();
        nint hwnd = 0x1001;
        driver.ValidWindows.Add(hwnd);
        var model = new WindowPinOpacityModel();

        var first = model.ToggleAlwaysOnTop(hwnd, driver);
        Assert.True(first.Success);
        Assert.True(first.IsPinned);
        Assert.True(model.IsPinned(hwnd));
        Assert.True(driver.TopMostState[hwnd]);
        Assert.Equal("Pinned", model.FormatBadge(hwnd));
        Assert.Equal(1, model.TrackedCount);

        var second = model.ToggleAlwaysOnTop(hwnd, driver);
        Assert.True(second.Success);
        Assert.False(second.IsPinned);
        Assert.False(model.IsPinned(hwnd));
        Assert.False(driver.TopMostState[hwnd]);
        Assert.Equal(string.Empty, model.FormatBadge(hwnd));
        Assert.Equal(0, model.TrackedCount);
    }

    [Fact]
    public void StepOpacity_DecreasesClampsAndRestoresOriginalLayeredFlag()
    {
        var driver = new FakeDriver();
        nint hwnd = 0x2002;
        driver.ValidWindows.Add(hwnd);
        driver.ExStyles[hwnd] = 0x00000100;
        var model = new WindowPinOpacityModel();

        var s1 = model.StepOpacity(hwnd, -WindowPinOpacityMetrics.OpacityStep, driver);
        Assert.True(s1.Success);
        Assert.Equal(0.90, s1.Opacity);
        Assert.Equal("90%", model.FormatBadge(hwnd));

        var s2 = model.StepOpacity(hwnd, -WindowPinOpacityMetrics.OpacityStep, driver);
        Assert.True(s2.Success);
        Assert.Equal(0.80, s2.Opacity);
        Assert.Equal((byte)204, driver.AlphaBytes[hwnd]);

        // Stepping far below minimum clamps at 30%.
        var floor = model.StepOpacity(hwnd, -0.90, driver);
        Assert.True(floor.Success);
        Assert.Equal(0.30, floor.Opacity);
        Assert.Equal((byte)77, driver.AlphaBytes[hwnd]);

        // Reset restores 100% and removes the WS_EX_LAYERED bit we added.
        Assert.True(model.ResetOpacity(hwnd, driver));
        Assert.Equal(1.0, model.GetOpacity(hwnd));
        Assert.Equal((nint)0x00000100, driver.ExStyles[hwnd]);
        Assert.Single(driver.StyleRestorations);
        Assert.True(driver.StyleRestorations[0].Restored);
        Assert.Equal(0, model.TrackedCount);
    }

    [Fact]
    public void FormatBadge_CombinesPinnedAndTranslucency()
    {
        var driver = new FakeDriver();
        nint hwnd = 0x3003;
        driver.ValidWindows.Add(hwnd);
        var model = new WindowPinOpacityModel();

        _ = model.ToggleAlwaysOnTop(hwnd, driver);
        _ = model.StepOpacity(hwnd, -0.20, driver);

        Assert.Equal("Pinned \u00B7 80%", model.FormatBadge(hwnd));
    }

    [Fact]
    public void PruneClosedAndRestoreAll_CleanUpDeadAndLiveWindows()
    {
        var driver = new FakeDriver();
        nint live = 0x4001;
        nint dead = 0x4002;
        driver.ValidWindows.Add(live);
        driver.ValidWindows.Add(dead);
        var model = new WindowPinOpacityModel();

        _ = model.ToggleAlwaysOnTop(live, driver);
        _ = model.StepOpacity(live, -0.30, driver);
        _ = model.ToggleAlwaysOnTop(dead, driver);

        // Simulate second window closing.
        driver.ValidWindows.Remove(dead);
        Assert.Equal(1, model.PruneClosed(driver.IsWindowValid));
        Assert.False(model.IsPinned(dead));
        Assert.Equal(1, model.TrackedCount);

        // RestoreAll restores the remaining live window and clears state.
        Assert.Equal(1, model.RestoreAll(driver));
        Assert.False(driver.TopMostState[live]);
        Assert.Equal((byte)255, driver.AlphaBytes[live]);
        Assert.Equal(0, model.TrackedCount);
    }

    [Fact]
    public void ElevatedOrInvalidHandles_FailSafelyWithoutMutatingState()
    {
        var driver = new FakeDriver();
        nint elevated = 0x5001;
        nint missing = 0x5002;
        driver.ValidWindows.Add(elevated);
        driver.ElevatedWindows.Add(elevated);
        var model = new WindowPinOpacityModel();

        Assert.False(model.ToggleAlwaysOnTop(0, driver).Success);
        Assert.False(model.ToggleAlwaysOnTop(missing, driver).Success);
        Assert.False(model.ToggleAlwaysOnTop(elevated, driver).Success);
        Assert.False(model.StepOpacity(elevated, -0.10, driver).Success);
        Assert.False(model.Reset(elevated, driver));
        Assert.Equal(0, model.TrackedCount);
        Assert.Equal(1.0, model.GetOpacity(elevated));
    }

    [Fact]
    public void WindowPinOpacityAction_ParsesTokensAndMatchesAllFourActions()
    {
        var actions = WindowPinOpacityAction.CreateRowActions();
        Assert.Equal(4, actions.Length);
        Assert.Equal(WindowPinOpacityActionKind.ToggleAlwaysOnTop, WindowPinOpacityAction.Match(actions[0]));
        Assert.Equal(WindowPinOpacityActionKind.DecreaseOpacity, WindowPinOpacityAction.Match(actions[1]));
        Assert.Equal(WindowPinOpacityActionKind.IncreaseOpacity, WindowPinOpacityAction.Match(actions[2]));
        Assert.Equal(WindowPinOpacityActionKind.ResetOpacity, WindowPinOpacityAction.Match(actions[3]));

        Assert.True(WindowPinOpacityAction.IsEligibleWindowRow(RecordKinds.Window, SearchScope.Root));
        Assert.True(WindowPinOpacityAction.IsEligibleWindowRow(RecordKinds.PluginItem, SearchScope.OpenWindows));
        Assert.False(WindowPinOpacityAction.IsEligibleWindowRow(RecordKinds.File, SearchScope.Files));

        Assert.True(WindowPinOpacityAction.TryParseHandle("open_windows:1a2b", out var h1));
        Assert.Equal((nint)0x1a2b, h1);
        Assert.True(WindowPinOpacityAction.TryParseHandle("7a2b3c4d", out var h2));
        Assert.Equal((nint)0x7a2b3c4d, h2);
        Assert.False(WindowPinOpacityAction.TryParseHandle("open_windows:0", out _));
        Assert.False(WindowPinOpacityAction.TryParseHandle("not-hex", out _));
        Assert.False(WindowPinOpacityAction.TryParseHandle(null, out _));
    }
}
