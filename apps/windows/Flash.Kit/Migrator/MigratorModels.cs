using System.Text.Json.Serialization;

namespace Flash.Kit.Migrator;

/// <summary>Supported neutral migration format descriptor returned by the core.</summary>
public sealed class MigratorFormatDescriptor
{
    /// <summary>Stable format identifier (<c>auto</c>, <c>launcher_archive</c>, <c>alfred_snippets</c>, <c>quicklinks_json</c>, <c>snippets_csv</c>, <c>flash_export</c>).</summary>
    [JsonPropertyName("id")]
    public string Id { get; set; } = "";

    /// <summary>Human-readable neutral display label.</summary>
    [JsonPropertyName("label")]
    public string Label { get; set; } = "";

    /// <summary>Common file extensions accepted by this format.</summary>
    [JsonPropertyName("extensions")]
    public List<string> Extensions { get; set; } = [];

    /// <summary>Categories supported by this format.</summary>
    [JsonPropertyName("supports")]
    public List<string> Supports { get; set; } = [];
}

/// <summary>Response to <c>{"op":"formats"}</c>.</summary>
public sealed class MigratorFormatsResult
{
    /// <summary>True when the command succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Maximum input file or payload size accepted by the core in bytes.</summary>
    [JsonPropertyName("max_file_bytes")]
    public long MaxFileBytes { get; set; } = MigratorValues.MaxFileBytesFallback;

    /// <summary>Supported conflict policies in display order.</summary>
    [JsonPropertyName("conflict_policies")]
    public List<string> ConflictPolicies { get; set; } = [];

    /// <summary>Supported migration categories in display order.</summary>
    [JsonPropertyName("categories")]
    public List<string> Categories { get; set; } = [];

    /// <summary>Supported migration formats.</summary>
    [JsonPropertyName("formats")]
    public List<MigratorFormatDescriptor> Formats { get; set; } = [];
}

/// <summary>Per-category inclusion switches sent to <c>preview</c> and <c>apply</c>.</summary>
public sealed class MigratorCategoryInclude
{
    /// <summary>Include text snippets.</summary>
    [JsonPropertyName("snippets")]
    public bool Snippets { get; set; } = true;

    /// <summary>Include quicklinks.</summary>
    [JsonPropertyName("quicklinks")]
    public bool Quicklinks { get; set; } = true;

    /// <summary>Include command and item aliases.</summary>
    [JsonPropertyName("aliases")]
    public bool Aliases { get; set; } = true;

    /// <summary>Include global hotkeys.</summary>
    [JsonPropertyName("hotkeys")]
    public bool Hotkeys { get; set; } = true;

    /// <summary>Include saved window layouts.</summary>
    [JsonPropertyName("window_layouts")]
    public bool WindowLayouts { get; set; } = true;

    /// <summary>True when at least one category is selected.</summary>
    [JsonIgnore]
    public bool AnySelected => Snippets || Quicklinks || Aliases || Hotkeys || WindowLayouts;

    /// <summary>Creates a fresh default selection with all five categories enabled.</summary>
    public static MigratorCategoryInclude All() => new();
}

/// <summary>Item counts broken down across all five migration categories.</summary>
public sealed class MigratorCategoryCounts
{
    /// <summary>Number of snippets.</summary>
    [JsonPropertyName("snippets")]
    public uint Snippets { get; set; }

    /// <summary>Number of quicklinks.</summary>
    [JsonPropertyName("quicklinks")]
    public uint Quicklinks { get; set; }

    /// <summary>Number of aliases.</summary>
    [JsonPropertyName("aliases")]
    public uint Aliases { get; set; }

    /// <summary>Number of hotkeys.</summary>
    [JsonPropertyName("hotkeys")]
    public uint Hotkeys { get; set; }

    /// <summary>Number of saved window layouts.</summary>
    [JsonPropertyName("window_layouts")]
    public uint WindowLayouts { get; set; }

    /// <summary>Total items across all five categories.</summary>
    [JsonIgnore]
    public long Total => (long)Snippets + Quicklinks + Aliases + Hotkeys + WindowLayouts;
}

