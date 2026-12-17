using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One item of the Commands page: a built-in command, an installed app, or another item with an alias or a hotkey.</summary>
public sealed record CommandRow(string ItemKey, string Title, bool Missing, IReadOnlyList<string> Aliases, Combo? Hotkey, string? HotkeyStatus)
{
    /// <summary>Where the item comes from, for the page's filter.</summary>
    public CommandSource Source => CommandsPageModel.SourceOf(ItemKey);

    /// <summary>Concise family subtitle for the command table (e.g. "System", "Clipboard", "Application").</summary>
    public string Category => CommandCategories.For(ItemKey, Source);

    /// <summary>Cached PNG icon path when this row represents an installed application, else null.</summary>
    public string? IconPath { get; init; }

    /// <summary>False when the item is in <c>[root] disabled</c>, so root search and home leave it out.</summary>
    public bool Enabled { get; init; } = true;
}

/// <summary>The Commands page's filter groups, read from an item key's plugin prefix.</summary>
public enum CommandSource
{
    /// <summary>Flash's own commands and built-in items.</summary>
    BuiltIn,
    /// <summary>Installed applications.</summary>
    Apps,
    /// <summary>Items of installed plugins and the store.</summary>
    Plugins,
    /// <summary>The user's own quicklinks, snippets, files and shell commands.</summary>
    Custom,
}

/// <summary>Commands: every built-in command in the core's order and under its titles, then every other item
/// that has an alias or a hotkey, joined by item key.</summary>
public sealed class CommandsPageModel(ICoreClient core, SettingsServices services) : PageModel(core), ISettingsTargetPage
{
    /// <summary>The rows.</summary>
    public IReadOnlyList<CommandRow> Rows { get; private set; } = [];

    /// <summary>"N shortcuts point at items that are not installed", or null.</summary>
    public string? DanglingLine { get; private set; }

    /// <summary>The item a row action asked to edit, until the page opened its editor.</summary>
    public SettingsTarget? PendingFocus { get; private set; }

    /// <summary>Opens the page at an item; an item with no alias or hotkey yet gets a row of its own.</summary>
    public void Focus(SettingsTarget target)
    {
        PendingFocus = target;
        Reload();
    }

    /// <summary>The pending item, once; the page opens its editor.</summary>
    public SettingsTarget? TakeFocus()
    {
        var target = PendingFocus;
        PendingFocus = null;
        return target;
    }

    /// <inheritdoc />
    public override void Reload()
    {
        try
        {
            var aliases = Core.Aliases();
            var hotkeys = Core.Hotkeys();
            var commands = Core.CommandList();
            var apps = services.InstalledApps();
            var registrations = services.CommandHotkeys();
            var disabled = DisabledKeys();
            var titles = commands.ToDictionary(c => c.ItemKey, c => c.Title, StringComparer.Ordinal);
            var appTitles = new Dictionary<string, string>(StringComparer.Ordinal);
            foreach (var app in apps)
            {
                appTitles["apps:" + app.Id] = app.Name;
            }
            var keys = commands.Select(c => c.ItemKey)
                .Concat(aliases.Select(a => a.ItemKey))
                .Concat(hotkeys.Select(h => h.ItemKey))
                .Concat(apps.Select(a => "apps:" + a.Id));
            if (PendingFocus is { } focus)
            {
                keys = keys.Append(focus.ItemKey);
            }
            Rows = keys.Distinct(StringComparer.Ordinal)
                .Select(key =>
                {
                    var title = titles.GetValueOrDefault(key) ?? appTitles.GetValueOrDefault(key) ?? services.TitleOf(key);
                    var combo = hotkeys.Where(h => h.ItemKey == key).Select(h => Combo.Parse(h.Combo)).FirstOrDefault();
                    var iconPath = key.StartsWith("apps:", StringComparison.Ordinal)
                        ? services.AppIconFile(key["apps:".Length..])
                        : null;
                    return new CommandRow(key, title ?? key, title is null,
                        aliases.Where(a => a.ItemKey == key).Select(a => a.Alias).ToList(), combo,
                        registrations?.StateOf(key)?.StatusText)
                    {
                        Enabled = !disabled.Contains(key),
                        IconPath = iconPath,
                    };
                })
                .ToList();
            var dangling = Core.GetDanglingShortcuts();
            var total = dangling.Aliases + dangling.Hotkeys;
            DanglingLine = total == 0 ? null : $"{total} shortcuts point at items that are not installed";
        }
        catch (FlashException e)
        {
            AppLog.Warn($"commands not read kind={e.Kind}");
        }
        RaiseChanged();
    }

