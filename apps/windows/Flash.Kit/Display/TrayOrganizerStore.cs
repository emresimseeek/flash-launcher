using System.Text.Json;

namespace Flash.Kit.Display;

/// <summary>Persisted configuration for the Collapsible Quick-Tools Tray Organizer.</summary>
public sealed record TrayOrganizerConfig(
    bool IsEnabled,
    TrayAutoRehideInterval AutoRehide,
    TrayDockEdge DockEdge,
    IReadOnlyList<TrayQuickToolKind> PinnedTools)
{
    /// <summary>Default configuration: disabled (0 windows, 0 timers, 0 CPU) with 5 curated tools.</summary>
    public static TrayOrganizerConfig Default() => new(
        IsEnabled: false,
        AutoRehide: TrayAutoRehideInterval.Off,
        DockEdge: TrayDockEdge.TopRight,
        PinnedTools:
        [
            TrayQuickToolKind.AudioMixer,
            TrayQuickToolKind.MonitorBrightness,
            TrayQuickToolKind.MicMute,
            TrayQuickToolKind.VisualSwitcher,
            TrayQuickToolKind.BatteryHealth,
        ]);
}

/// <summary>Persistence interface for <see cref="TrayOrganizerConfig"/>.</summary>
public interface ITrayOrganizerStore
{
    /// <summary>Loads persisted configuration, falling back to defaults on missing or corrupt files.</summary>
    TrayOrganizerConfig Load();

    /// <summary>Persists configuration atomically.</summary>
    void Save(TrayOrganizerConfig config);
}

/// <summary>In-memory <see cref="ITrayOrganizerStore"/> for headless tests and memory-store mode.</summary>
public sealed class InMemoryTrayOrganizerStore : ITrayOrganizerStore
{
    private TrayOrganizerConfig _config;

    /// <summary>Creates an in-memory store with an optional initial configuration.</summary>
    public InMemoryTrayOrganizerStore(TrayOrganizerConfig? initial = null) =>
        _config = initial ?? TrayOrganizerConfig.Default();

    /// <inheritdoc />
    public TrayOrganizerConfig Load() => _config;

    /// <inheritdoc />
    public void Save(TrayOrganizerConfig config) => _config = config;
}

/// <summary>
/// NativeAOT reflection-free atomic JSON store for <see cref="TrayOrganizerConfig"/>.
/// Writes via temp file + atomic move and quarantines malformed files with a <c>.corrupt</c> suffix.
/// </summary>
public sealed class FileTrayOrganizerStore : ITrayOrganizerStore
{
    private readonly string _path;

    /// <summary>Creates a file-backed store at <paramref name="path"/>.</summary>
    public FileTrayOrganizerStore(string path) => _path = path;

    /// <inheritdoc />
    public TrayOrganizerConfig Load()
    {
        if (!File.Exists(_path))
        {
            return TrayOrganizerConfig.Default();
        }
        try
        {
            var bytes = File.ReadAllBytes(_path);
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
            {
                QuarantineCorruptFile();
                return TrayOrganizerConfig.Default();
            }

            var isEnabled = doc.RootElement.TryGetProperty("isEnabled", out var enProp)
                && enProp.ValueKind == JsonValueKind.True;

            var autoRehide = TrayAutoRehideInterval.Off;
            if (doc.RootElement.TryGetProperty("autoRehideSec", out var rhProp) && rhProp.TryGetInt32(out var rhSec))
            {
                autoRehide = ParseAutoRehide(rhSec);
            }

            var dockEdge = TrayDockEdge.TopRight;
            if (doc.RootElement.TryGetProperty("dockEdge", out var edgeProp) && edgeProp.ValueKind == JsonValueKind.String)
            {
                dockEdge = ParseDockEdge(edgeProp.GetString());
            }

            var pinned = new List<TrayQuickToolKind>();
            if (doc.RootElement.TryGetProperty("pinnedTools", out var arrProp) && arrProp.ValueKind == JsonValueKind.Array)
            {
                foreach (var item in arrProp.EnumerateArray())
                {
                    if (item.ValueKind == JsonValueKind.String
                        && TryParseTool(item.GetString(), out var tool)
                        && !pinned.Contains(tool))
                    {
                        pinned.Add(tool);
                    }
                }
            }

            return new TrayOrganizerConfig(
                IsEnabled: isEnabled,
                AutoRehide: autoRehide,
                DockEdge: dockEdge,
                PinnedTools: pinned.Count > 0 ? pinned : TrayOrganizerConfig.Default().PinnedTools);
        }
        catch
        {
            QuarantineCorruptFile();
            return TrayOrganizerConfig.Default();
        }
    }

