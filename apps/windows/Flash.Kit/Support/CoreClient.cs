using Flash.Core;
using Flash.Kit.Launcher;

namespace Flash.Kit.Support;

/// <summary>The core calls the app makes; production adapts <see cref="Core"/>, the tests fake it.</summary>
public partial interface ICoreClient
{
    /// <summary>Replaces the installed apps.</summary>
    void AppsSync(IReadOnlyList<AppRecord> apps);

    /// <summary>Adds or updates and removes apps, atomically.</summary>
    void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed);

    /// <summary>Queues a search; the block arrives later as an event.</summary>
    ulong Search(string text, SearchScope scope = SearchScope.Root);

    /// <summary>Queues a built-in scope's search narrowed to clip kinds (the clipboard scope) or a category tag (the
    /// emoji scope); a core that cannot narrow searches the whole scope.</summary>
    ulong Search(string text, SearchScope scope, ClipKinds clipKinds, string tag) => Search(text, scope);

    /// <summary>The action for one row of a delivered block, for the pick asked.</summary>
    FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary);

    /// <summary>The empty window's block, built now on the caller's thread; the caller disposes it.</summary>
    (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew);

    /// <summary>The item key of a shown row; records nothing.</summary>
    string RowItemKey(ulong queryNo, ulong blockNo, uint row);

    /// <summary>A shown row's action list in display order, resolved like <see cref="RowItemKey"/>; records nothing.</summary>
    IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row);

    /// <summary>Every built-in command in the core's order; it changes no search state.</summary>
    IReadOnlyList<CommandEntry> CommandList();

    /// <summary>Pins an item at a position (the end when <see cref="uint.MaxValue"/>).</summary>
    void SetPin(string itemKey, uint position = uint.MaxValue);

    /// <summary>Unpins an item.</summary>
    void RemovePin(string itemKey);

    /// <summary>The pins in order.</summary>
    IReadOnlyList<string> Pins();

    /// <summary>Never suggests the item again.</summary>
    void HideSuggestion(string itemKey);

    /// <summary>Lets every hidden item be suggested again.</summary>
    void UnhideAllSuggestions();

    /// <summary>The command hotkeys.</summary>
    IReadOnlyList<(string Combo, string ItemKey)> Hotkeys();

    /// <summary>Binds a combo to an item.</summary>
    void SetHotkey(string combo, string itemKey);

    /// <summary>Removes an item's hotkey.</summary>
    void RemoveHotkey(string itemKey);

    /// <summary>The action a fired command hotkey asks for.</summary>
    FlashAction HotkeyFired(string combo);

    /// <summary>The aliases.</summary>
    IReadOnlyList<(string Alias, string ItemKey)> Aliases();

    /// <summary>Adds an alias.</summary>
    void AddAlias(string alias, string itemKey);

    /// <summary>Removes an alias.</summary>
    void RemoveAlias(string alias);

    /// <summary>How many aliases and hotkeys point at missing items.</summary>
    DanglingShortcuts GetDanglingShortcuts();

    /// <summary>The quicklinks.</summary>
    IReadOnlyList<Quicklink> Quicklinks();

    /// <summary>Adds a quicklink and returns its id.</summary>
    long AddQuicklink(string name, string urlTemplate);

    /// <summary>Deletes the web panel's history; the number of entries removed.</summary>
    ulong WebHistoryClear() => throw new FlashException(FlashErrorKind.InvalidArgument, "Web history is not available", "");

    /// <summary>Changes a quicklink.</summary>
    void UpdateQuicklink(long id, string name, string urlTemplate);

    /// <summary>Adds (id 0) or replaces a quicklink with every field, where it opens included; its id.</summary>
    long PutQuicklink(QuicklinkInput input) => throw new FlashException(FlashErrorKind.InvalidArgument, "Quicklinks are not available", "");

    /// <summary>Removes a quicklink.</summary>
    void RemoveQuicklink(long id);

    /// <summary>One setting's value as text.</summary>
    string GetSetting(string key);

    /// <summary>Writes one setting through the core.</summary>
    void SetSetting(string key, string value);

    /// <summary>Every setting the core knows.</summary>
    IReadOnlyList<SettingDescriptor> SettingDescriptors();

    /// <summary>Forgets what was learned from use.</summary>
    void ClearLearnedHistory();

    /// <summary>A copy was seen; called off the UI thread.</summary>
    void ClipboardChanged(ClipContent content, string? sourceApp);

    /// <summary>One clip by id.</summary>
    Clip Clip(string id);

    /// <summary>Deletes one clip.</summary>
    void DeleteClip(string id);

    /// <summary>Clears clips and returns how many went.</summary>
    ulong ClearClips(ClipClear mode);

    /// <summary>The snippets.</summary>
    IReadOnlyList<Snippet> GetSnippets();

    /// <summary>Adds a snippet and returns its id.</summary>
    long AddSnippet(string name, string keyword, string text);

    /// <summary>Changes a snippet.</summary>
    void UpdateSnippet(long id, string name, string keyword, string text);

    /// <summary>Removes a snippet.</summary>
    void RemoveSnippet(long id);

    /// <summary>One typed key; called from one thread only.</summary>
    KeyDecision KeyTyped(KeyEvent key);

    /// <summary>Asks for a walk of the file roots and returns at once; the newest request wins.</summary>
    void ScanFiles();

    /// <summary>Queues one batch of file changes; returns how many the core skipped as not UTF-8.</summary>
    int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor);

    /// <summary>The file index's state and counts.</summary>
    IndexStatus GetIndexStatus();

    /// <summary>Disables an item so root search and home omit it.</summary>
    void DisableItem(string itemKey);

    /// <summary>Enables a disabled item again; an item not in the list is NotFound.</summary>
    void EnableItem(string itemKey);

    /// <summary>Every entry of <c>[root] disabled</c> in config order.</summary>
    IReadOnlyList<DisabledItem> DisabledItems();

    /// <summary>Resets learned ranking for one item.</summary>
    void ForgetRanking(string itemKey);

    /// <summary>Pins or unpins a clip in clipboard history.</summary>
    void SetClipPinned(string id, bool pinned);

    /// <summary>Deletes one calculator history entry by item key.</summary>
    void DeleteCalcHistoryEntry(string itemKey);

    /// <summary>Clears calculator history and returns the removed count.</summary>
    ulong ClearCalcHistory();

    /// <summary>Every eligible fallback entry in shown order, followed by hidden entries.</summary>
    IReadOnlyList<FallbackEntry> FallbackList();

    /// <summary>Moves, removes, or adds back one fallback entry.</summary>
    void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue);

    /// <summary>Formats a <c>flash://item/...</c> link for a linkable item.</summary>
    string LinkFor(string itemKey);

    /// <summary>Parses and validates a <c>flash://</c> link.</summary>
    FlashLink ParseLink(string url);

    /// <summary>Renders a snippet template with OS facts.</summary>
    RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default);

    /// <summary>Argument declarations for a snippet, quicklink, or command item.</summary>
    IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey);

    /// <summary>Renders a quicklink by id with OS facts and argument values.</summary>
    RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default);

    /// <summary>Queues a plugin-scoped search for <paramref name="plugin"/>.</summary>
    ulong SearchPlugin(string text, string plugin) => Search(text, SearchScope.Plugin);

    /// <summary>Queues a plugin-scoped search with optional header filter and pagination cursor.</summary>
    ulong SearchPlugin(string text, string plugin, string filter, string cursor) => SearchPlugin(text, plugin);

    /// <summary>Queues a search of the pushed list page on top of <paramref name="plugin"/>'s page stack.</summary>
    ulong SearchPluginPage(string text, string plugin, string filter, string cursor) => Search(text, SearchScope.PluginPage);

    /// <summary>Tells the core which scope the panel shows; the store loads its catalog when it is entered.</summary>
    void ScopeShown(SearchScope scope)
    {
    }

    /// <summary>Reads the compiled split-view detail document for a plugin row.</summary>
    IReadOnlyList<DocRun> PluginRowDetail(ulong queryNo, ulong blockNo, uint row) => [];

    /// <summary>Activates a V3 plugin row action by its 0-based action index.</summary>
    FlashAction ActivatePluginAction(ulong queryNo, ulong blockNo, uint row, uint actionIndex) =>
        new(FlashActionKind.None, "");

    /// <summary>Reads layout metadata and records for a plugin result block.</summary>
    (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) =>
        (new(BlockLayoutKind.List, 0, 0, 0, false), []);

    /// <summary>Resolves and verifies a plugin image reference; the default refuses every reference.</summary>
    ImageOpenResult ImageOpen(string plugin, string imageRef) =>
        new(ImageOpenState.Refused, PluginImageType.None, 0, "");

    /// <summary>Reads metadata and compiled content for a pushed plugin page.</summary>
    PagePayload PageGet(string plugin, uint pageNo) =>
        new(new(PageKind.List, pageNo, 0, false, 0), [], []);

    /// <summary>Lists page-level actions for a pushed plugin page.</summary>
    IReadOnlyList<RowAction> PageActions(string plugin, uint pageNo) => [];

    /// <summary>Activates a page-level action on a pushed plugin page.</summary>
    FlashAction PageActivate(string plugin, uint pageNo, uint pick) => new(FlashActionKind.None, "");

    /// <summary>Closes <paramref name="pageNo"/> and every page above it (0 closes all), returning the new top.</summary>
    uint PageClose(string plugin, uint pageNo) => 0;

    /// <summary>Reads current state records for a pushed plugin form page.</summary>
    IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => [];

    /// <summary>Validates and submits a pushed plugin form page.</summary>
    void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values)
    {
    }

    /// <summary>Reads compiled help markdown for an installed plugin.</summary>
    IReadOnlyList<DocRun> PluginHelp(string plugin) => [];

    /// <summary>Lists installed plugins and their states.</summary>
    IReadOnlyList<InstalledPlugin> Plugins() => [];

    /// <summary>Enables or disables an installed plugin.</summary>
    void SetPluginEnabled(string id, bool enabled)
    {
    }

    /// <summary>Removes an installed plugin.</summary>
    void RemovePlugin(string id)
    {
    }

    /// <summary>Inspects a plugin folder and returns trust review items.</summary>
    IReadOnlyList<PluginReviewItem> ReviewPlugin(string folder) => [];

    /// <summary>Approves and installs or updates a reviewed plugin folder.</summary>
    void ApprovePlugin(string folder, string hash)
    {
    }

    /// <summary>Lists declared settings for an installed plugin.</summary>
    IReadOnlyList<PluginSetting> PluginSettings(string id) => [];

    /// <summary>Writes a non-secret plugin setting (TOML fragment or empty to reset).</summary>
    void SetPluginSetting(string id, string key, string value)
    {
    }

    /// <summary>Provides a secret plugin setting value in RAM.</summary>
    void ProvidePluginSecret(string id, string key, string value)
    {
    }

    /// <summary>Returns typed Store detail/permission/source lines for <paramref name="itemKey"/>.</summary>
    IReadOnlyList<StoreDetailLine> StoreDetail(string itemKey) => [];

    /// <summary>Prepares a Store publish draft for <paramref name="folder"/> (off-UI).</summary>
    void StorePublishPrepare(string folder)
    {
    }

    /// <summary>Reads the current OAuth grant snapshot for <paramref name="plugin"/>.</summary>
    OAuthGrantRecord PluginOAuth(string plugin) => new();

    /// <summary>Queues an OAuth sign-in flow for <paramref name="plugin"/>.</summary>
    void SignInPlugin(string plugin)
    {
    }

    /// <summary>Cancels sign-in or revokes the OAuth grant for <paramref name="plugin"/>.</summary>
    void SignOutPlugin(string plugin)
    {
    }

    /// <summary>Reads the current tray/menu items for <paramref name="plugin"/>.</summary>
    IReadOnlyList<PluginMenuItem> PluginMenu(string plugin) => [];

    /// <summary>Activates a record of <paramref name="plugin"/>'s menu snapshot.</summary>
    FlashAction ActivatePluginMenuItem(string plugin, uint snapshot, uint index) => new(FlashActionKind.None, "");

    /// <summary>Notes that <paramref name="plugin"/>'s menu was opened (triggers throttled refresh).</summary>
    void PluginMenuOpened(string plugin)
    {
    }

    /// <summary>Turns <paramref name="plugin"/>'s menu/tray item on or off (off-UI).</summary>
    void SetPluginMenuEnabled(string plugin, bool enabled)
    {
    }

    /// <summary>Creates a new plugin from <paramref name="templateId"/> and <paramref name="name"/> (off-UI).</summary>
    FlashAction CreatePlugin(string templateId, string name) => new(FlashActionKind.None, "");

    /// <summary>The launcher entries an installed plugin declares, for their aliases and hotkeys.</summary>
    IReadOnlyList<PluginEntry> PluginEntries(string id) => [];

    /// <summary>Allows or stops the selected text and clipboard input a plugin declares.</summary>
    void AllowPluginInput(string plugin, bool allowed)
    {
    }

    /// <summary>Clones a plugin's git repository into a staging folder (network, off-UI); empty when current.</summary>
    string GitFetchPlugin(string url) => "";

    /// <summary>Asks the core for live suggestions for a form field; they arrive as page state.</summary>
    void FormSuggest(string plugin, uint pageNo, uint fieldNo, string text)
    {
    }

    /// <summary>The connected calendar accounts, from RAM.</summary>
    IReadOnlyList<CalendarAccountRecord> CalendarAccounts() => Array.Empty<CalendarAccountRecord>();

    /// <summary>The calendars of every account, from RAM.</summary>
    IReadOnlyList<CalendarRecord> CalendarList() => Array.Empty<CalendarRecord>();

    /// <summary>The cached events of the shown calendars, from RAM.</summary>
    IReadOnlyList<CalendarEventRecord> CalendarEvents() => Array.Empty<CalendarEventRecord>();

    /// <summary>Queues a calendar sync on the core's worker.</summary>
    void CalendarRefresh()
    {
    }

    /// <summary>Runs a calendar write op on an event (empty key for <c>create</c>).</summary>
    void CalendarEventAction(string itemKey, string op)
    {
    }

    /// <summary>The live notes.</summary>
    IReadOnlyList<FlashNoteItem> NotesList() => Array.Empty<FlashNoteItem>();

    /// <summary>Saves a new note and returns its id.</summary>
    string NotesSave(string title, string body) => "";

    /// <summary>The live Flash Focus state as the core's JSON; a core without Focus refuses.</summary>
    string FocusStateJson() => throw new FlashException(FlashErrorKind.Internal, "Focus is not available", "");

    /// <summary>Runs one JSON Focus command and returns the core's JSON answer.</summary>
    string FocusCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Focus is not available", "");

    /// <summary>Runs one JSON Dictation command and returns the core's JSON answer.</summary>
    string DictationCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "Dictation is not available", "");

    /// <summary>The Flash AI state as the core's JSON (settings, providers, models, stream); it never holds a key.</summary>
    string AiStateJson() => throw new FlashException(FlashErrorKind.Internal, "AI is not available", "");

    /// <summary>Runs one JSON Flash AI command and returns the core's JSON answer.</summary>
    string AiCommandJson(string commandJson) => throw new FlashException(FlashErrorKind.Internal, "AI is not available", "");
}