    /// <summary>Binds a recorded combo to a row; the red line, or null when it was set.</summary>
    public string? SetHotkey(string itemKey, Combo combo) => AssignHotkey(itemKey, combo, services);

    /// <summary>Removes a row's hotkey.</summary>
    public void RemoveHotkey(string itemKey) => ClearHotkey(itemKey);

    /// <summary>The control a row's enable switch keys its error line by.</summary>
    public static string EnabledControl(string itemKey) => itemKey + ".enabled";

    /// <summary>Turns an item on or off in root search and home; false shows the core's line under the row.</summary>
    public bool SetEnabled(string itemKey, bool enabled) =>
        Write(EnabledControl(itemKey), () =>
        {
            if (enabled)
            {
                Core.EnableItem(itemKey);
            }
            else
            {
                Core.DisableItem(itemKey);
            }
        });

    /// <summary>The filter group of <paramref name="itemKey"/>, from the plugin name before its first colon.</summary>
    public static CommandSource SourceOf(string itemKey)
    {
        var colon = itemKey.IndexOf(':', StringComparison.Ordinal);
        var plugin = colon < 0 ? itemKey : itemKey[..colon];
        return plugin switch
        {
            "commands" or "windows" or "calculator" or "calc_history" or "clipboard" => CommandSource.BuiltIn,
            "apps" => CommandSource.Apps,
            "quicklinks" or "snippets" or "files" or "shell" => CommandSource.Custom,
            _ => CommandSource.Plugins,
        };
    }

    /// <summary>The rows <paramref name="query"/> matches in a title, an alias, a hotkey or a category (case
    /// ignored), inside <paramref name="source"/> when one is given; direct title/alias/hotkey matches rank ahead
    /// of category-only matches, keeping page order within each group.</summary>
    public static IReadOnlyList<CommandRow> Filter(IReadOnlyList<CommandRow> rows, string? query, CommandSource? source)
    {
        var needle = query?.Trim() ?? "";
        if (needle.Length == 0)
        {
            return rows.Where(r => source is null || r.Source == source).ToList();
        }
        var direct = new List<CommandRow>();
        var categoryOnly = new List<CommandRow>();
        foreach (var r in rows)
        {
            if (source is not null && r.Source != source)
            {
                continue;
            }
            if (MatchesDirect(r, needle))
            {
                direct.Add(r);
            }
            else if (r.Category.Contains(needle, StringComparison.OrdinalIgnoreCase))
            {
                categoryOnly.Add(r);
            }
        }
        direct.AddRange(categoryOnly);
        return direct;
    }

    private static bool MatchesDirect(CommandRow row, string needle) =>
        row.Title.Contains(needle, StringComparison.OrdinalIgnoreCase)
        || row.Aliases.Any(a => a.Contains(needle, StringComparison.OrdinalIgnoreCase))
        || (row.Hotkey is { } combo && combo.Display.Contains(needle, StringComparison.OrdinalIgnoreCase));

    private HashSet<string> DisabledKeys()
    {
        try
        {
            return Core.DisabledItems().Select(d => d.ItemKey).ToHashSet(StringComparer.Ordinal);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"disabled items not read kind={e.Kind}");
            return [];
        }
    }
}

/// <summary>Quicklinks: the list with add, edit and remove.</summary>
public sealed class QuicklinksPageModel(ICoreClient core) : PageModel(core), ISettingsTargetPage
{
    /// <summary>The control the sheet's errors are keyed by.</summary>
    public const string SheetControl = "sheet";

    /// <summary>The hint under the URL field.</summary>
    public const string UrlHint = "Use {query} where the search text goes";

    /// <summary>The quicklinks.</summary>
    public IReadOnlyList<Quicklink> Links { get; private set; } = [];

    /// <summary>The favicon provider and the selection prefill shown on this page.</summary>
    public ErgonomicsPageModel Ergonomics { get; } = new(core, new SettingsServices());

