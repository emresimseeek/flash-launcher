using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Launcher;
using Flash.Kit.Settings.Pages;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>A core that keeps settings, pins, shortcuts, quicklinks and snippets in memory, records every
/// write, and refuses a write when told to.</summary>
internal sealed class SettingsCore : ICoreClient
{
    public Dictionary<string, string> Values { get; } = new(StringComparer.Ordinal)
    {
        ["commands.launcher_hotkey"] = "\"alt+Space\"",
        ["ui.appearance"] = "\"system\"",
        ["ui.window_mode"] = "\"expanded\"",
        ["ui.window_size"] = "\"default\"",
        ["ui.suggestions"] = "true",
        ["ui.suggestion_count"] = "6",
        ["emoji.skin_tone"] = "\"default\"",
        ["home.hidden"] = "[]",
        ["clipboard.ignored_apps"] = "[]",
        ["core.learning"] = "true",
        ["calculator.decimal_separator"] = "\"auto\"",
        ["core.developer_mode"] = "false",
        ["files.roots"] = "[\"~\"]",
        ["files.skip"] = "[\"node_modules\", \".git\", \"target\", \"bin\", \"obj\", \"Caches\", \"Library\", \"AppData\", \".Trash\", \"$Recycle.Bin\"]",
        ["files.skip_hidden"] = "true",
    };

    public List<string> Writes { get; } = [];

    /// <summary>The account snapshot <see cref="Account"/> returns; null throws as an app without host services.</summary>
    public AccountRecord? AccountNow { get; set; }

    /// <summary>Every account call, in order: read, sign-in, sign-out, refresh.</summary>
    public List<string> AccountCalls { get; } = [];

    public AccountRecord Account()
    {
        AccountCalls.Add("read");
        return AccountNow ?? throw new FlashException(FlashErrorKind.NotFound, "this app has no host services", "");
    }

    public void SignIn() => AccountCalls.Add("sign-in");

    public void SignOut() => AccountCalls.Add("sign-out");

    public void RefreshAccount() => AccountCalls.Add("refresh");

    public List<string> PinList { get; } = [];

    public List<(string Alias, string ItemKey)> AliasList { get; } = [];

    public List<(string Combo, string ItemKey)> HotkeyList { get; } = [];

    public List<Quicklink> Links { get; } = [];

    public List<Snippet> SnippetList { get; } = [];

    public ulong Cleared { get; set; } = 7;

    public FlashException? Fail { get; set; }

    public int HomeCalls { get; private set; }

    /// <summary>What Plugins answers.</summary>
    public List<InstalledPlugin> Installed { get; } = [];

    /// <summary>What PluginSettings answers, per plugin id.</summary>
    public Dictionary<string, IReadOnlyList<PluginSetting>> DeclaredSettings { get; } = new(StringComparer.Ordinal);

    /// <summary>Every secret handed over, in order.</summary>
    public List<(string Plugin, string Key, string Value)> Provided { get; } = [];

    public IReadOnlyList<InstalledPlugin> Plugins() => Installed;

    /// <summary>What PluginEntries answers, per plugin id.</summary>
    public Dictionary<string, IReadOnlyList<PluginEntry>> DeclaredEntries { get; } = new(StringComparer.Ordinal);

    /// <summary>What GitFetchPlugin answers: the staging folder, or empty when current.</summary>
    public string FetchedFolder { get; set; } = "";

    public IReadOnlyList<PluginEntry> PluginEntries(string id) =>
        DeclaredEntries.TryGetValue(id, out var entries) ? entries : [];

    public void AllowPluginInput(string plugin, bool allowed) => Write($"input {plugin} {(allowed ? 1 : 0)}");

    /// <summary>Every folder reviewed, in order.</summary>
    public List<string> Reviewed { get; } = [];

    public IReadOnlyList<PluginReviewItem> ReviewPlugin(string folder)
    {
        Reviewed.Add(folder);
        return [new PluginReviewItem(ReviewPart.Id, false, false, false, false, "Id", "acme/notes"),
            new PluginReviewItem(ReviewPart.Hash, false, false, false, false, "", "hash")];
    }

    /// <summary>Set once a clone started, so a test acts while it runs.</summary>
    public TaskCompletionSource GitStarted { get; } = new(TaskCreationOptions.RunContinuationsAsynchronously);

    /// <summary>Holds a clone until set; null lets it finish at once.</summary>
    public TaskCompletionSource? GitGate { get; set; }

    /// <summary>A fault the clone throws that is no FlashException, as a dropped core would.</summary>
    public Exception? GitFault { get; set; }

    public string GitFetchPlugin(string url)
    {
        Write($"git fetch {url}");
        _ = GitStarted.TrySetResult();
        GitGate?.Task.Wait();
        return GitFault is { } fault ? throw fault : FetchedFolder;
    }

