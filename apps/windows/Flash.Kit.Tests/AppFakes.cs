using System.Collections.Concurrent;
using Flash.Core;
using Flash.Kit.Apps;
using Flash.Kit.Launcher;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>Records what the app sends the core; can be told to refuse the next call.</summary>
internal sealed class FakeCore : ICoreClient
{
    public List<string> Calls { get; } = [];

    public List<IReadOnlyList<AppRecord>> Synced { get; } = [];

    public List<(IReadOnlyList<AppRecord> Added, IReadOnlyList<string> Removed)> Changes { get; } = [];

    public bool FailNext { get; set; }

    public List<string> Searches { get; } = [];

    public Queue<Func<ulong, ulong, uint, FlashAction>> Activations { get; } = new();

    public List<(ulong QueryNo, ulong BlockNo, uint Row)> Activated { get; } = [];

    public List<Pick> Picks { get; } = [];

    public List<SearchScope> Scopes { get; } = [];

    /// <summary>What each Home call answers; the default is a cold start with one Flash row.</summary>
    public Func<ulong, (IRowBlock, HomeSections)>? HomeAnswer { get; set; }

    public int HomeCount { get; private set; }

    public List<IRowBlock> HomeBlocks { get; } = [];

    /// <summary>What BlockLayout answers for every block; a plain list by default.</summary>
    public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) Layout { get; set; } = (new(BlockLayoutKind.List, 0, 0, 0, false), []);

    public ulong LastQueryNo => _queryNo;

    private ulong _queryNo;

    public void AppsSync(IReadOnlyList<AppRecord> apps)
    {
        Refuse();
        Calls.Add($"sync {apps.Count}");
        Synced.Add(apps);
    }

    public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed)
    {
        Refuse();
        Calls.Add($"changed +{added.Count} -{removed.Count}");
        Changes.Add((added, removed));
    }

    public ulong Search(string text, SearchScope scope = SearchScope.Root)
    {
        Searches.Add(text);
        Scopes.Add(scope);
        return ++_queryNo;
    }

    /// <summary>The clip kinds and category tag each narrowed search carried, in order.</summary>
    public List<(ClipKinds Kinds, string Tag)> Filters { get; } = [];

    public ulong Search(string text, SearchScope scope, ClipKinds clipKinds, string tag)
    {
        Filters.Add((clipKinds, tag));
        return Search(text, scope);
    }

    public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) => Layout;

    public FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary)
    {
        Activated.Add((queryNo, blockNo, row));
        Picks.Add(pick);
        return Activations.Count > 0 ? Activations.Dequeue()(queryNo, blockNo, row) : new FlashAction(FlashActionKind.None, "");
    }

    public (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew)
    {
        HomeCount++;
        Calls.Add("home");
        var q = ++_queryNo;
        var answer = HomeAnswer?.Invoke(q) ?? (new FakeBlock(q, 1, ("Flash Settings", (ushort)2)), new HomeSections(1, 0, 0));
        HomeBlocks.Add(answer.Item1);
        return answer;
    }

    public string RowItemKey(ulong queryNo, ulong blockNo, uint row) => RowKeys?.Invoke(row) ?? $"key:{row}";

    /// <summary>The item key of a row, when a test needs its own keys.</summary>
    public Func<uint, string>? RowKeys { get; set; }

    /// <summary>What each RowActions call answers; the default is an empty list.</summary>
    public Func<ulong, ulong, uint, IReadOnlyList<RowAction>>? RowActionsAnswer { get; set; }

    public List<(ulong QueryNo, ulong BlockNo, uint Row)> RowActionsAsked { get; } = [];

    public IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row)
    {
        RowActionsAsked.Add((queryNo, blockNo, row));
        return RowActionsAnswer?.Invoke(queryNo, blockNo, row) ?? [];
    }

    public List<CommandEntry> Commands { get; } = [];

    public IReadOnlyList<CommandEntry> CommandList() => Commands;

    public List<string> PinList { get; } = [];

    /// <summary>The next pin write fails with this.</summary>
    public FlashException? FailPin { get; set; }

    public void SetPin(string itemKey, uint position = uint.MaxValue)
    {
        if (FailPin is { } e)
        {
            FailPin = null;
            throw e;
        }
        Calls.Add($"pin {itemKey} {position}");
    }

    public void RemovePin(string itemKey) => Calls.Add($"unpin {itemKey}");

    public IReadOnlyList<string> Pins() => PinList.ToList();

    public void HideSuggestion(string itemKey) => Calls.Add($"hide {itemKey}");

    public void UnhideAllSuggestions() => Calls.Add("unhide all");

    public IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() => [];

    public void SetHotkey(string combo, string itemKey) => Calls.Add("set hotkey");

    public void RemoveHotkey(string itemKey) => Calls.Add("remove hotkey");

    public FlashAction HotkeyFired(string combo) => new(FlashActionKind.None, "");

    public IReadOnlyList<(string Alias, string ItemKey)> Aliases() => [];

    public void AddAlias(string alias, string itemKey) => Calls.Add("add alias");

    public void RemoveAlias(string alias) => Calls.Add("remove alias");

    public DanglingShortcuts GetDanglingShortcuts() => default;

    public IReadOnlyList<Quicklink> Quicklinks() => [];

    public long AddQuicklink(string name, string urlTemplate) => 1;

    public void UpdateQuicklink(long id, string name, string urlTemplate) => Calls.Add("update quicklink");

    public void RemoveQuicklink(long id) => Calls.Add("remove quicklink");

    /// <summary>Setting fragments a test sets; any other key reads empty.</summary>
    public Dictionary<string, string> SettingValues { get; } = new(StringComparer.Ordinal);

    public string GetSetting(string key) => SettingValues.GetValueOrDefault(key, "");

    /// <summary>Whether a written setting is read back, as the core would; off, a write is only recorded.</summary>
    public bool StoresSettings { get; set; }

    public void SetSetting(string key, string value)
    {
        if (StoresSettings)
        {
            Refuse();
            SettingValues[key] = value;
            Calls.Add($"set {key}={value}");
            return;
        }
        Calls.Add($"set {key}");
    }

    public IReadOnlyList<SettingDescriptor> SettingDescriptors() => [];

    public void ClearLearnedHistory() => Calls.Add("clear history");

    public void ClipboardChanged(ClipContent content, string? sourceApp) => Calls.Add("clip");

    public Clip Clip(string id) => throw new FlashException(FlashErrorKind.NotFound, "no clip", "");

    public void DeleteClip(string id) => Calls.Add($"delete clip {id}");

    public ulong ClearClips(ClipClear mode) => 0;

    public IReadOnlyList<Snippet> GetSnippets() => [];

    public long AddSnippet(string name, string keyword, string text) => 1;

    public void UpdateSnippet(long id, string name, string keyword, string text) => Calls.Add("update snippet");

    public void RemoveSnippet(long id) => Calls.Add("remove snippet");

    public KeyDecision KeyTyped(KeyEvent key) => default;

    public void ScanFiles() => Calls.Add("scan files");

    public int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor) => 0;

    public IndexStatus GetIndexStatus() => new(IndexState.Ready, 0, 0, 0, 0, false, false, false);

    public void DisableItem(string itemKey)
    {
        Refuse();
        Calls.Add($"disable {itemKey}");
    }

    public void EnableItem(string itemKey)
    {
        Refuse();
        Calls.Add($"enable {itemKey}");
    }

    public IReadOnlyList<DisabledItem> DisabledItems() => [];

    public void ForgetRanking(string itemKey)
    {
        Refuse();
        Calls.Add($"forget-ranking {itemKey}");
    }

    public void SetClipPinned(string id, bool pinned)
    {
        Refuse();
        Calls.Add($"clip-pin {id} {(pinned ? 1 : 0)}");
    }

    public void DeleteCalcHistoryEntry(string itemKey)
    {
        Refuse();
        Calls.Add($"calc-delete {itemKey}");
    }

    public ulong ClearCalcHistory()
    {
        Refuse();
        Calls.Add("calc-clear");
        return 0;
    }

    public IReadOnlyList<FallbackEntry> FallbackList() => [];

    public void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue)
    {
        Refuse();
        Calls.Add($"fallback-edit {itemKey} {edit} {position}");
    }

    public string LinkFor(string itemKey)
    {
        Refuse();
        Calls.Add($"link-for {itemKey}");
        return $"flash://item/{Uri.EscapeDataString(itemKey)}";
    }

    public FlashLink ParseLink(string url) => new(FlashLinkKind.Search, SearchScope.Root, "", "");

    public RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default) =>
        new(text, text.Length, ExpandMode.Paste);

    public IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey) => [];

    public RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default) =>
        new("https://example.com", "", QuicklinkLinkKind.Url);

    private void Refuse()
    {
        if (FailNext)
        {
            FailNext = false;
            throw new FlashException(FlashErrorKind.InvalidArgument, "refused", "");
        }
    }

    /// <summary>The plugin id of every plugin or page search, in order.</summary>
    public List<string> PluginSearches { get; } = [];

    /// <summary>The filter value of every plugin search, in order.</summary>
    public List<string> PluginFilters { get; } = [];

    public ulong SearchPlugin(string text, string plugin, string filter, string cursor)
    {
        PluginSearches.Add(plugin);
        PluginFilters.Add(filter);
        return Search(text, SearchScope.Plugin);
    }

    public ulong SearchPluginPage(string text, string plugin, string filter, string cursor)
    {
        PluginSearches.Add(plugin);
        return Search(text, SearchScope.PluginPage);
    }

    /// <summary>The pushed page stack's kinds, bottom first: page number n is entry n - 1.</summary>
    public List<PageKind> PageStack { get; } = [];

    /// <summary>Every page close, with the page number asked (0 closes all).</summary>
    public List<(string Plugin, uint PageNo)> ClosedPages { get; } = [];

    /// <summary>Page numbers whose read fails as if the core no longer knew them.</summary>
    public HashSet<uint> FailingPages { get; } = [];

    /// <summary>Form pages by number, answered ahead of the page stack (the calendar's event forms).</summary>
    public Dictionary<uint, IReadOnlyList<FormRecord>> FormPages { get; } = [];

    public PagePayload PageGet(string plugin, uint pageNo) =>
        FailingPages.Contains(pageNo)
            ? throw new FlashException(FlashErrorKind.NotFound, "no page", "")
            : FormPages.TryGetValue(pageNo, out var form)
                ? new(new(PageKind.Form, pageNo, pageNo, false, 0), [], form)
                : new(new(PageStack[(int)pageNo - 1], pageNo, pageNo, false, 0), [], []);

    public uint PageClose(string plugin, uint pageNo)
    {
        ClosedPages.Add((plugin, pageNo));
        var keep = pageNo == 0 ? 0 : (int)pageNo - 1;
        if (PageStack.Count > keep)
        {
            PageStack.RemoveRange(keep, PageStack.Count - keep);
        }
        return (uint)PageStack.Count;
    }

    /// <summary>Every scope the panel said it showed.</summary>
    public List<SearchScope> ShownScopes { get; } = [];

    public void ScopeShown(SearchScope scope) => ShownScopes.Add(scope);

    /// <summary>What Plugins answers.</summary>
    public List<InstalledPlugin> Installed { get; } = [];

    public IReadOnlyList<InstalledPlugin> Plugins() => Installed;

    /// <summary>What PageState answers.</summary>
    public List<PageStateRecord> FormState { get; } = [];

    /// <summary>Every form submit, with the values sent.</summary>
    public List<(string Plugin, uint PageNo, IReadOnlyDictionary<string, string> Values)> Submitted { get; } = [];

    public IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => FormState;

    public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values)
    {
        Refuse();
        Submitted.Add((plugin, pageNo, values));
    }

    /// <summary>What CalendarEvents answers.</summary>
    public List<CalendarEventRecord> CalendarEventList { get; } = [];

    /// <summary>What CalendarList answers.</summary>
    public List<CalendarRecord> CalendarCalendars { get; } = [];

    /// <summary>What NotesList answers; NotesSave adds to it.</summary>
    public List<FlashNoteItem> Notes { get; } = [];

    public IReadOnlyList<FlashNoteItem> NotesList() => Notes;

    public string NotesSave(string title, string body)
    {
        Refuse();
        var id = $"note-{Notes.Count + 1}";
        Notes.Add(new FlashNoteItem(id, title, body, false, 0, 0));
        return id;
    }

    /// <summary>What AiStateJson answers; null answers an empty object.</summary>
    public Func<string>? AiState { get; set; }

    /// <summary>What AiCommandJson answers per command; null answers an empty object.</summary>
    public Func<string, string>? AiCommand { get; set; }

    /// <summary>Every AI command sent, as its JSON.</summary>
    public List<string> AiCommands { get; } = [];

    public string AiStateJson()
    {
        Refuse();
        return AiState?.Invoke() ?? "{}";
    }

    public string AiCommandJson(string commandJson)
    {
        Refuse();
        AiCommands.Add(commandJson);
        return AiCommand?.Invoke(commandJson) ?? "{}";
    }

    /// <summary>Every calendar write, as (item key, op).</summary>
    public List<(string ItemKey, string Op)> CalendarActions { get; } = [];

    public IReadOnlyList<CalendarEventRecord> CalendarEvents()
    {
        Refuse();
        return CalendarEventList;
    }

    public IReadOnlyList<CalendarRecord> CalendarList() => CalendarCalendars;

    /// <summary>What CalendarAccounts answers.</summary>
    public List<CalendarAccountRecord> CalendarAccountList { get; } = [];

    public IReadOnlyList<CalendarAccountRecord> CalendarAccounts() => CalendarAccountList;

    public void CalendarAccountAdd(CalendarProvider provider, string user = "", string password = "")
    {
        Refuse();
        // The password is never recorded, only that one came.
        Calls.Add($"calendar add {provider} {user} {(password.Length > 0 ? "secret" : "")}".TrimEnd());
    }

    public void CalendarAccountRemove(ulong accountId) => Calls.Add($"calendar remove {accountId}");

    public void CalendarSet(ulong accountId, ulong calendarId, CalendarFlags flags) => Calls.Add($"calendar set {accountId}/{calendarId} {flags}");

    public void CalendarRefresh()
    {
        Refuse();
        Calls.Add("calendar refresh");
    }

    public void CalendarEventAction(string itemKey, string op)
    {
        Refuse();
        CalendarActions.Add((itemKey, op));
    }
}