    /// <inheritdoc />
    public override void Reload()
    {
        try
        {
            Links = Core.Quicklinks();
        }
        catch (FlashException e)
        {
            AppLog.Warn($"quicklinks not read kind={e.Kind}");
        }
        Ergonomics.Reload();
        RaiseChanged();
    }

    /// <summary>Adds a quicklink; false keeps the sheet open with the core's line.</summary>
    public bool Add(string name, string url) => Write(SheetControl, () => Core.AddQuicklink(name, url));

    /// <summary>Changes a quicklink.</summary>
    public bool Update(long id, string name, string url) => Write(SheetControl, () => Core.UpdateQuicklink(id, name, url));

    /// <summary>Whether <paramref name="link"/> may open in Flash: a quicklink tied to an app always opens there.</summary>
    public static bool CanOpenInFlash(Quicklink? link) => link is null || link.OpenWith.Length == 0;

    /// <summary>Adds a quicklink, or changes <paramref name="link"/>, from the sheet, as the Mac sheet saves it:
    /// its app and tags are kept, it opens in Flash only when no app is set, and Prefer Existing Tab applies only
    /// when not opening inside Flash's web panel.</summary>
    public bool Save(Quicklink? link, string name, string url, bool opensInFlash, bool preferExistingTab = false)
    {
        var openInFlash = opensInFlash && CanOpenInFlash(link);
        var preferTab = preferExistingTab && !openInFlash;
        return Write(SheetControl, () => Core.PutQuicklink(new QuicklinkInput(
            link?.Id ?? 0, name, url, link?.OpenWith ?? "", link?.Tags ?? "", openInFlash, preferTab)));
    }

    /// <summary>Removes a quicklink.</summary>
    public bool Remove(long id) => Write("list", () => Core.RemoveQuicklink(id));

    /// <summary>A sheet opened afresh shows no old line.</summary>
    public void ClearSheetError() => SetError(SheetControl, null);

    /// <summary>The quicklink a row action asked to edit, until the page opened its editor.</summary>
    public long? PendingEdit { get; private set; }

    /// <summary>A new quicklink a row action asked to save, until the page opened its editor.</summary>
    public QuicklinkDraft? PendingDraft { get; private set; }

    /// <summary>Opens the page at a quicklink's editor, or at a new one filled in with the target's draft.</summary>
    public void Focus(SettingsTarget target)
    {
        PendingEdit = target.QuicklinkId;
        PendingDraft = target.Draft;
        RaiseChanged();
    }

    /// <summary>The pending draft, once; the page opens the add editor with it.</summary>
    public QuicklinkDraft? TakeDraft()
    {
        var draft = PendingDraft;
        PendingDraft = null;
        return draft;
    }

    /// <summary>The pending quicklink, once; the page opens its editor.</summary>
    public Quicklink? TakeEdit()
    {
        var id = PendingEdit;
        PendingEdit = null;
        return id is { } wanted ? Links.FirstOrDefault(l => l.Id == wanted) : null;
    }
}

/// <summary>Clipboard: the watcher's state, clearing history, the ignored apps, and the history settings.</summary>
public sealed partial class ClipboardPageModel(ICoreClient core, SettingsServices services) : PageModel(core)
{
    /// <summary>The clear question.</summary>
    public const string ClearQuestion = "Clear clipboard history? This removes every item Flash kept.";
    /// <summary>The line under the ignored list.</summary>
    public const string IgnoredNote = "Copies from these apps never enter clipboard history.";
    /// <summary>The line shown when no Windows apps are ignored yet.</summary>
    public const string EmptyIgnoredNote = "No ignored apps yet. Add password managers like 1Password.exe, Bitwarden.exe, or KeePassXC.exe.";
    /// <summary>The placeholder in the ignored-app field.</summary>
    public const string IgnoredPlaceholder = "Program name or AUMID (e.g. Bitwarden.exe)";

    /// <summary>True for macOS-only bundle identifiers (such as <c>com.apple.*</c>) that never match Windows apps.</summary>
    public static bool IsMacOsOnlyAppId(string id) =>
        id.StartsWith("com.apple.", StringComparison.OrdinalIgnoreCase);

    /// <summary>The watcher's state line.</summary>
    public string State => services.ClipboardState();

    /// <summary>"Cleared N items" after a clear, else null.</summary>
    public string? ClearedLine { get; private set; }

