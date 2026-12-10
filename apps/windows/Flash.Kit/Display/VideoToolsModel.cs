using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Operation mode for the Quick Video Compressor, Trimmer, and Audio Extractor HUD.</summary>
public enum VideoToolMode
{
    /// <summary>Re-encode video to a smaller MP4 using the selected quality preset.</summary>
    Compress,

    /// <summary>Trim video to a validated start/end time range.</summary>
    Trim,

    /// <summary>Extract the audio track to an AAC M4A file.</summary>
    ExtractAudio,
}

/// <summary>Target video quality preset for compression and trimming.</summary>
public enum VideoCompressPreset
{
    /// <summary>720p balanced size and quality.</summary>
    Hd720Medium,

    /// <summary>1080p high quality.</summary>
    Fhd1080High,

    /// <summary>Compact WVGA/480p for fast sharing.</summary>
    CompactShare,
}

/// <summary>Lifecycle state of a video export operation.</summary>
public enum VideoExportState
{
    /// <summary>No export is running.</summary>
    Idle,

    /// <summary>A transcode operation is currently in progress.</summary>
    Running,

    /// <summary>The last export completed successfully.</summary>
    Succeeded,

    /// <summary>The last export was cancelled by the user or on shutdown.</summary>
    Cancelled,

    /// <summary>The last export failed validation or transcoding.</summary>
    Failed,
}

/// <summary>Actions exposed in the launcher Actions panel for Video Tools.</summary>
public enum VideoToolsActionKind
{
    /// <summary>Toggle the Video Tools HUD window.</summary>
    ToggleHud,

    /// <summary>Open the Video Tools HUD in Compress mode.</summary>
    CompressVideo,

    /// <summary>Open the Video Tools HUD in Trim mode.</summary>
    TrimVideo,

    /// <summary>Open the Video Tools HUD in Extract Audio mode.</summary>
    ExtractAudio,
}

/// <summary>Sizing and bounds constants for the Video Tools HUD.</summary>
public static class VideoToolsMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 420;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 460;

    /// <summary>Maximum collision suffix attempts when generating a non-overwriting output path.</summary>
    public const int MaxOutputSuffixAttempts = 10_000;
}

/// <summary>Validated inclusive-start / exclusive-end trim interval in seconds.</summary>
public sealed record VideoTrimRange(double StartSeconds, double EndSeconds)
{
    /// <summary>Duration of the trimmed segment in seconds.</summary>
    public double LengthSeconds => Math.Max(0, EndSeconds - StartSeconds);

    /// <summary>Validates that <c>0 &lt;= StartSeconds &lt; EndSeconds &lt;= durationSeconds</c>.</summary>
    public bool IsValidForDuration(double durationSeconds) =>
        durationSeconds > 0
        && !double.IsNaN(StartSeconds)
        && !double.IsNaN(EndSeconds)
        && !double.IsInfinity(StartSeconds)
        && !double.IsInfinity(EndSeconds)
        && StartSeconds >= 0
        && EndSeconds > StartSeconds
        && EndSeconds <= durationSeconds + 0.001;

    /// <summary>Clamps raw start/end seconds to a valid range inside <paramref name="durationSeconds"/> when possible.</summary>
    public static VideoTrimRange? TryClamp(double rawStart, double rawEnd, double durationSeconds)
    {
        if (durationSeconds <= 0
            || double.IsNaN(rawStart) || double.IsInfinity(rawStart)
            || double.IsNaN(rawEnd) || double.IsInfinity(rawEnd))
        {
            return null;
        }
        var start = Math.Clamp(rawStart, 0, durationSeconds);
        var end = Math.Clamp(rawEnd, 0, durationSeconds);
        return end > start ? new VideoTrimRange(start, end) : null;
    }
}

/// <summary>Media metadata probed from an input video file.</summary>
public sealed record VideoProbeInfo(double DurationSeconds, int Width, int Height);

/// <summary>Immutable export request handed to <see cref="IVideoToolsDriver"/>.</summary>
public sealed record VideoExportRequest(
    string InputPath,
    string OutputPath,
    VideoToolMode Mode,
    VideoCompressPreset Preset,
    VideoTrimRange? TrimRange);

/// <summary>Platform media transcoding and file reveal driver (pure WinRT MediaTranscoder on Windows).</summary>
public interface IVideoToolsDriver
{
    /// <summary>Probes video duration and dimensions off the UI thread.</summary>
    Task<VideoProbeInfo?> ProbeAsync(string inputPath, CancellationToken ct = default);