    public IReadOnlyList<PluginSetting> PluginSettings(string id) =>
        DeclaredSettings.TryGetValue(id, out var settings) ? settings : [];

    public void ProvidePluginSecret(string id, string key, string value)
    {
        Write($"secret {id} {key}");
        lock (Provided)
        {
            Provided.Add((id, key, value));
        }
    }

    public void RemovePlugin(string id)
    {
        Write($"remove plugin {id}");
        _ = Installed.RemoveAll(p => p.Id == id);
    }

    private void Write(string what)
    {
        if (Fail is { } e)
        {
            Fail = null;
            throw e;
        }
        Writes.Add(what);
    }

    public void AppsSync(IReadOnlyList<AppRecord> apps)
    {
    }

    public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed)
    {
    }

    public ulong Search(string text, SearchScope scope = SearchScope.Root) => 1;

    public FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary) => default;

    public (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew)
    {
        HomeCalls++;
        throw new InvalidOperationException("settings never builds a home");
    }

    public string RowItemKey(ulong queryNo, ulong blockNo, uint row) => $"key:{row}";

    public IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row) => [];

    public List<CommandEntry> CommandEntries { get; } = [];

    public IReadOnlyList<CommandEntry> CommandList() => CommandEntries.ToList();

    public void SetPin(string itemKey, uint position = uint.MaxValue)
    {
        Write($"pin {itemKey} {(position == uint.MaxValue ? "end" : position.ToString(System.Globalization.CultureInfo.InvariantCulture))}");
        _ = PinList.Remove(itemKey);
        PinList.Insert(position == uint.MaxValue ? PinList.Count : (int)Math.Min(position, (uint)PinList.Count), itemKey);
    }

    public void RemovePin(string itemKey)
    {
        Write($"unpin {itemKey}");
        _ = PinList.Remove(itemKey);
    }

    public IReadOnlyList<string> Pins() => PinList.ToList();

    public void HideSuggestion(string itemKey) => Write($"hide {itemKey}");

    public void UnhideAllSuggestions()
    {
        Write("unhide all");
        Values["home.hidden"] = "[]";
    }

    public IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() => HotkeyList.ToList();

    public void SetHotkey(string combo, string itemKey)
    {
        Write($"hotkey {combo} {itemKey}");
        HotkeyList.RemoveAll(h => h.ItemKey == itemKey);
        HotkeyList.Add((combo, itemKey));
    }

    public void RemoveHotkey(string itemKey)
    {
        Write($"unhotkey {itemKey}");
        HotkeyList.RemoveAll(h => h.ItemKey == itemKey);
    }

    public FlashAction HotkeyFired(string combo) => default;

    public IReadOnlyList<(string Alias, string ItemKey)> Aliases() => AliasList.ToList();

    public void AddAlias(string alias, string itemKey)
    {
        Write($"alias {alias} {itemKey}");
        AliasList.Add((alias, itemKey));
    }

    public void RemoveAlias(string alias)
    {
        Write($"unalias {alias}");
        AliasList.RemoveAll(a => a.Alias == alias);
    }

    public DanglingShortcuts GetDanglingShortcuts() => new(1, 2);

    public IReadOnlyList<Quicklink> Quicklinks() => Links.ToList();

    public long AddQuicklink(string name, string urlTemplate)
    {
        Write($"quicklink {name}");
        Links.Add(new Quicklink(Links.Count + 1, name, urlTemplate));
        return Links.Count;
    }

    public void UpdateQuicklink(long id, string name, string urlTemplate) => Write($"update quicklink {id}");

    public long PutQuicklink(QuicklinkInput input)
    {
        Write($"put quicklink {input.Id} {input.Name} {input.Link} with={input.OpenWith} tags={input.Tags.Replace('\n', ',')} flash={input.OpensInFlash}");
        return input.Id == 0 ? Links.Count + 1 : input.Id;
    }

    public ulong WebHistoryEntries { get; set; } = 3;

    public ulong WebHistoryClear()
    {
        Write("clear web history");
        var removed = WebHistoryEntries;
        WebHistoryEntries = 0;
        return removed;
    }

    public void RemoveQuicklink(long id) => Write($"remove quicklink {id}");

    public string GetSetting(string key) => Values.TryGetValue(key, out var v) ? v : throw new FlashException(FlashErrorKind.NotFound, "no such setting", "");

    public void SetSetting(string key, string value)
    {
        Write($"set {key}={value}");
        Values[key] = value;
    }

    public IReadOnlyList<SettingDescriptor> SettingDescriptors() => [];

    public void ClearLearnedHistory() => Write("clear history");

    public void ClipboardChanged(ClipContent content, string? sourceApp)
    {
    }

    public Clip Clip(string id) => throw new FlashException(FlashErrorKind.NotFound, "no clip", "");

    public void DeleteClip(string id) => Write("delete clip");

    public ulong ClearClips(ClipClear mode)
    {
        Write("clear clips");
        return Cleared;
    }

    public IReadOnlyList<Snippet> GetSnippets() => SnippetList.ToList();

    public long AddSnippet(string name, string keyword, string text)
    {
        Write($"snippet {name}");
        SnippetList.Add(new Snippet(SnippetList.Count + 1, name, keyword, text, false));
        return SnippetList.Count;
    }

    public void UpdateSnippet(long id, string name, string keyword, string text) => Write($"update snippet {id}");

    public void RemoveSnippet(long id) => Write($"remove snippet {id}");

    public KeyDecision KeyTyped(KeyEvent key) => default;

    public int Scans { get; private set; }

    public IndexStatus Status { get; set; } = new(IndexState.Ready, 0, 0, 0, 0, false, false, false);

    /// <summary>Every batch handed over, in order.</summary>
    public List<IReadOnlyList<FileChange>> Batches { get; } = [];

    /// <summary>Errors the next batches throw, one each.</summary>
    public Queue<FlashException> BatchFailures { get; } = new();

    /// <summary>A shared order of calls across the fakes of one test.</summary>
    public List<string>? Order { get; set; }

    public void ScanFiles()
    {
        Write("scan");
        Scans++;
        Order?.Add("scan");
    }

    public int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor)
    {
        Batches.Add([.. changes]);
        Order?.Add("batch");
        return BatchFailures.TryDequeue(out var e) ? throw e : 0;
    }

    public IndexStatus GetIndexStatus() => Status;

    public HashSet<string> Disabled { get; } = [];

    public void DisableItem(string itemKey)
    {
        Writes.Add($"disable {itemKey}");
        Disabled.Add(itemKey);
    }

    public void EnableItem(string itemKey)
    {
        Writes.Add($"enable {itemKey}");
        Disabled.Remove(itemKey);
    }

    public IReadOnlyList<DisabledItem> DisabledItems() => Disabled.Select(k => new DisabledItem(k, k, 0, false)).ToList();

    public void ForgetRanking(string itemKey) => Writes.Add($"forget-ranking {itemKey}");

    public void SetClipPinned(string id, bool pinned) => Writes.Add($"clip-pin {id} {(pinned ? 1 : 0)}");

    public void DeleteCalcHistoryEntry(string itemKey) => Writes.Add($"calc-delete {itemKey}");

    public ulong ClearCalcHistory()
    {
        Writes.Add("calc-clear");
        return 0;
    }

    public IReadOnlyList<FallbackEntry> FallbackList() => [];

    public void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue) =>
        Writes.Add($"fallback-edit {itemKey} {edit} {position}");

    public string LinkFor(string itemKey) => $"flash://item/{Uri.EscapeDataString(itemKey)}";

    public FlashLink ParseLink(string url) => new(FlashLinkKind.Search, SearchScope.Root, "", "");

    public RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default) =>
        new(text, text.Length, ExpandMode.Paste);

    public IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey) => [];

    public RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default) =>
        new("https://example.com", "", QuicklinkLinkKind.Url);
}

