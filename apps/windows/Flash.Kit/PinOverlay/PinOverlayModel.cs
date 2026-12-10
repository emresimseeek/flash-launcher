using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Clipboard;

namespace Flash.Kit.PinOverlay;

/// <summary>Shared layout bounds and stepping constants for always-on-top pinned image overlays.</summary>
public static class PinOverlayMetrics
{
    /// <summary>Maximum number of concurrent pinned image overlay windows (FIFO eviction).</summary>
    public const int MaxCount = 8;

    /// <summary>Minimum zoom scale (25%).</summary>
    public const double MinScale = 0.25;

    /// <summary>Maximum zoom scale (400%).</summary>
    public const double MaxScale = 4.0;

    /// <summary>Default 1:1 zoom scale (100%).</summary>
    public const double DefaultScale = 1.0;

    /// <summary>Per-click / per-key zoom increment (25%).</summary>
    public const double ScaleStep = 0.25;

    /// <summary>Minimum window opacity (25%).</summary>
    public const double MinOpacity = 0.25;

    /// <summary>Maximum window opacity (100%).</summary>
    public const double MaxOpacity = 1.0;

    /// <summary>Default opaque state (100%).</summary>
    public const double DefaultOpacity = 1.0;

    /// <summary>Per-step opacity increment (15%).</summary>
    public const double OpacityStep = 0.15;

    /// <summary>Maximum initial edge length in effective pixels at 1.0x scale.</summary>
    public const double DefaultMaxEdge = 480.0;

    /// <summary>Minimum edge length in effective pixels so the overlay stays draggable.</summary>
    public const double MinEdge = 160.0;

    /// <summary>Fallback width when image dimensions are unavailable.</summary>
    public const double FallbackWidth = 360.0;

    /// <summary>Fallback height when image dimensions are unavailable.</summary>
    public const double FallbackHeight = 240.0;

    /// <summary>Diagonal cascade offset between successive overlays in effective pixels.</summary>
    public const double CascadeStep = 28.0;

    /// <summary>Margin kept inside the monitor work area when placing overlays.</summary>
    public const double ScreenMargin = 48.0;
}

/// <summary>Shared identity for the Windows-side "Pin to Screen" row action.</summary>
public static class PinOverlayAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Pin to Screen";

    /// <summary>Internal marker on <see cref="RowAction.Section"/> so interception never collides with core entries.</summary>
    private const string SentinelIcon = "flash.pin_overlay";

    /// <summary>Creates the synthetic actions-panel entry for pinning an eligible image row.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('P', Primary: true, Shift: true, Alt: false),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Pin to Screen entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;

    /// <summary>Returns true when a launcher row represents an image clip or screenshot that can be pinned.</summary>
    public static bool IsEligibleImageRow(ushort kind, string iconKey, string stableId) =>
        (kind == RecordKinds.Clip && ClipboardScope.IsThumbnailKey(iconKey))
        || (kind == RecordKinds.Screenshot && !string.IsNullOrWhiteSpace(stableId));
}

/// <summary>Integer rectangle in effective pixels used for headless overlay placement tests.</summary>
public readonly record struct OverlayBounds(int X, int Y, int Width, int Height);