    /// <summary>The ignored identities (an AUMID, or a lowercase exe name), with macOS-only bundle IDs filtered out.</summary>
    public IReadOnlyList<string> Ignored { get; private set; } = [];

    /// <inheritdoc />
    public override void Reload()
    {
        var raw = Read("clipboard.ignored_apps") is { } v && Toml.StringArray(v) is { } list ? list : [];
        Ignored = raw.Where(id => !IsMacOsOnlyAppId(id)).ToList();
        ReloadHistory();
        RaiseChanged();
    }

    /// <summary>Clears every clip (after the user confirmed) and shows the count.</summary>
    public void Clear()
    {
        ulong count = 0;
        if (Write("clear", () => count = Core.ClearClips(ClipClear.All)))
        {
            ClearedLine = $"Cleared {count} items";
            RaiseChanged();
        }
    }

    /// <summary>Adds an identity; exe names are kept lowercase, as the watcher compares them.</summary>
    public void AddIgnored(string identity)
    {
        var id = identity.EndsWith(".exe", StringComparison.OrdinalIgnoreCase) ? identity.ToLowerInvariant() : identity;
        if (Ignored.Contains(id, StringComparer.OrdinalIgnoreCase))
        {
            return;
        }
        _ = Write("ignored", () => Core.SetSetting("clipboard.ignored_apps", Toml.Array(Ignored.Append(id))));
    }

    /// <summary>Removes an identity.</summary>
    public void RemoveIgnored(int index)
    {
        if (index < 0 || index >= Ignored.Count)
        {
            return;
        }
        var kept = Ignored.Where((_, i) => i != index).ToList();
        _ = Write("ignored", () => Core.SetSetting("clipboard.ignored_apps", Toml.Array(kept)));
    }
}

/// <summary>Snippets: the searchable table and the editor; the core's own message wins on save.</summary>
public sealed class SnippetsPageModel(ICoreClient core, SettingsServices services) : PageModel(core)
{
    /// <summary>The control the editor's errors are keyed by.</summary>
    public const string SheetControl = "sheet";
    /// <summary>The caption of a snippet the core does not expand.</summary>
    public const string DisabledCaption = "Not expanding: keyword clashes with an older snippet";

    private IReadOnlyList<Snippet> _all = [];

    /// <summary>The search text.</summary>
    public string Filter { get; private set; } = "";

    /// <summary>The snippets the search keeps.</summary>
    public IReadOnlyList<Snippet> Visible { get; private set; } = [];

    /// <summary>"N snippets".</summary>
    public string CountLine => _all.Count == 1 ? "1 snippet" : $"{_all.Count} snippets";

    /// <summary>The watcher's state line.</summary>
    public string State => services.SnippetsState(_all.Count);

    /// <summary>Whether keywords expand as they are typed (the core's <c>snippets.expand</c>).</summary>
    public bool ExpandOn { get; private set; } = true;

    /// <summary>Turns expansion on or off; the core's settings event then starts or stops the watcher.</summary>
    public void SetExpand(bool on) => Write("expand", () => Core.SetSetting("snippets.expand", on ? "true" : "false"));

    /// <summary>The first line of a snippet's text, for the table.</summary>
    public static string FirstLine(string text) => text.Split('\n')[0].TrimEnd('\r');

    /// <summary>The delete question.</summary>
    public static string DeleteQuestion(string name) => $"Delete the snippet {name}?";

    /// <inheritdoc />
    public override void Reload()
    {
        try
        {
            _all = Core.GetSnippets();
        }
        catch (FlashException e)
        {
            AppLog.Warn($"snippets not read kind={e.Kind}");
        }
        ExpandOn = Read("snippets.expand") is not { } expand || Toml.Bool(expand) != false;
        Apply();
        RaiseChanged();
    }

    /// <summary>Narrows the table to names, keywords and texts that contain <paramref name="text"/>.</summary>
    public void Search(string text)
    {
        Filter = text;
        Apply();
        RaiseChanged();
    }

    /// <summary>Adds a snippet; false keeps the editor open with the core's line.</summary>
    public bool Add(string name, string keyword, string text) => Written(Write(SheetControl, () => Core.AddSnippet(name, keyword, text)));

    /// <summary>Changes a snippet.</summary>
    public bool Update(long id, string name, string keyword, string text) => Written(Write(SheetControl, () => Core.UpdateSnippet(id, name, keyword, text)));

