using Flash.Core;
using Flash.Kit.Launcher;
using Flash.Kit.Plugins;

namespace Flash.Kit.Tests;

/// <summary>
/// Pushed plugin pages: a list page is searched in the page scope (with its own layout and hero), a
/// document page is drawn over the scope, and Esc walks back through stacks that mix both kinds.
/// </summary>
public sealed class PluginPageScopeTests
{
    private const string Plugin = "acme/weather";

    private readonly FakeCore _core = new();
    private readonly SearchSession _session;
    private readonly PluginPageModel _page;
    private readonly PluginPageNavigator _navigator;

    public PluginPageScopeTests()
    {
        _session = new SearchSession(_core, new FakeTimers(), _ => { });
        _page = new PluginPageModel(_core);
        _navigator = new PluginPageNavigator(_session, _page);
    }

    private void Push(params PageKind[] kinds) => _core.PageStack.AddRange(kinds);

    [Fact]
    public void AListPageEntersThePageScopeAndSearchesThatPage()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);

        _navigator.Show(Plugin, 1);

        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.True(_session.InPluginScope);
        Assert.Equal(Plugin, _session.PluginId);
        Assert.Equal(SearchScope.PluginPage, _core.Scopes[^1]);
        Assert.Equal(Plugin, _core.PluginSearches[^1]);
        Assert.False(_page.IsOpen);
        Assert.True(_page.IsListPage);
        Assert.Equal(1u, _page.PageNo);
    }

    [Fact]
    public void TypingOnAListPageSearchesThePageNotThePluginRoot()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);

        _session.TextChanged("ber");

        Assert.Equal("ber", _core.Searches[^1]);
        Assert.Equal(SearchScope.PluginPage, _core.Scopes[^1]);
    }

    [Fact]
    public void APageBlockKeepsItsDashboardLayoutAndHero()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);
        _core.Layout = (new(BlockLayoutKind.Dashboard, 2, 0, 0, false), [new LayoutRecord(LayoutRecordKind.Hero, 0, 0, 0, "", "")]);

        _session.OnResults(new FakeBlock(_core.LastQueryNo, 1, ("Now", 30), ("Later", 30)));

        Assert.Equal(BlockLayoutKind.Dashboard, _session.LayoutInfo.Kind);
        Assert.Equal(0, _session.PluginHeroRow);
        Assert.NotNull(_session.Grid);
    }

    [Fact]
    public void TheHeaderBackClosesAListPageEvenWithTextTyped()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.List);
        _navigator.Show(Plugin, 2);
        _session.TextChanged("ber");

        Assert.True(_session.LeavePluginPage());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.Equal("", _session.Text);
        Assert.Equal(1u, _page.PageNo);
    }

    [Fact]
    public void TheHeaderBackDoesNothingOutsideAListPage()
    {
        _session.EnterPluginScope(Plugin);

        Assert.False(_session.LeavePluginPage());

        Assert.Empty(_core.ClosedPages);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
    }

    [Fact]
    public void EscapeOnAnEmptyListPageClosesItAndReturnsToThePluginRows()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);

        Assert.True(_session.Escape());

        Assert.Equal([(Plugin, 1u)], _core.ClosedPages);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.Equal(Plugin, _session.PluginId);
        Assert.Equal(SearchScope.Plugin, _core.Scopes[^1]);
        Assert.False(_page.IsListPage);
    }

    [Fact]
    public void EscapeOnAListPageWithTextClearsTheTextFirst()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);
        _session.TextChanged("x");

        Assert.True(_session.Escape());

        Assert.Equal("", _session.Text);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.Empty(_core.ClosedPages);
    }

    [Fact]
    public void BackspaceOnAnEmptyListPageGoesBackOnePage()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.List);
        _navigator.Show(Plugin, 1);
        _navigator.Show(Plugin, 2);

        Assert.True(_session.BackspaceOnEmpty());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.Equal(1u, _page.PageNo);
    }

    [Fact]
    public void ADocumentOverAListGoesBackToTheListInThePageScope()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.Detail);
        _navigator.Show(Plugin, 1);
        _navigator.Show(Plugin, 2);
        Assert.True(_page.IsOpen);
        var searches = _core.Scopes.Count;

        Assert.True(_navigator.Escape());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.False(_page.IsOpen);
        Assert.True(_page.IsListPage);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.Equal(SearchScope.PluginPage, _core.Scopes[^1]);
        Assert.True(_core.Scopes.Count > searches);
    }

    [Fact]
    public void AListOverADocumentGoesBackToTheDocumentThenToThePluginRows()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.Detail, PageKind.List);
        _navigator.Show(Plugin, 1);
        Assert.True(_page.IsOpen);
        _navigator.Show(Plugin, 2);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);

        Assert.True(_session.Escape());
        Assert.True(_page.IsOpen);
        Assert.Equal(1u, _page.PageNo);

        Assert.True(_navigator.Escape());
        Assert.False(_page.IsOpen);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.Equal([(Plugin, 2u), (Plugin, 1u)], _core.ClosedPages);
    }

    [Fact]
    public void PageZeroClosesEveryPageAndShowsThePluginRows()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);

        _navigator.Show(Plugin, 0);

        Assert.Equal([(Plugin, 0u)], _core.ClosedPages);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.False(_page.IsListPage);
    }

    [Fact]
    public void AMultiCommandScopeKeepsItsCommandOnTheWayInAndOut()
    {
        const string command = Plugin + "#city";
        _session.EnterPluginScope(command);
        Push(PageKind.List);

        _navigator.Show(Plugin, 1);
        Assert.Equal(command, _session.PluginId);

        Assert.True(_session.Escape());
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.Equal(command, _session.PluginId);
    }

    [Fact]
    public void AHideClosesTheListPageStackInTheCore()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);

        _page.CloseAll();
        _session.Clear();

        Assert.Equal([(Plugin, 0u)], _core.ClosedPages);
        Assert.Equal(SearchScope.Root, _session.Scope);
    }

    [Fact]
    public void BackspaceWithADocumentOverAListPageClosesTheDocumentAndKeepsTheList()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.Detail);
        _navigator.Show(Plugin, 1);
        _navigator.Show(Plugin, 2);

        Assert.True(_navigator.BackspaceOnEmpty());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.True(_page.IsListPage);
        Assert.False(_page.IsOpen);
    }

    [Fact]
    public void TheHeaderBackWithADocumentOverAListPageClosesOnlyTheDocument()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.Detail);
        _navigator.Show(Plugin, 1);
        _navigator.Show(Plugin, 2);

        Assert.True(_session.LeavePluginPage());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.Equal(SearchScope.PluginPage, _session.Scope);
        Assert.True(_page.IsListPage);
    }

    [Fact]
    public void BackspaceWithADocumentOverThePluginRowsClosesTheDocumentAndStaysInThePlugin()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.Detail);
        _navigator.Show(Plugin, 1);

        Assert.True(_navigator.BackspaceOnEmpty());

        Assert.Equal([(Plugin, 1u)], _core.ClosedPages);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.False(_page.IsOpen);
    }

    [Fact]
    public void BackspaceWithNoPageLeavesThePluginScopeAsBefore()
    {
        _session.EnterPluginScope(Plugin);

        Assert.True(_navigator.BackspaceOnEmpty());

        Assert.Equal(SearchScope.Root, _session.Scope);
    }

    [Fact]
    public void APageUnderTheClosedOneThatCannotBeReadFallsBackToThePluginRows()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List, PageKind.List);
        _navigator.Show(Plugin, 1);
        _navigator.Show(Plugin, 2);
        _core.FailingPages.Add(1);

        Assert.True(_session.Escape());

        Assert.Equal([(Plugin, 2u)], _core.ClosedPages);
        Assert.False(_page.IsListPage);
        Assert.False(_page.IsOpen);
        Assert.Equal(0u, _page.PageNo);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.False(_navigator.Escape());
    }

    [Fact]
    public void PageZeroOverThePluginRowsKeepsWhatWasTyped()
    {
        _session.EnterPluginScope(Plugin);
        _session.TextChanged("ber");
        Push(PageKind.Detail);
        _navigator.Show(Plugin, 1);
        var entries = _session.ScopeEntries;

        _navigator.Show(Plugin, 0);

        Assert.Equal("ber", _session.Text);
        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.Equal(entries, _session.ScopeEntries);
        Assert.False(_page.IsOpen);
    }

    [Fact]
    public void PageZeroFromAListPageStillGoesBackToThePluginRows()
    {
        _session.EnterPluginScope(Plugin);
        Push(PageKind.List);
        _navigator.Show(Plugin, 1);

        _navigator.Show(Plugin, 0);

        Assert.Equal(SearchScope.Plugin, _session.Scope);
        Assert.False(_page.IsListPage);
    }
}