/// <summary>Immutable snapshot of one floating always-on-top pinned image overlay.</summary>
public sealed record PinOverlayItem(
    Guid Id,
    string ImagePath,
    double BaseWidth,
    double BaseHeight,
    double Scale = PinOverlayMetrics.DefaultScale,
    double Opacity = PinOverlayMetrics.DefaultOpacity)
{
    /// <summary>Clamps a scale value into [<see cref="PinOverlayMetrics.MinScale"/>, <see cref="PinOverlayMetrics.MaxScale"/>].</summary>
    public static double ClampScale(double value) =>
        double.IsFinite(value)
            ? Math.Clamp(value, PinOverlayMetrics.MinScale, PinOverlayMetrics.MaxScale)
            : PinOverlayMetrics.DefaultScale;

    /// <summary>Clamps an opacity value into [<see cref="PinOverlayMetrics.MinOpacity"/>, <see cref="PinOverlayMetrics.MaxOpacity"/>].</summary>
    public static double ClampOpacity(double value) =>
        double.IsFinite(value)
            ? Math.Clamp(value, PinOverlayMetrics.MinOpacity, PinOverlayMetrics.MaxOpacity)
            : PinOverlayMetrics.DefaultOpacity;

    /// <summary>Computes the initial 1.0x content size preserving aspect ratio within configured bounds.</summary>
    public static (double Width, double Height) InitialContentSize(
        double rawWidth,
        double rawHeight,
        double maxEdge = PinOverlayMetrics.DefaultMaxEdge,
        double minEdge = PinOverlayMetrics.MinEdge)
    {
        if (!double.IsFinite(rawWidth) || !double.IsFinite(rawHeight) || rawWidth <= 0 || rawHeight <= 0)
        {
            return (PinOverlayMetrics.FallbackWidth, PinOverlayMetrics.FallbackHeight);
        }

        var width = rawWidth;
        var height = rawHeight;
        var longest = Math.Max(width, height);
        if (longest > maxEdge)
        {
            var ratio = maxEdge / longest;
            width *= ratio;
            height *= ratio;
        }

        var shortest = Math.Min(width, height);
        if (shortest < minEdge)
        {
            var ratio = minEdge / shortest;
            var scaledW = width * ratio;
            var scaledH = height * ratio;
            if (Math.Max(scaledW, scaledH) <= maxEdge)
            {
                width = scaledW;
                height = scaledH;
            }
            else
            {
                width = Math.Max(width, minEdge);
                height = Math.Max(height, minEdge);
            }
        }

        return (Math.Round(width), Math.Round(height));
    }

    /// <summary>Current scaled width in effective pixels, never below <see cref="PinOverlayMetrics.MinEdge"/>.</summary>
    public double ScaledWidth => Math.Max(Math.Round(BaseWidth * Scale), PinOverlayMetrics.MinEdge);

    /// <summary>Current scaled height in effective pixels, never below <see cref="PinOverlayMetrics.MinEdge"/>.</summary>
    public double ScaledHeight => Math.Max(Math.Round(BaseHeight * Scale), PinOverlayMetrics.MinEdge);

    /// <summary>Formatted zoom percentage, e.g. <c>"100%"</c>.</summary>
    public string ScaleText => $"{(int)Math.Round(Scale * 100.0)}%";

    /// <summary>Formatted opacity percentage, e.g. <c>"85%"</c>.</summary>
    public string OpacityText => $"{(int)Math.Round(Opacity * 100.0)}%";

    /// <summary>Compact HUD badge text showing zoom and, when translucent, opacity.</summary>
    public string HudBadgeText
    {
        get
        {
            var opacityPct = (int)Math.Round(Opacity * 100.0);
            return opacityPct >= 100 ? ScaleText : $"{ScaleText} · {OpacityText}";
        }
    }

    /// <summary>Computes a centered, gently cascaded frame inside <paramref name="workArea"/>.</summary>
    public static OverlayBounds CascadedBounds(double width, double height, int slotIndex, OverlayBounds workArea)
    {
        var maxW = Math.Max(workArea.Width - PinOverlayMetrics.ScreenMargin, PinOverlayMetrics.MinEdge);
        var maxH = Math.Max(workArea.Height - PinOverlayMetrics.ScreenMargin, PinOverlayMetrics.MinEdge);
        var clampedW = Math.Min(width, maxW);
        var clampedH = Math.Min(height, maxH);
        var step = (Math.Abs(slotIndex) % PinOverlayMetrics.MaxCount) * PinOverlayMetrics.CascadeStep;
        var centerX = workArea.X + ((workArea.Width - clampedW) / 2.0) + step;
        var centerY = workArea.Y + ((workArea.Height - clampedH) / 2.0) + step;
        var minX = workArea.X + (PinOverlayMetrics.ScreenMargin / 2.0);
        var maxX = Math.Max(minX, workArea.X + workArea.Width - clampedW - (PinOverlayMetrics.ScreenMargin / 2.0));
        var minY = workArea.Y + (PinOverlayMetrics.ScreenMargin / 2.0);
        var maxY = Math.Max(minY, workArea.Y + workArea.Height - clampedH - (PinOverlayMetrics.ScreenMargin / 2.0));
        return new OverlayBounds(
            (int)Math.Round(Math.Clamp(centerX, minX, maxX)),
            (int)Math.Round(Math.Clamp(centerY, minY, maxY)),
            (int)Math.Round(clampedW),
            (int)Math.Round(clampedH));
    }

    /// <summary>Computes a center-anchored resized frame clamped inside <paramref name="workArea"/>.</summary>
    public static OverlayBounds ResizedBounds(OverlayBounds current, double newWidth, double newHeight, OverlayBounds workArea)
    {
        var maxW = Math.Max(workArea.Width - PinOverlayMetrics.ScreenMargin, PinOverlayMetrics.MinEdge);
        var maxH = Math.Max(workArea.Height - PinOverlayMetrics.ScreenMargin, PinOverlayMetrics.MinEdge);
        var clampedW = Math.Min(newWidth, maxW);
        var clampedH = Math.Min(newHeight, maxH);
        var midX = current.X + (current.Width / 2.0);
        var midY = current.Y + (current.Height / 2.0);
        var rawX = midX - (clampedW / 2.0);
        var rawY = midY - (clampedH / 2.0);
        var maxX = Math.Max(workArea.X, workArea.X + workArea.Width - clampedW);
        var maxY = Math.Max(workArea.Y, workArea.Y + workArea.Height - clampedH);
        return new OverlayBounds(
            (int)Math.Round(Math.Clamp(rawX, workArea.X, maxX)),
            (int)Math.Round(Math.Clamp(rawY, workArea.Y, maxY)),
            (int)Math.Round(clampedW),
            (int)Math.Round(clampedH));
    }
}