/// <summary>Aggregate dry-run outcome counts across all categories.</summary>
public sealed class MigratorActionableCounts
{
    /// <summary>Items that will be imported as new entries.</summary>
    [JsonPropertyName("import_new")]
    public uint ImportNew { get; set; }

    /// <summary>Existing items that will be overwritten in place.</summary>
    [JsonPropertyName("overwrite")]
    public uint Overwrite { get; set; }

    /// <summary>Conflicting or duplicate items that will be skipped.</summary>
    [JsonPropertyName("skip")]
    public uint Skip { get; set; }

    /// <summary>Conflicting items that will be kept alongside existing entries.</summary>
    [JsonPropertyName("keep_both")]
    public uint KeepBoth { get; set; }

    /// <summary>Items rejected during validation with a warning.</summary>
    [JsonPropertyName("invalid")]
    public uint Invalid { get; set; }

    /// <summary>Total mutations that <c>apply</c> would write (<c>import_new + overwrite + keep_both</c>).</summary>
    [JsonIgnore]
    public long TotalMutations => (long)ImportNew + Overwrite + KeepBoth;
}

/// <summary>One detected conflict between an incoming item and live core state.</summary>
public sealed class MigratorConflict
{
    /// <summary>Category (<c>snippet</c>, <c>quicklink</c>, <c>alias</c>, <c>hotkey</c>, <c>window_layout</c>).</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>Colliding identifier (keyword, name, alias, combo, or layout name).</summary>
    [JsonPropertyName("key")]
    public string Key { get; set; } = "";

    /// <summary>Summary of the currently stored item.</summary>
    [JsonPropertyName("existing")]
    public string Existing { get; set; } = "";

    /// <summary>Summary of the incoming item.</summary>
    [JsonPropertyName("incoming")]
    public string Incoming { get; set; } = "";

    /// <summary>Effective resolution under the selected conflict policy.</summary>
    [JsonPropertyName("resolution")]
    public string Resolution { get; set; } = "";

    /// <summary>Redacted summary that never leaks user item keys or values.</summary>
    public override string ToString() => $"MigratorConflict(kind={Kind}, resolution={Resolution})";
}

/// <summary>One representative sample item returned by a dry-run preview.</summary>
public sealed class MigratorSampleItem
{
    /// <summary>Category (<c>snippet</c>, <c>quicklink</c>, <c>alias</c>, <c>hotkey</c>, <c>window_layout</c>).</summary>
    [JsonPropertyName("kind")]
    public string Kind { get; set; } = "";

    /// <summary>Item title.</summary>
    [JsonPropertyName("title")]
    public string Title { get; set; } = "";

    /// <summary>Secondary detail (keyword, target, combo, or layout info).</summary>
    [JsonPropertyName("detail")]
    public string Detail { get; set; } = "";

    /// <summary>Preview status (<c>new</c>, <c>overwrite</c>, <c>skip</c>, <c>keep_both</c>).</summary>
    [JsonPropertyName("status")]
    public string Status { get; set; } = "";

    /// <summary>Redacted summary that never leaks item titles or details.</summary>
    public override string ToString() => $"MigratorSampleItem(kind={Kind}, status={Status})";
}

/// <summary>Dry-run preview report returned by <c>{"op":"preview",...}</c>.</summary>
public sealed class MigratorPreviewReport
{
    /// <summary>True when preview succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Detected or requested format identifier.</summary>
    [JsonPropertyName("detected_format")]
    public string DetectedFormat { get; set; } = "";

    /// <summary>Human-readable neutral label for <see cref="DetectedFormat"/>.</summary>
    [JsonPropertyName("detected_label")]
    public string DetectedLabel { get; set; } = "";

    /// <summary>Effective conflict policy used to compute the preview.</summary>
    [JsonPropertyName("conflict_policy")]
    public string ConflictPolicy { get; set; } = "skip";

    /// <summary>True when the input is an encrypted envelope and no passphrase was supplied.</summary>
    [JsonPropertyName("needs_passphrase")]
    public bool NeedsPassphrase { get; set; }

    /// <summary>Valid candidate counts per included category.</summary>
    [JsonPropertyName("counts")]
    public MigratorCategoryCounts Counts { get; set; } = new();

