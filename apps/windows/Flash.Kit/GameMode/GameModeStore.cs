using System.Text.Json;

namespace Flash.Kit.GameMode;

/// <summary>Where the Game Mode Guard's settings live.</summary>
public interface IGameModeStore
{
    /// <summary>The saved settings, or the defaults when none are saved or the file is unreadable.</summary>
    GameModeSettings Load();

    /// <summary>Saves <paramref name="settings"/>; a failed write keeps the settings for this run only.</summary>
    void Save(GameModeSettings settings);
}

/// <summary>Settings kept in memory (tests and the memory-store switch).</summary>
public sealed class InMemoryGameModeStore(GameModeSettings? initial = null) : IGameModeStore
{
    /// <summary>The settings last saved.</summary>
    public GameModeSettings Current { get; private set; } = initial ?? GameModeSettings.Default;

    /// <summary>How many times the settings were saved.</summary>
    public int Saves { get; private set; }

    /// <inheritdoc />
    public GameModeSettings Load() => Current;

    /// <inheritdoc />
    public void Save(GameModeSettings settings)
    {
        Current = settings;
        Saves++;
    }
}

/// <summary>
/// The settings as a small JSON file in the data folder, read and written with the reader and writer (no
/// reflection, so NativeAOT keeps it). A write goes to a temporary file first and then replaces the old one.
/// </summary>
public sealed class FileGameModeStore(string path) : IGameModeStore
{
    /// <inheritdoc />
    public GameModeSettings Load()
    {
        try
        {
            if (!File.Exists(path))
            {
                return GameModeSettings.Default;
            }
            using var doc = JsonDocument.Parse(File.ReadAllBytes(path));
            var root = doc.RootElement;
            if (root.ValueKind != JsonValueKind.Object)
            {
                return GameModeSettings.Default;
            }
            var enabled = !root.TryGetProperty("enabled", out var on) || on.ValueKind != JsonValueKind.False;
            var excluded = new List<string>();
            if (root.TryGetProperty("excluded", out var list) && list.ValueKind == JsonValueKind.Array)
            {
                foreach (var item in list.EnumerateArray())
                {
                    if (item.ValueKind == JsonValueKind.String && GameModeSettings.NormalizeProcess(item.GetString()) is { } name
                        && !excluded.Contains(name, StringComparer.Ordinal) && excluded.Count < GameModeSettings.MaxExcluded)
                    {
                        excluded.Add(name);
                    }
                }
            }
            return new GameModeSettings(enabled, excluded);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            return GameModeSettings.Default;
        }
    }

    /// <inheritdoc />
    public void Save(GameModeSettings settings)
    {
        ArgumentNullException.ThrowIfNull(settings);
        var temp = path + ".tmp";
        try
        {
            if (Path.GetDirectoryName(path) is { Length: > 0 } dir)
            {
                _ = Directory.CreateDirectory(dir);
            }
            using (var stream = new FileStream(temp, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartObject();
                writer.WriteBoolean("enabled", settings.Enabled);
                writer.WriteStartArray("excluded");
                foreach (var name in settings.Excluded)
                {
                    writer.WriteStringValue(name);
                }
                writer.WriteEndArray();
                writer.WriteEndObject();
            }
            File.Move(temp, path, overwrite: true);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            Support.AppLog.Warn($"game mode settings not saved type={e.GetType().Name}");
        }
    }
}