/// <summary>The real core behind <see cref="ICoreClient"/>.</summary>
public sealed partial class CoreClient : ICoreClient
{
    /// <inheritdoc />
    public void AppsSync(IReadOnlyList<AppRecord> apps) => CurrentCore?.AppsSync(apps);

    /// <inheritdoc />
    public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed) => CurrentCore?.AppsChanged(added, removed);

    /// <inheritdoc />
    public ulong Search(string text, SearchScope scope = SearchScope.Root) => CurrentCore is { } c ? c.Search(text, scope) : Detached.Search(text, scope);

    /// <inheritdoc />
    public ulong Search(string text, SearchScope scope, ClipKinds clipKinds, string tag) =>
        CurrentCore is { } c ? c.Search(text, scope, clipKinds: clipKinds, tag: tag) : Detached.Search(text, scope, clipKinds, tag);

    /// <inheritdoc />
    public FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary) => CurrentCore is { } c ? c.Activate(queryNo, blockNo, row, pick) : Detached.Activate(queryNo, blockNo, row, pick);

    /// <inheritdoc />
    public (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew)
    {
        var (block, sections) = LiveCore.Home(suggestionLimit, whatsNew);
        return (new CoreRowBlock(block), sections);
    }

    /// <inheritdoc />
    public string RowItemKey(ulong queryNo, ulong blockNo, uint row) => LiveCore.RowItemKey(queryNo, blockNo, row);

    /// <inheritdoc />
    public IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row) => CurrentCore is { } c ? c.RowActions(queryNo, blockNo, row) : Detached.RowActions(queryNo, blockNo, row);

    /// <inheritdoc />
    public IReadOnlyList<CommandEntry> CommandList() => CurrentCore is { } c ? c.CommandList() : Detached.CommandList();

    /// <inheritdoc />
    public void SetPin(string itemKey, uint position = uint.MaxValue) => LiveCore.SetPin(itemKey, position);

    /// <inheritdoc />
    public void RemovePin(string itemKey) => LiveCore.RemovePin(itemKey);

    /// <inheritdoc />
    public IReadOnlyList<string> Pins() => CurrentCore is { } c ? c.Pins() : Detached.Pins();

    /// <inheritdoc />
    public void HideSuggestion(string itemKey) => LiveCore.HideSuggestion(itemKey);

    /// <inheritdoc />
    public void UnhideAllSuggestions() => LiveCore.UnhideAllSuggestions();

    /// <inheritdoc />
    public IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() => CurrentCore is { } c ? c.Hotkeys() : Detached.Hotkeys();

    /// <inheritdoc />
    public void SetHotkey(string combo, string itemKey) => LiveCore.SetHotkey(combo, itemKey);

    /// <inheritdoc />
    public void RemoveHotkey(string itemKey) => LiveCore.RemoveHotkey(itemKey);

    /// <inheritdoc />
    public FlashAction HotkeyFired(string combo) => CurrentCore is { } c ? c.HotkeyFired(combo) : Detached.HotkeyFired(combo);

    /// <inheritdoc />
    public IReadOnlyList<(string Alias, string ItemKey)> Aliases() => CurrentCore is { } c ? c.Aliases() : Detached.Aliases();

    /// <inheritdoc />
    public void AddAlias(string alias, string itemKey) => LiveCore.AddAlias(alias, itemKey);

    /// <inheritdoc />
    public void RemoveAlias(string alias) => LiveCore.RemoveAlias(alias);

    /// <inheritdoc />
    public DanglingShortcuts GetDanglingShortcuts() => CurrentCore is { } c ? c.GetDanglingShortcuts() : Detached.GetDanglingShortcuts();

    /// <inheritdoc />
    public IReadOnlyList<Quicklink> Quicklinks() => CurrentCore is { } c ? c.Quicklinks() : Detached.Quicklinks();

    /// <inheritdoc />
    public long AddQuicklink(string name, string urlTemplate) => LiveCore.AddQuicklink(name, urlTemplate);

    /// <inheritdoc />
    public ulong WebHistoryClear() => LiveCore.WebHistoryClear();

    /// <inheritdoc />
    public void UpdateQuicklink(long id, string name, string urlTemplate) => LiveCore.UpdateQuicklink(id, name, urlTemplate);

    /// <inheritdoc />
    public long PutQuicklink(QuicklinkInput input) => LiveCore.PutQuicklink(input);

    /// <inheritdoc />
    public void RemoveQuicklink(long id) => LiveCore.RemoveQuicklink(id);

    /// <inheritdoc />
    public string GetSetting(string key) => LiveCore.GetSetting(key);

    /// <inheritdoc />
    public void SetSetting(string key, string value) => LiveCore.SetSetting(key, value);

    /// <inheritdoc />
    public IReadOnlyList<SettingDescriptor> SettingDescriptors() => CurrentCore is { } c ? c.SettingDescriptors() : Detached.SettingDescriptors();

    /// <inheritdoc />
    public void ClearLearnedHistory() => LiveCore.ClearLearnedHistory();

    /// <inheritdoc />
    public void ClipboardChanged(ClipContent content, string? sourceApp) => CurrentCore?.ClipboardChanged(content, sourceApp);

    /// <inheritdoc />
    public Clip Clip(string id) => LiveCore.Clip(id);

    /// <inheritdoc />
    public void DeleteClip(string id) => LiveCore.DeleteClip(id);

    /// <inheritdoc />
    public ulong ClearClips(ClipClear mode) => LiveCore.ClearClips(mode);

    /// <inheritdoc />
    public IReadOnlyList<Snippet> GetSnippets() => CurrentCore is { } c ? c.GetSnippets() : Detached.GetSnippets();

    /// <inheritdoc />
    public long AddSnippet(string name, string keyword, string text) => LiveCore.AddSnippet(name, keyword, text);

    /// <inheritdoc />
    public void UpdateSnippet(long id, string name, string keyword, string text) => LiveCore.UpdateSnippet(id, name, keyword, text);

    /// <inheritdoc />
    public void RemoveSnippet(long id) => LiveCore.RemoveSnippet(id);

    /// <inheritdoc />
    public KeyDecision KeyTyped(KeyEvent key) => CurrentCore is { } c ? c.KeyTyped(key) : Detached.KeyTyped(key);

    /// <inheritdoc />
    public void ScanFiles() => LiveCore.ScanFiles();

    /// <inheritdoc />
    public int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor) =>
        LiveCore.FilesChanged(changes is FileChange[] array ? array : [.. changes], cursor);

    /// <inheritdoc />
    public IndexStatus GetIndexStatus() => LiveCore.GetIndexStatus();

    /// <inheritdoc />
    public void DisableItem(string itemKey) => LiveCore.DisableItem(itemKey);

    /// <inheritdoc />
    public void EnableItem(string itemKey) => LiveCore.EnableItem(itemKey);

    /// <inheritdoc />
    public IReadOnlyList<DisabledItem> DisabledItems() => CurrentCore is { } c ? c.DisabledItems() : Detached.DisabledItems();

    /// <inheritdoc />
    public void ForgetRanking(string itemKey) => LiveCore.ForgetRanking(itemKey);

    /// <inheritdoc />
    public void SetClipPinned(string id, bool pinned) => LiveCore.SetClipPinned(id, pinned);

    /// <inheritdoc />
    public void DeleteCalcHistoryEntry(string itemKey) => LiveCore.DeleteCalcHistoryEntry(itemKey);

    /// <inheritdoc />
    public ulong ClearCalcHistory() => LiveCore.ClearCalcHistory();

    /// <inheritdoc />
    public IReadOnlyList<FallbackEntry> FallbackList() => CurrentCore is { } c ? c.FallbackList() : Detached.FallbackList();

    /// <inheritdoc />
    public void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue) =>
        LiveCore.EditFallback(itemKey, edit, position);

    /// <inheritdoc />
    public string LinkFor(string itemKey) => LiveCore.LinkFor(itemKey);

    /// <inheritdoc />
    public FlashLink ParseLink(string url) => LiveCore.ParseLink(url);

    /// <inheritdoc />
    public RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default) =>
        LiveCore.RenderSnippet(text, request);

    /// <inheritdoc />
    public IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey) => CurrentCore is { } c ? c.ItemArguments(itemKey) : Detached.ItemArguments(itemKey);

    /// <inheritdoc />
    public RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default) =>
        LiveCore.RenderQuicklink(id, request);

    /// <inheritdoc />
    public ulong SearchPlugin(string text, string plugin) => CurrentCore is { } c ? c.Search(text, SearchScope.Plugin, plugin: plugin) : Detached.SearchPlugin(text, plugin);

    /// <inheritdoc />
    public ulong SearchPlugin(string text, string plugin, string filter, string cursor) =>
        CurrentCore is { } c ? c.Search(text, SearchScope.Plugin, plugin: plugin, filter: filter, cursor: cursor) : Detached.SearchPlugin(text, plugin, filter, cursor);

    /// <inheritdoc />
    public ulong SearchPluginPage(string text, string plugin, string filter, string cursor) =>
        CurrentCore is { } c ? c.Search(text, SearchScope.PluginPage, plugin: plugin, filter: filter, cursor: cursor) : Detached.SearchPluginPage(text, plugin, filter, cursor);

    /// <inheritdoc />
    public void ScopeShown(SearchScope scope) => CurrentCore?.ScopeShown(scope);

    /// <inheritdoc />
    public IReadOnlyList<DocRun> PluginRowDetail(ulong queryNo, ulong blockNo, uint row) =>
        CurrentCore is { } c ? c.PluginRowDetail(queryNo, blockNo, row) : Detached.PluginRowDetail(queryNo, blockNo, row);

    /// <inheritdoc />
    public FlashAction ActivatePluginAction(ulong queryNo, ulong blockNo, uint row, uint actionIndex) =>
        LiveCore.ActivatePluginAction(queryNo, blockNo, row, actionIndex);

    /// <inheritdoc />
    public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) =>
        CurrentCore is { } c ? c.BlockLayout(queryNo, blockNo) : Detached.BlockLayout(queryNo, blockNo);

    /// <inheritdoc />
    public ImageOpenResult ImageOpen(string plugin, string imageRef) => CurrentCore is { } c ? c.ImageOpen(plugin, imageRef) : Detached.ImageOpen(plugin, imageRef);

    /// <inheritdoc />
    public PagePayload PageGet(string plugin, uint pageNo) => LiveCore.PageGet(plugin, pageNo);

    /// <inheritdoc />
    public IReadOnlyList<RowAction> PageActions(string plugin, uint pageNo) => CurrentCore is { } c ? c.PageActions(plugin, pageNo) : Detached.PageActions(plugin, pageNo);

    /// <inheritdoc />
    public FlashAction PageActivate(string plugin, uint pageNo, uint pick) => LiveCore.PageActivate(plugin, pageNo, pick);

    /// <inheritdoc />
    public uint PageClose(string plugin, uint pageNo) => CurrentCore is { } c ? c.PageClose(plugin, pageNo) : Detached.PageClose(plugin, pageNo);

    /// <inheritdoc />
    public IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => CurrentCore is { } c ? c.PageState(plugin, pageNo) : Detached.PageState(plugin, pageNo);

    /// <inheritdoc />
    public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values) =>
        LiveCore.FormSubmit(plugin, pageNo, values);

    /// <inheritdoc />
    public IReadOnlyList<DocRun> PluginHelp(string plugin) => CurrentCore is { } c ? c.PluginHelp(plugin) : Detached.PluginHelp(plugin);

    /// <inheritdoc />
    public IReadOnlyList<InstalledPlugin> Plugins() => CurrentCore is { } c ? c.Plugins() : Detached.Plugins();

    /// <inheritdoc />
    public void SetPluginEnabled(string id, bool enabled) => LiveCore.SetPluginEnabled(id, enabled);

    /// <inheritdoc />
    public void RemovePlugin(string id) => LiveCore.RemovePlugin(id);

    /// <inheritdoc />
    public IReadOnlyList<PluginReviewItem> ReviewPlugin(string folder) => LiveCore.ReviewPlugin(folder);

    /// <inheritdoc />
    public void ApprovePlugin(string folder, string hash) => LiveCore.ApprovePlugin(folder, hash);

    /// <inheritdoc />
    public IReadOnlyList<PluginSetting> PluginSettings(string id) => CurrentCore is { } c ? c.PluginSettings(id) : Detached.PluginSettings(id);

    /// <inheritdoc />
    public void SetPluginSetting(string id, string key, string value) => LiveCore.SetPluginSetting(id, key, value);

    /// <inheritdoc />
    public void ProvidePluginSecret(string id, string key, string value) => LiveCore.ProvidePluginSecret(id, key, value);

    /// <inheritdoc />
    public IReadOnlyList<StoreDetailLine> StoreDetail(string itemKey) => CurrentCore is { } c ? c.StoreDetail(itemKey) : Detached.StoreDetail(itemKey);

    /// <inheritdoc />
    public void StorePublishPrepare(string folder) => LiveCore.StorePublishPrepare(folder);

    /// <inheritdoc />
    public OAuthGrantRecord PluginOAuth(string plugin) => CurrentCore is { } c ? c.PluginOAuth(plugin) : Detached.PluginOAuth(plugin);

    /// <inheritdoc />
    public void SignInPlugin(string plugin) => LiveCore.SignInPlugin(plugin);

    /// <inheritdoc />
    public void SignOutPlugin(string plugin) => LiveCore.SignOutPlugin(plugin);

    /// <inheritdoc />
    public IReadOnlyList<PluginMenuItem> PluginMenu(string plugin) => CurrentCore is { } c ? c.PluginMenu(plugin) : Detached.PluginMenu(plugin);

    /// <inheritdoc />
    public FlashAction ActivatePluginMenuItem(string plugin, uint snapshot, uint index) =>
        LiveCore.ActivatePluginMenuItem(plugin, snapshot, index);

    /// <inheritdoc />
    public void PluginMenuOpened(string plugin) => CurrentCore?.PluginMenuOpened(plugin);

    /// <inheritdoc />
    public void SetPluginMenuEnabled(string plugin, bool enabled) => LiveCore.SetPluginMenuEnabled(plugin, enabled);

    /// <inheritdoc />
    public FlashAction CreatePlugin(string templateId, string name) => LiveCore.CreatePlugin(templateId, name);

    /// <inheritdoc />
    public IReadOnlyList<PluginEntry> PluginEntries(string id) => CurrentCore is { } c ? c.PluginEntries(id) : Detached.PluginEntries(id);

    /// <inheritdoc />
    public void AllowPluginInput(string plugin, bool allowed) => CurrentCore?.AllowPluginInput(plugin, allowed);

    /// <inheritdoc />
    public string GitFetchPlugin(string url) => CurrentCore is { } c ? c.GitFetchPlugin(url) : Detached.GitFetchPlugin(url);

    /// <inheritdoc />
    public void FormSuggest(string plugin, uint pageNo, uint fieldNo, string text) => CurrentCore?.FormSuggest(plugin, pageNo, fieldNo, text);

    /// <inheritdoc />
    public IReadOnlyList<CalendarAccountRecord> CalendarAccounts() => CurrentCore is { } c ? c.CalendarAccounts() : Detached.CalendarAccounts();

    /// <inheritdoc />
    public IReadOnlyList<CalendarRecord> CalendarList() => CurrentCore is { } c ? c.CalendarList() : Detached.CalendarList();

    /// <inheritdoc />
    public IReadOnlyList<CalendarEventRecord> CalendarEvents() => CurrentCore is { } c ? c.CalendarEvents() : Detached.CalendarEvents();

    /// <inheritdoc />
    public void CalendarRefresh() => CurrentCore?.CalendarRefresh();

    /// <inheritdoc />
    public void CalendarEventAction(string itemKey, string op) => CurrentCore?.CalendarEventAction(itemKey, op);

    /// <inheritdoc />
    public IReadOnlyList<FlashNoteItem> NotesList() => CurrentCore is { } c ? c.NotesList() : Detached.NotesList();

    /// <inheritdoc />
    public string NotesSave(string title, string body) => CurrentCore is { } c ? c.NotesSave(title, body) : Detached.NotesSave(title, body);

    /// <inheritdoc />
    public string FocusStateJson() => LiveCore.FocusStateJson();

    /// <inheritdoc />
    public string FocusCommandJson(string commandJson) => LiveCore.FocusCommandJson(commandJson);

    /// <inheritdoc />
    public string DictationCommandJson(string commandJson) => LiveCore.DictationCommandJson(commandJson);

    /// <inheritdoc />
    public string AiStateJson() => LiveCore.AiStateJson();

    /// <inheritdoc />
    public string AiCommandJson(string commandJson) => LiveCore.AiCommandJson(commandJson);
}