    /// <summary>Transcodes or extracts audio according to <paramref name="request"/> with progress and cancellation.</summary>
    Task<bool> ExportAsync(
        VideoExportRequest request,
        IProgress<double>? progress = null,
        CancellationToken ct = default);

    /// <summary>Reveals the exported output file in File Explorer.</summary>
    bool RevealOutput(string outputPath);
}

/// <summary>Host callback for rendering updates to the Video Tools HUD window.</summary>
public interface IVideoToolsHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Video Tools HUD.</summary>
public static class VideoToolsAction
{
    /// <summary>Icon key for toggling the Video Tools HUD.</summary>
    public const string ToggleIcon = "video-tools-toggle";

    /// <summary>Icon key for opening Video Tools in Compress mode.</summary>
    public const string CompressIcon = "video-tools-compress";

    /// <summary>Icon key for opening Video Tools in Trim mode.</summary>
    public const string TrimIcon = "video-tools-trim";

    /// <summary>Icon key for opening Video Tools in Extract Audio mode.</summary>
    public const string AudioIcon = "video-tools-audio";

    /// <summary>Global shortcut to toggle the Video Tools HUD (Ctrl+Alt+V, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('V', Primary: true, Shift: false, Alt: true);

    /// <summary>Creates the Actions-panel entries for Video Tools.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Quick Video Compressor, Trimmer & Audio Extractor",
            Footer: "Video Tools",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Compress Video (MP4)",
            Footer: "Compress Video",
            NamesFrontApp: false,
            Icon: CompressIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Trim Video Clip",
            Footer: "Trim Video",
            NamesFrontApp: false,
            Icon: TrimIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Extract Audio from Video (.m4a)",
            Footer: "Extract Audio",
            NamesFrontApp: false,
            Icon: AudioIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="VideoToolsActionKind"/>.</summary>
    public static VideoToolsActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => VideoToolsActionKind.ToggleHud,
        CompressIcon => VideoToolsActionKind.CompressVideo,
        TrimIcon => VideoToolsActionKind.TrimVideo,
        AudioIcon => VideoToolsActionKind.ExtractAudio,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Quick Video Compressor, Trimmer, and Audio Extractor HUD.
/// Validates extensions and path traversal, generates non-overwriting output paths, validates trim bounds,
/// and formats strictly privacy-safe logs (zero file paths or file names).
/// </summary>
public sealed class VideoToolsModel
{
    private static readonly string[] _allowedExtensions = [".mp4", ".mov", ".m4v", ".mkv", ".wmv"];

    /// <summary>Allowed input video extensions.</summary>
    public static IReadOnlyList<string> AllowedExtensions => _allowedExtensions;

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Selected input video file path, if any.</summary>
    public string? InputPath { get; private set; }

    /// <summary>Probed duration of the selected video in seconds (0 if unknown).</summary>
    public double DurationSeconds { get; private set; }

    /// <summary>Active tool mode.</summary>
    public VideoToolMode Mode { get; private set; } = VideoToolMode.Compress;

    /// <summary>Active compression quality preset.</summary>
    public VideoCompressPreset Preset { get; private set; } = VideoCompressPreset.Hd720Medium;

    /// <summary>Trim start time in seconds.</summary>
    public double TrimStartSeconds { get; private set; }

    /// <summary>Trim end time in seconds.</summary>
    public double TrimEndSeconds { get; private set; }

    /// <summary>Current export lifecycle state.</summary>
    public VideoExportState State { get; private set; } = VideoExportState.Idle;

    /// <summary>Current export progress percentage (0..100).</summary>
    public int ProgressPercent { get; private set; }

    /// <summary>Output file path produced by the most recent successful export.</summary>
    public string? LastOutputPath { get; private set; }