    /// <summary>Removes a snippet (after the user confirmed).</summary>
    public bool Remove(long id) => Written(Write("list", () => Core.RemoveSnippet(id)));

    private bool Written(bool ok)
    {
        if (ok)
        {
            services.SnippetsWritten();
        }
        return ok;
    }

    /// <summary>A sheet opened afresh shows no old line.</summary>
    public void ClearSheetError() => SetError(SheetControl, null);

    private void Apply()
    {
        var f = Filter.Trim();
        Visible = f.Length == 0
            ? _all
            : _all.Where(s => s.Name.Contains(f, StringComparison.OrdinalIgnoreCase)
                || s.Keyword.Contains(f, StringComparison.OrdinalIgnoreCase)
                || s.Text.Contains(f, StringComparison.OrdinalIgnoreCase)).ToList();
    }
}

/// <summary>Advanced: learning, the calculator's separator, developer mode and the folders.</summary>
public sealed partial class AdvancedPageModel(ICoreClient core, SettingsServices services) : PageModel(core)
{
    /// <summary>The Hyper key, Auto-Quit, per-app paste, Notes and window switches shown on this page.</summary>
    public ErgonomicsPageModel Ergonomics { get; } = new(core, services);

    /// <summary>Scheduled Encrypted Backups, BYO-Folder Sync, and Cloud Sync E2EE shown on this page.</summary>
    public BackupSyncPageModel BackupSync { get; } = new(core, services);

    /// <summary>30-Second Full Migrator (import snippets, quicklinks, aliases, hotkeys, and window layouts).</summary>
    public MigratorPageModel Migrator { get; } = new(core, services);

    /// <summary>The line when the settings file has no handler and the chooser failed too.</summary>
    public const string ConfigOpenFailedText = "Flash could not open the settings file";

    /// <summary>Whether Flash learns from what is opened.</summary>
    public bool Learning { get; private set; } = true;

    /// <summary>"auto", "." or ",".</summary>
    public string DecimalSeparator { get; private set; } = "auto";

    /// <summary>Developer mode.</summary>
    public bool DeveloperMode { get; private set; }

    /// <inheritdoc />
    public override void Reload()
    {
        Learning = Read("core.learning") is not { } l || Toml.Bool(l) != false;
        DecimalSeparator = Read("calculator.decimal_separator") is { } d && Toml.String(d) is { } dv ? dv : "auto";
        DeveloperMode = Read("core.developer_mode") is { } m && Toml.Bool(m) == true;
        KeepWebHistory = Read("web.history") is not { } w || Toml.Bool(w) != false;
        Ergonomics.Reload();
        BackupSync.Reload();
        Migrator.Reload();
        RaiseChanged();
    }

    /// <summary>Turns learning on or off.</summary>
    public void SetLearning(bool on) => Write("learning", () => Core.SetSetting("core.learning", on ? "true" : "false"));

    /// <summary>Sets the separator.</summary>
    public void SetDecimalSeparator(string value) => Write("separator", () => Core.SetSetting("calculator.decimal_separator", Toml.Quote(value)));

    /// <summary>Turns developer mode on or off.</summary>
    public void SetDeveloperMode(bool on) => Write("developer", () => Core.SetSetting("core.developer_mode", on ? "true" : "false"));

    /// <summary>Opens the log folder.</summary>
    public void OpenLogFolder()
    {
        if (services.Paths is { } p)
        {
            Directory.CreateDirectory(p.Logs);
            _ = services.Shell?.Open(p.Logs);
        }
    }

    /// <inheritdoc />
    protected override void Released()
    {
        Ergonomics.Dispose();
        BackupSync.Dispose();
        Migrator.Dispose();
    }

    /// <summary>Opens the data folder that holds config.toml.</summary>
    public void OpenSettingsFolder()
    {
        if (services.Paths is { } p)
        {
            _ = services.Shell?.Open(p.Data);
        }
    }

    /// <summary>Opens config.toml; without a handler for .toml the chooser opens instead.</summary>
    public void OpenConfig()
    {
        if (services.Paths is not { } p || services.Shell is not { } shell)
        {
            return;
        }
        var file = Path.Combine(p.Data, "config.toml");
        var opened = shell.Open(file) || shell.OpenWith(file);
        SetError("config", opened ? null : ConfigOpenFailedText);
        RaiseChanged();
    }
}
