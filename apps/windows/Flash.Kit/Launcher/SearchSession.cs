using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Apps;
using Flash.Kit.Plugins;
using Flash.Kit.Support;

namespace Flash.Kit.Launcher;

/// <summary>A delivered block of rows; the session holds at most one and disposes it when replaced.</summary>
public interface IRowBlock : IDisposable
{
    /// <summary>The query this block answers.</summary>
    ulong QueryNo { get; }

    /// <summary>This block's number, passed back on activation.</summary>
    ulong BlockNo { get; }

    /// <summary>Rows in the block.</summary>
    int Count { get; }

    /// <summary>Copies row <paramref name="index"/> out of the block.</summary>
    ResultRecord Record(int index);
}

/// <summary>The core's own block behind <see cref="IRowBlock"/>.</summary>
public sealed class CoreRowBlock(ResultBlock block) : IRowBlock
{
    /// <inheritdoc />
    public ulong QueryNo => block.QueryNo;

    /// <inheritdoc />
    public ulong BlockNo => block.BlockNo;

    /// <inheritdoc />
    public int Count => block.Count;

    /// <inheritdoc />
    public ResultRecord Record(int index) => block.Record(index);

    /// <inheritdoc />
    public void Dispose() => block.Dispose();
}

/// <summary>What the panel shows below the search row.</summary>
public enum SessionView
{
    /// <summary>The search row alone (empty query, or no block for the query yet).</summary>
    SearchOnly,
    /// <summary>A list of rows.</summary>
    Rows,
    /// <summary>The "No results" line.</summary>
    NoResults,
    /// <summary>The empty query's home sections.</summary>
    Home,
    /// <summary>The clipboard scope with no rows: its empty line or the watcher's off line.</summary>
    ScopeEmpty,
}

/// <summary>An action the core gave for a picked row, with the pick asked, the row's record kind and its title.</summary>
public readonly record struct PickedAction(FlashAction Action, Pick Pick, ushort RecordKind, string Title = "");

/// <summary>
/// The search flow (UI thread): every text change outside an input-method composition is one search,
/// only the latest query's block is shown, Enter before that block arrives waits for it, and every hide
/// clears everything. The core drops stale queries itself, so there is no debounce. An empty query in
/// expanded mode holds the home block instead, built synchronously; it is then the only block held.
/// </summary>
public sealed partial class SearchSession(ICoreClient core, IUiTimers timers, Action<PickedAction> perform)
{
    /// <summary>How long an Enter waits for the latest query's block.</summary>
    public static readonly TimeSpan PendingEnterLimit = TimeSpan.FromMilliseconds(500);

    /// <summary>The app record kind.</summary>
    public const ushort AppKind = RecordKinds.App;

    private ulong _latestQueryNo;
    private bool _staleRerun;
    private bool _composing;
    private IDisposable? _pendingTimer;
    private Pick _pendingPick;

    /// <summary>The field's text.</summary>
    public string Text { get; private set; } = "";

    /// <summary>The block shown now, or null.</summary>
    public IRowBlock? Block
    {
        get;
        private set
        {
            field = value;
            // Any block but the one a link hands over answers a search or builds the home.
            IsLinkBlock = false;
        }
    }

    /// <summary>The selected row (meaningful only with rows).</summary>
    public int Selection { get; private set; }

    /// <summary>
    /// True while the rows were opened by a search link and none is armed yet: a web page may craft the text, so
    /// Enter must not run a command or script row until the user moves, clicks or types. Held across later blocks.
    /// </summary>
    public bool IsUnselected { get; private set; }

    /// <summary>Whether an Enter waits for the latest block.</summary>
    public bool PendingEnter { get; private set; }

    /// <summary>The home's sections while the block held is the home, else null.</summary>
    public HomeSections? Sections { get; private set; }

    /// <summary>The home's display lines while the block held is the home, else empty.</summary>
    public IReadOnlyList<HomeItem> HomeItems { get; private set; } = [];

    /// <summary>Expanded shows the home on an empty query; compact the search row only.</summary>
    public WindowMode Mode { get; set; } = WindowMode.Expanded;

