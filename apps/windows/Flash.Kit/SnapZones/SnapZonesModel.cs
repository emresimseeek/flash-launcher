using System.Globalization;
using System.Text;
using System.Text.Json;
using Flash.Core;

namespace Flash.Kit.SnapZones;

/// <summary>Shared limits and gap constants for Custom Snap Zones.</summary>
public static class SnapZonesMetrics
{
    /// <summary>Maximum number of user-defined custom snap zones.</summary>
    public const int MaxCustomZones = 24;

    /// <summary>Minimum normalized width or height fraction (10%).</summary>
    public const double MinZoneFraction = 0.10;

    /// <summary>Default inset gap between snapped windows and work-area edges in pixels.</summary>
    public const int DefaultGapPx = 8;

    /// <summary>Maximum allowed inset gap in pixels.</summary>
    public const int MaxGapPx = 48;

    /// <summary>Maximum number of quick-select keyboard slots (1..9).</summary>
    public const int MaxQuickSlotCount = 9;
}

/// <summary>Integer pixel rectangle representing a monitor work area or projected snap target.</summary>
public readonly record struct SnapZoneRect(int X, int Y, int Width, int Height);

/// <summary>Shared identity for the Windows-side Custom Snap Zones action.</summary>
public static class SnapZonesAction
{
    /// <summary>Display title in the actions panel.</summary>
    public const string Title = "Custom Snap Zones";

    private const string SentinelIcon = "flash.snap_zones";

    /// <summary>Creates the synthetic actions-panel entry for opening Custom Snap Zones.</summary>
    public static RowAction CreateRowAction() =>
        new(
            Kind: RowActionKind.Activate,
            Pick: Pick.Action8,
            Shortcut: new Shortcut('Z', Primary: true, Shift: false, Alt: true),
            Title: Title,
            Footer: Title,
            NamesFrontApp: false,
            Icon: SentinelIcon);

    /// <summary>Returns true when <paramref name="action"/> is the synthetic Custom Snap Zones entry.</summary>
    public static bool IsMatch(RowAction action) =>
        action.Icon == SentinelIcon && action.Title == Title;
}

/// <summary>Normalized rectangular snap zone (<c>0.0..=1.0</c> coordinates) over any monitor work area.</summary>
public sealed record SnapZone(
    string Id,
    string Name,
    double X,
    double Y,
    double Width,
    double Height,
    bool IsBuiltIn)
{
    /// <summary>Creates a normalized <see cref="SnapZone"/> clamped strictly inside <c>[0.0, 1.0]</c>.</summary>
    public static SnapZone Normalize(
        string id,
        string name,
        double x,
        double y,
        double width,
        double height,
        bool isBuiltIn)
    {
        var cleanId = string.IsNullOrWhiteSpace(id) ? Guid.NewGuid().ToString("N") : id.Trim();
        var cleanName = string.IsNullOrWhiteSpace(name) ? "Custom Zone" : name.Trim();

        var maxOrigin = 1.0 - SnapZonesMetrics.MinZoneFraction;
        var nx = double.IsFinite(x) ? Math.Clamp(x, 0.0, maxOrigin) : 0.0;
        var ny = double.IsFinite(y) ? Math.Clamp(y, 0.0, maxOrigin) : 0.0;
        var maxW = Math.Max(SnapZonesMetrics.MinZoneFraction, 1.0 - nx);
        var maxH = Math.Max(SnapZonesMetrics.MinZoneFraction, 1.0 - ny);
        var nw = double.IsFinite(width)
            ? Math.Clamp(width, SnapZonesMetrics.MinZoneFraction, maxW)
            : SnapZonesMetrics.MinZoneFraction;
        var nh = double.IsFinite(height)
            ? Math.Clamp(height, SnapZonesMetrics.MinZoneFraction, maxH)
            : SnapZonesMetrics.MinZoneFraction;

        return new SnapZone(
            cleanId,
            cleanName,
            Math.Round(nx, 4, MidpointRounding.AwayFromZero),
            Math.Round(ny, 4, MidpointRounding.AwayFromZero),
            Math.Round(nw, 4, MidpointRounding.AwayFromZero),
            Math.Round(nh, 4, MidpointRounding.AwayFromZero),
            isBuiltIn);
    }

    /// <summary>Projects this normalized zone into pixel coordinates inside <paramref name="workArea"/> with overflow protection.</summary>
    public SnapZoneRect ProjectRect(SnapZoneRect workArea, int gapPx = SnapZonesMetrics.DefaultGapPx)
    {
        var safeW = Math.Max(1, workArea.Width);
        var safeH = Math.Max(1, workArea.Height);
        var gap = Math.Clamp(gapPx, 0, SnapZonesMetrics.MaxGapPx);

        var rawLeft = workArea.X + (int)Math.Round(X * safeW, MidpointRounding.AwayFromZero);
        var rawTop = workArea.Y + (int)Math.Round(Y * safeH, MidpointRounding.AwayFromZero);
        var rawRight = workArea.X + (int)Math.Round((X + Width) * safeW, MidpointRounding.AwayFromZero);
        var rawBottom = workArea.Y + (int)Math.Round((Y + Height) * safeH, MidpointRounding.AwayFromZero);

        var maxGapX = Math.Max(0, (rawRight - rawLeft - 2) / 2);
        var maxGapY = Math.Max(0, (rawBottom - rawTop - 2) / 2);
        var gx = Math.Min(gap, maxGapX);
        var gy = Math.Min(gap, maxGapY);

        var left = Math.Clamp(rawLeft + gx, workArea.X, workArea.X + safeW - 1);
        var top = Math.Clamp(rawTop + gy, workArea.Y, workArea.Y + safeH - 1);
        var right = Math.Clamp(rawRight - gx, left + 1, workArea.X + safeW);
        var bottom = Math.Clamp(rawBottom - gy, top + 1, workArea.Y + safeH);

        return new SnapZoneRect(left, top, right - left, bottom - top);
    }
}

