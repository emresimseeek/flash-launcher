using Flash.Core;
using Flash.Kit.Support;

namespace Flash.Kit.Plugins;

/// <summary>Snapshot of one active plugin's tray / menu items.</summary>
public sealed record PluginMenuSnapshot(
    string PluginId,
    string PluginName,
    PluginMenuItem? Head,
    IReadOnlyList<PluginMenuItem> Items)
{
    /// <summary>Snapshot generation passed back to <see cref="ICoreClient.ActivatePluginMenuItem"/>.</summary>
    public uint Snapshot => Head?.Snapshot ?? (Items.Count > 0 ? Items[0].Snapshot : 0);

    /// <summary>Display title for the tray submenu header.</summary>
    public string DisplayTitle =>
        !string.IsNullOrWhiteSpace(Head?.Title) ? Head.Title : PluginName;
}

/// <summary>
/// Headless model for Plugin Tray / Menu items (`PluginMenu`, `ActivatePluginMenuItem`,
/// `PluginMenuOpened`, `SetPluginMenuEnabled`) and `CreatePlugin`.
/// </summary>
public sealed class PluginMenuModel(ICoreClient core)
{
    /// <summary>All enabled plugin menus currently exposed by the core.</summary>
    public IReadOnlyList<PluginMenuSnapshot> ActiveMenus { get; private set; } = [];

    /// <summary>Last error message from menu activation or plugin creation.</summary>
    public string? LastError { get; private set; }

    /// <summary>Raised whenever <see cref="ActiveMenus"/> changes.</summary>
    public event Action? Changed;

    /// <summary>Refreshes every installed plugin whose menu-bar / tray item is enabled.</summary>
    public void RefreshAll()
    {
        try
        {
            var plugins = core.Plugins();
            var next = new List<PluginMenuSnapshot>();
            foreach (var plugin in plugins)
            {
                if (!plugin.HasMenuBar || !plugin.MenuBarOn || string.IsNullOrWhiteSpace(plugin.Id))
                {
                    continue;
                }
                if (ReadSnapshot(plugin.Id, plugin.Name) is { } snap)
                {
                    next.Add(snap);
                }
            }
            ActiveMenus = next;
            LastError = null;
        }
        catch (FlashException e)
        {
            LastError = e.Message;
            ActiveMenus = [];
        }
        Changed?.Invoke();
    }

    /// <summary>Refreshes one plugin's menu after a <see cref="PluginMenuChangedEvent"/>.</summary>
    public void RefreshPlugin(string pluginId)
    {
        if (string.IsNullOrWhiteSpace(pluginId))
        {
            RefreshAll();
            return;
        }
        var baseId = Flash.Kit.Launcher.SearchSession.BasePluginId(pluginId);
        var plugins = core.Plugins();
        var match = plugins.FirstOrDefault(p => string.Equals(p.Id, baseId, StringComparison.Ordinal));
        if (match is null || !match.HasMenuBar || !match.MenuBarOn)
        {
            ActiveMenus = ActiveMenus
                .Where(m => !string.Equals(m.PluginId, baseId, StringComparison.Ordinal))
                .ToList();
            Changed?.Invoke();
            return;
        }
        var snap = ReadSnapshot(match.Id, match.Name);
        var updated = new List<PluginMenuSnapshot>(ActiveMenus.Count + 1);
        var replaced = false;
        foreach (var existing in ActiveMenus)
        {
            if (string.Equals(existing.PluginId, baseId, StringComparison.Ordinal))
            {
                if (snap is not null)
                {
                    updated.Add(snap);
                }
                replaced = true;
            }
            else
            {
                updated.Add(existing);
            }
        }
        if (!replaced && snap is not null)
        {
            updated.Add(snap);
        }
        ActiveMenus = updated;
        Changed?.Invoke();
    }

    /// <summary>Notifies the core that the user opened <paramref name="pluginId"/>'s menu.</summary>
    public void MarkOpened(string pluginId)
    {
        try
        {
            core.PluginMenuOpened(Flash.Kit.Launcher.SearchSession.BasePluginId(pluginId));
        }
        catch (FlashException e)
        {
            LastError = e.Message;
        }
    }

    /// <summary>Activates a menu item record and returns the resulting <see cref="FlashAction"/>.</summary>
    public FlashAction Activate(string pluginId, uint snapshot, uint index)
    {
        try
        {
            LastError = null;
            return core.ActivatePluginMenuItem(pluginId, snapshot, index);
        }
        catch (FlashException e)
        {
            LastError = e.Message;
            return new FlashAction(FlashActionKind.None, "");
        }
    }

    /// <summary>Enables or disables a plugin's tray / menu item and refreshes <see cref="ActiveMenus"/>.</summary>
    public bool SetMenuEnabled(string pluginId, bool enabled)
    {
        try
        {
            core.SetPluginMenuEnabled(pluginId, enabled);
            LastError = null;
            RefreshAll();
            return true;
        }
        catch (FlashException e)
        {
            LastError = e.Message;
            Changed?.Invoke();
            return false;
        }
    }

    /// <summary>Creates a new developer plugin from <paramref name="templateId"/> and <paramref name="name"/>.</summary>
    public FlashAction? CreatePlugin(string templateId, string name)
    {
        if (string.IsNullOrWhiteSpace(templateId) || string.IsNullOrWhiteSpace(name))
        {
            LastError = "Choose a template and enter a plugin name.";
            Changed?.Invoke();
            return null;
        }
        try
        {
            var action = core.CreatePlugin(templateId.Trim(), name.Trim());
            LastError = null;
            RefreshAll();
            return action;
        }
        catch (FlashException e)
        {
            LastError = e.Message;
            Changed?.Invoke();
            return null;
        }
    }

    private PluginMenuSnapshot? ReadSnapshot(string pluginId, string pluginName)
    {
        try
        {
            var raw = core.PluginMenu(pluginId);
            if (raw.Count == 0)
            {
                return null;
            }
            var head = raw[0].Kind == PluginMenuItemKind.Head ? raw[0] : null;
            var items = head is not null ? raw.Skip(1).ToList() : raw.ToList();
            return new PluginMenuSnapshot(pluginId, pluginName, head, items);
        }
        catch (FlashException)
        {
            return null;
        }
    }
}
