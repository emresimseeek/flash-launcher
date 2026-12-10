using Flash.Kit.Files;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One folder of the Files page as configured, with what the user reads for it.</summary>
/// <param name="Configured">The root as written in config.toml.</param>
/// <param name="Display">The home folder shown by its name, any other root as written.</param>
/// <param name="Caption">"Not found" for a folder that does not exist, else null.</param>
public sealed record FileRootRow(string Configured, string Display, string? Caption);

/// <summary>Files: the folders to search, the skipped names, hidden folders, the index and watch lines and
/// Rebuild. Every write goes through the core, which checks it and keeps its own messages.</summary>
public sealed class FilesPageModel : PageModel
{
    /// <summary>The line under the skipped names.</summary>
    public const string SkipNote = "Flash never looks inside folders with these names.";

    /// <summary>A root's caption when the folder does not exist; the core keeps it and indexes nothing there.</summary>
    public const string NotFound = "Not found";

    /// <summary>The hidden switch's label: names that start with a dot are what the core skips.</summary>
    public const string HiddenLabel = "Skip hidden folders";

    private readonly SettingsServices _services;
    private readonly FilesStatus? _status;

    /// <summary>A model over the core and the app's file services.</summary>
    public FilesPageModel(ICoreClient core, SettingsServices services) : base(core)
    {
        _services = services;
        _status = services.Files;
        if (_status is not null)
        {
            _status.Changed += OnStatusChanged;
        }
    }

    /// <summary>The folders to search, in config order.</summary>
    public IReadOnlyList<FileRootRow> Roots { get; private set; } = [];

    /// <summary>The skipped folder names.</summary>
    public IReadOnlyList<string> SkipNames { get; private set; } = [];

    /// <summary>Whether dot-folders are skipped.</summary>
    public bool SkipHidden { get; private set; } = true;

    /// <summary>The core's description of the hidden setting.</summary>
    public string HiddenNote { get; private set; } = "";

    /// <summary>The index line.</summary>
    public string IndexLine => _status?.IndexLine ?? "";

    /// <summary>The watch line, or null while nothing follows changes.</summary>
    public string? WatchLine => _status?.WatchLine;

    /// <summary>The fast-indexing line; never a link, a button or a prompt.</summary>
    public string HelperLine => _status?.HelperLine ?? FilesStatus.HelperNotInstalled;

    /// <inheritdoc />
    public override void Reload()
    {
        var configured = Read("files.roots") is { } r && Toml.StringArray(r) is { } list ? list : [];
        var home = _services.Home();
        Roots = configured.Select(root => Row(root, home)).ToList();
        SkipNames = Read("files.skip") is { } s && Toml.StringArray(s) is { } names ? names : [];
        SkipHidden = Read("files.skip_hidden") is not { } h || Toml.Bool(h) != false;
        try
        {
            HiddenNote = Core.SettingDescriptors().FirstOrDefault(d => d.Key == "files.skip_hidden")?.Doc ?? "";
        }
        catch (Flash.Core.FlashException e)
        {
            AppLog.Warn($"files descriptors not read kind={e.Kind}");
        }
        RaiseChanged();
    }

    private FileRootRow Row(string root, string? home)
    {
        var display = root == "~" ? _services.HomeName
            : root.StartsWith("~/", StringComparison.Ordinal) || root.StartsWith("~\\", StringComparison.Ordinal) ? _services.HomeName + "\\" + root[2..].Replace('/', '\\')
            : root;
        var resolved = EffectiveRoots.Resolve([root], home).Roots;
        var exists = resolved.Count == 1 && _services.FolderExists(resolved[0]);
        return new FileRootRow(root, display, exists ? null : NotFound);
    }

    /// <summary>Adds a folder (a picked path); one already listed in any spelling of its case is not added twice.</summary>
    public bool AddRoot(string path)
    {
        var current = Roots.Select(r => r.Configured).ToList();
        if (current.Contains(path, StringComparer.OrdinalIgnoreCase))
        {
            return true;
        }
        return Write("roots", () => Core.SetSetting("files.roots", Toml.Array(current.Append(path))));
    }

    /// <summary>Removes a folder.</summary>
    public bool RemoveRoot(int index)
    {
        if (index < 0 || index >= Roots.Count)
        {
            return false;
        }
        var kept = Roots.Where((_, i) => i != index).Select(r => r.Configured).ToList();
        return Write("roots", () => Core.SetSetting("files.roots", Toml.Array(kept)));
    }

    /// <summary>Adds a skipped name.</summary>
    public bool AddSkip(string name)
    {
        var trimmed = name.Trim();
        if (trimmed.Length == 0 || SkipNames.Contains(trimmed, StringComparer.Ordinal))
        {
            return true;
        }
        return Write("skip", () => Core.SetSetting("files.skip", Toml.Array(SkipNames.Append(trimmed))));
    }

    /// <summary>Removes a skipped name.</summary>
    public bool RemoveSkip(int index)
    {
        if (index < 0 || index >= SkipNames.Count)
        {
            return false;
        }
        var kept = SkipNames.Where((_, i) => i != index).ToList();
        return Write("skip", () => Core.SetSetting("files.skip", Toml.Array(kept)));
    }

    /// <summary>Turns skipping dot-folders on or off.</summary>
    public bool SetSkipHidden(bool on) => Write("hidden", () => Core.SetSetting("files.skip_hidden", on ? "true" : "false"));

    /// <summary>Asks for a new walk of every folder and changes nothing else.</summary>
    public bool Rebuild() => Write("rebuild", _services.RebuildIndex is { } rebuild ? rebuild : Core.ScanFiles);

    private void OnStatusChanged()
    {
        if (Disposed)
        {
            _status!.Changed -= OnStatusChanged;
            return;
        }
        RaiseChanged();
    }

    /// <inheritdoc />
    protected override void Released()
    {
        if (_status is not null)
        {
            _status.Changed -= OnStatusChanged;
        }
    }
}
