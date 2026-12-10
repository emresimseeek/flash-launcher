using System.Text;
using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class ScreenRecorderTests
{
    private sealed class FakeScreenRecorderDriver : IScreenRecorderDriver
    {
        public List<string> WrittenPaths { get; } = [];
        public byte[]? LastWrittenBytes { get; private set; }
        public int CaptureCalls { get; private set; }

        public GifFrame? CaptureFrame(
            ScreenRecorderRegion region,
            nint excludeHwnd,
            int maxOutputWidth,
            int delayCentiseconds)
        {
            CaptureCalls++;
            return MakeSolidFrame(32, 24, (byte)((CaptureCalls * 60) % 255), 120, 40, delayCentiseconds);
        }

        public Task<bool> WriteGifFileAsync(string outputPath, byte[] gifBytes, CancellationToken ct = default)
        {
            WrittenPaths.Add(outputPath);
            LastWrittenBytes = gifBytes;
            return Task.FromResult(true);
        }

        public bool RevealFile(string outputPath) => true;
        public bool CopyPathToClipboard(string outputPath) => true;
    }

    private sealed class FakeScreenRecorderHost : IScreenRecorderHost
    {
        public int? ActiveTimerMs { get; private set; }
        public int RenderCount { get; private set; }

        public void SetCaptureTimer(int? intervalMs) => ActiveTimerMs = intervalMs;
        public void RenderHud() => RenderCount++;
    }

    private static GifFrame MakeSolidFrame(int w, int h, byte r, byte g, byte b, int delayCs = 10)
    {
        var pixels = new byte[w * h * 4];
        for (var i = 0; i < w * h; i++)
        {
            var off = i * 4;
            pixels[off] = b;
            pixels[off + 1] = g;
            pixels[off + 2] = r;
            pixels[off + 3] = 255;
        }
        return new GifFrame(w, h, pixels, delayCs);
    }

    [Fact]
    public void Encodes_three_synthetic_frames_into_valid_looping_gif89a_with_lzw_subblocks()
    {
        var frames = new[]
        {
            MakeSolidFrame(24, 16, 255, 0, 0, delayCs: 10),
            MakeSolidFrame(24, 16, 0, 255, 0, delayCs: 10),
            MakeSolidFrame(24, 16, 0, 0, 255, delayCs: 10),
        };

        var gif = AnimatedGifEncoder.Encode(frames);
        Assert.True(gif.Length > 800);

        // Header == "GIF89a"
        Assert.Equal("GIF89a", Encoding.ASCII.GetString(gif, 0, 6));

        // Trailer == 0x3B
        Assert.Equal((byte)0x3B, gif[^1]);

        // NETSCAPE2.0 infinite loop application extension present
        var ascii = Encoding.ASCII.GetString(gif);
        Assert.Contains("NETSCAPE2.0", ascii, StringComparison.Ordinal);

        // Walk blocks after header (6) + LSD (7) + Global Color Table (768) = offset 781
        var pos = 6 + 7 + 768;
        var gceCount = 0;
        var imageCount = 0;
        while (pos < gif.Length && gif[pos] != 0x3B)
        {
            if (gif[pos] == 0x21)
            {
                var label = gif[pos + 1];
                if (label == 0xF9)
                {
                    gceCount++;
                }
                pos += 2;
                // Skip sub-blocks
                while (gif[pos] != 0x00)
                {
                    pos += 1 + gif[pos];
                }
                pos++; // block terminator
            }
            else if (gif[pos] == 0x2C)
            {
                imageCount++;
                pos += 10; // image descriptor
                var minCodeSize = gif[pos++];
                Assert.Equal((byte)8, minCodeSize);
                while (gif[pos] != 0x00)
                {
                    pos += 1 + gif[pos];
                }
                pos++; // sub-block terminator
            }
            else
            {
                Assert.Fail($"Unexpected GIF block marker 0x{gif[pos]:X2} at offset {pos}");
            }
        }

        Assert.Equal(3, gceCount);
        Assert.Equal(3, imageCount);
        Assert.Equal(gif.Length - 1, pos);

        // Downscale guard caps width at 960 px
        var wide = MakeSolidFrame(1920, 1080, 10, 20, 30);
        var scaled = AnimatedGifEncoder.DownscaleIfNeeded(wide, ScreenRecorderMetrics.MaxOutputWidth);
        Assert.Equal(960, scaled.Width);
        Assert.Equal(540, scaled.Height);
    }

    [Fact]
    public async Task Runs_countdown_recording_encoding_saved_lifecycle_and_enforces_hard_caps()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeScreenRecorderHost();
        var driver = new FakeScreenRecorderDriver();
        var model = new ScreenRecorderModel();

        model.SetFps(15, host);
        model.SetMaxDuration(60, host);
        Assert.Equal(15, model.Fps);
        Assert.Equal(60, model.MaxDurationSeconds);

        // Start with 3s countdown
        model.StartRecording(host);
        Assert.Equal(ScreenRecorderState.Countdown, model.State);
        Assert.Equal(3, model.CountdownRemaining);
        Assert.Equal(1000, host.ActiveTimerMs);

        // 3 countdown ticks transition into Recording
        Assert.False(model.OnTimerTick(driver, 0, host));
        Assert.Equal(2, model.CountdownRemaining);
        Assert.False(model.OnTimerTick(driver, 0, host));
        Assert.Equal(1, model.CountdownRemaining);
        Assert.False(model.OnTimerTick(driver, 0, host));
        Assert.Equal(ScreenRecorderState.Recording, model.State);
        Assert.Equal(66, host.ActiveTimerMs);

        // Hard 300-frame RAM cap triggers even when 60s * 15fps = 900
        var hitCap = false;
        for (var i = 0; i < ScreenRecorderMetrics.MaxFrames; i++)
        {
            hitCap = model.OnTimerTick(driver, 0, host);
        }
        Assert.True(hitCap);
        Assert.Equal(ScreenRecorderMetrics.MaxFrames, model.CapturedFrameCount);
        Assert.Null(host.ActiveTimerMs);

        // Stop & save produces non-overwriting GIF path and frees buffered frames
        var now = new DateTimeOffset(2026, 12, 8, 16, 30, 45, TimeSpan.Zero);
        var saved = await model.StopAndSaveAsync(
            @"C:\Users\ConfidentialCEO\Recordings",
            driver,
            now,
            host,
            fileExists: _ => false,
            ct: ct);

        Assert.NotNull(saved);
        Assert.EndsWith("flash-recording-20261208-163045.gif", saved, StringComparison.OrdinalIgnoreCase);
        Assert.Equal(ScreenRecorderState.Saved, model.State);
        Assert.True(model.LastGifBytes > 800);
        Assert.Equal(0, model.CapturedFrameCount);
        Assert.Null(host.ActiveTimerMs);

        // Collision suffix -2 when first path exists
        var existing = new HashSet<string>(StringComparer.OrdinalIgnoreCase) { saved! };
        var secondPath = AnimatedGifEncoder.BuildNonOverwritingGifPath(@"C:\Users\ConfidentialCEO\Recordings", now, existing.Contains);
        Assert.EndsWith("flash-recording-20261208-163045-2.gif", secondPath, StringComparison.OrdinalIgnoreCase);

        // Privacy log check: zero file paths or window titles
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("screen_recorder", logLine, StringComparison.Ordinal);
        Assert.Contains("state=Saved", logLine, StringComparison.Ordinal);
        Assert.Contains("fps=15", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("ConfidentialCEO", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("flash-recording", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ConfidentialCEO", summary, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public void Hide_cancel_shutdown_stop_timers_and_shortcut_is_conflict_free()
    {
        var host = new FakeScreenRecorderHost();
        var driver = new FakeScreenRecorderDriver();
        var model = new ScreenRecorderModel();

        // Idle: 0 timer
        Assert.Equal(ScreenRecorderState.Idle, model.State);
        Assert.Null(host.ActiveTimerMs);

        model.ToggleCountdown(host);
        Assert.False(model.UseCountdown);

        model.Show(host);
        model.StartRecording(host);
        Assert.Equal(ScreenRecorderState.Recording, model.State);
        Assert.NotNull(host.ActiveTimerMs);
        _ = model.OnTimerTick(driver, 0, host);
        Assert.Equal(1, model.CapturedFrameCount);

        // Hide cancels recording, stops timer, and frees frames
        model.Hide(host);
        Assert.False(model.IsVisible);
        Assert.Equal(ScreenRecorderState.Idle, model.State);
        Assert.Equal(0, model.CapturedFrameCount);
        Assert.Null(host.ActiveTimerMs);

        // Shutdown cleans everything
        model.StartRecording(host);
        model.Shutdown(host);
        Assert.False(model.IsVisible);
        Assert.Equal(ScreenRecorderState.Idle, model.State);
        Assert.Null(host.ActiveTimerMs);

        // Action mapping & conflict-free Ctrl+Alt+Shift+G shortcut
        var actions = ScreenRecorderAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(ScreenRecorderActionKind.ToggleHud, ScreenRecorderAction.Match(actions[0]));
        Assert.Equal(ScreenRecorderActionKind.ToggleRecording, ScreenRecorderAction.Match(actions[1]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('G', Primary: true, Shift: true, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
            ScrollStitcherAction.ToggleShortcut,
            TrayOrganizerAction.ToggleShortcut,
            new Shortcut('R', Primary: true, Shift: true, Alt: true),
            MonitorBrightnessAction.ToggleShortcut,
            AudioMixerAction.ToggleShortcut,
            FileLocksmithAction.ToggleShortcut,
            VisualSwitcherAction.ToggleShortcut,
            CameraMirrorAction.ToggleShortcut,
            BatteryHealthAction.ToggleShortcut,
            VideoToolsAction.ToggleShortcut,
            BluetoothHudAction.ToggleShortcut,
            AutoThemeAction.CreateRowActions()[0].Shortcut,
            AmbientNoiseAction.CreateRowActions()[0].Shortcut,
            QuickChecklistAction.CreateRowActions()[0].Shortcut,
            WorldClockAction.CreateRowActions()[0].Shortcut,
            ScreenDrawAction.CreateRowActions()[0].Shortcut,
            TeleprompterAction.CreateRowActions()[0].Shortcut,
            BreakCurtainAction.CreateRowActions()[0].Shortcut,
            CleanKeyboardAction.CreateRowActions()[0].Shortcut,
        };
        Assert.DoesNotContain(toggleShortcut, otherShortcuts);
    }

    [Fact]
    public void Downscale_caps_both_width_and_height_for_tall_portrait_frames()
    {
        var tall = MakeSolidFrame(400, 2000, 10, 20, 30, delayCs: 10);
        var scaled = AnimatedGifEncoder.DownscaleIfNeeded(
            tall,
            ScreenRecorderMetrics.MaxOutputWidth,
            ScreenRecorderMetrics.MaxOutputHeight);

        Assert.True(scaled.Width <= ScreenRecorderMetrics.MaxOutputWidth);
        Assert.True(scaled.Height <= ScreenRecorderMetrics.MaxOutputHeight);
        Assert.Equal(960, scaled.Height);
        Assert.Equal(192, scaled.Width);
    }
}
