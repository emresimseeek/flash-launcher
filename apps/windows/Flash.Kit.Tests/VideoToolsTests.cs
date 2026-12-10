using Flash.Core;
using Flash.Kit.Audio;
using Flash.Kit.Display;

namespace Flash.Kit.Tests;

public sealed class VideoToolsTests
{
    private sealed class FakeVideoToolsDriver : IVideoToolsDriver
    {
        public bool Succeed { get; set; } = true;
        public bool CancelDuringExport { get; set; }
        public List<VideoExportRequest> Requests { get; } = [];
        public List<string> RevealedPaths { get; } = [];

        public Task<VideoProbeInfo?> ProbeAsync(string inputPath, CancellationToken ct = default) =>
            Task.FromResult<VideoProbeInfo?>(new VideoProbeInfo(120.0, 1920, 1080));

        public Task<bool> ExportAsync(
            VideoExportRequest request,
            IProgress<double>? progress = null,
            CancellationToken ct = default)
        {
            Requests.Add(request);
            progress?.Report(25.0);
            if (CancelDuringExport)
            {
                throw new OperationCanceledException(ct);
            }
            ct.ThrowIfCancellationRequested();
            progress?.Report(100.0);
            return Task.FromResult(Succeed);
        }

        public bool RevealOutput(string outputPath)
        {
            RevealedPaths.Add(outputPath);
            return true;
        }
    }

    private sealed class FakeVideoToolsHost : IVideoToolsHost
    {
        public int RenderCount { get; private set; }
        public void RenderHud() => RenderCount++;
    }

    [Fact]
    public void Validates_extensions_and_rejects_path_traversal()
    {
        Assert.True(VideoToolsModel.ValidateInputPath(@"C:\Videos\clip.mp4", checkExists: false));
        Assert.True(VideoToolsModel.ValidateInputPath(@"C:\Videos\clip.MOV", checkExists: false));
        Assert.True(VideoToolsModel.ValidateInputPath(@"C:\Videos\clip.m4v", checkExists: false));
        Assert.True(VideoToolsModel.ValidateInputPath(@"C:\Videos\clip.mkv", checkExists: false));
        Assert.True(VideoToolsModel.ValidateInputPath(@"C:\Videos\clip.wmv", checkExists: false));

        Assert.False(VideoToolsModel.ValidateInputPath(@"C:\Videos\script.exe", checkExists: false));
        Assert.False(VideoToolsModel.ValidateInputPath(@"C:\Videos\notes.txt", checkExists: false));
        Assert.False(VideoToolsModel.ValidateInputPath(@"C:\Videos\..\secret.mp4", checkExists: false));
        Assert.False(VideoToolsModel.ValidateInputPath("../escape.mov", checkExists: false));
        Assert.False(VideoToolsModel.ValidateInputPath("   ", checkExists: false));
    }

    [Fact]
    public void Generates_non_overwriting_output_paths_with_collision_suffixes()
    {
        var input = Path.Combine("C:", "Videos", "demo.mov");
        var existing = new HashSet<string>(StringComparer.OrdinalIgnoreCase);

        var comp1 = VideoToolsModel.BuildNonOverwritingOutputPath(input, VideoToolMode.Compress, existing.Contains);
        Assert.Equal(Path.Combine("C:", "Videos", "demo_compressed.mp4"), comp1);
        Assert.NotEqual(input, comp1);

        existing.Add(comp1);
        var comp2 = VideoToolsModel.BuildNonOverwritingOutputPath(input, VideoToolMode.Compress, existing.Contains);
        Assert.Equal(Path.Combine("C:", "Videos", "demo_compressed-2.mp4"), comp2);

        existing.Add(comp2);
        var comp3 = VideoToolsModel.BuildNonOverwritingOutputPath(input, VideoToolMode.Compress, existing.Contains);
        Assert.Equal(Path.Combine("C:", "Videos", "demo_compressed-3.mp4"), comp3);

        var trim1 = VideoToolsModel.BuildNonOverwritingOutputPath(input, VideoToolMode.Trim, existing.Contains);
        Assert.Equal(Path.Combine("C:", "Videos", "demo_trimmed.mp4"), trim1);

        var audio1 = VideoToolsModel.BuildNonOverwritingOutputPath(input, VideoToolMode.ExtractAudio, existing.Contains);
        Assert.Equal(Path.Combine("C:", "Videos", "demo_audio.m4a"), audio1);
    }

