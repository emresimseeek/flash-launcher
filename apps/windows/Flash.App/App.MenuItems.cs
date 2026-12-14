using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.MenuItems;
using Flash.Kit.Support;

namespace Flash.App;

/// <summary>
/// Search Menu Items: entering the scope reads the menus of the window that was in front before the launcher and
/// feeds them to the core; leaving the scope or hiding empties the core's list. Running an item hands the focus
/// back to that window first. The feed and its reader exist only once the scope is first used.
/// </summary>
public partial class App
{
    private MenuItemsFeed? _menuFeed;
    private Win32MenuReader? _menuReader;
    private SourceAppResolver? _menuApps;

    private MenuItemsFeed MenuFeed()
    {
        if (_menuFeed is not null)
        {
            return _menuFeed;
        }
        var queue = Microsoft.UI.Dispatching.DispatcherQueue.GetForCurrentThread();
        _menuReader = new Win32MenuReader();
        _menuFeed = new MenuItemsFeed(
            _menuReader,
            _menuReader,
            PushMenuItems,
            work =>
            {
                if (!queue.TryEnqueue(() => work()))
                {
                    AppLog.Warn("menu items result dropped: the app is quitting");
                }
            },
            line => ((IActionHost)this).SetActionStatus(line));
        return _menuFeed;
    }

    private void PushMenuItems(string iconKey, IReadOnlyList<MenuItemRecord> records)
    {
        if (_core is null || _quitting)
        {
            return;
        }
        try
        {
            _core.SetMenuItems(iconKey, records);
        }
        catch (FlashException e)
        {
            AppLog.Warn($"menu items not sent kind={e.Kind} count={records.Count}");
        }
    }

    // Called after every scope entry: only the menu items scope starts a read.
    private void OnScopeShown(SearchScope scope)
    {
        if (scope != SearchScope.MenuItems || _window is null)
        {
            return;
        }
        var target = _window.ShownOverWindow;
        _menuApps ??= new SourceAppResolver();
        var iconKey = _menuApps.ExePath(_window.ShownOverProcess) ?? "";
        _ = MenuFeed().Begin(target, iconKey);
    }

    // The session changes on every keystroke; this only compares the scope.
    private void SyncMenuItemsScope()
    {
        if (_menuFeed is { IsActive: true } feed && _session?.Scope != SearchScope.MenuItems)
        {
            feed.End();
        }
    }

    void IActionPerformers.PressMenuItem(string token, Action<string?> done) => _ = MenuFeed().Press(token, done);

    private void EndMenuItems() => _menuFeed?.End();
}