/// <summary>Persistence seam for custom snap zones JSON.</summary>
public interface ISnapZonesStorage
{
    /// <summary>Loads persisted JSON text, or returns null when absent.</summary>
    string? LoadJson();

    /// <summary>Persists custom zones JSON text.</summary>
    void SaveJson(string json);
}

/// <summary>In-memory <see cref="ISnapZonesStorage"/> for headless unit tests.</summary>
public sealed class MemorySnapZonesStorage : ISnapZonesStorage
{
    /// <summary>Current JSON payload stored in memory.</summary>
    public string? Json { get; set; }

    /// <inheritdoc />
    public string? LoadJson() => Json;

    /// <inheritdoc />
    public void SaveJson(string json) => Json = json;
}

/// <summary>Atomic file-backed <see cref="ISnapZonesStorage"/> storing <c>snap_zones.json</c>.</summary>
public sealed class FileSnapZonesStorage : ISnapZonesStorage
{
    private readonly string _path;

    /// <summary>Creates a file-backed storage pointing at <paramref name="filePath"/>.</summary>
    public FileSnapZonesStorage(string filePath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(filePath);
        _path = filePath;
    }

    /// <inheritdoc />
    public string? LoadJson()
    {
        try
        {
            return File.Exists(_path) ? File.ReadAllText(_path, Encoding.UTF8) : null;
        }
        catch (Exception)
        {
            return null;
        }
    }

    /// <inheritdoc />
    public void SaveJson(string json)
    {
        try
        {
            var dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var tmp = $"{_path}.tmp";
            File.WriteAllText(tmp, json, Encoding.UTF8);
            File.Move(tmp, _path, overwrite: true);
        }
        catch (Exception)
        {
            // Ignore transient IO failures; in-memory state remains valid.
        }
    }
}

/// <summary>Platform seam for moving a native window into a projected snap rectangle.</summary>
public interface ISnapZoneApplier
{
    /// <summary>Moves <paramref name="hwnd"/> into <paramref name="targetRect"/>; returns false safely on failure.</summary>
    bool ApplyZone(nint hwnd, SnapZoneRect targetRect);
}

/// <summary>Pure C# state store for built-in and custom snap zones with NativeAOT-safe JSON persistence.</summary>
public sealed class SnapZonesModel
{
    private static readonly SnapZone[] _builtIns =
    {
        SnapZone.Normalize("left-60", "Left 60%", 0.0, 0.0, 0.60, 1.0, isBuiltIn: true),
        SnapZone.Normalize("right-40", "Right 40%", 0.60, 0.0, 0.40, 1.0, isBuiltIn: true),
        SnapZone.Normalize("ultrawide-center-50", "Ultrawide Center 50%", 0.25, 0.0, 0.50, 1.0, isBuiltIn: true),
        SnapZone.Normalize("ultrawide-left-25", "Ultrawide Left 25%", 0.0, 0.0, 0.25, 1.0, isBuiltIn: true),
        SnapZone.Normalize("ultrawide-right-25", "Ultrawide Right 25%", 0.75, 0.0, 0.25, 1.0, isBuiltIn: true),
        SnapZone.Normalize("top-right-pip-30", "Top-Right PiP 30%", 0.70, 0.0, 0.30, 0.35, isBuiltIn: true),
        SnapZone.Normalize("focus-center-70", "Focus Center 70%", 0.15, 0.10, 0.70, 0.80, isBuiltIn: true),
    };

