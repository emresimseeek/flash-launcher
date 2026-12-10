using Flash.Kit.Actions;

namespace Flash.Kit.Tests;

/// <summary>
/// Headless tests for native Win32 action adapters: WindowPlacement geometry, MediaKeyCodes mapping,
/// and SystemCommandRunner error/dispatch behavior.
/// </summary>
public sealed class NativeActionsTests
{
    private static readonly WorkRect _screen = new(0, 0, 1920, 1040);
    private static readonly WorkRect _sampleWindow = new(100, 100, 800, 600);

    [Theory]
    [InlineData("left_half", 0, 0, 960, 1040)]
    [InlineData("right_half", 960, 0, 960, 1040)]
    [InlineData("top_half", 0, 0, 1920, 520)]
    [InlineData("bottom_half", 0, 520, 1920, 520)]
    [InlineData("top_left", 0, 0, 960, 520)]
    [InlineData("top_right", 960, 0, 960, 520)]
    [InlineData("bottom_left", 0, 520, 960, 520)]
    [InlineData("bottom_right", 960, 520, 960, 520)]
    [InlineData("first_third", 0, 0, 640, 1040)]
    [InlineData("center_third", 640, 0, 640, 1040)]
    [InlineData("last_third", 1280, 0, 640, 1040)]
    [InlineData("first_two_thirds", 0, 0, 1280, 1040)]
    [InlineData("last_two_thirds", 640, 0, 1280, 1040)]
    public void WindowPlacementComputesExactTileBounds(string cmd, int left, int top, int width, int height)
    {
        var result = WindowPlacement.Compute(cmd, _screen, _sampleWindow);
        Assert.NotNull(result);
        Assert.Equal(new WorkRect(left, top, width, height), result!.Value.Bounds);
        Assert.True(result.Value.Restore);
    }

    [Fact]
    public void WindowPlacementHandlesCenterMaximizeMinimizeRestoreResizeAndUnknown()
    {
        var centered = WindowPlacement.Compute("center", _screen, _sampleWindow);
        Assert.NotNull(centered);
        Assert.Equal(new WorkRect(560, 220, 800, 600), centered!.Value.Bounds);

        var almost = WindowPlacement.Compute("almost_maximize", _screen, _sampleWindow);
        Assert.NotNull(almost);
        Assert.Equal(new WorkRect(96, 52, 1728, 936), almost!.Value.Bounds);

        var max = WindowPlacement.Compute("maximize", _screen, _sampleWindow);
        Assert.True(max!.Value.Maximize);

        var min = WindowPlacement.Compute("minimize", _screen, _sampleWindow);
        Assert.True(min!.Value.Minimize);

        var larger = WindowPlacement.Compute("make_larger", _screen, _sampleWindow);
        Assert.True(larger!.Value.Bounds.Width > _sampleWindow.Width);
        Assert.True(larger.Value.Bounds.Height > _sampleWindow.Height);

        var smaller = WindowPlacement.Compute("make_smaller", _screen, _sampleWindow);
        Assert.True(smaller!.Value.Bounds.Width < _sampleWindow.Width);
        Assert.True(smaller.Value.Bounds.Height < _sampleWindow.Height);

        Assert.Null(WindowPlacement.Compute("unknown_cmd", _screen, _sampleWindow));
    }

    [Theory]
    [InlineData("toggle_mute", MediaKeyCodes.VolumeMute)]
    [InlineData("volume_down", MediaKeyCodes.VolumeDown)]
    [InlineData("volume_up", MediaKeyCodes.VolumeUp)]
    [InlineData("next_track", MediaKeyCodes.MediaNextTrack)]
    [InlineData("previous_track", MediaKeyCodes.MediaPreviousTrack)]
    [InlineData("play_pause", MediaKeyCodes.MediaPlayPause)]
    public void MediaKeyCodesMapsKnownCommands(string name, ushort expectedVk)
    {
        Assert.True(MediaKeyCodes.TryGet(name, out var vk));
        Assert.Equal(expectedVk, vk);
    }

    [Fact]
    public void MediaKeyCodesRejectsUnknownCommand()
    {
        Assert.False(MediaKeyCodes.TryGet("not_a_media_key", out var vk));
        Assert.Equal(0, vk);
    }

    [Fact]
    public void SystemCommandRunnerPropagatesToggleErrors()
    {
        var api = new FailingToggleApi();
        var runner = new SystemCommandRunner(api, work => work(), ui => ui());
        string? hiddenErr = null;
        string? darkErr = null;
        runner.Run("toggle_hidden_files", e => hiddenErr = e);
        runner.Run("toggle_dark_mode", e => darkErr = e);
        Assert.Equal("hidden failed", hiddenErr);
        Assert.Equal("dark failed", darkErr);
    }

    private sealed class FailingToggleApi : ISystemApi
    {
        public int LockWorkStation() => 0;

        public bool IsModernStandby() => false;

        public (int Error, IDisposable? Restore) EnableShutdownPrivilege() => (0, null);

        public int Suspend() => 0;

        public int ExitWindows(uint flags, uint reason) => 0;

        public void GrantOwnerForeground() { }

        public int EmptyRecycleBin(uint flags) => 0;

        public void StartScreenSaver() { }

        public void TurnOffDisplays() { }

        public string? ToggleHiddenFiles() => "hidden failed";

        public string? ToggleDarkMode() => "dark failed";
    }
}