/// <summary>
/// The client when the core did not start: searches and the home return nothing, reads are empty and
/// every write is refused, so the field still takes text while the status line explains.
/// </summary>
public sealed partial class NoCoreClient : ICoreClient
{
    private static FlashException Missing() => new(FlashErrorKind.Internal, "the core is not running", "");

    /// <inheritdoc />
    public void AppsSync(IReadOnlyList<AppRecord> apps)
    {
    }

    /// <inheritdoc />
    public void AppsChanged(IReadOnlyList<AppRecord> added, IReadOnlyList<string> removed)
    {
    }

    /// <inheritdoc />
    public ulong Search(string text, SearchScope scope = SearchScope.Root) => 0;

    /// <inheritdoc />
    public FlashAction Activate(ulong queryNo, ulong blockNo, uint row, Pick pick = Pick.Primary) => new(FlashActionKind.None, "");

    /// <inheritdoc />
    public (IRowBlock Block, HomeSections Sections) Home(uint suggestionLimit, bool whatsNew) => throw Missing();

    /// <inheritdoc />
    public string RowItemKey(ulong queryNo, ulong blockNo, uint row) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<RowAction> RowActions(ulong queryNo, ulong blockNo, uint row) => [];

    /// <inheritdoc />
    public IReadOnlyList<CommandEntry> CommandList() => [];

