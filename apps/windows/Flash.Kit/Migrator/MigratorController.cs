using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Migrator;

/// <summary>Core Migrator JSON bridge; production wraps <see cref="ICoreClient"/>, tests may fake it.</summary>
public interface IMigratorCore
{
    /// <summary>Executes one JSON-encoded migrator command and returns the core's UTF-8 JSON response.</summary>
    string Command(string json);
}

/// <summary><see cref="IMigratorCore"/> backed by <see cref="ICoreClient"/>.</summary>
public sealed class CoreMigrator(ICoreClient core) : IMigratorCore
{
    /// <inheritdoc />
    public string Command(string json) => core.MigratorCommandJson(json);
}

/// <summary>
/// Controller for the 30-Second Full Migrator (<c>formats</c>, <c>preview</c>, <c>apply</c>).
/// Privacy invariant: never logs file paths, passphrases, archive contents, snippet bodies, URLs, or aliases.
/// </summary>
public sealed class MigratorController
{
    private readonly IMigratorCore _core;
    private readonly Action<string>? _status;

    /// <summary>Creates a migrator controller over <paramref name="core"/>.</summary>
    public MigratorController(IMigratorCore core, Action<string>? status = null)
    {
        _core = core;
        _status = status;
    }

    /// <summary>Supported formats loaded from the core.</summary>
    public IReadOnlyList<MigratorFormatDescriptor> Formats { get; private set; } = [];

    /// <summary>Maximum accepted input size in bytes reported by the core.</summary>
    public long MaxFileBytes { get; private set; } = MigratorValues.MaxFileBytesFallback;

    /// <summary>Latest dry-run preview report, or null.</summary>
    public MigratorPreviewReport? LastPreview { get; private set; }

    /// <summary>Latest apply report, or null.</summary>
    public MigratorApplyReport? LastApply { get; private set; }

    /// <summary>Last non-sensitive error line, or null when the last operation succeeded.</summary>
    public string? LastError { get; private set; }

    /// <summary>Last non-sensitive status line.</summary>
    public string? LastLine { get; private set; }

    /// <summary>Raised when formats, preview, apply, or error state changes.</summary>
    public event Action? Changed;

    /// <summary>Loads supported formats and limits from the core.</summary>
    public MigratorFormatsResult? LoadFormats()
    {
        var raw = Run("formats", MigratorJson.FormatsCommand());
        if (raw is null)
        {
            Changed?.Invoke();
            return null;
        }
        var result = MigratorJson.Formats(raw);
        Formats = result.Formats;
        if (result.MaxFileBytes > 0)
        {
            MaxFileBytes = result.MaxFileBytes;
        }
        LastError = null;
        Changed?.Invoke();
        return result;
    }

    /// <summary>Computes a non-mutating dry-run preview for <paramref name="request"/>.</summary>
    public MigratorPreviewReport? Preview(MigratorRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var raw = Run("preview", MigratorJson.PreviewCommand(request));
        if (raw is null)
        {
            LastPreview = null;
            Changed?.Invoke();
            return null;
        }
        var report = MigratorJson.Preview(raw);
        LastPreview = report;
        LastApply = null;
        LastError = null;
        var line = report.NeedsPassphrase
            ? $"Encrypted archive detected ({report.DetectedLabel}). Enter the archive passphrase to preview."
            : $"{report.DetectedLabel}: {MigratorValues.FormatCountsSummary(report.Counts)} ({MigratorValues.FormatActionableSummary(report.ActionableCounts)})";
        SetStatus(line);
        Changed?.Invoke();
        return report;
    }

    /// <summary>Applies <paramref name="request"/> atomically through the core.</summary>
    public MigratorApplyReport? Apply(MigratorRequest request)
    {
        ArgumentNullException.ThrowIfNull(request);
        var raw = Run("apply", MigratorJson.ApplyCommand(request));
        if (raw is null)
        {
            Changed?.Invoke();
            return null;
        }
        var report = MigratorJson.Apply(raw);
        LastApply = report;
        LastError = null;
        var line = $"Migration complete: {MigratorValues.FormatCountsSummary(report.Imported)} imported, "
            + $"{report.Overwritten.Total} overwritten, {report.Skipped.Total} skipped.";
        SetStatus(line);
        Changed?.Invoke();
        return report;
    }

    /// <summary>Clears cached preview, apply result, and error state.</summary>
    public void Clear()
    {
        LastPreview = null;
        LastApply = null;
        LastError = null;
        LastLine = null;
        Changed?.Invoke();
    }

    private string? Run(string op, string commandJson)
    {
        try
        {
            return _core.Command(commandJson);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"migrator {op} failed kind={e.Kind}");
            var message = string.IsNullOrWhiteSpace(e.Message)
                ? $"Migrator {op} failed ({e.Kind})."
                : e.Message;
            LastError = message;
            SetStatus(message);
            return null;
        }
    }

    private void SetStatus(string line)
    {
        LastLine = line;
        _status?.Invoke(line);
    }
}
