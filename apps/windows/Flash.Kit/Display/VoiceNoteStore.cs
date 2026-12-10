using System.Globalization;
using System.Text.Json;

namespace Flash.Kit.Display;

/// <summary>Single locally persisted voice note with UTC timestamp.</summary>
public sealed record VoiceNoteEntry(string Id, DateTimeOffset CreatedAtUtc, string Text);

/// <summary>Persistence interface for locally saved voice notes.</summary>
public interface IVoiceNoteStore
{
    /// <summary>True when the most recent <see cref="Load"/> failed due to a transient I/O error rather than missing/corrupt data.</summary>
    bool LastLoadHadTransientError { get; }

    /// <summary>Loads saved notes (newest first), falling back to empty on missing or corrupt files.</summary>
    IReadOnlyList<VoiceNoteEntry> Load();

    /// <summary>Persists saved notes atomically (capped at <see cref="VoiceNoteMetrics.MaxSavedNotes"/>).</summary>
    void Save(IReadOnlyList<VoiceNoteEntry> notes);
}

/// <summary>In-memory <see cref="IVoiceNoteStore"/> for headless tests and memory-store mode.</summary>
public sealed class InMemoryVoiceNoteStore : IVoiceNoteStore
{
    private List<VoiceNoteEntry> _notes;

    /// <summary>Creates an in-memory store with optional initial notes.</summary>
    public InMemoryVoiceNoteStore(IEnumerable<VoiceNoteEntry>? initial = null) =>
        _notes = initial is null ? [] : initial.Take(VoiceNoteMetrics.MaxSavedNotes).ToList();

    /// <inheritdoc />
    public bool LastLoadHadTransientError { get; set; }

    /// <inheritdoc />
    public IReadOnlyList<VoiceNoteEntry> Load() => _notes.ToList();

    /// <inheritdoc />
    public void Save(IReadOnlyList<VoiceNoteEntry> notes)
    {
        if (LastLoadHadTransientError)
        {
            return;
        }
        _notes = notes.Take(VoiceNoteMetrics.MaxSavedNotes).ToList();
    }
}

/// <summary>
/// NativeAOT reflection-free atomic JSON store for <see cref="VoiceNoteEntry"/> records.
/// Writes via temp file + atomic move, quarantines malformed JSON with a <c>.corrupt</c> suffix,
/// and protects existing notes from being overwritten after a transient I/O read failure.
/// </summary>
public sealed class FileVoiceNoteStore : IVoiceNoteStore
{
    private readonly string _path;

    /// <summary>Creates a file-backed store at <paramref name="path"/>.</summary>
    public FileVoiceNoteStore(string path) => _path = path;

    /// <inheritdoc />
    public bool LastLoadHadTransientError { get; private set; }

    /// <inheritdoc />
    public IReadOnlyList<VoiceNoteEntry> Load()
    {
        LastLoadHadTransientError = false;
        if (!File.Exists(_path))
        {
            return [];
        }
        byte[] bytes;
        try
        {
            bytes = File.ReadAllBytes(_path);
        }
        catch
        {
            // Transient I/O lock or permission error: do NOT quarantine and do NOT allow overwriting existing file.
            LastLoadHadTransientError = true;
            return [];
        }

        try
        {
            using var doc = JsonDocument.Parse(bytes);
            if (doc.RootElement.ValueKind != JsonValueKind.Array)
            {
                QuarantineCorruptFile();
                return [];
            }

            var list = new List<VoiceNoteEntry>();
            foreach (var elem in doc.RootElement.EnumerateArray())
            {
                if (list.Count >= VoiceNoteMetrics.MaxSavedNotes)
                {
                    break;
                }
                if (elem.ValueKind != JsonValueKind.Object)
                {
                    continue;
                }
                var id = elem.TryGetProperty("id", out var idProp) && idProp.ValueKind == JsonValueKind.String
                    ? idProp.GetString()
                    : null;
                var text = elem.TryGetProperty("text", out var txtProp) && txtProp.ValueKind == JsonValueKind.String
                    ? txtProp.GetString()
                    : null;
                var ts = DateTimeOffset.UtcNow;
                if (elem.TryGetProperty("createdAtUtc", out var tsProp)
                    && tsProp.ValueKind == JsonValueKind.String
                    && DateTimeOffset.TryParse(tsProp.GetString(), CultureInfo.InvariantCulture, DateTimeStyles.RoundtripKind, out var parsed))
                {
                    ts = parsed;
                }

                if (!string.IsNullOrWhiteSpace(id) && !string.IsNullOrWhiteSpace(text))
                {
                    list.Add(new VoiceNoteEntry(id, ts, text));
                }
            }
            return list;
        }
        catch
        {
            QuarantineCorruptFile();
            return [];
        }
    }

    /// <inheritdoc />
    public void Save(IReadOnlyList<VoiceNoteEntry> notes)
    {
        if (LastLoadHadTransientError && File.Exists(_path))
        {
            // Refuse to clobber an existing file whose initial read failed transiently.
            return;
        }
        try
        {
            var dir = Path.GetDirectoryName(_path);
            if (!string.IsNullOrEmpty(dir))
            {
                Directory.CreateDirectory(dir);
            }
            var tempPath = string.Concat(_path, ".", Guid.NewGuid().ToString("N")[..8], ".tmp");
            var count = Math.Min(notes.Count, VoiceNoteMetrics.MaxSavedNotes);
            using (var stream = new FileStream(tempPath, FileMode.Create, FileAccess.Write, FileShare.None))
            using (var writer = new Utf8JsonWriter(stream, new JsonWriterOptions { Indented = true }))
            {
                writer.WriteStartArray();
                for (var i = 0; i < count; i++)
                {
                    var n = notes[i];
                    writer.WriteStartObject();
                    writer.WriteString("id", n.Id);
                    writer.WriteString("createdAtUtc", n.CreatedAtUtc.ToString("O", CultureInfo.InvariantCulture));
                    writer.WriteString("text", n.Text);
                    writer.WriteEndObject();
                }
                writer.WriteEndArray();
            }
            File.Move(tempPath, _path, overwrite: true);
        }
        catch
        {
            // Ignore transient I/O errors.
        }
    }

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