    [Fact]
    public void Validates_and_clamps_trim_bounds()
    {
        var model = new VideoToolsModel();
        Assert.True(model.SetInput(@"C:\Videos\talk.mp4", durationSeconds: 60.0, checkExists: false));
        model.SetMode(VideoToolMode.Trim);

        Assert.True(model.SetTrimRange(5.0, 25.0));
        Assert.Equal(5.0, model.TrimStartSeconds);
        Assert.Equal(25.0, model.TrimEndSeconds);

        Assert.False(model.SetTrimRange(-1.0, 10.0));
        Assert.False(model.SetTrimRange(20.0, 20.0));
        Assert.False(model.SetTrimRange(30.0, 10.0));
        Assert.False(model.SetTrimRange(10.0, 90.0));

        var clamped = VideoTrimRange.TryClamp(-5.0, 100.0, 60.0);
        Assert.NotNull(clamped);
        Assert.Equal(0.0, clamped!.StartSeconds);
        Assert.Equal(60.0, clamped.EndSeconds);
        Assert.Null(VideoTrimRange.TryClamp(30.0, 20.0, 60.0));
    }

    [Fact]
    public async Task Export_cancel_privacy_logging_shortcut_and_shutdown_work_cleanly()
    {
        var model = new VideoToolsModel();
        var host = new FakeVideoToolsHost();
        var driver = new FakeVideoToolsDriver();
        var ct = TestContext.Current.CancellationToken;
        var secretInput = @"C:\Users\ConfidentialCEO\PrivateBoardMeeting_2026.mp4";

        Assert.True(model.SetInput(secretInput, durationSeconds: 95.5, host: host, checkExists: false));
        model.SetMode(VideoToolMode.ExtractAudio, host);

        var ok = await model.ExportAsync(
            driver,
            host,
            fileExists: _ => false,
            checkInputExists: false,
            ct: ct);

        Assert.True(ok);
        Assert.Equal(VideoExportState.Succeeded, model.State);
        Assert.Equal(100, model.ProgressPercent);
        Assert.Single(driver.Requests);
        Assert.EndsWith("_audio.m4a", model.LastOutputPath, StringComparison.OrdinalIgnoreCase);

        // Negative privacy test: log line and summary must NEVER contain file path or file name.
        var logLine = model.FormatLogLine();
        var summary = model.FormatSummary();
        Assert.Contains("video_tools", logLine, StringComparison.Ordinal);
        Assert.Contains("mode=ExtractAudio", logLine, StringComparison.Ordinal);
        Assert.Contains("ok=True", logLine, StringComparison.Ordinal);
        Assert.DoesNotContain("ConfidentialCEO", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("PrivateBoardMeeting", logLine, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("ConfidentialCEO", summary, StringComparison.OrdinalIgnoreCase);
        Assert.DoesNotContain("PrivateBoardMeeting", summary, StringComparison.OrdinalIgnoreCase);

        // Cancellation path
        driver.CancelDuringExport = true;
        var cancelledOk = await model.ExportAsync(
            driver,
            host,
            fileExists: _ => false,
            checkInputExists: false,
            ct: ct);
        Assert.False(cancelledOk);
        Assert.Equal(VideoExportState.Cancelled, model.State);

        // Shutdown cleanup
        model.Show(host);
        Assert.True(model.IsVisible);
        model.Shutdown();
        Assert.False(model.IsVisible);

        // Action mapping & conflict-free Ctrl+Alt+V shortcut
        var actions = VideoToolsAction.CreateRowActions();
        Assert.Equal(4, actions.Count);
        Assert.Equal(VideoToolsActionKind.ToggleHud, VideoToolsAction.Match(actions[0]));
        Assert.Equal(VideoToolsActionKind.CompressVideo, VideoToolsAction.Match(actions[1]));
        Assert.Equal(VideoToolsActionKind.TrimVideo, VideoToolsAction.Match(actions[2]));
        Assert.Equal(VideoToolsActionKind.ExtractAudio, VideoToolsAction.Match(actions[3]));

        var toggleShortcut = actions[0].Shortcut;
        Assert.Equal(new Shortcut('V', Primary: true, Shift: false, Alt: true), toggleShortcut);

        var otherShortcuts = new Shortcut?[]
        {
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
}