    /// <inheritdoc />
    public void SetPin(string itemKey, uint position = uint.MaxValue) => throw Missing();

    /// <inheritdoc />
    public void RemovePin(string itemKey) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<string> Pins() => [];

    /// <inheritdoc />
    public void HideSuggestion(string itemKey) => throw Missing();

    /// <inheritdoc />
    public void UnhideAllSuggestions() => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<(string Combo, string ItemKey)> Hotkeys() => [];

    /// <inheritdoc />
    public void SetHotkey(string combo, string itemKey) => throw Missing();

    /// <inheritdoc />
    public void RemoveHotkey(string itemKey) => throw Missing();

    /// <inheritdoc />
    public FlashAction HotkeyFired(string combo) => new(FlashActionKind.None, "");

    /// <inheritdoc />
    public IReadOnlyList<(string Alias, string ItemKey)> Aliases() => [];

    /// <inheritdoc />
    public void AddAlias(string alias, string itemKey) => throw Missing();

    /// <inheritdoc />
    public void RemoveAlias(string alias) => throw Missing();

    /// <inheritdoc />
    public DanglingShortcuts GetDanglingShortcuts() => default;

    /// <inheritdoc />
    public IReadOnlyList<Quicklink> Quicklinks() => [];

    /// <inheritdoc />
    public long AddQuicklink(string name, string urlTemplate) => throw Missing();

