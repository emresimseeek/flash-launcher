using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;
using Flash.Kit.Support;

namespace Flash.Kit.Tests;

/// <summary>
/// The Plugin Store while its list loads: a loading state on entry, an unavailable state with Retry and the
/// installed plugins when no store rows arrive in time, and the list as soon as store rows arrive.
/// </summary>
public sealed class StoreLoadStateTests
{
    private readonly FakeCore _core = new();
    private readonly FakeTimers _timers = new();
    private readonly StoreMarketplaceModel _store;

    public StoreLoadStateTests() => _store = new StoreMarketplaceModel(_core, _timers);

    private static ResultRecord Row(string title, string icon, string accessory) => new(0, 0, 0, 1f, title, "", icon, accessory, []);

    private static IRowBlock Block(params ResultRecord[] rows) => new FakeBlockOf(rows);

    // Only what the core lists without a store index: built-ins, installed or not, and a notice.
    private static IRowBlock BuiltInOnly() => Block(
        Row("Editor Projects", "storeicon:native.projects", "Installed"),
        Row("Package Search", "storeicon:native.packages", ""),
        Row("Store notice", "storeicon:warning", ""));

    private static IRowBlock WithCatalog() => Block(
        Row("Editor Projects", "storeicon:native.projects", "Installed"),
        Row("GitHub", "storeicon:plugin", ""));

    private void Feed(IRowBlock block) => _store.UpdateFromBlock(block, "", i => $"store:{i}");

    [Fact]
    public void EnteringTheStoreLoadsAndTellsTheCore()
    {
        _store.Enter();

        Assert.Equal(StoreLoadState.Loading, _store.LoadState);
        Assert.Equal([SearchScope.Store], _core.ShownScopes);
        Assert.Equal(StoreMarketplaceModel.LoadLimit, Assert.Single(_timers.Live).Delay);
    }

    [Fact]
    public void StoreRowsEndTheLoading()
    {
        _store.Enter();

        Feed(WithCatalog());

        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
        Assert.Empty(_timers.Live);
    }

    [Fact]
    public void BuiltInRowsAloneKeepLoadingUntilTheLimitThenShowTheInstalledPlugins()
    {
        _core.Installed.Add(new InstalledPlugin(PluginState.Ready, false, "acme/notes", "Notes", "n", "Quick notes", "", "", ""));
        _store.Enter();
        Feed(BuiltInOnly());
        Assert.Equal(StoreLoadState.Loading, _store.LoadState);

        _timers.FireAll();

        Assert.Equal(StoreLoadState.Unavailable, _store.LoadState);
        Assert.Equal("acme/notes", Assert.Single(_store.InstalledFallback).Id);
    }

    [Fact]
    public void RetryLoadsAgainAndAskTheCoreOnceMore()
    {
        _store.Enter();
        _timers.FireAll();
        var changes = 0;
        _store.Changed += () => changes++;

        _store.Retry();

        Assert.Equal(StoreLoadState.Loading, _store.LoadState);
        Assert.Equal([SearchScope.Store, SearchScope.Store], _core.ShownScopes);
        Assert.Single(_timers.Live);
        Assert.Equal(1, changes);

        Feed(WithCatalog());
        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
        Assert.Empty(_store.InstalledFallback);
    }

    [Fact]
    public void StoreRowsAfterTheLimitStillShowTheList()
    {
        _store.Enter();
        _timers.FireAll();

        Feed(WithCatalog());

        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
    }

    [Fact]
    public void ASearchWithNoMatchesKeepsALoadedStoreLoaded()
    {
        _store.Enter();
        Feed(WithCatalog());

        _store.UpdateFromBlock(Block(), "zzz", i => $"store:{i}");

        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
    }

    [Fact]
    public void ATypedQueryWithNoMatchesIsNotCalledUnavailable()
    {
        _store.Enter();
        _store.UpdateFromBlock(BuiltInOnly(), "zzz", i => $"store:{i}");

        _timers.FireAll();

        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
    }

    [Fact]
    public void ClearingTheQueryAfterTheLimitWithOnlyBuiltInsShowsUnavailable()
    {
        _store.Enter();
        _store.UpdateFromBlock(BuiltInOnly(), "zzz", i => $"store:{i}");
        _timers.FireAll();

        Feed(BuiltInOnly());

        Assert.Equal(StoreLoadState.Unavailable, _store.LoadState);
    }

    [Fact]
    public void TheCoreFinishingItsCheckEndsTheWaitBeforeTheLimit()
    {
        _store.Enter();
        Feed(BuiltInOnly());

        // The core reports a change when its check starts and again when it ends; the list is asked for
        // again after each, and the list after the end decides.
        _store.OnStoreChanged();
        Feed(BuiltInOnly());
        Assert.Equal(StoreLoadState.Loading, _store.LoadState);
        _store.OnStoreChanged();
        Assert.Equal(StoreLoadState.Loading, _store.LoadState);
        Feed(BuiltInOnly());

        Assert.Equal(StoreLoadState.Unavailable, _store.LoadState);
        Assert.Empty(_timers.Live);
    }

    [Fact]
    public void ACheckThatBringsTheIndexNeverShowsUnavailable()
    {
        _store.Enter();
        Feed(BuiltInOnly());
        var states = new List<StoreLoadState>();
        _store.Changed += () => states.Add(_store.LoadState);

        _store.OnStoreChanged();
        _store.OnStoreChanged();
        Feed(WithCatalog());

        Assert.DoesNotContain(StoreLoadState.Unavailable, states);
        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
        Assert.Empty(_timers.Live);
    }

    [Fact]
    public void AStoreChangeOutsideTheStoreChangesNothing()
    {
        _store.OnStoreChanged();
        _store.OnStoreChanged();

        Assert.Equal(StoreLoadState.Loaded, _store.LoadState);
        Assert.Empty(_core.ShownScopes);
    }

    [Fact]
    public void ACoreThatCannotBeReachedForInstalledPluginsGivesAnEmptyFallback()
    {
        var store = new StoreMarketplaceModel(new NoCoreClient(), _timers);
        store.Enter();

        _timers.FireAll();

        Assert.Equal(StoreLoadState.Unavailable, store.LoadState);
        Assert.Empty(store.InstalledFallback);
    }

    private sealed class FakeBlockOf(IReadOnlyList<ResultRecord> rows) : IRowBlock
    {
        public ulong QueryNo => 1;

        public ulong BlockNo => 1;

        public int Count => rows.Count;

        public ResultRecord Record(int index) => rows[index];

        public void Dispose()
        {
        }
    }
}
