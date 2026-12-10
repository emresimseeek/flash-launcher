using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Capture region preset for the Quick Animated GIF Screen Recorder HUD.</summary>
public enum ScreenRecorderRegion
{
    /// <summary>Capture the active foreground window.</summary>
    ActiveWindow,

    /// <summary>Capture the primary display scaled down to &lt;= 960 px wide.</summary>
    PrimaryScreen,

    /// <summary>Capture a centered 960x540 region of the primary display.</summary>
    Center960x540,

    /// <summary>Capture a centered 640x480 region of the primary display.</summary>
    Center640x480,
}

/// <summary>Lifecycle state of the Quick Animated GIF Screen Recorder.</summary>
public enum ScreenRecorderState
{
    /// <summary>Ready to record (0 capture timers, 0 buffers).</summary>
    Idle,

    /// <summary>3-2-1 pre-recording countdown active.</summary>
    Countdown,

    /// <summary>Actively capturing frames on the FPS interval.</summary>
    Recording,

    /// <summary>Encoding captured frames into a GIF89a file.</summary>
    Encoding,

    /// <summary>GIF saved cleanly to disk.</summary>
    Saved,

    /// <summary>Capture or encoding failed.</summary>
    Error,
}

/// <summary>Actions exposed in the launcher Actions panel for the Screen Recorder HUD.</summary>
public enum ScreenRecorderActionKind
{
    /// <summary>Toggle the Quick Animated GIF Screen Recorder HUD window.</summary>
    ToggleHud,

    /// <summary>Start or stop a GIF screen recording.</summary>
    ToggleRecording,
}

/// <summary>Sizing, FPS, duration, and hard RAM safety bounds for the GIF Screen Recorder.</summary>
public static class ScreenRecorderMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 440;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 460;

    /// <summary>Hard RAM cap on frames buffered in a single recording.</summary>
    public const int MaxFrames = 300;

    /// <summary>Maximum output GIF width in pixels.</summary>
    public const int MaxOutputWidth = 960;

    /// <summary>Maximum output GIF height in pixels (bounds RAM for tall portrait captures).</summary>
    public const int MaxOutputHeight = 960;

    /// <summary>Optional pre-recording countdown duration in seconds.</summary>
    public const int CountdownSeconds = 3;

    /// <summary>Supported FPS presets.</summary>
    public static readonly int[] FpsPresets = [5, 10, 15];

    /// <summary>Supported maximum duration presets in seconds.</summary>
    public static readonly int[] MaxDurationPresets = [15, 30, 60];
}

/// <summary>Platform screen capture, file save, and reveal driver.</summary>
public interface IScreenRecorderDriver
{
    /// <summary>Captures a single downscaled BGRA32 frame for <paramref name="region"/>.</summary>
    GifFrame? CaptureFrame(ScreenRecorderRegion region, nint excludeHwnd, int maxOutputWidth, int delayCentiseconds);

    /// <summary>Writes encoded GIF89a bytes to <paramref name="outputPath"/>.</summary>
    Task<bool> WriteGifFileAsync(string outputPath, byte[] gifBytes, CancellationToken ct = default);

    /// <summary>Reveals <paramref name="outputPath"/> in File Explorer.</summary>
    bool RevealFile(string outputPath);

    /// <summary>Copies <paramref name="outputPath"/> to the system clipboard.</summary>
    bool CopyPathToClipboard(string outputPath);
}

/// <summary>Host callbacks for capture timer management and HUD rendering.</summary>
public interface IScreenRecorderHost
{
    /// <summary>Starts or stops the countdown/capture timer (null when Idle/Encoding/Saved/Error/hidden).</summary>
    void SetCaptureTimer(int? intervalMs);

    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the GIF Screen Recorder.</summary>
public static class ScreenRecorderAction
{
    /// <summary>Icon key for toggling the GIF Screen Recorder HUD.</summary>
    public const string ToggleIcon = "screen-recorder-toggle";

    /// <summary>Icon key for starting or stopping a GIF recording.</summary>
    public const string RecordIcon = "screen-recorder-record";

    /// <summary>Global shortcut to toggle the GIF Screen Recorder HUD (Ctrl+Alt+Shift+G, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('G', Primary: true, Shift: true, Alt: true);