    /// <inheritdoc />
    public void UpdateQuicklink(long id, string name, string urlTemplate) => throw Missing();

    /// <inheritdoc />
    public long PutQuicklink(QuicklinkInput input) => throw Missing();

    /// <inheritdoc />
    public void RemoveQuicklink(long id) => throw Missing();

    /// <inheritdoc />
    public string GetSetting(string key) => throw Missing();

    /// <inheritdoc />
    public void SetSetting(string key, string value) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<SettingDescriptor> SettingDescriptors() => [];

    /// <inheritdoc />
    public void ClearLearnedHistory() => throw Missing();

    /// <inheritdoc />
    public void ClipboardChanged(ClipContent content, string? sourceApp)
    {
    }

    /// <inheritdoc />
    public Clip Clip(string id) => throw Missing();

    /// <inheritdoc />
    public void DeleteClip(string id) => throw Missing();

    /// <inheritdoc />
    public ulong ClearClips(ClipClear mode) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<Snippet> GetSnippets() => [];

    /// <inheritdoc />
    public long AddSnippet(string name, string keyword, string text) => throw Missing();

    /// <inheritdoc />
    public void UpdateSnippet(long id, string name, string keyword, string text) => throw Missing();

    /// <inheritdoc />
    public void RemoveSnippet(long id) => throw Missing();

