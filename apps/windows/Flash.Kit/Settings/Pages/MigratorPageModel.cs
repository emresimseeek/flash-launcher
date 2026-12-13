using Flash.Kit.Migrator;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>
/// Settings state model for the 30-Second Full Migrator: format selection, source file or inline input,
/// optional decryption passphrase, conflict policy (<c>skip</c>, <c>overwrite</c>, <c>keep_both</c>),
/// five category toggles, dry-run preview report, and atomic apply result.
/// Passphrases, file paths, and inline contents are never logged and are cleared on dispose.
/// </summary>
public sealed class MigratorPageModel : PageModel
{
    /// <summary>Error key used with <see cref="PageModel.ErrorOf(string)"/> for migrator feedback.</summary>
    public const string ErrorKey = "migrator";

    private readonly MigratorController _controller;
    private readonly SettingsServices? _services;

    /// <summary>Creates a migrator settings model over the core and optional app services.</summary>
    public MigratorPageModel(ICoreClient core, SettingsServices? services = null, MigratorController? controller = null)
        : base(core)
    {
        _services = services;
        _controller = controller ?? new MigratorController(new CoreMigrator(core), line => StatusLine = line);
    }

    /// <summary>Supported neutral migration formats returned by the core.</summary>
    public IReadOnlyList<MigratorFormatDescriptor> Formats => _controller.Formats;

    /// <summary>Maximum accepted file size in bytes reported by the core.</summary>
    public long MaxFileBytes => _controller.MaxFileBytes;

    /// <summary>Selected format id (defaults to <c>auto</c>).</summary>
    public string SelectedFormat { get; private set; } = "auto";

    /// <summary>Selected source file path on disk (never logged).</summary>
    public string FilePath { get; private set; } = "";

    /// <summary>Optional inline UTF-8 archive content (never logged).</summary>
    public string? InlineContent { get; private set; }

    /// <summary>Optional inline base64 archive content (never logged).</summary>
    public string? ContentBase64 { get; private set; }

    /// <summary>Optional passphrase for encrypted archives (never logged; cleared on apply/reset/dispose).</summary>
    public string Passphrase { get; private set; } = "";

    /// <summary>Conflict resolution strategy (<c>skip</c>, <c>overwrite</c>, or <c>keep_both</c>).</summary>
    public string ConflictPolicy { get; private set; } = "skip";

    /// <summary>Whether text snippets are included in preview and apply.</summary>
    public bool IncludeSnippets { get; private set; } = true;

    /// <summary>Whether quicklinks are included in preview and apply.</summary>
    public bool IncludeQuicklinks { get; private set; } = true;

    /// <summary>Whether command and item aliases are included in preview and apply.</summary>
    public bool IncludeAliases { get; private set; } = true;

    /// <summary>Whether global hotkeys are included in preview and apply.</summary>
    public bool IncludeHotkeys { get; private set; } = true;

    /// <summary>Whether saved window layouts are included in preview and apply.</summary>
    public bool IncludeWindowLayouts { get; private set; } = true;

    /// <summary>Current per-category include snapshot.</summary>
    public MigratorCategoryInclude Include => new()
    {
        Snippets = IncludeSnippets,
        Quicklinks = IncludeQuicklinks,
        Aliases = IncludeAliases,
        Hotkeys = IncludeHotkeys,
        WindowLayouts = IncludeWindowLayouts,
    };

    /// <summary>Latest dry-run preview report, or null.</summary>
    public MigratorPreviewReport? Preview { get; private set; }

    /// <summary>Latest apply result, or null.</summary>
    public MigratorApplyReport? ApplyResult { get; private set; }

    /// <summary>Last non-sensitive status line.</summary>
    public string? StatusLine { get; private set; }

    /// <summary>True when at least one source input (file path, text, or base64) has been supplied.</summary>
    public bool HasSource =>
        !string.IsNullOrWhiteSpace(FilePath)
        || !string.IsNullOrWhiteSpace(InlineContent)
        || !string.IsNullOrWhiteSpace(ContentBase64);

    /// <summary>True when the latest preview reported that a decryption passphrase is required.</summary>
    public bool NeedsPassphrase => Preview?.NeedsPassphrase == true;

    /// <summary>True when a preview can be executed with the current inputs and category selection.</summary>
    public bool CanPreview => HasSource && Include.AnySelected;