    /// <summary>Aggregate actionable outcome counts.</summary>
    [JsonPropertyName("actionable_counts")]
    public MigratorActionableCounts ActionableCounts { get; set; } = new();

    /// <summary>Detected conflicts against live core state.</summary>
    [JsonPropertyName("conflicts")]
    public List<MigratorConflict> Conflicts { get; set; } = [];

    /// <summary>Non-fatal validation or parsing warnings.</summary>
    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];

    /// <summary>Representative sample items.</summary>
    [JsonPropertyName("sample_items")]
    public List<MigratorSampleItem> SampleItems { get; set; } = [];

    /// <summary>Redacted summary containing counts and outcomes only.</summary>
    public override string ToString() =>
        $"MigratorPreviewReport(format={DetectedFormat}, policy={ConflictPolicy}, needsPassphrase={NeedsPassphrase}, total={Counts.Total}, conflicts={Conflicts.Count}, warnings={Warnings.Count})";
}

/// <summary>Result returned by <c>{"op":"apply",...}</c>.</summary>
public sealed class MigratorApplyReport
{
    /// <summary>True when apply succeeded.</summary>
    [JsonPropertyName("ok")]
    public bool Ok { get; set; }

    /// <summary>Detected or requested format identifier.</summary>
    [JsonPropertyName("detected_format")]
    public string DetectedFormat { get; set; } = "";

    /// <summary>Effective conflict policy applied.</summary>
    [JsonPropertyName("conflict_policy")]
    public string ConflictPolicy { get; set; } = "skip";

    /// <summary>Counts of newly imported items (including <c>keep_both</c> additions).</summary>
    [JsonPropertyName("imported")]
    public MigratorCategoryCounts Imported { get; set; } = new();

    /// <summary>Counts of skipped items.</summary>
    [JsonPropertyName("skipped")]
    public MigratorCategoryCounts Skipped { get; set; } = new();

    /// <summary>Counts of existing items overwritten in place.</summary>
    [JsonPropertyName("overwritten")]
    public MigratorCategoryCounts Overwritten { get; set; } = new();

    /// <summary>Non-fatal warnings recorded during apply.</summary>
    [JsonPropertyName("warnings")]
    public List<string> Warnings { get; set; } = [];

    /// <summary>Redacted summary containing counts only.</summary>
    public override string ToString() =>
        $"MigratorApplyReport(format={DetectedFormat}, policy={ConflictPolicy}, imported={Imported.Total}, overwritten={Overwritten.Total}, skipped={Skipped.Total}, warnings={Warnings.Count})";
}

/// <summary>
/// Parameters for a migrator <c>preview</c> or <c>apply</c> command. Provide exactly one of <see cref="Path"/>,
/// <see cref="Content"/>, or <see cref="ContentBase64"/>. <see cref="ToString"/> is strictly redacted and never
/// reveals file paths, archive contents, or passphrases.
/// </summary>
public sealed class MigratorRequest
{
    /// <summary>Requested format id (defaults to <c>auto</c>).</summary>
    public string Format { get; init; } = "auto";

    /// <summary>Path to an input archive or text file on disk (never logged).</summary>
    public string? Path { get; init; }

    /// <summary>Inline UTF-8 text content such as JSON or CSV (never logged).</summary>
    public string? Content { get; init; }

    /// <summary>Inline base64-encoded binary content such as ZIP, gzip, or encrypted archive bytes (never logged).</summary>
    public string? ContentBase64 { get; init; }

    /// <summary>Optional decryption passphrase for encrypted archives (never logged).</summary>
    public string? Passphrase { get; init; }

    /// <summary>Conflict resolution strategy: <c>skip</c>, <c>overwrite</c>, or <c>keep_both</c>.</summary>
    public string ConflictPolicy { get; init; } = "skip";

    /// <summary>Per-category inclusion switches.</summary>
    public MigratorCategoryInclude Include { get; init; } = MigratorCategoryInclude.All();

    /// <summary>Strictly redacted representation that never leaks paths, contents, or passphrases.</summary>
    public override string ToString() =>
        $"MigratorRequest(format={Format}, policy={ConflictPolicy}, hasPath={!string.IsNullOrEmpty(Path)}, hasContent={!string.IsNullOrEmpty(Content)}, hasBase64={!string.IsNullOrEmpty(ContentBase64)}, hasPassphrase={!string.IsNullOrEmpty(Passphrase)})";
}

