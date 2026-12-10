using System.Text.Json;

namespace Flash.Kit.Display;

/// <summary>
/// Persisted configuration for Monitor Brightness. Keys are strictly deterministic display indices
/// (<c>display-1</c>, <c>display-2</c>); never stores monitor names, serial numbers, or EDID strings.
/// </summary>
public sealed record MonitorBrightnessConfig(
    bool SyncAll,
    IReadOnlyDictionary<string, int> DisplayBrightness)
{
    /// <summary>Returns the default configuration (Sync All off, no saved overrides).</summary>
    public static MonitorBrightnessConfig Default() =>
        new(SyncAll: false, DisplayBrightness: new Dictionary<string, int>(StringComparer.Ordinal));
}

/// <summary>Persistence abstraction for <see cref="MonitorBrightnessConfig"/>.</summary>
public interface IMonitorBrightnessStore
{
    /// <summary>Loads persisted configuration, falling back to defaults on missing or corrupt files.</summary>
    MonitorBrightnessConfig Load();

    /// <summary>Persists configuration atomically.</summary>
    void Save(MonitorBrightnessConfig config);
}

/// <summary>In-memory <see cref="IMonitorBrightnessStore"/> for headless tests and memory-store mode.</summary>
public sealed class InMemoryMonitorBrightnessStore : IMonitorBrightnessStore
{
    private MonitorBrightnessConfig _config;

    /// <summary>Creates an in-memory store with an optional initial configuration.</summary>
    public InMemoryMonitorBrightnessStore(MonitorBrightnessConfig? initial = null) =>
        _config = initial ?? MonitorBrightnessConfig.Default();

    /// <inheritdoc />
    public MonitorBrightnessConfig Load() => _config;

    /// <inheritdoc />
    public void Save(MonitorBrightnessConfig config) => _config = config;
}

/// <summary>
/// NativeAOT reflection-free atomic JSON store for <see cref="MonitorBrightnessConfig"/>.
/// Writes via temp file + atomic move and quarantines malformed files with a <c>.corrupt</c> suffix.
/// </summary>
public sealed class FileMonitorBrightnessStore : IMonitorBrightnessStore
{
    private readonly string _path;

    /// <summary>Creates a file-backed store at <paramref name="path"/>.</summary>
    public FileMonitorBrightnessStore(string path) => _path = path;

    /// <inheritdoc />
    public MonitorBrightnessConfig Load()
    {
        if (!File.Exists(_path))
        {
            return MonitorBrightnessConfig.Default();
        }
        try
        {
            var bytes = File.ReadAllBytes(_path);
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                QuarantineCorruptFile();
                return MonitorBrightnessConfig.Default();
            }

            var syncAll = doc.RootElement.TryGetProperty("syncAll", out var syncProp)
                && syncProp.ValueKind == JsonValueKind.True;

            var map = new Dictionary<string, int>(StringComparer.Ordinal);
            if (doc.RootElement.TryGetProperty("displays", out var displaysProp)
                && displaysProp.ValueKind == JsonValueKind.Object)
            {
                foreach (var entry in displaysProp.EnumerateObject())
                {
                    if (!IsSafeDisplayKey(entry.Name) || !entry.Value.TryGetInt32(out var pct))
                    {
                        continue;
                    }
                    map[entry.Name] = MonitorBrightnessMetrics.ClampBrightness(pct);
                }
            }

            return new MonitorBrightnessConfig(syncAll, map);
        }
        catch
        {
            QuarantineCorruptFile();
            return MonitorBrightnessConfig.Default();
        }
    }

    /// <inheritdoc />
    public void Save(MonitorBrightnessConfig config)
    {
        try
        {
            var dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var tempPath = string.Concat(_path, ".", Guid.NewGuid().ToString("N")[..8], ".tmp");
            using (var stream = new FileStream(tempPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartObject();
                writer.WriteBoolean("syncAll", config.SyncAll);
                writer.WriteStartObject("displays");
                foreach (var kv in config.DisplayBrightness)
                {
                    if (IsSafeDisplayKey(kv.Key))
                    {
                        writer.WriteNumber(kv.Key, MonitorBrightnessMetrics.ClampBrightness(kv.Value));
                    }
                }
                writer.WriteEndObject();
                writer.WriteEndObject();
            }
            File.Move(tempPath, _path, overwrite: true);
        }
        catch
        {
            // Ignore transient I/O errors.
        }
    }

    private static bool IsSafeDisplayKey(string key) =>
        key.StartsWith("display-", StringComparison.Ordinal)
        && key.Length is > 8 and <= 16
        && int.TryParse(key.AsSpan(8), out var n)
        && n is >= 1 and <= 64;

    private void QuarantineCorruptFile()
    {
        try
        {
            if (File.Exists(_path))
            {
                File.Move(_path, string.Concat(_path, ".corrupt"), overwrite: true);
            }
        }
        catch
        {
            // Ignore quarantine failures.
        }
    }
}