/// <summary>Records announcements.</summary>
internal sealed class FakeAnnouncer : IAnnouncer
{
    public List<string> Said { get; } = [];

    public void Announce(string text) => Said.Add(text);
}

/// <summary>Records shell calls; each can be told to fail.</summary>
internal sealed class FakeShell : IShellOpener
{
    public List<string> Calls { get; } = [];

    public bool OpenWorks { get; set; } = true;

    public bool OpenWithWorks { get; set; } = true;

    public bool Open(string path)
    {
        Calls.Add("open " + Path.GetFileName(path));
        return OpenWorks;
    }

    public bool OpenWith(string path)
    {
        Calls.Add("openas " + Path.GetFileName(path));
        return OpenWithWorks;
    }
}

/// <summary>A registrar per id, recording the id with each call.</summary>
internal sealed class IdRegistrars
{
    public List<string> Calls { get; } = [];

    public Dictionary<string, int> ErrorByVk { get; } = [];

    public Queue<int> Errors { get; } = new();

    public IHotkeyRegistrar For(int id) => new One(this, id);

    private sealed class One(IdRegistrars owner, int id) : IHotkeyRegistrar
    {
        public int Register(HotKeyModifiers flags, uint virtualKey)
        {
            owner.Calls.Add($"register {id} {virtualKey:X}");
            if (owner.Errors.Count > 0)
            {
                return owner.Errors.Dequeue();
            }
            return owner.ErrorByVk.TryGetValue($"{virtualKey:X}", out var e) ? e : 0;
        }

        public void Unregister() => owner.Calls.Add($"unregister {id}");
    }
}

/// <summary>A layout where Ctrl+Alt+Q types a character (Turkish Q's "@").</summary>
internal sealed class AltGrQ : IComboCharacters
{
    public bool TypesCharacter(Combo combo) => combo.Code == "KeyQ";
}
