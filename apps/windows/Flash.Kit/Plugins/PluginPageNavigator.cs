using Flash.Core;
using Flash.Kit.Launcher;

namespace Flash.Kit.Plugins;

/// <summary>
/// Routes a plugin's pushed pages by kind (UI thread): a list page becomes the session's page scope, whose
/// rows, layout and hero come from a page search; a document or form page is drawn over the scope by the
/// page host. The kind is known only after the page is read, so every show, Esc and Backspace lands here
/// and stacks that mix both kinds go back the way they came.
/// </summary>
public sealed class PluginPageNavigator
{
    private readonly SearchSession _session;
    private readonly PluginPageModel _page;

    /// <summary>Wires the session's page-back key to this navigator.</summary>
    public PluginPageNavigator(SearchSession session, PluginPageModel page)
    {
        _session = session;
        _page = page;
        _session.ClosePluginPage = CloseTopPage;
    }

    /// <summary>The core's show-page action: page <paramref name="pageNo"/> of <paramref name="pluginId"/>, or
    /// with <c>0</c> no page at all and the plugin's root rows.</summary>
    public void Show(string pluginId, uint pageNo)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pluginId);
        if (pageNo == 0)
        {
            var scopeId = _session.PluginScopeIdFor(pluginId);
            _page.CloseAll();
            // Already on the plugin's rows (a document was drawn over them), what was typed stays.
            if (_session.Scope != SearchScope.Plugin || _session.PluginId != scopeId)
            {
                _session.ReturnToPluginScope(scopeId);
            }
            return;
        }
        _page.Open(pluginId, pageNo);
        Follow(pluginId);
    }

    /// <summary>Esc on a document or form page: it closes and the page under it is shown by its kind.</summary>
    public bool Escape() => _page.IsOpen && CloseTopPage();

    /// <summary>
    /// Backspace on the empty field: a document on top closes as with Esc, since leaving the scope under it
    /// would keep it drawn over a scope it no longer belongs to; otherwise the session goes back.
    /// </summary>
    public bool BackspaceOnEmpty() => Escape() || _session.BackspaceOnEmpty();

    // The session's way back from a list page (Esc, Backspace, the header's Back): a document drawn over
    // the list closes first, so the list stays the scope under it.
    private bool CloseTopPage()
    {
        if (!_page.IsOpen && !_page.IsListPage)
        {
            return false;
        }
        var pluginId = _page.PluginId;
        _ = _page.CloseTop();
        Follow(pluginId);
        return true;
    }

    // A list on top is searched in page scope; with no page left a page scope goes back to the plugin's
    // root rows; a document on top is drawn over whatever the session shows.
    private void Follow(string pluginId)
    {
        if (_page.IsListPage)
        {
            _session.EnterPluginPageScope(_page.PluginId);
        }
        else if (!_page.IsOpen && _session.InPluginPageScope)
        {
            _session.ReturnToPluginScope(_session.PluginScopeIdFor(pluginId));
        }
    }
}