    /// <summary>Non-PII validation or status message for HUD display.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Validates that <paramref name="path"/> has a supported video extension and no traversal segments.</summary>
    public static bool ValidateInputPath(string? path, bool checkExists = true)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return false;
        }
        var trimmed = path.Trim();
        if (HasTraversalSegment(trimmed))
        {
            return false;
        }
        var ext = Path.GetExtension(trimmed);
        if (string.IsNullOrEmpty(ext)
            || !_allowedExtensions.Any(e => string.Equals(e, ext, StringComparison.OrdinalIgnoreCase)))
        {
            return false;
        }
        return !checkExists || File.Exists(trimmed);
    }

    /// <summary>
    /// Generates an output path next to <paramref name="inputPath"/> that never overwrites the source
    /// or any existing file (<c>_compressed.mp4</c>, <c>_trimmed.mp4</c>, <c>_audio.m4a</c>, then <c>-2</c>, <c>-3</c>).
    /// </summary>
    public static string BuildNonOverwritingOutputPath(
        string inputPath,
        VideoToolMode mode,
        Func<string, bool>? fileExists = null)
    {
        var exists = fileExists ?? File.Exists;
        var dir = Path.GetDirectoryName(inputPath) ?? string.Empty;
        var stem = Path.GetFileNameWithoutExtension(inputPath);
        var (suffix, ext) = mode switch
        {
            VideoToolMode.Trim => ("_trimmed", ".mp4"),
            VideoToolMode.ExtractAudio => ("_audio", ".m4a"),
            _ => ("_compressed", ".mp4"),
        };

        var candidate = Path.Combine(dir, string.Concat(stem, suffix, ext));
        if (!string.Equals(candidate, inputPath, StringComparison.OrdinalIgnoreCase) && !exists(candidate))
        {
            return candidate;
        }

        for (var n = 2; n <= VideoToolsMetrics.MaxOutputSuffixAttempts; n++)
        {
            candidate = Path.Combine(
                dir,
                string.Format(CultureInfo.InvariantCulture, "{0}{1}-{2}{3}", stem, suffix, n, ext));
            if (!string.Equals(candidate, inputPath, StringComparison.OrdinalIgnoreCase) && !exists(candidate))
            {
                return candidate;
            }
        }

        return Path.Combine(
            dir,
            string.Format(CultureInfo.InvariantCulture, "{0}{1}-{2}{3}", stem, suffix, Guid.NewGuid().ToString("N")[..8], ext));
    }

    /// <summary>Marks the HUD visible.</summary>
    public void Show(IVideoToolsHost? host = null)
    {
        IsVisible = true;
        host?.RenderHud();
    }

    /// <summary>Marks the HUD hidden.</summary>
    public void Hide(IVideoToolsHost? host = null)
    {
        IsVisible = false;
        host?.RenderHud();
    }

    /// <summary>Selects a validated input video file and resets export state.</summary>
    public bool SetInput(
        string? path,
        double durationSeconds = 0,
        IVideoToolsHost? host = null,
        bool checkExists = true)
    {
        if (!ValidateInputPath(path, checkExists))
        {
            StatusMessage = "Unsupported or invalid video file";
            host?.RenderHud();
            return false;
        }

        InputPath = path!.Trim();
        DurationSeconds = Math.Max(0, durationSeconds);
        TrimStartSeconds = 0;
        TrimEndSeconds = DurationSeconds;
        State = VideoExportState.Idle;
        ProgressPercent = 0;
        LastOutputPath = null;
        StatusMessage = null;
        host?.RenderHud();
        return true;
    }

    /// <summary>Updates the probed duration of the currently selected input video.</summary>
    public void SetDuration(double durationSeconds, IVideoToolsHost? host = null)
    {
        DurationSeconds = Math.Max(0, durationSeconds);
        if (TrimEndSeconds <= 0 || TrimEndSeconds > DurationSeconds)
        {
            TrimEndSeconds = DurationSeconds;
        }
        if (TrimStartSeconds >= TrimEndSeconds)
        {
            TrimStartSeconds = 0;
        }
        host?.RenderHud();
    }

    /// <summary>Switches between Compress, Trim, and ExtractAudio modes.</summary>
    public void SetMode(VideoToolMode mode, IVideoToolsHost? host = null)
    {
        Mode = mode;
        StatusMessage = null;
        host?.RenderHud();
    }

    /// <summary>Updates the active compression quality preset.</summary>
    public void SetPreset(VideoCompressPreset preset, IVideoToolsHost? host = null)
    {
        Preset = preset;
        host?.RenderHud();
    }

    /// <summary>Validates and updates the trim start/end seconds.</summary>
    public bool SetTrimRange(double startSeconds, double endSeconds, IVideoToolsHost? host = null)
    {
        var candidate = new VideoTrimRange(startSeconds, endSeconds);
        if (DurationSeconds > 0 && !candidate.IsValidForDuration(DurationSeconds))
        {
            StatusMessage = "Trim range must satisfy 0 <= start < end <= duration";
            host?.RenderHud();
            return false;
        }
        if (DurationSeconds <= 0 && (startSeconds < 0 || endSeconds <= startSeconds))
        {
            StatusMessage = "Trim end must be greater than start";
            host?.RenderHud();
            return false;
        }
        TrimStartSeconds = startSeconds;
        TrimEndSeconds = endSeconds;
        StatusMessage = null;
        host?.RenderHud();
        return true;
    }

    /// <summary>Validates inputs, builds a non-overwriting output path, and runs the export via <paramref name="driver"/>.</summary>
    public async Task<bool> ExportAsync(
        IVideoToolsDriver driver,
        IVideoToolsHost? host = null,
        Func<string, bool>? fileExists = null,
        bool checkInputExists = true,
        CancellationToken ct = default)
    {
        if (!ValidateInputPath(InputPath, checkInputExists))
        {
            State = VideoExportState.Failed;
            StatusMessage = "Select a valid video file first";
            host?.RenderHud();
            return false;
        }

        VideoTrimRange? trimRange = null;
        if (Mode == VideoToolMode.Trim)
        {
            var range = new VideoTrimRange(TrimStartSeconds, TrimEndSeconds);
            var valid = DurationSeconds > 0
                ? range.IsValidForDuration(DurationSeconds)
                : (range.StartSeconds >= 0 && range.EndSeconds > range.StartSeconds);
            if (!valid)
            {
                State = VideoExportState.Failed;
                StatusMessage = "Invalid trim start/end range";
                host?.RenderHud();
                return false;
            }
            trimRange = range;
        }

        var outputPath = BuildNonOverwritingOutputPath(InputPath!, Mode, fileExists);
        var request = new VideoExportRequest(InputPath!, outputPath, Mode, Preset, trimRange);

        State = VideoExportState.Running;
        ProgressPercent = 0;
        LastOutputPath = null;
        StatusMessage = null;
        host?.RenderHud();

        var progress = new Progress<double>(pct =>
        {
            var clamped = Math.Clamp((int)Math.Round(pct), 0, 100);
            if (clamped != ProgressPercent && State == VideoExportState.Running)
            {
                ProgressPercent = clamped;
                host?.RenderHud();
            }
        });

        try
        {
            var ok = await driver.ExportAsync(request, progress, ct).ConfigureAwait(false);
            if (ct.IsCancellationRequested)
            {
                State = VideoExportState.Cancelled;
                StatusMessage = "Export cancelled";
                return false;
            }
            if (ok)
            {
                State = VideoExportState.Succeeded;
                ProgressPercent = 100;
                LastOutputPath = outputPath;
                StatusMessage = "Export complete";
                return true;
            }
            State = VideoExportState.Failed;
            StatusMessage = "Export failed";
            return false;
        }
        catch (OperationCanceledException)
        {
            State = VideoExportState.Cancelled;
            StatusMessage = "Export cancelled";
            return false;
        }
        catch
        {
            State = VideoExportState.Failed;
            StatusMessage = "Export failed";
            return false;
        }
        finally
        {
            host?.RenderHud();
        }
    }

    /// <summary>Resets visibility and state cleanly on shutdown.</summary>
    public void Shutdown()
    {
        IsVisible = false;
        if (State == VideoExportState.Running)
        {
            State = VideoExportState.Cancelled;
        }
    }

    /// <summary>Formats a privacy-safe launcher status summary (zero file paths or names).</summary>
    public string FormatSummary() => State switch
    {
        VideoExportState.Running => string.Format(CultureInfo.InvariantCulture, "Video Tools: {0} {1}%", Mode, ProgressPercent),
        VideoExportState.Succeeded => string.Format(CultureInfo.InvariantCulture, "Video Tools: Exported ({0})", Mode),
        VideoExportState.Cancelled => "Video Tools: Cancelled",
        VideoExportState.Failed => "Video Tools: Export failed",
        _ => string.Format(CultureInfo.InvariantCulture, "Video Tools: {0}", Mode),
    };

    /// <summary>Formats a strictly privacy-safe log line (counts/modes/booleans only; never file paths or names).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "video_tools mode={0} preset={1} durationSec={2:F1} state={3} progress={4} ok={5}",
        Mode,
        Preset,
        DurationSeconds,
        State,
        ProgressPercent,
        State == VideoExportState.Succeeded);

    private static bool HasTraversalSegment(string path)
    {
        var segments = path.Split(['\\', '/'], StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < segments.Length; i++)
        {
            if (string.Equals(segments[i], "..", StringComparison.Ordinal))
            {
                return true;
            }
        }
        return false;
    }
}