    /// <summary>Whether the home asks for the What's-new row.</summary>
    public bool WhatsNew { get; set; }

    /// <summary>When false the show builds the home itself instead of a prefetch after the hide.</summary>
    public bool PrefetchHome { get; set; } = HomePrefetch.Enabled;

    /// <summary>How many times the home was built.</summary>
    public int HomeCalls { get; private set; }

    /// <summary>Raised after a home block was built, with its sections.</summary>
    public event Action<HomeSections>? HomeBuilt;

    /// <summary>Whether the block held is the home.</summary>
    public bool IsHome => Sections is not null && Block is not null;

    /// <summary>The scope the field searches: the root, or a non-root scope.</summary>
    public SearchScope Scope { get; private set; } = SearchScope.Root;

    /// <summary>The active plugin id while <see cref="Scope"/> is <see cref="SearchScope.Plugin"/> or
    /// <see cref="SearchScope.PluginPage"/>; empty otherwise.</summary>
    public string PluginId { get; private set; } = "";

    /// <summary>Strips any <c>#&lt;commandId&gt;</c> suffix from a multi-command plugin scope identifier.</summary>
    public static string BasePluginId(string pluginId)
    {
        var hash = pluginId.IndexOf('#', StringComparison.Ordinal);
        return hash >= 0 ? pluginId[..hash] : pluginId;
    }

    /// <summary>The base plugin id without any <c>#&lt;commandId&gt;</c> suffix.</summary>
    public string BasePluginIdValue => BasePluginId(PluginId);

    /// <summary>Whether the panel is currently searching an installed plugin's scope.</summary>
    public bool InPluginScope => Scope is SearchScope.Plugin or SearchScope.PluginPage && PluginId.Length > 0;

    /// <summary>
    /// Counts scope entries (a pushed page after its plugin's rows included), so the field can take the text a
    /// new scope starts with even when the panel stays in a scope.
    /// </summary>
    public int ScopeEntries { get; private set; }

    /// <summary>Whether the panel lists a plugin's pushed list page rather than its root rows.</summary>
    public bool InPluginPageScope => Scope == SearchScope.PluginPage && PluginId.Length > 0;

    /// <summary>
    /// Closes the pushed list page on top when Esc or Backspace leaves an empty page field; false when there
    /// was no page to close. The page model owns the stack, so the session only asks.
    /// </summary>
    public Func<bool>? ClosePluginPage { get; set; }

    /// <summary>Layout metadata for the current plugin result block (defaults to List).</summary>
    public BlockLayoutInfo LayoutInfo { get; private set; } = new(BlockLayoutKind.List, 0, 0, 0, false);

    /// <summary>Layout section/item records for a Grid or Agenda plugin block; empty for List.</summary>
    public IReadOnlyList<LayoutRecord> LayoutRecords { get; private set; } = [];

    // The shown order of a grid or dashboard, or of a list or agenda with a hero; null for a plain list.
    private GridGeometry? _grid;

    /// <summary>The lines of the current plugin block when its layout is a grid or a dashboard, else null.</summary>
    public GridGeometry? Grid => InPluginScope && LayoutInfo.Kind is BlockLayoutKind.Grid or BlockLayoutKind.Dashboard ? _grid : null;

    /// <summary>The block row the current plugin block features as its hero, or -1.</summary>
    public int PluginHeroRow { get; private set; } = -1;

    /// <summary>
    /// Whether the block shown refreshes the one before it with the selection kept (a plugin's live update
    /// arrives as a stale rerun), rather than answering a new query.
    /// </summary>
    public bool LiveRefresh { get; private set; }

    /// <summary>Parsed M6 rich-UI metadata for the current plugin block.</summary>
    public PluginRichUiState RichUi { get; private set; } = PluginRichUiState.Empty;

    /// <summary>Sectioned display lines for a plugin list block; empty when no sections are declared.</summary>
    public IReadOnlyList<PluginListItem> PluginItems { get; private set; } = [];

    /// <summary>Split-view detail runs for the selected row when <see cref="BlockLayoutInfo.SplitView"/> is true.</summary>
    public IReadOnlyList<DocRun> SplitDetailRuns { get; private set; } = [];