    /// <inheritdoc />
    public KeyDecision KeyTyped(KeyEvent key) => default;

    /// <inheritdoc />
    public void ScanFiles() => throw Missing();

    /// <inheritdoc />
    public int FilesChanged(IReadOnlyList<FileChange> changes, ulong cursor) => throw Missing();

    /// <inheritdoc />
    public IndexStatus GetIndexStatus() => throw Missing();

    /// <inheritdoc />
    public void DisableItem(string itemKey) => throw Missing();

    /// <inheritdoc />
    public void EnableItem(string itemKey) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<DisabledItem> DisabledItems() => throw Missing();

    /// <inheritdoc />
    public void ForgetRanking(string itemKey) => throw Missing();

    /// <inheritdoc />
    public void SetClipPinned(string id, bool pinned) => throw Missing();

    /// <inheritdoc />
    public void DeleteCalcHistoryEntry(string itemKey) => throw Missing();

    /// <inheritdoc />
    public ulong ClearCalcHistory() => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<FallbackEntry> FallbackList() => [];

    /// <inheritdoc />
    public void EditFallback(string itemKey, FallbackEdit edit, uint position = uint.MaxValue) => throw Missing();

    /// <inheritdoc />
    public string LinkFor(string itemKey) => throw Missing();

    /// <inheritdoc />
    public FlashLink ParseLink(string url) => throw Missing();

