using System.Globalization;
using Flash.Core;

namespace Flash.Kit.Display;

/// <summary>Actions exposed in the launcher Actions panel for the Scrolling Capture Stitcher HUD.</summary>
public enum ScrollStitcherActionKind
{
    /// <summary>Toggle the Scrolling Capture Stitcher HUD window.</summary>
    ToggleHud,

    /// <summary>Open the HUD and paste an image frame from the clipboard.</summary>
    PasteFromClipboard,
}

/// <summary>Sizing and manual nudge constants for the Scrolling Capture Stitcher HUD.</summary>
public static class ScrollStitcherMetrics
{
    /// <summary>Default HUD window width in DIPs.</summary>
    public const int WindowWidth = 500;

    /// <summary>Default HUD window height in DIPs.</summary>
    public const int WindowHeight = 560;

    /// <summary>Manual seam overlap fine-tune step in pixels (+/- 4 px).</summary>
    public const int OverlapNudgeStepPx = 4;

    /// <summary>Sticky header/footer adjustment step in pixels.</summary>
    public const int StickyStepPx = 10;

    /// <summary>Supported input image file extensions.</summary>
    public static readonly string[] AllowedImageExtensions = [".png", ".jpg", ".jpeg", ".bmp", ".webp"];
}

/// <summary>Metadata and pixel buffer for one frame in the stitching queue.</summary>
public sealed record ScrollStitchFrameItem(
    int Index,
    ScrollFrameBuffer Buffer,
    int DetectedOverlapPx,
    int ManualOverlapOffsetPx,
    int ConfidencePercent)
{
    /// <summary>Effective seam overlap applied above this frame (clamped >= 0).</summary>
    public int EffectiveOverlapPx => Math.Max(0, DetectedOverlapPx + ManualOverlapOffsetPx);
}

/// <summary>Platform image decoding, clipboard image reading, and PNG saving/copying driver.</summary>
public interface IScrollStitcherDriver
{
    /// <summary>Loads an image file into a BGRA32 <see cref="ScrollFrameBuffer"/> off the UI thread.</summary>
    Task<ScrollFrameBuffer?> LoadImageFileAsync(string path, CancellationToken ct = default);

    /// <summary>Reads a non-concealed image from the system clipboard into a BGRA32 buffer.</summary>
    Task<ScrollFrameBuffer?> ReadClipboardImageAsync(CancellationToken ct = default);

    /// <summary>Encodes <paramref name="buffer"/> to PNG and places it onto the clipboard.</summary>
    Task<bool> CopyPngToClipboardAsync(ScrollFrameBuffer buffer, CancellationToken ct = default);

    /// <summary>Encodes <paramref name="buffer"/> and writes it as a PNG file to <paramref name="outputPath"/>.</summary>
    Task<bool> SavePngFileAsync(ScrollFrameBuffer buffer, string outputPath, CancellationToken ct = default);
}

/// <summary>Host callback for rendering updates to the Scrolling Capture Stitcher HUD.</summary>
public interface IScrollStitcherHost
{
    /// <summary>Renders the latest model state to the HUD window if open.</summary>
    void RenderHud();
}

/// <summary>Action descriptors and conflict-free shortcut mapping for the Scrolling Capture Stitcher.</summary>
public static class ScrollStitcherAction
{
    /// <summary>Icon key for toggling the Scrolling Capture Stitcher HUD.</summary>
    public const string ToggleIcon = "scroll-stitcher-toggle";

    /// <summary>Icon key for pasting a clipboard image into the stitcher.</summary>
    public const string PasteIcon = "scroll-stitcher-paste";

    /// <summary>Global shortcut to toggle the Scrolling Capture Stitcher HUD (Ctrl+Alt+Shift+S, conflict-free).</summary>
    public static readonly Shortcut ToggleShortcut = new('S', Primary: true, Shift: true, Alt: true);

    /// <summary>Creates the Actions-panel entries for the Scrolling Capture Stitcher.</summary>
    public static IReadOnlyList<RowAction> CreateRowActions() =>
    [
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: ToggleShortcut,
            Title: "Scrolling Capture Stitcher HUD",
            Footer: "Scroll Stitcher",
            NamesFrontApp: false,
            Icon: ToggleIcon),
        new RowAction(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: null,
            Title: "Scroll Stitcher: Paste Frame from Clipboard",
            Footer: "Paste Frame",
            NamesFrontApp: false,
            Icon: PasteIcon),
    ];

    /// <summary>Maps an invoked <see cref="RowAction"/> back to its <see cref="ScrollStitcherActionKind"/>.</summary>
    public static ScrollStitcherActionKind? Match(RowAction action) => action.Icon switch
    {
        ToggleIcon => ScrollStitcherActionKind.ToggleHud,
        PasteIcon => ScrollStitcherActionKind.PasteFromClipboard,
        _ => null,
    };
}