    /// <summary>Active header filter dropdown value in plugin scope.</summary>
    public string PluginFilter { get; private set; } = "";

    /// <summary>
    /// The filter value just chosen whose answer has not arrived yet, or null. The block shown still marks the
    /// option it was answered with, so a dropdown shows this one meanwhile.
    /// </summary>
    public string? PendingPluginFilter { get; private set; }

    // The text the latest query was sent with, which the block it answers carries on to AnsweredText.
    private string _queryText = "";

    /// <summary>
    /// The text the block shown answered, which may be behind <see cref="Text"/> while the next answer is on its
    /// way; empty without a block.
    /// </summary>
    public string AnsweredText { get; private set; } = "";

    // A list page pushed from a plugin's root rows keeps what was typed there, for the way back.
    private (string PluginId, string Text)? _pageReturn;

    /// <summary>Active pagination cursor in plugin scope.</summary>
    public string PluginCursor { get; private set; } = "";

    /// <summary>Whether the panel shows the clipboard history.</summary>
    public bool InClipboardScope => Scope == SearchScope.Clipboard;

    /// <summary>Whether the panel is in any non-root scope (clipboard, files, calculator).</summary>
    public bool InScope => Scope != SearchScope.Root;

    /// <summary>Runs a capture still waiting for its quiet window, so a copy just made is listed.</summary>
    public Action CheckNow { get; set; } = () => { };

    /// <summary>The view below the search row.</summary>
    public SessionView View => InScope ? (Block is null ? SessionView.SearchOnly : Block.Count == 0 ? SessionView.ScopeEmpty : SessionView.Rows)
        : Block is null ? SessionView.SearchOnly
        : IsHome ? (Block.Count == 0 ? SessionView.SearchOnly : SessionView.Home)
        : Block.Count == 0 ? SessionView.NoResults : SessionView.Rows;

    /// <summary>Raised whenever the rows, the view or the selection changed.</summary>
    public event Action? Changed;

    /// <summary>The kind label at a row's right edge.</summary>
    public static string KindLabel(ushort kind) => KindLabels.For(kind);

    /// <summary>Ctrl+Enter on an app row: the app shows it in File Explorer itself, so the core is not asked
    /// and no use is recorded.</summary>
    public Action<ResultRecord>? RevealApp { get; set; }

    /// <summary>The selected row of the block shown now, as the core resolves it, or null without one.</summary>
    public (ulong QueryNo, ulong BlockNo, uint Row)? SelectedRef =>
        !IsUnselected && Block is { Count: > 0 } block && Selection < block.Count && (IsHome || block.QueryNo == _latestQueryNo)
            ? (block.QueryNo, block.BlockNo, (uint)Selection)
            : null;

    /// <summary>How many times the core was asked for a row's action list.</summary>
    public int RowActionCalls { get; private set; }

    private (ulong QueryNo, ulong BlockNo, uint Row)? _actionsOf;
    private IReadOnlyList<RowAction> _actions = [];

    /// <summary>
    /// The selected row's action list; empty without a row or when the core no longer resolves it (a newer
    /// block is on its way). The footer reads it on every redraw, so it is read once per row of a block;
    /// <paramref name="fresh"/> reads it again, for the panel and the shortcuts, whose Pin is Unpin once
    /// the row was pinned.
    /// </summary>
    public IReadOnlyList<RowAction> SelectedActions(bool fresh = false)
    {
        if (SelectedRef is not { } at)
        {
            return [];
        }
        if (!fresh && _actionsOf == at)
        {
            return _actions;
        }
        RowActionCalls++;
        try
        {
            _actions = core.RowActions(at.QueryNo, at.BlockNo, at.Row);
        }
        catch (FlashException e)
        {
            AppLog.Info($"row actions not read kind={e.Kind}");
            _actions = [];
        }
        _actionsOf = at;
        return _actions;
    }

    /// <summary>Active responsive window preset driven by the current plugin manifest or reply layout.</summary>
    public WindowPreset ActiveWindowPreset { get; private set; } = WindowPreset.Default;

    private string _pluginTitleOf = "";
    private string _pluginTitle = "";