    /// <summary>True when the current preview is decrypted and has at least one actionable mutation to apply.</summary>
    public bool CanApply =>
        HasSource
        && Include.AnySelected
        && Preview is { Ok: true, NeedsPassphrase: false } report
        && report.ActionableCounts.TotalMutations > 0;

    /// <inheritdoc />
    public override void Reload()
    {
        if (Formats.Count == 0)
        {
            var result = _controller.LoadFormats();
            if (result is null && _controller.LastError is { } err)
            {
                SetError(ErrorKey, err);
            }
        }
        RaiseChanged();
    }

    /// <summary>Selects a format id (e.g. <c>auto</c>, <c>launcher_archive</c>, <c>snippets_csv</c>).</summary>
    public bool SetFormat(string formatId)
    {
        var trimmed = (formatId ?? "").Trim();
        if (trimmed.Length == 0)
        {
            trimmed = "auto";
        }
        if (Formats.Count > 0 && !Formats.Any(f => string.Equals(f.Id, trimmed, StringComparison.Ordinal)))
        {
            SetError(ErrorKey, "Unsupported migration format.");
            RaiseChanged();
            return false;
        }
        SelectedFormat = trimmed;
        SetError(ErrorKey, null);
        Preview = null;
        ApplyResult = null;
        RaiseChanged();
        return true;
    }

    /// <summary>Sets the source file path (clears any inline content and stale preview).</summary>
    public void SetFilePath(string path)
    {
        FilePath = (path ?? "").Trim();
        InlineContent = null;
        ContentBase64 = null;
        Preview = null;
        ApplyResult = null;
        SetError(ErrorKey, null);
        RaiseChanged();
    }

    /// <summary>Sets inline UTF-8 content such as JSON or CSV (clears any file path and stale preview).</summary>
    public void SetInlineContent(string content)
    {
        FilePath = "";
        InlineContent = content ?? "";
        ContentBase64 = null;
        Preview = null;
        ApplyResult = null;
        SetError(ErrorKey, null);
        RaiseChanged();
    }

    /// <summary>Sets inline base64-encoded binary archive content (clears any file path and stale preview).</summary>
    public void SetContentBase64(string base64)
    {
        FilePath = "";
        InlineContent = null;
        ContentBase64 = (base64 ?? "").Trim();
        Preview = null;
        ApplyResult = null;
        SetError(ErrorKey, null);
        RaiseChanged();
    }

    /// <summary>Updates the transient passphrase for encrypted archives (never logged).</summary>
    public void SetPassphrase(string passphrase)
    {
        Passphrase = passphrase ?? "";
        SetError(ErrorKey, null);
    }

    /// <summary>Sets the conflict resolution policy (<c>skip</c>, <c>overwrite</c>, or <c>keep_both</c>).</summary>
    public bool SetConflictPolicy(string policy)
    {
        var trimmed = (policy ?? "").Trim();
        if (!MigratorValues.IsValidConflictPolicy(trimmed))
        {
            SetError(ErrorKey, "Conflict policy must be skip, overwrite, or keep_both.");
            RaiseChanged();
            return false;
        }
        if (string.Equals(ConflictPolicy, trimmed, StringComparison.Ordinal))
        {
            return true;
        }
        ConflictPolicy = trimmed;
        ApplyResult = null;
        SetError(ErrorKey, null);
        if (Preview is not null && CanPreview)
        {
            _ = RunPreview();
            return true;
        }
        RaiseChanged();
        return true;
    }

    /// <summary>Toggles text snippets inclusion.</summary>
    public void SetIncludeSnippets(bool include)
    {
        IncludeSnippets = include;
        OnCategoryToggleChanged();
    }

    /// <summary>Toggles quicklinks inclusion.</summary>
    public void SetIncludeQuicklinks(bool include)
    {
        IncludeQuicklinks = include;
        OnCategoryToggleChanged();
    }

    /// <summary>Toggles aliases inclusion.</summary>
    public void SetIncludeAliases(bool include)
    {
        IncludeAliases = include;
        OnCategoryToggleChanged();
    }

    /// <summary>Toggles hotkeys inclusion.</summary>
    public void SetIncludeHotkeys(bool include)
    {
        IncludeHotkeys = include;
        OnCategoryToggleChanged();
    }