    /// <inheritdoc />
    public RenderedSnippet RenderSnippet(string text, SnippetRenderRequest request = default) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<ArgumentSpec> ItemArguments(string itemKey) => [];

    /// <inheritdoc />
    public RenderedQuicklink RenderQuicklink(long id, SnippetRenderRequest request = default) => throw Missing();

    /// <inheritdoc />
    public ulong SearchPlugin(string text, string plugin) => 0;

    /// <inheritdoc />
    public ulong SearchPlugin(string text, string plugin, string filter, string cursor) => 0;

    /// <inheritdoc />
    public ulong SearchPluginPage(string text, string plugin, string filter, string cursor) => 0;

    /// <inheritdoc />
    public IReadOnlyList<DocRun> PluginRowDetail(ulong queryNo, ulong blockNo, uint row) => [];

    /// <inheritdoc />
    public FlashAction ActivatePluginAction(ulong queryNo, ulong blockNo, uint row, uint actionIndex) => throw Missing();

    /// <inheritdoc />
    public (BlockLayoutInfo Info, IReadOnlyList<LayoutRecord> Records) BlockLayout(ulong queryNo, ulong blockNo) =>
        (new(BlockLayoutKind.List, 0, 0, 0, false), []);

    /// <inheritdoc />
    public PagePayload PageGet(string plugin, uint pageNo) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<RowAction> PageActions(string plugin, uint pageNo) => [];

