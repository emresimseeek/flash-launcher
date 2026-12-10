using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Launcher;

/// <summary>Plugin scope entry, pushed pages, header filters and pagination of the search session.</summary>
public sealed partial class SearchSession
{
    /// <summary>Activates V3 plugin row action <paramref name="actionIndex"/> (0-based, up to 20 actions).</summary>
    public void ActivatePluginAction(uint actionIndex)
    {
        if (Block is not { Count: > 0 } block || Selection < 0 || Selection >= block.Count)
        {
            return;
        }
        var record = block.Record(Selection);
        var kind = record.Kind;
        FlashAction action;
        try
        {
            action = core.ActivatePluginAction(block.QueryNo, block.BlockNo, (uint)Selection, actionIndex);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"plugin action failed kind={e.Kind}");
            return;
        }
        perform(new PickedAction(action, Pick.Primary, kind, record.Title));
    }

    /// <summary>Applies a new header filter dropdown value in plugin scope and re-searches.</summary>
    public void ApplyPluginFilter(string value)
    {
        if (!InPluginScope)
        {
            return;
        }
        PluginFilter = value ?? "";
        PendingPluginFilter = PluginFilter;
        PluginCursor = "";
        ClearPending();
        Run(stale: false);
        Changed?.Invoke();
    }

    /// <summary>Requests the next pagination page using <paramref name="cursor"/> in plugin scope.</summary>
    public void LoadNextPluginPage(string cursor)
    {
        if (!InPluginScope || string.IsNullOrEmpty(cursor))
        {
            return;
        }
        PluginCursor = cursor;
        ClearPending();
        Run(stale: false);
        Changed?.Invoke();
    }

    /// <summary>Enters an installed plugin's scope (<c>plugins:&lt;id&gt;</c>) and runs its initial query.</summary>
    public void EnterPluginScope(string pluginId, string initialText = "")
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pluginId);
        ClearPending();
        _composing = false;
        _instantKeyword = null;
        _pageReturn = null;
        _pluginTitleOf = "";
        ScopeEntries++;
        Scope = SearchScope.Plugin;
        PluginId = pluginId;
        var baseId = BasePluginId(pluginId);
        ActiveWindowPreset = core.Plugins().FirstOrDefault(p => p.Id == baseId)?.WindowPreset ?? WindowPreset.Default;
        PluginFilter = "";
        PluginCursor = "";
        Text = initialText;
        Selection = 0;
        DropBlock();
        _staleRerun = false;
        _queryText = initialText;
        _latestQueryNo = core.SearchPlugin(initialText, pluginId, PluginFilter, PluginCursor);
        Changed?.Invoke();
    }

    /// <summary>
    /// Shows a plugin's pushed list page: the field searches that page from now on. The plugin id the scope
    /// already holds is kept when it names the same plugin, so a multi-command scope keeps its command.
    /// </summary>
    public void EnterPluginPageScope(string pluginId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pluginId);
        ClearPending();
        _composing = false;
        var sameBase = InPluginScope && BasePluginIdValue == BasePluginId(pluginId);
        if (Scope == SearchScope.Plugin && sameBase)
        {
            _pageReturn = (PluginId, Text);
        }
        ScopeEntries++;
        Scope = SearchScope.PluginPage;
        PluginId = sameBase ? PluginId : pluginId;
        PluginFilter = "";
        PluginCursor = "";
        Text = "";
        Selection = 0;
        DropBlock();
        _staleRerun = false;
        _queryText = Text;
        _latestQueryNo = core.SearchPluginPage(Text, PluginId, PluginFilter, PluginCursor);
        Changed?.Invoke();
    }

    /// <summary>The plugin id a return to a plugin's root rows uses: the scope's own when it names that plugin.</summary>
    public string PluginScopeIdFor(string pluginId) =>
        InPluginScope && BasePluginIdValue == BasePluginId(pluginId) ? PluginId : pluginId;

    /// <summary>
    /// Back from a pushed list page to the plugin's root rows, with the text typed there before the page was
    /// pushed: a page that picks a setting (a target language, say) would otherwise cost the user their input.
    /// </summary>
    public void ReturnToPluginScope(string pluginId)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(pluginId);
        var text = _pageReturn is { } back && back.PluginId == pluginId ? back.Text : "";
        EnterPluginScope(pluginId, text);
    }
}