/// <summary>Shared constants, validation helpers, and neutral display summaries for the 30-Second Full Migrator.</summary>
public static class MigratorValues
{
    /// <summary>Fallback maximum accepted file size (16 MiB) before the core reports its limit.</summary>
    public const long MaxFileBytesFallback = 16 * 1024 * 1024;

    /// <summary>Conflict policy options in display order.</summary>
    public static IReadOnlyList<(string Value, string Label)> ConflictPolicyChoices { get; } =
    [
        ("skip", "Skip existing"),
        ("overwrite", "Overwrite existing"),
        ("keep_both", "Keep both"),
    ];

    /// <summary>True when <paramref name="policy"/> is one of <c>skip</c>, <c>overwrite</c>, or <c>keep_both</c>.</summary>
    public static bool IsValidConflictPolicy(string? policy) =>
        policy is "skip" or "overwrite" or "keep_both";

    /// <summary>Builds a concise per-category summary string (e.g. <c>2 snippets · 1 quicklink</c>).</summary>
    public static string FormatCountsSummary(MigratorCategoryCounts counts)
    {
        var parts = new List<string>(5);
        if (counts.Snippets > 0)
        {
            parts.Add(counts.Snippets == 1 ? "1 snippet" : $"{counts.Snippets} snippets");
        }
        if (counts.Quicklinks > 0)
        {
            parts.Add(counts.Quicklinks == 1 ? "1 quicklink" : $"{counts.Quicklinks} quicklinks");
        }
        if (counts.Aliases > 0)
        {
            parts.Add(counts.Aliases == 1 ? "1 alias" : $"{counts.Aliases} aliases");
        }
        if (counts.Hotkeys > 0)
        {
            parts.Add(counts.Hotkeys == 1 ? "1 hotkey" : $"{counts.Hotkeys} hotkeys");
        }
        if (counts.WindowLayouts > 0)
        {
            parts.Add(counts.WindowLayouts == 1 ? "1 layout" : $"{counts.WindowLayouts} layouts");
        }
        return parts.Count == 0 ? "0 items" : string.Join(" · ", parts);
    }

    /// <summary>Builds a concise summary of dry-run actionable outcomes.</summary>
    public static string FormatActionableSummary(MigratorActionableCounts counts)
    {
        var parts = new List<string>(5);
        if (counts.ImportNew > 0)
        {
            parts.Add($"{counts.ImportNew} new");
        }
        if (counts.Overwrite > 0)
        {
            parts.Add($"{counts.Overwrite} overwrite");
        }
        if (counts.KeepBoth > 0)
        {
            parts.Add($"{counts.KeepBoth} keep both");
        }
        if (counts.Skip > 0)
        {
            parts.Add($"{counts.Skip} skip");
        }
        if (counts.Invalid > 0)
        {
            parts.Add($"{counts.Invalid} invalid");
        }
        return parts.Count == 0 ? "No actionable items" : string.Join(" · ", parts);
    }

    /// <summary>Human-readable label for a migration item kind.</summary>
    public static string KindLabel(string kind) => kind switch
    {
        "snippet" => "Text snippet",
        "quicklink" => "Web quicklink",
        "alias" => "Alias",
        "hotkey" => "Hotkey",
        "window_layout" => "Window layout",
        _ => kind,
    };

    /// <summary>Human-readable label for a conflict resolution or preview status.</summary>
    public static string ResolutionLabel(string resolution) => resolution switch
    {
        "new" => "Import new",
        "skip" => "Skip",
        "overwrite" => "Overwrite",
        "keep_both" => "Keep both",
        _ => resolution,
    };
}

[JsonSourceGenerationOptions(
    PropertyNameCaseInsensitive = true,
    DefaultIgnoreCondition = JsonIgnoreCondition.WhenWritingNull)]
[JsonSerializable(typeof(MigratorFormatsResult))]
[JsonSerializable(typeof(MigratorPreviewReport))]
[JsonSerializable(typeof(MigratorApplyReport))]
internal sealed partial class MigratorJsonContext : JsonSerializerContext
{
}