    /// <inheritdoc />
    public FlashAction PageActivate(string plugin, uint pageNo, uint pick) => throw Missing();

    /// <inheritdoc />
    public uint PageClose(string plugin, uint pageNo) => 0;

    /// <inheritdoc />
    public IReadOnlyList<PageStateRecord> PageState(string plugin, uint pageNo) => [];

    /// <inheritdoc />
    public void FormSubmit(string plugin, uint pageNo, IReadOnlyDictionary<string, string> values) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<DocRun> PluginHelp(string plugin) => [];

    /// <inheritdoc />
    public IReadOnlyList<InstalledPlugin> Plugins() => [];

    /// <inheritdoc />
    public void SetPluginEnabled(string id, bool enabled) => throw Missing();

    /// <inheritdoc />
    public void RemovePlugin(string id) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<PluginReviewItem> ReviewPlugin(string folder) => throw Missing();

    /// <inheritdoc />
    public void ApprovePlugin(string folder, string hash) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<PluginSetting> PluginSettings(string id) => [];

    /// <inheritdoc />
    public void SetPluginSetting(string id, string key, string value) => throw Missing();

    /// <inheritdoc />
    public void ProvidePluginSecret(string id, string key, string value) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<StoreDetailLine> StoreDetail(string itemKey) => [];

    /// <inheritdoc />
    public void StorePublishPrepare(string folder) => throw Missing();

    /// <inheritdoc />
    public OAuthGrantRecord PluginOAuth(string plugin) => new();

    /// <inheritdoc />
    public void SignInPlugin(string plugin) => throw Missing();

    /// <inheritdoc />
    public void SignOutPlugin(string plugin) => throw Missing();

    /// <inheritdoc />
    public IReadOnlyList<PluginMenuItem> PluginMenu(string plugin) => [];

    /// <inheritdoc />
    public FlashAction ActivatePluginMenuItem(string plugin, uint snapshot, uint index) => throw Missing();

    /// <inheritdoc />
    public void PluginMenuOpened(string plugin)
    {
    }

    /// <inheritdoc />
    public void SetPluginMenuEnabled(string plugin, bool enabled) => throw Missing();

    /// <inheritdoc />
    public FlashAction CreatePlugin(string templateId, string name) => throw Missing();
}
