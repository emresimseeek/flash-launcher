using Flash.Core;
using Flash.Kit.HotKey;
using Flash.Kit.Support;

namespace Flash.Kit.Settings.Pages;

/// <summary>One launcher entry of the selected plugin with its shortcuts.</summary>
/// <param name="ItemKey">The entry's item key, which aliases and hotkeys point at.</param>
/// <param name="Title">The entry's title.</param>
/// <param name="Aliases">Its aliases in core order.</param>
/// <param name="Hotkey">Its hotkey, or null.</param>
/// <param name="Problem">Why its hotkey does not work now, or null.</param>
public sealed record PluginEntryRow(string ItemKey, string Title, IReadOnlyList<string> Aliases, Combo? Hotkey, string? Problem);

/// <summary>The detail pane's parts beyond the manifest settings: the entries' shortcuts, the input
/// permission and Developer Mode.</summary>
public sealed partial class PluginsPageModel
{
    /// <summary>The installed list with its search; the page filters it per keystroke without the core.</summary>
    public PluginListModel List { get; } = new();

    /// <summary>Whether Developer Mode is on: it shows the install buttons and each plugin's folder.</summary>
    public bool IsDeveloperMode { get; private set; }

    /// <summary>The selected plugin's launcher entries with their aliases and hotkeys.</summary>
    public IReadOnlyList<PluginEntryRow> Entries { get; private set; } = [];

    /// <summary>Binds a recorded combo to an entry; the red line, or null when it was set.</summary>
    public string? SetEntryHotkey(string itemKey, Combo combo) => AssignHotkey(itemKey, combo, _services);

    /// <summary>Removes an entry's hotkey.</summary>
    public bool ClearEntryHotkey(string itemKey) => ClearHotkey(itemKey);

    /// <summary>Allows or stops the selected text and clipboard input the plugin declares.</summary>
    public bool SetInputAllowed(string pluginId, bool allowed)
    {
        try
        {
            Core.AllowPluginInput(pluginId, allowed);
            StatusLine = null;
            ErrorLine = null;
            Reload();
            return true;
        }
        catch (FlashException e)
        {
            ErrorLine = SettingErrors.Text(e);
            RaiseChanged();
            return false;
        }
    }

    private void LoadEntries(string pluginId)
    {
        try
        {
            var entries = Core.PluginEntries(pluginId);
            if (entries.Count == 0)
            {
                Entries = [];
                return;
            }
            var aliases = Core.Aliases();
            var hotkeys = Core.Hotkeys();
            var registrations = _services.CommandHotkeys();
            var rows = new List<PluginEntryRow>(entries.Count);
            foreach (var entry in entries)
            {
                var key = entry.ItemKey;
                var combo = hotkeys.Where(h => h.ItemKey == key).Select(h => Combo.Parse(h.Combo)).FirstOrDefault();
                rows.Add(new PluginEntryRow(key, entry.Title.Length > 0 ? entry.Title : key,
                    aliases.Where(a => a.ItemKey == key).Select(a => a.Alias).ToList(), combo,
                    registrations?.StateOf(key)?.StatusText));
            }
            Entries = rows;
        }
        catch (FlashException e)
        {
            AppLog.Warn($"plugin entries not read kind={e.Kind}");
            Entries = [];
        }
    }
}