/// <summary>
/// Pure headless state machine for the Scrolling Capture Stitcher HUD.
/// Manages frame ordering, pixel-level overlap detection, sticky header/footer margins, OOM caps,
/// non-overwriting PNG export, and strictly privacy-safe count-only logging.
/// </summary>
public sealed class ScrollStitcherModel
{
    private readonly List<ScrollStitchFrameItem> _frames = [];

    /// <summary>Whether the HUD window is currently visible.</summary>
    public bool IsVisible { get; private set; }

    /// <summary>Sticky header height skipped on frames 2..N (0..160 px).</summary>
    public int StickyHeaderPx { get; private set; }

    /// <summary>Sticky footer height skipped on frames 1..N-1 (0..160 px).</summary>
    public int StickyFooterPx { get; private set; }

    /// <summary>Current frame queue.</summary>
    public IReadOnlyList<ScrollStitchFrameItem> Frames => _frames;

    /// <summary>Computed output width in pixels (0 when empty).</summary>
    public int OutputWidth { get; private set; }

    /// <summary>Computed output height in pixels (0 when empty).</summary>
    public int OutputHeight { get; private set; }

    /// <summary>Whether output height hit the 16,384 px OOM safety cap.</summary>
    public bool WasHeightCapped { get; private set; }

    /// <summary>Non-PII status banner message for HUD display.</summary>
    public string? StatusMessage { get; private set; }

    /// <summary>Short token naming the last operation for privacy-safe telemetry logs.</summary>
    public string LastAction { get; private set; } = "idle";