    /// <summary>
    /// The scoped plugin's name, or its id when it has none; empty outside a plugin scope. Looked up once per
    /// scope entry, since the plugin list is read across the core boundary and renders ask on every change; a
    /// plugin renamed by a reload shows its new name the next time its scope is entered.
    /// </summary>
    public string PluginTitle
    {
        get
        {
            if (!InPluginScope)
            {
                return "";
            }
            var baseId = BasePluginIdValue;
            if (baseId != _pluginTitleOf)
            {
                _pluginTitleOf = baseId;
                _pluginTitle = core.Plugins().FirstOrDefault(p => p.Id == baseId) is { Name.Length: > 0 } plugin
                    ? plugin.Name
                    : baseId;
            }
            return _pluginTitle;
        }
    }

    private string? _instantKeyword;

    /// <summary>Matches <c>&lt;keyword&gt; &lt;remainder&gt;</c> for a ready instant plugin.</summary>
    public static (InstalledPlugin Plugin, string Keyword, string Remainder)? MatchInstantPlugin(
        string text, IReadOnlyList<InstalledPlugin> plugins)
    {
        var space = text.IndexOf(' ');
        if (space <= 0)
        {
            return null;
        }
        var prefix = text[..space];
        var remainder = text[(space + 1)..];
        foreach (var plugin in plugins)
        {
            if (plugin.State == PluginState.Ready
                && plugin.IsInstant
                && !string.IsNullOrEmpty(plugin.Keyword)
                && string.Equals(plugin.Keyword, prefix, StringComparison.OrdinalIgnoreCase))
            {
                return (plugin, prefix, remainder);
            }
        }
        return null;
    }

    /// <summary>The field's text changed.</summary>
    public void TextChanged(string text)
    {
        IsLinkBlock = false;
        IsUnselected = false;
        Text = text;
        if (_composing)
        {
            return;
        }
        if (!InScope && MatchInstantPlugin(text, core.Plugins()) is { } instant)
        {
            EnterPluginScope(instant.Plugin.Id, instant.Remainder);
            _instantKeyword = instant.Keyword;
            return;
        }
        ClearPending();
        Run(stale: false);
    }

    /// <summary>Whether an input-method composition is open; the panel's keys then belong to the input method.</summary>
    public bool Composing => _composing;

    /// <summary>An input-method composition started: nothing is searched until it ends.</summary>
    public void CompositionStarted() => _composing = true;

    /// <summary>The composition ended; the text it left is searched once.</summary>
    public void CompositionEnded(string text)
    {
        _composing = false;
        TextChanged(text);
    }

    /// <summary>The core says results may be stale: the visible query runs again, the selection kept.</summary>
    public void ResultsStale(bool visible)
    {
        if (visible && (InScope || Text.Trim().Length > 0))
        {
            Run(stale: true);
        }
    }