    private readonly ISnapZonesStorage? _storage;
    private readonly List<SnapZone> _custom = [];

    /// <summary>Creates a model with the 7 built-in zones and loads any saved custom zones from <paramref name="storage"/>.</summary>
    public SnapZonesModel(ISnapZonesStorage? storage = null)
    {
        _storage = storage;
        if (storage?.LoadJson() is { Length: > 0 } json)
        {
            foreach (var zone in DeserializeCustomZones(json))
            {
                if (_custom.Count < SnapZonesMetrics.MaxCustomZones)
                {
                    _custom.Add(zone);
                }
            }
        }
    }

    /// <summary>The 7 built-in pro snap zones.</summary>
    public static IReadOnlyList<SnapZone> BuiltInZones => _builtIns;

    /// <summary>Count of user-defined custom snap zones.</summary>
    public int CustomCount => _custom.Count;

    /// <summary>All zones in display order (built-ins followed by custom zones).</summary>
    public IReadOnlyList<SnapZone> Zones
    {
        get
        {
            var all = new List<SnapZone>(_builtIns.Length + _custom.Count);
            all.AddRange(_builtIns);
            all.AddRange(_custom);
            return all;
        }
    }

    /// <summary>Adds a new custom snap zone up to <see cref="SnapZonesMetrics.MaxCustomZones"/> and persists it.</summary>
    public SnapZone? AddCustom(
        string name,
        double x,
        double y,
        double width,
        double height,
        string? id = null)
    {
        if (_custom.Count >= SnapZonesMetrics.MaxCustomZones)
        {
            return null;
        }
        var zone = SnapZone.Normalize(
            id ?? $"custom-{Guid.NewGuid():N}",
            name,
            x,
            y,
            width,
            height,
            isBuiltIn: false);
        if (_builtIns.Any(z => string.Equals(z.Id, zone.Id, StringComparison.OrdinalIgnoreCase))
            || _custom.Any(z => string.Equals(z.Id, zone.Id, StringComparison.OrdinalIgnoreCase)))
        {
            return null;
        }
        _custom.Add(zone);
        Persist();
        return zone;
    }

    /// <summary>Updates an existing custom snap zone by id; returns null if not found or built-in.</summary>
    public SnapZone? UpdateCustom(string id, string name, double x, double y, double width, double height)
    {
        var idx = _custom.FindIndex(z => string.Equals(z.Id, id, StringComparison.OrdinalIgnoreCase));
        if (idx < 0)
        {
            return null;
        }
        var updated = SnapZone.Normalize(_custom[idx].Id, name, x, y, width, height, isBuiltIn: false);
        _custom[idx] = updated;
        Persist();
        return updated;
    }

    /// <summary>Removes a custom snap zone by id (built-in zones cannot be removed).</summary>
    public bool RemoveCustom(string id)
    {
        var idx = _custom.FindIndex(z => string.Equals(z.Id, id, StringComparison.OrdinalIgnoreCase));
        if (idx < 0)
        {
            return false;
        }
        _custom.RemoveAt(idx);
        Persist();
        return true;
    }

    /// <summary>Removes all custom snap zones and persists the reset.</summary>
    public int ResetCustom()
    {
        var count = _custom.Count;
        _custom.Clear();
        Persist();
        return count;
    }

    /// <summary>Returns the zone bound to quick-select slot <paramref name="oneBasedSlot"/> (<c>1..9</c>), or null.</summary>
    public SnapZone? ZoneForSlot(int oneBasedSlot)
    {
        if (oneBasedSlot < 1 || oneBasedSlot > SnapZonesMetrics.MaxQuickSlotCount)
        {
            return null;
        }
        var all = Zones;
        return oneBasedSlot <= all.Count ? all[oneBasedSlot - 1] : null;
    }