    /// <summary>Validates that <paramref name="path"/> has a supported image extension and no <c>..</c> traversal.</summary>
    public static bool ValidateImagePath(string? path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            return false;
        }
        var trimmed = path.Trim().Trim('"');
        var segments = trimmed.Split(['\\', '/'], StringSplitOptions.RemoveEmptyEntries);
        for (var i = 0; i < segments.Length; i++)
        {
            if (string.Equals(segments[i], "..", StringComparison.Ordinal))
            {
                return false;
            }
        }
        var ext = Path.GetExtension(trimmed);
        return !string.IsNullOrEmpty(ext)
            && ScrollStitcherMetrics.AllowedImageExtensions.Any(e => string.Equals(e, ext, StringComparison.OrdinalIgnoreCase));
    }

    /// <summary>Marks the HUD visible.</summary>
    public void Show(IScrollStitcherHost? host = null)
    {
        IsVisible = true;
        LastAction = "show";
        host?.RenderHud();
    }

    /// <summary>Marks the HUD hidden.</summary>
    public void Hide(IScrollStitcherHost? host = null)
    {
        IsVisible = false;
        LastAction = "hide";
        host?.RenderHud();
    }

    /// <summary>Appends a validated BGRA32 frame buffer (enforcing the 32-frame cap) and recomputes overlaps.</summary>
    public bool AddFrame(ScrollFrameBuffer? buffer, IScrollStitcherHost? host = null)
    {
        if (buffer is null || !buffer.IsValid)
        {
            StatusMessage = "Invalid image frame";
            LastAction = "invalid_frame";
            host?.RenderHud();
            return false;
        }

        if (_frames.Count >= ScrollStitcherEngine.MaxFrames)
        {
            StatusMessage = string.Format(
                CultureInfo.InvariantCulture,
                "Maximum {0} frames reached",
                ScrollStitcherEngine.MaxFrames);
            LastAction = "frame_cap";
            host?.RenderHud();
            return false;
        }

        _frames.Add(new ScrollStitchFrameItem(_frames.Count, buffer, 0, 0, 100));
        StatusMessage = null;
        LastAction = "add_frame";
        RecomputeOverlapsAndSize();
        host?.RenderHud();
        return true;
    }

    /// <summary>Loads an image file via <paramref name="driver"/> and appends it to the stitch queue.</summary>
    public async Task<bool> AddImageFileAsync(
        string? path,
        IScrollStitcherDriver driver,
        IScrollStitcherHost? host = null,
        CancellationToken ct = default)
    {
        if (!ValidateImagePath(path))
        {
            StatusMessage = "Unsupported image file";
            LastAction = "invalid_file";
            host?.RenderHud();
            return false;
        }

        var buffer = await driver.LoadImageFileAsync(path!.Trim().Trim('"'), ct).ConfigureAwait(false);
        return AddFrame(buffer, host);
    }

    /// <summary>Pastes a non-concealed image from the clipboard via <paramref name="driver"/>.</summary>
    public async Task<bool> PasteClipboardFrameAsync(
        IScrollStitcherDriver driver,
        IScrollStitcherHost? host = null,
        CancellationToken ct = default)
    {
        var buffer = await driver.ReadClipboardImageAsync(ct).ConfigureAwait(false);
        if (buffer is null)
        {
            StatusMessage = "No image available on clipboard";
            LastAction = "clipboard_empty";
            host?.RenderHud();
            return false;
        }
        return AddFrame(buffer, host);
    }

    /// <summary>Moves a frame up or down in the stitching order and recomputes seam overlaps.</summary>
    public bool MoveFrame(int index, int delta, IScrollStitcherHost? host = null)
    {
        var target = index + delta;
        if (index < 0 || index >= _frames.Count || target < 0 || target >= _frames.Count || index == target)
        {
            return false;
        }
        (_frames[index], _frames[target]) = (_frames[target], _frames[index]);
        LastAction = "reorder";
        RecomputeOverlapsAndSize();
        host?.RenderHud();
        return true;
    }

    /// <summary>Removes the frame at <paramref name="index"/> and recomputes overlaps.</summary>
    public bool RemoveFrame(int index, IScrollStitcherHost? host = null)
    {
        if (index < 0 || index >= _frames.Count)
        {
            return false;
        }
        _frames.RemoveAt(index);
        LastAction = "remove";
        RecomputeOverlapsAndSize();
        host?.RenderHud();
        return true;
    }

    /// <summary>Adjusts the manual overlap offset for frame <paramref name="index"/> by <paramref name="deltaPx"/> (+/- 4 px).</summary>
    public bool NudgeOverlap(int index, int deltaPx, IScrollStitcherHost? host = null)
    {
        if (index <= 0 || index >= _frames.Count)
        {
            return false;
        }
        var item = _frames[index];
        var nextOffset = item.ManualOverlapOffsetPx + deltaPx;
        var nextEffective = Math.Clamp(item.DetectedOverlapPx + nextOffset, 0, item.Buffer.Height);
        _frames[index] = item with { ManualOverlapOffsetPx = nextEffective - item.DetectedOverlapPx };
        LastAction = "nudge_overlap";
        RecomputeOutputSizeOnly();
        host?.RenderHud();
        return true;
    }

    /// <summary>Updates sticky header and footer exclusion margins (clamped 0..160 px) and recomputes overlaps.</summary>
    public void SetStickyMargins(int headerPx, int footerPx, IScrollStitcherHost? host = null)
    {
        StickyHeaderPx = Math.Clamp(headerPx, 0, ScrollStitcherEngine.MaxStickyMarginPx);
        StickyFooterPx = Math.Clamp(footerPx, 0, ScrollStitcherEngine.MaxStickyMarginPx);
        LastAction = "set_sticky";
        RecomputeOverlapsAndSize();
        host?.RenderHud();
    }

    /// <summary>Builds the stitched output buffer using current frames, overlaps, and sticky margins.</summary>
    public ScrollStitchOutput? BuildStitchedOutput()
    {
        if (_frames.Count == 0)
        {
            return null;
        }
        var buffers = _frames.Select(f => f.Buffer).ToList();
        var overlaps = _frames.Skip(1).Select(f => f.EffectiveOverlapPx).ToList();
        return ScrollStitcherEngine.StitchFrames(buffers, overlaps, StickyHeaderPx, StickyFooterPx);
    }

    /// <summary>Stitches all frames and copies the result as PNG onto the clipboard.</summary>
    public async Task<bool> CopyStitchedAsync(
        IScrollStitcherDriver driver,
        IScrollStitcherHost? host = null,
        CancellationToken ct = default)
    {
        var output = BuildStitchedOutput();
        if (output is null)
        {
            StatusMessage = "Add at least one frame first";
            LastAction = "copy_empty";
            host?.RenderHud();
            return false;
        }

        var ok = await driver.CopyPngToClipboardAsync(output.Buffer, ct).ConfigureAwait(false);
        StatusMessage = ok ? "Copied stitched PNG to clipboard" : "Failed to copy stitched PNG";
        LastAction = ok ? "copy_png" : "copy_failed";
        host?.RenderHud();
        return ok;
    }

    /// <summary>Stitches all frames and saves them to a collision-free PNG inside <paramref name="directory"/>.</summary>
    public async Task<string?> SaveStitchedAsync(
        string directory,
        IScrollStitcherDriver driver,
        DateTimeOffset now,
        IScrollStitcherHost? host = null,
        Func<string, bool>? fileExists = null,
        CancellationToken ct = default)
    {
        var output = BuildStitchedOutput();
        if (output is null || string.IsNullOrWhiteSpace(directory))
        {
            StatusMessage = "Add at least one frame first";
            LastAction = "save_empty";
            host?.RenderHud();
            return null;
        }

        var outPath = ScrollStitcherEngine.BuildNonOverwritingPngPath(directory, now, fileExists);
        var ok = await driver.SavePngFileAsync(output.Buffer, outPath, ct).ConfigureAwait(false);
        StatusMessage = ok ? "Saved stitched PNG" : "Failed to save stitched PNG";
        LastAction = ok ? "save_png" : "save_failed";
        host?.RenderHud();
        return ok ? outPath : null;
    }

    /// <summary>Clears all frames and resets output dimensions.</summary>
    public void Clear(IScrollStitcherHost? host = null)
    {
        _frames.Clear();
        OutputWidth = 0;
        OutputHeight = 0;
        WasHeightCapped = false;
        StatusMessage = null;
        LastAction = "clear";
        host?.RenderHud();
    }

    /// <summary>Releases all frame pixel buffers cleanly on shutdown.</summary>
    public void Shutdown()
    {
        IsVisible = false;
        _frames.Clear();
        OutputWidth = 0;
        OutputHeight = 0;
        WasHeightCapped = false;
        LastAction = "shutdown";
    }

    /// <summary>Formats a privacy-safe launcher status summary (counts and pixel dimensions only).</summary>
    public string FormatSummary() => _frames.Count == 0
        ? "Scroll Stitcher: Ready"
        : string.Format(
            CultureInfo.InvariantCulture,
            "Scroll Stitcher: {0} frames ({1}x{2})",
            _frames.Count,
            OutputWidth,
            OutputHeight);

    /// <summary>Formats a strictly privacy-safe log line (counts and dimensions only; never paths or clipboard text).</summary>
    public string FormatLogLine()
    {
        var totalOverlap = _frames.Skip(1).Sum(f => f.EffectiveOverlapPx);
        return string.Format(
            CultureInfo.InvariantCulture,
            "scroll_stitcher shown={0} frames={1} height={2} overlap={3} action={4}",
            IsVisible,
            _frames.Count,
            OutputHeight,
            totalOverlap,
            LastAction);
    }

    private void RecomputeOverlapsAndSize(bool preserveManualOffsets = true)
    {
        Dictionary<(ScrollFrameBuffer Upper, ScrollFrameBuffer Lower), int>? previousOffsets = null;
        if (preserveManualOffsets && _frames.Count > 1)
        {
            previousOffsets = new Dictionary<(ScrollFrameBuffer, ScrollFrameBuffer), int>(_frames.Count - 1);
            for (var i = 1; i < _frames.Count; i++)
            {
                if (_frames[i].ManualOverlapOffsetPx != 0)
                {
                    previousOffsets[(_frames[i - 1].Buffer, _frames[i].Buffer)] = _frames[i].ManualOverlapOffsetPx;
                }
            }
        }

        for (var i = 0; i < _frames.Count; i++)
        {
            if (i == 0)
            {
                _frames[i] = _frames[i] with
                {
                    Index = 0,
                    DetectedOverlapPx = 0,
                    ManualOverlapOffsetPx = 0,
                    ConfidencePercent = 100,
                };
            }
            else
            {
                var upper = _frames[i - 1].Buffer;
                var lower = _frames[i].Buffer;
                var match = ScrollStitcherEngine.DetectVerticalOverlap(
                    upper,
                    lower,
                    StickyHeaderPx,
                    StickyFooterPx);
                var manualOffset = 0;
                if (previousOffsets is not null
                    && previousOffsets.TryGetValue((upper, lower), out var savedOffset))
                {
                    var clampedEffective = Math.Clamp(match.OverlapPx + savedOffset, 0, lower.Height);
                    manualOffset = clampedEffective - match.OverlapPx;
                }
                _frames[i] = _frames[i] with
                {
                    Index = i,
                    DetectedOverlapPx = match.OverlapPx,
                    ManualOverlapOffsetPx = manualOffset,
                    ConfidencePercent = match.ConfidencePercent,
                };
            }
        }
        RecomputeOutputSizeOnly();
    }

    private void RecomputeOutputSizeOnly()
    {
        if (_frames.Count == 0)
        {
            OutputWidth = 0;
            OutputHeight = 0;
            WasHeightCapped = false;
            return;
        }

        OutputWidth = _frames.Min(f => f.Buffer.Width);
        var total = 0;
        var capped = false;
        for (var i = 0; i < _frames.Count; i++)
        {
            var h = _frames[i].Buffer.Height;
            var start = i == 0 ? 0 : Math.Clamp(StickyHeaderPx + _frames[i].EffectiveOverlapPx, 0, h);
            var end = i < _frames.Count - 1 ? Math.Max(start, h - StickyFooterPx) : h;
            var rows = Math.Max(0, end - start);
            if (total + rows > ScrollStitcherEngine.MaxOutputHeight)
            {
                total = ScrollStitcherEngine.MaxOutputHeight;
                capped = true;
                break;
            }
            total += rows;
        }
        OutputHeight = total;
        WasHeightCapped = capped;
    }
}