    /// <summary>A block arrived; anything but the latest query's is disposed at once.</summary>
    public void OnResults(IRowBlock block)
    {
        if (block.QueryNo != _latestQueryNo || _latestQueryNo == 0 || IsHome)
        {
            block.Dispose();
            return;
        }
        var keep = _staleRerun || Block?.QueryNo == block.QueryNo;
        var speedBefore = InPluginScope ? _grid?.SpeedTest : null;
        var selection = keep ? Math.Clamp(Selection, 0, Math.Max(block.Count - 1, 0)) : -1;
        LiveRefresh = keep && Block is not null;
        Block?.Dispose();
        Block = block;
        AnsweredText = _queryText;
        PendingPluginFilter = null;
        Sections = null;
        HomeItems = [];
        if (InPluginScope)
        {
            try
            {
                (LayoutInfo, LayoutRecords) = core.BlockLayout(block.QueryNo, block.BlockNo);
            }
            catch (FlashException e)
            {
                AppLog.Info($"block layout not read kind={e.Kind}");
                LayoutInfo = new(BlockLayoutKind.List, 0, 0, 0, false);
                LayoutRecords = [];
            }
            RichUi = PluginRichUiState.From(LayoutInfo, LayoutRecords);
            if (LayoutInfo.WindowPreset != WindowPreset.Default)
            {
                ActiveWindowPreset = LayoutInfo.WindowPreset;
            }
            PluginHeroRow = LayoutInfo.Kind == BlockLayoutKind.Grid ? -1 : PluginHero.RowOf(LayoutRecords, block.Count);
            PluginItems = LayoutInfo.Kind == BlockLayoutKind.List ? ListItems(block.Count) : [];
            _grid = LayoutInfo.Kind is BlockLayoutKind.Grid or BlockLayoutKind.Dashboard
                ? GridGeometry.ForLayout(block.Count, LayoutInfo, LayoutRecords, i => block.Record(i).Title)
                // One column: a hero on top of a list or agenda, then its rows in the core's order.
                : PluginHeroRow >= 0 ? GridGeometry.Build(block.Count, 1, LayoutRecords) : null;
        }
        else
        {
            LayoutInfo = new(BlockLayoutKind.List, 0, 0, 0, false);
            LayoutRecords = [];
            RichUi = PluginRichUiState.Empty;
            PluginItems = [];
            PluginHeroRow = -1;
            _grid = null;
        }
        // A refreshed speed test keeps the part the user was on, whichever row now carries it.
        if (selection >= 0 && speedBefore is not null && InPluginScope && _grid?.SpeedTest is { } speedNow)
        {
            selection = SpeedTestRows.CarrySelection(speedBefore, Selection, speedNow);
        }
        // A new block starts on its hero, which is drawn first; a visual dashboard on its first gauge.
        Selection = selection >= 0 ? selection
            : InPluginScope && _grid is { StartRow: >= 0 } visual ? visual.StartRow
            : Math.Max(PluginHeroRow, 0);
        RefreshSplitDetail();
        Changed?.Invoke();
        if (PendingEnter)
        {
            var pick = _pendingPick;
            ClearPending();
            Activate(pick);
        }
    }

    /// <summary>Down: the next row, never past the last; in a grid or under a hero, one visual line down.</summary>
    public void MoveDown()
    {
        if (ArmHeldRow())
        {
            return;
        }
        Select(InEmojiScope ? EmojiMove(GridMove.Down)
        : InPluginScope && _grid is { } lines ? lines.Move(Selection, GridMove.Down) : Selection + 1);
    }

    /// <summary>Up: the previous row, never above the first; in a grid or under a hero, one visual line up.</summary>
    public void MoveUp()
    {
        if (ArmHeldRow())
        {
            return;
        }
        Select(InEmojiScope ? EmojiMove(GridMove.Up)
        : InPluginScope && _grid is { } lines ? lines.Move(Selection, GridMove.Up) : Selection - 1);
    }

    // The first move after a search link arms the row the block starts on instead of stepping past it.
    private bool ArmHeldRow()
    {
        if (!IsUnselected || Block is not { Count: > 0 })
        {
            return false;
        }
        IsUnselected = false;
        RefreshSplitDetail();
        Changed?.Invoke();
        return true;
    }

    /// <summary>Left in a grid: the previous cell. False outside a grid, where the key stays the field's.</summary>
    public bool MoveLeft() => MoveInGrid(GridMove.Left);

    /// <summary>Right in a grid: the next cell. False outside a grid, where the key stays the field's.</summary>
    public bool MoveRight() => MoveInGrid(GridMove.Right);

    private bool MoveInGrid(GridMove move)
    {
        if ((InEmojiScope || Grid is not null) && ArmHeldRow())
        {
            return true;
        }
        if (InEmojiScope)
        {
            Select(EmojiMove(move));
            return true;
        }
        if (Grid is not { } grid)
        {
            return false;
        }
        Select(grid.Move(Selection, move));
        return true;
    }

    /// <summary>Selects a row (a click); out-of-range is clamped.</summary>
    public void Select(int row)
    {
        if (Block is not { Count: > 0 } block)
        {
            return;
        }
        var next = Math.Clamp(row, 0, block.Count - 1);
        if (next != Selection || IsUnselected)
        {
            IsUnselected = false;
            Selection = next;
            RefreshSplitDetail();
            Changed?.Invoke();
        }
    }

    /// <summary>Selects and activates a row (a double click).</summary>
    public void ActivateRow(int row)
    {
        Select(row);
        Activate();
    }