/// <summary>A source that returns whatever the test queued, or blocks until cancelled.</summary>
internal sealed class FakeSource : IAppSource
{
    public Queue<AppScan> Results { get; } = new();

    public bool Hang { get; set; }

    // A shell call that ignores the token: the scan returns only when the test lets it.
    public ManualResetEventSlim? Stuck { get; set; }

    public int Calls { get; private set; }

    public AppScan Scan(CancellationToken cancel)
    {
        Calls++;
        if (Stuck is { } stuck)
        {
            _ = stuck.Wait(TimeSpan.FromSeconds(10));
            return new AppScan.Done([], 0);
        }
        if (Hang)
        {
            cancel.WaitHandle.WaitOne(TimeSpan.FromSeconds(10));
            return new AppScan.Done([], 0);
        }
        return Results.Count > 0 ? Results.Dequeue() : new AppScan.Done([], 0);
    }
}

/// <summary>A package reader that returns whatever the test queued, or blocks until cancelled.</summary>
internal sealed class FakePackageSource : IPackageSource
{
    public Queue<AppScan> Results { get; } = new();

    public bool Hang { get; set; }

    public List<IReadOnlyCollection<string>?> Requests { get; } = [];

    public string? ThreadName { get; private set; }

    public AppScan Read(IReadOnlyCollection<string>? families, CancellationToken cancel)
    {
        Requests.Add(families);
        ThreadName = Thread.CurrentThread.Name;
        if (Hang)
        {
            cancel.WaitHandle.WaitOne(TimeSpan.FromSeconds(10));
            return new AppScan.Packages([]);
        }
        return Results.Count > 0 ? Results.Dequeue() : new AppScan.Packages([]);
    }
}