    /// <summary>Creates the Actions-panel entries for the GIF Screen Recorder.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Quick Animated GIF Screen Recorder HUD",
            Footer: "GIF Recorder",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "GIF Recorder: Start / Stop Recording",
            Footer: "Start / Stop GIF",
            NamesFrontApp: false,
            Icon: RecordIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="ScreenRecorderActionKind"/>.</summary>
    public static ScreenRecorderActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => ScreenRecorderActionKind.ToggleHud,
        RecordIcon => ScreenRecorderActionKind.ToggleRecording,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Quick Animated GIF Screen Recorder HUD.
/// Enforces hard RAM limits (300 frames, 60s max, 960 px max width), manages Countdown -> Recording ->
/// Encoding -> Saved lifecycle, guarantees zero timers when idle, and formats strictly privacy-safe logs.
/// </summary>
public sealed class ScreenRecorderModel
{
    private readonly List<GifFrame> _frames = [];

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Current recorder lifecycle state.</summary>
    public ScreenRecorderState State { get; private set; } = ScreenRecorderState.Idle;

    /// <summary>Selected capture region.</summary>
    public ScreenRecorderRegion Region { get; private set; } = ScreenRecorderRegion.ActiveWindow;

    /// <summary>Selected frame rate (5, 10, or 15 fps).</summary>
    public int Fps { get; private set; } = 10;

    /// <summary>Selected maximum recording duration in seconds (15, 30, or 60s).</summary>
    public int MaxDurationSeconds { get; private set; } = 30;

    /// <summary>Whether a 3-2-1 pre-recording countdown is enabled.</summary>
    public bool UseCountdown { get; private set; } = true;

    /// <summary>Remaining countdown seconds when in <see cref="ScreenRecorderState.Countdown"/>.</summary>
    public int CountdownRemaining { get; private set; }

    /// <summary>Number of frames currently buffered.</summary>
    public int CapturedFrameCount => _frames.Count;

    /// <summary>Estimated elapsed recording seconds (<c>CapturedFrameCount / Fps</c>).</summary>
    public int ElapsedSeconds => Fps > 0 ? _frames.Count / Fps : 0;

    /// <summary>Size in bytes of the most recently encoded GIF.</summary>
    public int LastGifBytes { get; private set; }

    /// <summary>Path of the most recently saved GIF file, if any.</summary>
    public string? LastSavedPath { get; private set; }

    /// <summary>Non-PII status banner message for HUD display.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Marks the HUD visible.</summary>
    public void Show(IScreenRecorderHost? host = null)
    {
        IsVisible = true;
        LastAction = "show";
        host?.RenderHud();
    }

    /// <summary>Marks the HUD hidden and cancels any in-progress countdown/recording cleanly.</summary>
    public void Hide(IScreenRecorderHost? host = null)
    {
        IsVisible = false;
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording)
        {
            CancelRecording(host);
        }
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Updates the capture region when not recording.</summary>
    public void SetRegion(ScreenRecorderRegion region, IScreenRecorderHost? host = null)
    {
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording or ScreenRecorderState.Encoding)
        {
            return;
        }
        Region = region;
        LastAction = "set_region";
        host?.RenderHud();
    }

    /// <summary>Updates the FPS preset (5, 10, or 15) when not recording.</summary>
    public void SetFps(int fps, IScreenRecorderHost? host = null)
    {
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording or ScreenRecorderState.Encoding)
        {
            return;
        }
        Fps = fps switch
        {
            <= 5 => 5,
            >= 15 => 15,
            _ => 10,
        };
        LastAction = "set_fps";
        host?.RenderHud();
    }