    /// <summary>Enter (the primary pick), Ctrl+Enter (the alternate), or the footer's primary action.</summary>
    public void Activate(Pick pick = Pick.Primary)
    {
        if (IsUnselected)
        {
            return;
        }
        // An item link's row sits at the empty root but is not the home: it activates like any block.
        if (Text.Trim().Length == 0 && !InScope && !IsLinkBlock)
        {
            ActivateHome(pick);
            return;
        }
        if (Block is not { } block || block.QueryNo != _latestQueryNo || IsHome)
        {
            WaitForBlock(pick);
            return;
        }
        if (block.Count == 0)
        {
            return;
        }
        var record = block.Record(Selection);
        var kind = record.Kind;
        FlashAction action;
        try
        {
            action = core.Activate(block.QueryNo, block.BlockNo, (uint)Selection, pick);
        }
        catch (FlashException e) when (e.Kind == FlashErrorKind.NotFound)
        {
            // The core moved on to a newer block of this query that has not reached the panel yet:
            // ask again and activate when it arrives with the same pick, so the key is never lost.
            WaitForBlock(pick);
            Run(stale: true);
            return;
        }
        catch (FlashException e)
        {
            AppLog.Warn($"activate failed kind={e.Kind}");
            return;
        }
        perform(new PickedAction(action, pick, kind, record.Title));
    }

    private void ActivateHome(Pick pick)
    {
        if (!IsHome || Block is not { Count: > 0 } block)
        {
            return;
        }
        var record = block.Record(Selection);
        var kind = record.Kind;
        FlashAction action;
        try
        {
            action = core.Activate(block.QueryNo, block.BlockNo, (uint)Selection, pick);
        }
        catch (FlashException e) when (e.Kind == FlashErrorKind.NotFound)
        {
            // The core moved past this home (a newer home or search): build it again and try the same
            // place once.
            var row = Selection;
            LoadHome(keepSelection: false);
            if (!IsHome || Block is not { Count: > 0 } fresh)
            {
                return;
            }
            Selection = Math.Clamp(row, 0, fresh.Count - 1);
            Changed?.Invoke();
            try
            {
                record = fresh.Record(Selection);
                kind = record.Kind;
                action = core.Activate(fresh.QueryNo, fresh.BlockNo, (uint)Selection, pick);
            }
            catch (FlashException again)
            {
                AppLog.Warn($"home activate failed kind={again.Kind}");
                return;
            }
        }
        catch (FlashException e)
        {
            AppLog.Warn($"activate failed kind={e.Kind}");
            return;
        }
        perform(new PickedAction(action, pick, kind, record.Title));
    }

    /// <summary>The record kind of the selected row, or null without rows.</summary>
    public ushort? SelectedKind => Block is { Count: > 0 } block && Selection < block.Count ? block.Record(Selection).Kind : null;

    /// <summary>Whether Enter on the selected row opens an app.</summary>
    public bool SelectedIsApp => SelectedKind == AppKind;

