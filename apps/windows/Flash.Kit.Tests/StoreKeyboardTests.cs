using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// The Plugin Store from the keyboard: arrows and pages move one selection over the entries in the order they
/// are drawn, the open detail follows it, Enter opens the detail and then installs, and the filter or a
/// refreshed block keeps the same plugin selected.
/// </summary>
public sealed class StoreKeyboardTests
{
    private readonly StoreMarketplaceModel _store = new(new FakeCore(), new FakeTimers());

    private static ResultRecord Row(string title, string icon, string accessory = "") => new(0, 0, 0, 1f, title, "", icon, accessory, []);

    private void Feed(params ResultRecord[] rows) => _store.UpdateFromBlock(new FakeBlockOf(rows), "", i => $"store:{rows[i].Title}");

    private void FeedTwelve() => Feed([.. Enumerable.Range(0, 12).Select(i => Row($"Plugin {i:D2}", "storeicon:plugin"))]);

    [Fact]
    public void TheFirstEntryIsSelectedAndArrowsStepAndStopAtTheEnds()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin"), Row("Gamma", "storeicon:plugin"));
        Assert.Equal("Alpha", _store.SelectedItem?.Title);

        Assert.True(_store.Key(StoreKey.Up, control: false).Handled);
        Assert.Equal("Alpha", _store.SelectedItem?.Title);

        _ = _store.Key(StoreKey.Down, control: false);
        _ = _store.Key(StoreKey.Down, control: false);
        _ = _store.Key(StoreKey.Down, control: false);
        Assert.Equal("Gamma", _store.SelectedItem?.Title);
        Assert.Equal(2, _store.SelectedItem?.RowIndex);
    }

    [Fact]
    public void PagesMoveByAPageAndClamp()
    {
        FeedTwelve();
        _ = _store.Key(StoreKey.PageDown, control: false);
        Assert.Equal($"Plugin {StoreMarketplaceModel.PageStep:D2}", _store.SelectedItem?.Title);
        _ = _store.Key(StoreKey.PageDown, control: false);
        Assert.Equal("Plugin 11", _store.SelectedItem?.Title);
        _ = _store.Key(StoreKey.PageUp, control: false);
        Assert.Equal($"Plugin {11 - StoreMarketplaceModel.PageStep:D2}", _store.SelectedItem?.Title);
        _ = _store.Key(StoreKey.PageUp, control: false);
        Assert.Equal("Plugin 00", _store.SelectedItem?.Title);
    }

    [Fact]
    public void NoticesComeFirstAsTheSurfaceDrawsThem()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Revoked plugin", "storeicon:warning"));
        Assert.Equal(["Revoked plugin", "Alpha"], _store.NavigableItems.Select(i => i.Title));
        Assert.Equal("Revoked plugin", _store.SelectedItem?.Title);
    }

    [Fact]
    public void EnterOpensTheDetailThenActivatesTheSelectedRow()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin"));
        _ = _store.Key(StoreKey.Down, control: false);

        var open = _store.Key(StoreKey.Enter, control: false);
        Assert.Equal(StoreKeyResult.Taken, open);
        Assert.Equal("Beta", _store.DetailItem?.Title);

        var install = _store.Key(StoreKey.Enter, control: false);
        Assert.Equal(new StoreKeyResult(true, 1, false), install);
        var source = _store.Key(StoreKey.Enter, control: true);
        Assert.Equal(new StoreKeyResult(true, 1, true), source);
    }

    [Fact]
    public void ArrowsInTheDetailMoveTheDetailWithTheSelection()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin"));
        _ = _store.Key(StoreKey.Enter, control: false);
        Assert.Equal("Alpha", _store.DetailItem?.Title);

        _ = _store.Key(StoreKey.Down, control: false);
        Assert.Equal("Beta", _store.DetailItem?.Title);
        Assert.Equal("Beta", _store.SelectedItem?.Title);

        Assert.True(_store.Escape());
        Assert.Null(_store.DetailItem);
        Assert.Equal("Beta", _store.SelectedItem?.Title);
    }

    [Fact]
    public void ARefreshedBlockOrAFilterKeepsTheSamePluginSelected()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin", "Installed"));
        _ = _store.Key(StoreKey.Down, control: false);

        Feed(Row("New", "storeicon:plugin"), Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin", "Installed"));
        Assert.Equal("Beta", _store.SelectedItem?.Title);
        Assert.Equal(2, _store.SelectedItem?.RowIndex);

        _store.SelectCategory(StoreCategory.Installed);
        Assert.Equal("Beta", _store.SelectedItem?.Title);

        // A filter that hides the selection falls back to the first entry it shows, never to a hidden row.
        _store.SelectCategory(StoreCategory.Native);
        Assert.Null(_store.SelectedItem);
        Assert.Equal(StoreKeyResult.Ignored, _store.Key(StoreKey.Enter, control: false));
        Assert.Equal(StoreKeyResult.Ignored, _store.Key(StoreKey.Down, control: false));
    }

    [Fact]
    public void LeavingTheStoreForgetsTheSelection()
    {
        Feed(Row("Alpha", "storeicon:plugin"), Row("Beta", "storeicon:plugin"));
        _ = _store.Key(StoreKey.Down, control: false);
        _store.Reset();
        Assert.Equal("Alpha", _store.SelectedItem?.Title);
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