    /// <summary>Projects and applies the zone at quick-select slot <paramref name="oneBasedSlot"/> to <paramref name="hwnd"/>.</summary>
    public bool ApplySlot(
        int oneBasedSlot,
        nint hwnd,
        SnapZoneRect workArea,
        ISnapZoneApplier applier,
        int gapPx = SnapZonesMetrics.DefaultGapPx)
    {
        ArgumentNullException.ThrowIfNull(applier);
        if (hwnd == 0 || ZoneForSlot(oneBasedSlot) is not { } zone)
        {
            return false;
        }
        return applier.ApplyZone(hwnd, zone.ProjectRect(workArea, gapPx));
    }

    /// <summary>Projects and applies the zone with <paramref name="zoneId"/> to <paramref name="hwnd"/>.</summary>
    public bool ApplyZone(
        string zoneId,
        nint hwnd,
        SnapZoneRect workArea,
        ISnapZoneApplier applier,
        int gapPx = SnapZonesMetrics.DefaultGapPx)
    {
        ArgumentNullException.ThrowIfNull(applier);
        if (hwnd == 0 || string.IsNullOrWhiteSpace(zoneId))
        {
            return false;
        }
        var zone = Zones.FirstOrDefault(z => string.Equals(z.Id, zoneId, StringComparison.OrdinalIgnoreCase));
        if (zone is null)
        {
            return false;
        }
        return applier.ApplyZone(hwnd, zone.ProjectRect(workArea, gapPx));
    }

    /// <summary>Serializes custom snap zones using reflection-free <see cref="Utf8JsonWriter"/>.</summary>
    public static string SerializeCustomZones(IReadOnlyList<SnapZone> zones)
    {
        using var ms = new MemoryStream();
        using (var writer = new Utf8JsonWriter(ms, new JsonWriterOptions { Indented = true }))
        {
            writer.WriteStartArray();
            foreach (var z in zones)
            {
                if (z.IsBuiltIn)
                {
                    continue;
                }
                writer.WriteStartObject();
                writer.WriteString("id", z.Id);
                writer.WriteString("name", z.Name);
                writer.WriteNumber("x", z.X);
                writer.WriteNumber("y", z.Y);
                writer.WriteNumber("width", z.Width);
                writer.WriteNumber("height", z.Height);
                writer.WriteEndObject();
            }
            writer.WriteEndArray();
        }
        return Encoding.UTF8.GetString(ms.ToArray());
    }

    /// <summary>Deserializes custom snap zones using reflection-free <see cref="JsonDocument"/>; returns empty on corrupt JSON.</summary>
    public static SnapZone[] DeserializeCustomZones(string json)
    {
        if (string.IsNullOrWhiteSpace(json))
        {
            return Array.Empty<SnapZone>();
        }
        try
        {
            using var doc = JsonDocument.Parse(json);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
            {
                return Array.Empty<SnapZone>();
            }
            var list = new List<SnapZone>();
            var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            foreach (var el in doc.RootElement.EnumerateArray())
            {
                if (list.Count >= SnapZonesMetrics.MaxCustomZones || el.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                var id = el.TryGetProperty("id", out var idEl) && idEl.ValueKind == JsonValueKind.String
                    ? idEl.GetString() ?? string.Empty
                    : string.Empty;
                var name = el.TryGetProperty("name", out var nEl) && nEl.ValueKind == JsonValueKind.String
                    ? nEl.GetString() ?? string.Empty
                    : string.Empty;
                var x = el.TryGetProperty("x", out var xEl) && xEl.TryGetDouble(out var xv) ? xv : 0.0;
                var y = el.TryGetProperty("y", out var yEl) && yEl.TryGetDouble(out var yv) ? yv : 0.0;
                var w = el.TryGetProperty("width", out var wEl) && wEl.TryGetDouble(out var wv) ? wv : SnapZonesMetrics.MinZoneFraction;
                var h = el.TryGetProperty("height", out var hEl) && hEl.TryGetDouble(out var hv) ? hv : SnapZonesMetrics.MinZoneFraction;
                var normalized = SnapZone.Normalize(id, name, x, y, w, h, isBuiltIn: false);
                if (seen.Add(normalized.Id))
                {
                    list.Add(normalized);
                }
            }
            return list.ToArray();
        }
        catch (Exception)
        {
            return Array.Empty<SnapZone>();
        }
    }

    /// <summary>Formats a compact zone badge (e.g. <c>"1 · Left 60%"</c>).</summary>
    public static string FormatSlotLabel(int oneBasedSlot, SnapZone zone) =>
        $"{oneBasedSlot.ToString(CultureInfo.InvariantCulture)} \u00B7 {zone.Name}";

    private void Persist() => _storage?.SaveJson(SerializeCustomZones(_custom));
}