    /// <inheritdoc />
    public void Save(TrayOrganizerConfig config)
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
                writer.WriteBoolean("isEnabled", config.IsEnabled);
                writer.WriteNumber("autoRehideSec", (int)config.AutoRehide);
                writer.WriteString("dockEdge", FormatDockEdge(config.DockEdge));
                writer.WriteStartArray("pinnedTools");
                for (var i = 0; i < config.PinnedTools.Count; i++)
                {
                    writer.WriteStringValue(FormatTool(config.PinnedTools[i]));
                }
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            File.Move(tempPath, _path, overwrite: true);
        }
        catch
        {
            // Ignore transient I/O errors.
        }
    }

    private static TrayAutoRehideInterval ParseAutoRehide(int seconds) => seconds switch
    {
        5 => TrayAutoRehideInterval.Seconds5,
        10 => TrayAutoRehideInterval.Seconds10,
        30 => TrayAutoRehideInterval.Seconds30,
        _ => TrayAutoRehideInterval.Off,
    };

    private static TrayDockEdge ParseDockEdge(string? raw) => raw switch
    {
        "BottomRight" => TrayDockEdge.BottomRight,
        "TopCenter" => TrayDockEdge.TopCenter,
        _ => TrayDockEdge.TopRight,
    };

    private static string FormatDockEdge(TrayDockEdge edge) => edge switch
    {
        TrayDockEdge.BottomRight => "BottomRight",
        TrayDockEdge.TopCenter => "TopCenter",
        _ => "TopRight",
    };

    private static bool TryParseTool(string? raw, out TrayQuickToolKind tool)
    {
        switch (raw)
        {
            case "AudioMixer":
                tool = TrayQuickToolKind.AudioMixer;
                return true;
            case "MonitorBrightness":
                tool = TrayQuickToolKind.MonitorBrightness;
                return true;
            case "MicMute":
                tool = TrayQuickToolKind.MicMute;
                return true;
            case "VisualSwitcher":
                tool = TrayQuickToolKind.VisualSwitcher;
                return true;
            case "FileLocksmith":
                tool = TrayQuickToolKind.FileLocksmith;
                return true;
            case "ColorLoupe":
                tool = TrayQuickToolKind.ColorLoupe;
                return true;
            case "BatteryHealth":
                tool = TrayQuickToolKind.BatteryHealth;
                return true;
            case "CameraMirror":
                tool = TrayQuickToolKind.CameraMirror;
                return true;
            case "TrayMonitor":
                tool = TrayQuickToolKind.TrayMonitor;
                return true;
            case "QuickChecklist":
                tool = TrayQuickToolKind.QuickChecklist;
                return true;
            default:
                tool = default;
                return false;
        }
    }

    private static string FormatTool(TrayQuickToolKind tool) => tool switch
    {
        TrayQuickToolKind.AudioMixer => "AudioMixer",
        TrayQuickToolKind.MonitorBrightness => "MonitorBrightness",
        TrayQuickToolKind.MicMute => "MicMute",
        TrayQuickToolKind.VisualSwitcher => "VisualSwitcher",
        TrayQuickToolKind.FileLocksmith => "FileLocksmith",
        TrayQuickToolKind.ColorLoupe => "ColorLoupe",
        TrayQuickToolKind.BatteryHealth => "BatteryHealth",
        TrayQuickToolKind.CameraMirror => "CameraMirror",
        TrayQuickToolKind.TrayMonitor => "TrayMonitor",
        TrayQuickToolKind.QuickChecklist => "QuickChecklist",
        _ => "AudioMixer",
    };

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