    /// <summary>Toggles saved window layouts inclusion.</summary>
    public void SetIncludeWindowLayouts(bool include)
    {
        IncludeWindowLayouts = include;
        OnCategoryToggleChanged();
    }

    /// <summary>Runs a non-mutating dry-run preview against the core.</summary>
    public MigratorPreviewReport? RunPreview()
    {
        if (!HasSource)
        {
            SetError(ErrorKey, "Choose a source archive file to preview.");
            RaiseChanged();
            return null;
        }
        if (!Include.AnySelected)
        {
            SetError(ErrorKey, "Select at least one category to migrate.");
            RaiseChanged();
            return null;
        }
        var report = _controller.Preview(BuildRequest());
        Preview = report;
        ApplyResult = null;
        StatusLine = _controller.LastLine;
        SetError(ErrorKey, report is not null ? null : _controller.LastError ?? "Migration preview failed.");
        RaiseChanged();
        return report;
    }

    /// <summary>Applies the migration atomically through the core and clears the transient passphrase on success.</summary>
    public MigratorApplyReport? RunApply()
    {
        if (!HasSource)
        {
            SetError(ErrorKey, "Choose a source archive file before applying.");
            RaiseChanged();
            return null;
        }
        if (!Include.AnySelected)
        {
            SetError(ErrorKey, "Select at least one category to migrate.");
            RaiseChanged();
            return null;
        }
        if (NeedsPassphrase && string.IsNullOrEmpty(Passphrase))
        {
            SetError(ErrorKey, "Enter the archive passphrase before applying.");
            RaiseChanged();
            return null;
        }
        var report = _controller.Apply(BuildRequest());
        ApplyResult = report;
        StatusLine = _controller.LastLine;
        if (report is { Ok: true })
        {
            Passphrase = "";
            SetError(ErrorKey, null);
            if (report.Imported.Snippets > 0 || report.Overwritten.Snippets > 0)
            {
                _services?.SnippetsWritten();
            }
            _services?.Prefetch();
        }
        else
        {
            SetError(ErrorKey, _controller.LastError ?? "Migration apply failed.");
        }
        RaiseChanged();
        return report;
    }

    /// <summary>Resets source inputs, passphrase, preview, apply result, and category defaults.</summary>
    public void Reset()
    {
        SelectedFormat = "auto";
        FilePath = "";
        InlineContent = null;
        ContentBase64 = null;
        Passphrase = "";
        ConflictPolicy = "skip";
        IncludeSnippets = true;
        IncludeQuicklinks = true;
        IncludeAliases = true;
        IncludeHotkeys = true;
        IncludeWindowLayouts = true;
        Preview = null;
        ApplyResult = null;
        StatusLine = null;
        SetError(ErrorKey, null);
        _controller.Clear();
        RaiseChanged();
    }

    /// <inheritdoc />
    protected override void Released()
    {
        Passphrase = "";
        FilePath = "";
        InlineContent = null;
        ContentBase64 = null;
    }

    /// <summary>Redacted summary that never leaks file paths, contents, or passphrases.</summary>
    public override string ToString() =>
        $"MigratorPageModel(format={SelectedFormat}, policy={ConflictPolicy}, hasSource={HasSource}, hasPassphrase={!string.IsNullOrEmpty(Passphrase)}, hasPreview={Preview is not null}, hasApply={ApplyResult is not null})";

    private void OnCategoryToggleChanged()
    {
        ApplyResult = null;
        SetError(ErrorKey, null);
        if (Preview is not null)
        {
            if (CanPreview)
            {
                _ = RunPreview();
                return;
            }
            Preview = null;
        }
        RaiseChanged();
    }

    private MigratorRequest BuildRequest() => new()
    {
        Format = SelectedFormat,
        Path = string.IsNullOrWhiteSpace(FilePath) ? null : FilePath,
        Content = string.IsNullOrWhiteSpace(FilePath) && !string.IsNullOrEmpty(InlineContent) ? InlineContent : null,
        ContentBase64 = string.IsNullOrWhiteSpace(FilePath) && string.IsNullOrEmpty(InlineContent) && !string.IsNullOrEmpty(ContentBase64)
            ? ContentBase64
            : null,
        Passphrase = string.IsNullOrEmpty(Passphrase) ? null : Passphrase,
        ConflictPolicy = ConflictPolicy,
        Include = Include,
    };
}