/// <summary>Records launches and answers with scripted results.</summary>
internal sealed class FakeLauncher : IAppLauncher
{
    public List<string> Calls { get; } = [];

    public int PackagedResult { get; set; }

    public int ShellResult { get; set; }

    public int ActivatePackaged(string id)
    {
        Calls.Add($"activate {id}");
        return PackagedResult;
    }

    public int OpenThroughShell(string id)
    {
        Calls.Add($"shell {id}");
        return ShellResult;
    }
}

/// <summary>Timers the test fires by hand.</summary>
internal sealed class FakeTimers : IUiTimers
{
    public List<Pending> All { get; } = [];

    public IEnumerable<Pending> Live => All.Where(p => !p.Cancelled && !p.Fired);

    public IDisposable Once(TimeSpan delay, Action action)
    {
        var p = new Pending(delay, action);
        All.Add(p);
        return p;
    }

    /// <summary>Fires every live timer (and any they start) once.</summary>
    public void FireAll()
    {
        foreach (var p in Live.ToList())
        {
            p.Fire();
        }
    }

    internal sealed class Pending(TimeSpan delay, Action action) : IDisposable
    {
        public TimeSpan Delay { get; } = delay;

        public bool Cancelled { get; private set; }

        public bool Fired { get; private set; }

        public void Fire()
        {
            if (!Cancelled && !Fired)
            {
                Fired = true;
                action();
            }
        }