    /// <summary>
    /// Builds the home now (expanded mode, empty query): the previous block is disposed and the new one
    /// is the only one held. With <paramref name="keepSelection"/> the selection is kept and clamped (a
    /// refresh while shown); otherwise it starts at the first row.
    /// </summary>
    public void LoadHome(bool keepSelection)
    {
        // A refresh never replaces an item link's row; typing or a hide ends it first.
        if (Mode != WindowMode.Expanded || Text.Trim().Length > 0 || InScope || IsLinkBlock)
        {
            return;
        }
        ClearPending();
        IRowBlock home;
        HomeSections sections;
        try
        {
            (home, sections) = core.Home(0, WhatsNew);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"home failed kind={e.Kind}");
            DropBlock();
            Changed?.Invoke();
            return;
        }
        HomeCalls++;
        var selection = keepSelection && IsHome ? Math.Clamp(Selection, 0, Math.Max(home.Count - 1, 0)) : 0;
        Block?.Dispose();
        Block = home;
        Sections = sections;
        HomeItems = HomeLayout.Items(sections, home.Count);
        _latestQueryNo = home.QueryNo;
        _staleRerun = false;
        Selection = selection;
        // The footer's words are read with the home, so a show of a prefetched home asks the core nothing.
        _ = SelectedActions();
        HomeBuilt?.Invoke(sections);
        Changed?.Invoke();
    }

    /// <summary>The panel is about to show: without a prefetch, the show builds the home itself.</summary>
    public void BeforeShow()
    {
        if (!PrefetchHome && Block is null)
        {
            LoadHome(keepSelection: false);
        }
    }

    /// <summary>A compact panel drops the home it held; an expanded hidden one builds it at once.</summary>
    public void ModeChanged(WindowMode mode, bool visible)
    {
        Mode = mode;
        if (visible)
        {
            return;
        }
        if (mode == WindowMode.Compact)
        {
            DropBlock();
            Changed?.Invoke();
        }
    }

    /// <summary>
    /// Opens the clipboard history: a copy still in its quiet window is captured first, then the scope's
    /// empty query runs. The home block is dropped, so the scope's block is the only one held.
    /// </summary>
    public void EnterClipboardScope() => EnterScope(SearchScope.Clipboard);

    /// <summary>
    /// Enters a non-root scope (clipboard, files, calculator, snippets, quicklinks) and runs its initial query.
    /// </summary>
    public void EnterScope(SearchScope scope, string initialText = "") => EnterScope(scope, initialText, unselected: false);

    private void EnterScope(SearchScope scope, string initialText, bool unselected)
    {
        IsUnselected = unselected;
        if (scope == SearchScope.Root)
        {
            LeaveScope();
            return;
        }
        if (scope == SearchScope.Clipboard)
        {
            CheckNow();
        }
        ClearPending();
        _composing = false;
        _pageReturn = null;
        ScopeEntries++;
        Scope = scope;
        PluginId = "";
        Text = initialText;
        Selection = 0;
        DropBlock();
        _staleRerun = false;
        _queryText = initialText;
        ResetFilters();
        ActiveWindowPreset = PresetFor(scope);
        _latestQueryNo = ScopeSearch(initialText);
        Changed?.Invoke();
    }

    /// <summary>Replaces the search field text in the current scope and runs a search.</summary>
    public void SetQuery(string query) => TextChanged(query);

    /// <summary>Back to the root's empty query (and its home).</summary>
    public void LeaveScope()
    {
        if (!InScope)
        {
            return;
        }
        ClearPending();
        IsUnselected = false;
        _instantKeyword = null;
        _pageReturn = null;
        ScopeEntries++;
        Scope = SearchScope.Root;
        PluginId = "";
        ActiveWindowPreset = WindowPreset.Default;
        ResetFilters();
        PluginFilter = "";
        PluginCursor = "";
        Text = "";
        Selection = 0;
        DropBlock();
        _latestQueryNo = 0;
        Run(stale: false);
    }

    /// <summary>Esc: in the scope it clears the text, then leaves the scope; false when the panel should hide.</summary>
    public bool Escape()
    {
        if (!InScope)
        {
            return false;
        }
        if (Text.Length > 0)
        {
            TextChanged("");
            return true;
        }
        if (LeavePluginPage())
        {
            return true;
        }
        LeaveScope();
        return true;
    }

    // A pushed list page goes back one page, to the page below it or to the plugin's root rows.
    /// <summary>Closes the pushed list page whatever is typed, as the header's Back does; true when it did.</summary>
    public bool LeavePluginPage()
    {
        if (!InPluginPageScope)
        {
            return false;
        }
        if (ClosePluginPage?.Invoke() != true)
        {
            ReturnToPluginScope(PluginId);
        }
        return true;
    }

    /// <summary>Backspace on an empty field leaves the scope; true when it did.</summary>
    public bool BackspaceOnEmpty()
    {
        if (!InScope || Text.Length > 0)
        {
            return false;
        }
        if (LeavePluginPage())
        {
            return true;
        }
        var restoredKeyword = _instantKeyword;
        LeaveScope();
        if (!string.IsNullOrEmpty(restoredKeyword))
        {
            TextChanged(restoredKeyword);
        }
        return true;
    }

    /// <summary>Tab: the root query opens the clipboard history, which searches what was typed; true when it did.</summary>
    public bool Tab()
    {
        if (InScope)
        {
            return false;
        }
        EnterScope(SearchScope.Clipboard, Text);
        return true;
    }

    /// <summary>Every hide: the query, the block and the selection go, and nothing is searched.</summary>
    public void Clear()
    {
        ClearPending();
        _pageReturn = null;
        Scope = SearchScope.Root;
        PluginId = "";
        PluginFilter = "";
        PluginCursor = "";
        // The scope goes back to the root, so its window size and filters go with it: the next show opens at the
        // root's size, not the studio's.
        ActiveWindowPreset = WindowPreset.Default;
        ResetFilters();
        _composing = false;
        _latestQueryNo = 0;
        _staleRerun = false;
        Text = "";
        Selection = 0;
        IsUnselected = false;
        DropBlock();
        Changed?.Invoke();
    }

    private void DropBlock()
    {
        Block?.Dispose();
        Block = null;
        AnsweredText = "";
        PendingPluginFilter = null;
        Sections = null;
        HomeItems = [];
        LayoutInfo = new(BlockLayoutKind.List, 0, 0, 0, false);
        LayoutRecords = [];
        RichUi = PluginRichUiState.Empty;
        PluginItems = [];
        PluginHeroRow = -1;
        LiveRefresh = false;
        SplitDetailRuns = [];
        _grid = null;
    }

    // A list's lines: its sections as before, and with a hero every row but the hero's, which the banner shows.
    private IReadOnlyList<PluginListItem> ListItems(int rowCount)
    {
        var items = RichUi.BuildSectionItems(rowCount);
        if (PluginHeroRow < 0)
        {
            return items;
        }
        var all = items.Count > 0 ? items : [.. Enumerable.Range(0, rowCount).Select(r => new PluginListItem(false, r, -1, ""))];
        return PluginHero.ListItemsWithout(all, PluginHeroRow);
    }

    private void RefreshSplitDetail()
    {
        if (!InPluginScope || !RichUi.Info.SplitView || Block is not { Count: > 0 } block
            || Selection < 0 || Selection >= block.Count)
        {
            SplitDetailRuns = [];
            return;
        }
        try
        {
            SplitDetailRuns = core.PluginRowDetail(block.QueryNo, block.BlockNo, (uint)Selection);
        }
        catch (FlashException e)
        {
            AppLog.Info($"plugin row detail not read kind={e.Kind}");
            SplitDetailRuns = [];
        }
    }

    private void Run(bool stale)
    {
        if (InScope)
        {
            _staleRerun = stale;
            _queryText = Text;
            // A pushed list page searches its own rows; the plugin scope's search would answer with its root rows.
            _latestQueryNo = InPluginPageScope
                ? core.SearchPluginPage(Text, PluginId, PluginFilter, PluginCursor)
                : InPluginScope
                    ? core.SearchPlugin(Text, PluginId, PluginFilter, PluginCursor)
                    : ScopeSearch(Text);
            return;
        }
        if (Text.Trim().Length == 0)
        {
            _latestQueryNo = 0;
            _staleRerun = false;
            Selection = 0;
            if (Mode == WindowMode.Expanded)
            {
                LoadHome(keepSelection: false);
                return;
            }
            DropBlock();
            Changed?.Invoke();
            return;
        }
        if (IsHome)
        {
            // A typed query leaves the home: its block is not kept beside the search.
            DropBlock();
        }
        _staleRerun = stale;
        _queryText = Text;
        _latestQueryNo = core.Search(Text);
    }

    private void WaitForBlock(Pick pick)
    {
        PendingEnter = true;
        _pendingPick = pick;
        _pendingTimer?.Dispose();
        _pendingTimer = timers.Once(PendingEnterLimit, () =>
        {
            _pendingTimer = null;
            if (PendingEnter)
            {
                PendingEnter = false;
                AppLog.Info("enter dropped: no block within 500 ms");
            }
        });
    }

    private void ClearPending()
    {
        PendingEnter = false;
        _pendingTimer?.Dispose();
        _pendingTimer = null;
    }
}