/// <summary>Ordered state store for all active always-on-top pinned image overlays, enforcing FIFO eviction at <see cref="MaxCount"/>.</summary>
public sealed class PinOverlayModel
{
    private readonly List<PinOverlayItem> _items = [];

    /// <summary>Creates a store with the specified cap (defaults to <see cref="PinOverlayMetrics.MaxCount"/>).</summary>
    public PinOverlayModel(int maxCount = PinOverlayMetrics.MaxCount)
    {
        MaxCount = maxCount > 0 ? maxCount : PinOverlayMetrics.MaxCount;
    }

    /// <summary>Maximum simultaneous overlays allowed.</summary>
    public int MaxCount { get; }

    /// <summary>Current pinned overlays in creation order (oldest first).</summary>
    public IReadOnlyList<PinOverlayItem> Items => _items;

    /// <summary>Current count of pinned overlays.</summary>
    public int Count => _items.Count;

    /// <summary>Returns the item with <paramref name="id"/>, or null.</summary>
    public PinOverlayItem? Get(Guid id) => _items.FirstOrDefault(i => i.Id == id);

    /// <summary>Pins an image file with its natural pixel size; evicts the oldest overlay when at capacity.</summary>
    public (PinOverlayItem Added, Guid? EvictedId) PinImage(string imagePath, double width, double height, Guid? id = null)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(imagePath);
        Guid? evictedId = null;
        if (_items.Count >= MaxCount)
        {
            evictedId = _items[0].Id;
            _items.RemoveAt(0);
        }

        var (baseW, baseH) = PinOverlayItem.InitialContentSize(width, height);
        var item = new PinOverlayItem(
            id ?? Guid.NewGuid(),
            imagePath,
            baseW,
            baseH,
            PinOverlayMetrics.DefaultScale,
            PinOverlayMetrics.DefaultOpacity);
        _items.Add(item);
        return (item, evictedId);
    }

    /// <summary>Removes one pinned overlay by id; returns true if found.</summary>
    public bool Unpin(Guid id)
    {
        var idx = _items.FindIndex(i => i.Id == id);
        if (idx < 0)
        {
            return false;
        }
        _items.RemoveAt(idx);
        return true;
    }

    /// <summary>Removes all pinned overlays and returns their ids in order.</summary>
    public IReadOnlyList<Guid> UnpinAll()
    {
        var removed = _items.Select(i => i.Id).ToArray();
        _items.Clear();
        return removed;
    }

    /// <summary>Adjusts zoom by <paramref name="delta"/> and returns the updated item, or null if not found.</summary>
    public PinOverlayItem? Zoom(Guid id, double delta) =>
        Update(id, item => item with { Scale = PinOverlayItem.ClampScale(item.Scale + delta) });

    /// <summary>Resets zoom to 100% and returns the updated item, or null if not found.</summary>
    public PinOverlayItem? ResetZoom(Guid id) =>
        Update(id, item => item with { Scale = PinOverlayMetrics.DefaultScale });

    /// <summary>Adjusts opacity by <paramref name="delta"/> and returns the updated item, or null if not found.</summary>
    public PinOverlayItem? StepOpacity(Guid id, double delta) =>
        Update(id, item => item with { Opacity = PinOverlayItem.ClampOpacity(item.Opacity + delta) });

    /// <summary>Resets opacity to 100% and returns the updated item, or null if not found.</summary>
    public PinOverlayItem? ResetOpacity(Guid id) =>
        Update(id, item => item with { Opacity = PinOverlayMetrics.DefaultOpacity });

    private PinOverlayItem? Update(Guid id, Func<PinOverlayItem, PinOverlayItem> mutate)
    {
        var idx = _items.FindIndex(i => i.Id == id);
        if (idx < 0)
        {
            return null;
        }
        var updated = mutate(_items[idx]);
        _items[idx] = updated;
        return updated;
    }
}
