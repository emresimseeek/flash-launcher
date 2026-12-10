using System.Text.Json;
using System.Text.Json.Serialization;

namespace Flash.Kit.Support;

/// <summary>Small flags the app keeps between runs (for example a note it has already shown).</summary>
public interface IKeyValueStore
{
    /// <summary>The value stored under <paramref name="key"/>, or null.</summary>
    string? Get(string key);

    /// <summary>Stores <paramref name="value"/> under <paramref name="key"/>.</summary>
    void Set(string key, string value);
}

/// <summary>A store that lives only as long as the process (the memory settings store of the tests).</summary>
public sealed class MemoryStore : IKeyValueStore
{
    private readonly Dictionary<string, string> _values = new(StringComparer.Ordinal);

    /// <inheritdoc />
    public string? Get(string key) => _values.GetValueOrDefault(key);

    /// <inheritdoc />
    public void Set(string key, string value) => _values[key] = value;
}

/// <summary>
/// ui-state.json in the cache folder. Read once at start; every change is written at once. When the
/// file cannot be written the values stay in memory for the rest of the process and one warning is
/// logged, so a flag set in this run is still honoured in this run.
/// </summary>
public sealed class JsonFileStore : IKeyValueStore
{
    private readonly string _path;
    private readonly Dictionary<string, string> _values;
    private readonly bool _writes;
    private bool _memoryOnly;

    /// <summary>Opens the store at <paramref name="path"/>; a missing or unreadable file starts empty.</summary>
    /// <param name="path">The file.</param>
    /// <param name="writes">False for a test run's stores: the file is read, every change stays in memory.</param>
    public JsonFileStore(string path, bool writes = true)
    {
        _path = path;
        _writes = writes;
        _values = Read(path);
    }

    /// <summary>Whether a write failed and the values now live only in memory.</summary>
    public bool MemoryOnly => _memoryOnly;

    /// <inheritdoc />
    public string? Get(string key) => _values.GetValueOrDefault(key);

    /// <inheritdoc />
    public void Set(string key, string value)
    {
        _values[key] = value;
        if (_memoryOnly || !_writes)
        {
            return;
        }
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
            File.WriteAllText(_path, JsonSerializer.Serialize(_values, UiStateJson.Default.DictionaryStringString));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            _memoryOnly = true;
            AppLog.Warn($"ui state not written type={e.GetType().Name}; kept in memory for this run");
        }
    }

    private static Dictionary<string, string> Read(string path)
    {
        try
        {
            var text = File.ReadAllText(path);
            return JsonSerializer.Deserialize(text, UiStateJson.Default.DictionaryStringString) is { } values
                ? new Dictionary<string, string>(values, StringComparer.Ordinal)
                : new(StringComparer.Ordinal);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException)
        {
            // Missing, unreadable or damaged: the flags start over, which only shows a note again.
            return new(StringComparer.Ordinal);
        }
    }
}

/// <summary>The source-generated serializer for the store (no reflection, so it works under NativeAOT).</summary>
[JsonSerializable(typeof(Dictionary<string, string>))]
internal sealed partial class UiStateJson : JsonSerializerContext;
