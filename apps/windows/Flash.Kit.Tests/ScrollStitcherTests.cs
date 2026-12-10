using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class ScrollStitcherTests
{
    private sealed class FakeScrollStitcherDriver : IScrollStitcherDriver
    {
        public ScrollFrameBuffer? NextFileBuffer { get; set; }
        public ScrollFrameBuffer? NextClipboardBuffer { get; set; }
        public List<string> SavedPaths { get; } = [];
        public int CopyCount { get; private set; }

        public Task<ScrollFrameBuffer?> LoadImageFileAsync(string path, CancellationToken ct = default) =>
            Task.FromResult(NextFileBuffer);

        public Task<ScrollFrameBuffer?> ReadClipboardImageAsync(CancellationToken ct = default) =>
            Task.FromResult(NextClipboardBuffer);

        public Task<bool> CopyPngToClipboardAsync(ScrollFrameBuffer buffer, CancellationToken ct = default)
        {
            CopyCount++;
            return Task.FromResult(true);
        }

        public Task<bool> SavePngFileAsync(ScrollFrameBuffer buffer, string outputPath, CancellationToken ct = default)
        {
            SavedPaths.Add(outputPath);
            return Task.FromResult(true);
        }
    }

    private sealed class FakeScrollStitcherHost : IScrollStitcherHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    private static ScrollFrameBuffer MakeStripedFrame(int width, int height, int startRowId, int stickyHeaderPx = 0)
    {
        var pixels = new byte[width * height * 4];
        for (var y = 0; y < height; y++)
        {
            byte r;
            byte g;
            byte b;
            if (y < stickyHeaderPx)
            {
                // Fixed navbar color independent of scroll position
                r = 250;
                g = 250;
                b = 250;
            }
            else
            {
                var rowId = startRowId + (y - stickyHeaderPx);
                r = (byte)((rowId * 37) % 251);
                g = (byte)((rowId * 73 + 19) % 251);
                b = (byte)((rowId * 113 + 41) % 251);
            }

            var rowOff = y * width * 4;
            for (var x = 0; x < width; x++)
            {
                var idx = rowOff + (x * 4);
                pixels[idx] = b;
                pixels[idx + 1] = g;
                pixels[idx + 2] = r;
                pixels[idx + 3] = 255;
            }
        }
        return new ScrollFrameBuffer(width, height, pixels);
    }

    [Fact]
    public void Detects_exact_vertical_overlap_and_stitches_pixel_accurately()
    {
        // Two 120x100 frames with exact 30 px vertical overlap (rows 70..99 of frame 1 == rows 0..29 of frame 2)
        var frame1 = MakeStripedFrame(120, 100, startRowId: 0);
        var frame2 = MakeStripedFrame(120, 100, startRowId: 70);

        var match = ScrollStitcherEngine.DetectVerticalOverlap(frame1, frame2);
        Assert.Equal(30, match.OverlapPx);
        Assert.Equal(100, match.ConfidencePercent);

        var stitched = ScrollStitcherEngine.StitchFrames([frame1, frame2], [match.OverlapPx]);
        Assert.NotNull(stitched);
        Assert.False(stitched!.WasHeightCapped);
        Assert.Equal(120, stitched.Buffer.Width);
        Assert.Equal(170, stitched.Buffer.Height);

        // Verify top row (rowId=0) and bottom row (rowId=169) pixel accuracy
        Assert.Equal((byte)((0 * 113 + 41) % 251), stitched.Buffer.Pixels[0]);
        var lastRowOff = 169 * 120 * 4;
        Assert.Equal((byte)((169 * 113 + 41) % 251), stitched.Buffer.Pixels[lastRowOff]);
    }

    [Fact]
    public void Skips_sticky_header_when_detecting_overlap_and_stitching()
    {
        // Frame 1: rows 0..99 (no sticky header on first frame content, bottom 30 rows are rowId 70..99)
        var frame1 = MakeStripedFrame(120, 100, startRowId: 0, stickyHeaderPx: 0);
        // Frame 2: 20 px fixed sticky navbar at top, followed by rows 70..149 (30 px overlap after sticky header)
        var frame2 = MakeStripedFrame(120, 100, startRowId: 70, stickyHeaderPx: 20);

        var match = ScrollStitcherEngine.DetectVerticalOverlap(frame1, frame2, stickyHeaderPx: 20, stickyFooterPx: 0);
        Assert.Equal(30, match.OverlapPx);
        Assert.Equal(100, match.ConfidencePercent);

        var stitched = ScrollStitcherEngine.StitchFrames([frame1, frame2], [match.OverlapPx], stickyHeaderPx: 20, stickyFooterPx: 0);
        Assert.NotNull(stitched);
        // 100 + (100 - 20 sticky - 30 overlap) = 150 px
        Assert.Equal(150, stitched!.Buffer.Height);
    }

    [Fact]
    public void Enforces_32_frame_and_16384_px_height_oom_caps_and_non_overwriting_png_paths()
    {
        var host = new FakeScrollStitcherHost();
        var model = new ScrollStitcherModel();
        var tiny = MakeStripedFrame(16, 16, 0);

        for (var i = 0; i < ScrollStitcherEngine.MaxFrames; i++)
        {
            Assert.True(model.AddFrame(tiny, host));
        }
        // 33rd frame rejected cleanly
        Assert.False(model.AddFrame(tiny, host));
        Assert.Equal(ScrollStitcherEngine.MaxFrames, model.Frames.Count);

        // Height cap test: 20 frames of 1000 px each with 0 overlap => capped at 16,384 px
        var tallFrames = new List<ScrollFrameBuffer>();
        var zeroOverlaps = new List<int>();
        for (var i = 0; i < 20; i++)
        {
            tallFrames.Add(MakeStripedFrame(8, 1000, i * 1000));
            if (i > 0)
            {
                zeroOverlaps.Add(0);
            }
        }
        var capped = ScrollStitcherEngine.StitchFrames(tallFrames, zeroOverlaps);
        Assert.NotNull(capped);
        Assert.True(capped!.WasHeightCapped);
        Assert.Equal(ScrollStitcherEngine.MaxOutputHeight, capped.Buffer.Height);

        // Collision-free PNG naming
        var now = new DateTimeOffset(2026, 12, 8, 16, 20, 30, TimeSpan.Zero);
        var existing = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        var p1 = ScrollStitcherEngine.BuildNonOverwritingPngPath(@"C:\Pics", now, existing.Contains);
        Assert.EndsWith("flash-scroll-stitch-20261208-162030.png", p1, StringComparison.OrdinalIgnoreCase);

        existing.Add(p1);
        var p2 = ScrollStitcherEngine.BuildNonOverwritingPngPath(@"C:\Pics", now, existing.Contains);
        Assert.EndsWith("flash-scroll-stitch-20261208-162030-2.png", p2, StringComparison.OrdinalIgnoreCase);
    }

    [Fact]
    public async Task Privacy_logs_clean_shutdown_clears_buffers_and_shortcut_is_conflict_free()
    {
        var ct = TestContext.Current.CancellationToken;
        var host = new FakeScrollStitcherHost();
        var driver = new FakeScrollStitcherDriver
        {
            NextFileBuffer = MakeStripedFrame(120, 100, 0),
            NextClipboardBuffer = MakeStripedFrame(120, 100, 70),
        };

        var model = new ScrollStitcherModel();
        model.Show(host);

        var secretPath = @"C:\Users\ConfidentialCEO\SecretInvoice_2026.png";
        Assert.True(await model.AddImageFileAsync(secretPath, driver, host, ct));
        Assert.True(await model.PasteClipboardFrameAsync(driver, host, ct));
        Assert.Equal(2, model.Frames.Count);
        Assert.Equal(170, model.OutputHeight);

        Assert.True(await model.CopyStitchedAsync(driver, host, ct));
        Assert.Equal(1, driver.CopyCount);

        var saved = await model.SaveStitchedAsync(
            @"C:\Users\ConfidentialCEO\Exports",
            driver,
            new DateTimeOffset(2026, 12, 8, 16, 20, 30, TimeSpan.Zero),
            host,
            fileExists: _ => false,
            ct: ct);
        Assert.NotNull(saved);
        Assert.Single(driver.SavedPaths);

        // Negative privacy check: logs and summary MUST NEVER leak paths or file names
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("scroll_stitcher", logLine, StringComparison.Ordinal);
        Assert.Contains("frames=2", logLine, StringComparison.Ordinal);
        Assert.Contains("height=170", logLine, StringComparison.Ordinal);
        Assert.Contains("overlap=30", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("ConfidentialCEO", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("SecretInvoice", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ConfidentialCEO", summary, StringComparison.OrdinalIgnoreCase);

        // Shutdown clears all buffers
        model.Shutdown();
        Assert.False(model.IsVisible);
        Assert.Empty(model.Frames);
        Assert.Equal(0, model.OutputHeight);

        // Action mapping & conflict-free Ctrl+Alt+Shift+S shortcut
        var actions = ScrollStitcherAction.CreateRowActions();
        Assert.Equal(2, actions.Count);
        Assert.Equal(ScrollStitcherActionKind.ToggleHud, ScrollStitcherAction.Match(actions[0]));
        Assert.Equal(ScrollStitcherActionKind.PasteFromClipboard, ScrollStitcherAction.Match(actions[1]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('S', Primary: true, Shift: true, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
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
    public void Rejects_flat_color_overlap_and_preserves_manual_nudges_on_append()
    {
        // Two solid white frames must NOT collapse to max overlap on flat-color ties.
        var solidPixels = new byte[64 * 80 * 4];
        Array.Fill(solidPixels, (byte)255);
        var solidA = new ScrollFrameBuffer(64, 80, solidPixels);
        var solidB = new ScrollFrameBuffer(64, 80, (byte[])solidPixels.Clone());
        var flatMatch = ScrollStitcherEngine.DetectVerticalOverlap(solidA, solidB);
        Assert.Equal(0, flatMatch.OverlapPx);

        // Appending a third frame preserves manual overlap nudge on seam 0->1.
        var host = new FakeScrollStitcherHost();
        var model = new ScrollStitcherModel();
        var f1 = MakeStripedFrame(120, 100, startRowId: 0);
        var f2 = MakeStripedFrame(120, 100, startRowId: 70);
        var f3 = MakeStripedFrame(120, 100, startRowId: 140);
        Assert.True(model.AddFrame(f1, host));
        Assert.True(model.AddFrame(f2, host));
        Assert.True(model.NudgeOverlap(1, 8, host));
        Assert.Equal(8, model.Frames[1].ManualOverlapOffsetPx);

        Assert.True(model.AddFrame(f3, host));
        Assert.Equal(8, model.Frames[1].ManualOverlapOffsetPx);
        Assert.Equal(38, model.Frames[1].EffectiveOverlapPx);
    }
}