        public void Dispose() => Cancelled = true;
    }
}

/// <summary>Core events collected on the core's threads.</summary>
internal sealed class EventQueue : IDisposable
{
    private readonly BlockingCollection<FlashEvent> _queue = [];

    public void Add(FlashEvent e) => _queue.Add(e);

    /// <summary>The block of <paramref name="queryNo"/> within 5 s; other blocks are disposed.</summary>
    public ResultBlock Block(ulong queryNo)
    {
        var deadline = DateTime.UtcNow + TimeSpan.FromSeconds(5);
        while (_queue.TryTake(out var e, Math.Max(0, (int)(deadline - DateTime.UtcNow).TotalMilliseconds)))
        {
            if (e is ResultsEvent r)
            {
                if (r.Block.QueryNo == queryNo)
                {
                    return r.Block;
                }
                r.Block.Dispose();
            }
        }
        throw new TimeoutException($"no block for query {queryNo}");
    }

    public void Dispose()
    {
        while (_queue.TryTake(out var e))
        {
            (e as ResultsEvent)?.Block.Dispose();
        }
        _queue.Dispose();
    }
}

internal static class Apps
{
    public const string Own = "FlashLauncher.Flash_2t1dnn541ys5t!Flash";

    public static AppEntry Packaged(string id, string name, string version = "1.0.0.0", long modified = 1) =>
        new(id, name, AppKind.Packaged, null, modified, version);

    public static AppEntry Classic(string id, string name, string? target = null, long modified = 1) =>
        new(id, name, AppKind.Classic, target, modified, modified.ToString(System.Globalization.CultureInfo.InvariantCulture));

    public static AppScan.Done Scan(params AppEntry[] entries) => new(entries, 0);

    public static FamilyRead Family(string family, params AppEntry[] entries) => new(family, entries);

    public static AppScan.Packages Read(params FamilyRead[] families) => new(families);
}