    /// <summary>Updates the maximum duration preset (15, 30, or 60 seconds) when not recording.</summary>
    public void SetMaxDuration(int seconds, IScreenRecorderHost? host = null)
    {
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording or ScreenRecorderState.Encoding)
        {
            return;
        }
        MaxDurationSeconds = seconds switch
        {
            <= 15 => 15,
            >= 60 => 60,
            _ => 30,
        };
        LastAction = "set_duration";
        host?.RenderHud();
    }

    /// <summary>Toggles the 3-2-1 pre-recording countdown.</summary>
    public void ToggleCountdown(IScreenRecorderHost? host = null)
    {
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording or ScreenRecorderState.Encoding)
        {
            return;
        }
        UseCountdown = !UseCountdown;
        LastAction = "toggle_countdown";
        host?.RenderHud();
    }

    /// <summary>Starts a recording (via 3-2-1 countdown if enabled, or immediately).</summary>
    public void StartRecording(IScreenRecorderHost? host = null)
    {
        if (State is ScreenRecorderState.Countdown or ScreenRecorderState.Recording or ScreenRecorderState.Encoding)
        {
            return;
        }
        _frames.Clear();
        LastGifBytes = 0;
        LastSavedPath = null;
        StatusMessage = null;

        if (UseCountdown)
        {
            CountdownRemaining = ScreenRecorderMetrics.CountdownSeconds;
            State = ScreenRecorderState.Countdown;
            LastAction = "countdown";
            host?.SetCaptureTimer(1000);
        }
        else
        {
            State = ScreenRecorderState.Recording;
            LastAction = "recording";
            host?.SetCaptureTimer(Math.Max(50, 1000 / Fps));
        }
        host?.RenderHud();
    }

    /// <summary>
    /// Advances one timer tick (countdown or frame capture). Returns <c>true</c> when the hard frame
    /// or duration cap has been reached and the caller should immediately invoke <see cref="StopAndSaveAsync"/>.
    /// </summary>
    public bool OnTimerTick(
        IScreenRecorderDriver driver,
        nint excludeHwnd = 0,
        IScreenRecorderHost? host = null)
    {
        if (State == ScreenRecorderState.Countdown)
        {
            CountdownRemaining--;
            if (CountdownRemaining <= 0)
            {
                State = ScreenRecorderState.Recording;
                LastAction = "recording";
                host?.SetCaptureTimer(Math.Max(50, 1000 / Fps));
            }
            host?.RenderHud();
            return false;
        }

        if (State != ScreenRecorderState.Recording)
        {
            host?.SetCaptureTimer(null);
            return false;
        }

        var delayCs = Math.Max(2, 100 / Fps);
        var frame = driver.CaptureFrame(Region, excludeHwnd, ScreenRecorderMetrics.MaxOutputWidth, delayCs);
        return AddCapturedFrame(frame, host);
    }

    /// <summary>
    /// Advances a countdown tick without capturing a frame. Returns <c>true</c> when the recorder
    /// is actively in <see cref="ScreenRecorderState.Recording"/> and ready for an off-thread capture.
    /// </summary>
    public bool AdvanceCountdownOrReadyToCapture(IScreenRecorderHost? host = null)
    {
        if (State == ScreenRecorderState.Countdown)
        {
            CountdownRemaining--;
            if (CountdownRemaining <= 0)
            {
                State = ScreenRecorderState.Recording;
                LastAction = "recording";
                host?.SetCaptureTimer(Math.Max(50, 1000 / Fps));
            }
            host?.RenderHud();
            return false;
        }
        if (State != ScreenRecorderState.Recording)
        {
            host?.SetCaptureTimer(null);
            return false;
        }
        return true;
    }

    /// <summary>
    /// Appends a frame captured off the UI thread while still recording. Returns <c>true</c> when the
    /// hard frame or duration cap is reached and the caller should invoke <see cref="StopAndSaveAsync"/>.
    /// </summary>
    public bool AddCapturedFrame(GifFrame? frame, IScreenRecorderHost? host = null)
    {
        if (State != ScreenRecorderState.Recording)
        {
            return false;
        }
        if (frame is not null && frame.IsValid)
        {
            _frames.Add(frame);
        }

        var maxByDuration = MaxDurationSeconds * Fps;
        var cap = Math.Min(ScreenRecorderMetrics.MaxFrames, maxByDuration);
        var reachedCap = _frames.Count >= cap;
        if (reachedCap)
        {
            host?.SetCaptureTimer(null);
        }
        host?.RenderHud();
        return reachedCap;
    }

    /// <summary>Stops recording, encodes captured frames into GIF89a, and writes to a non-overwriting path.</summary>
    public async Task<string?> StopAndSaveAsync(
        string outputDirectory,
        IScreenRecorderDriver driver,
        DateTimeOffset now,
        IScreenRecorderHost? host = null,
        Func<string, bool>? fileExists = null,
        CancellationToken ct = default)
    {
        host?.SetCaptureTimer(null);

        if (_frames.Count == 0)
        {
            State = ScreenRecorderState.Idle;
            StatusMessage = "No frames captured";
            LastAction = "empty";
            host?.RenderHud();
            return null;
        }

        State = ScreenRecorderState.Encoding;
        LastAction = "encoding";
        host?.RenderHud();

        try
        {
            var snapshot = _frames.ToList();
            var gifBytes = await Task.Run(
                () => AnimatedGifEncoder.Encode(snapshot, ScreenRecorderMetrics.MaxOutputWidth),
                ct).ConfigureAwait(false);

            if (gifBytes.Length == 0)
            {
                State = ScreenRecorderState.Error;
                StatusMessage = "GIF encoding failed";
                LastAction = "encode_failed";
                return null;
            }

            var path = AnimatedGifEncoder.BuildNonOverwritingGifPath(outputDirectory, now, fileExists);
            var ok = await driver.WriteGifFileAsync(path, gifBytes, ct).ConfigureAwait(false);
            if (!ok)
            {
                State = ScreenRecorderState.Error;
                StatusMessage = "Failed to save GIF";
                LastAction = "save_failed";
                return null;
            }

            LastGifBytes = gifBytes.Length;
            LastSavedPath = path;
            State = ScreenRecorderState.Saved;
            StatusMessage = string.Format(
                CultureInfo.InvariantCulture,
                "Saved GIF ({0} frames, {1} KB)",
                snapshot.Count,
                Math.Max(1, gifBytes.Length / 1024));
            LastAction = "saved";
            return path;
        }
        catch (OperationCanceledException)
        {
            State = ScreenRecorderState.Idle;
            StatusMessage = "Recording cancelled";
            LastAction = "cancelled";
            return null;
        }
        catch
        {
            State = ScreenRecorderState.Error;
            StatusMessage = "Failed to save GIF";
            LastAction = "error";
            return null;
        }
        finally
        {
            _frames.Clear();
            host?.RenderHud();
        }
    }

    /// <summary>Cancels any active countdown or recording and frees all buffered frames.</summary>
    public void CancelRecording(IScreenRecorderHost? host = null)
    {
        host?.SetCaptureTimer(null);
        _frames.Clear();
        CountdownRemaining = 0;
        State = ScreenRecorderState.Idle;
        StatusMessage = null;
        LastAction = "cancelled";
        host?.RenderHud();
    }

    /// <summary>Shuts down the recorder cleanly, stopping timers and clearing all frame buffers.</summary>
    public void Shutdown(IScreenRecorderHost? host = null)
    {
        IsVisible = false;
        host?.SetCaptureTimer(null);
        _frames.Clear();
        CountdownRemaining = 0;
        State = ScreenRecorderState.Idle;
        LastAction = "shutdown";
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts and state only; zero paths or titles).</summary>
    public string FormatSummary() => State switch
    {
        ScreenRecorderState.Countdown => string.Format(CultureInfo.InvariantCulture, "GIF Recorder: Starting in {0}...", CountdownRemaining),
        ScreenRecorderState.Recording => string.Format(
            CultureInfo.InvariantCulture,
            "REC {0:00}:{1:00} ({2} frames)",
            ElapsedSeconds / 60,
            ElapsedSeconds % 60,
            CapturedFrameCount),
        ScreenRecorderState.Encoding => "GIF Recorder: Encoding...",
        ScreenRecorderState.Saved => string.Format(CultureInfo.InvariantCulture, "GIF Recorder: Saved ({0} KB)", Math.Max(1, LastGifBytes / 1024)),
        ScreenRecorderState.Error => "GIF Recorder: Error",
        _ => "GIF Recorder: Ready",
    };

    /// <summary>Formats a strictly privacy-safe log line (counts/enums only; never file paths or window titles).</summary>
    public string FormatLogLine() => string.Format(
        CultureInfo.InvariantCulture,
        "screen_recorder state={0} frames={1} fps={2} bytes={3} action={4}",
        State,
        CapturedFrameCount,
        Fps,
        LastGifBytes,
        LastAction);
}
