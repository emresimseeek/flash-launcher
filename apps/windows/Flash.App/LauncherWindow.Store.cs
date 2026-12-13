using Flash.Core;
using Flash.Kit.Plugins;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Flash.App;

/// <summary>
/// The Plugin Store from the search field, as the Mac app's list: arrows and pages move the selected entry
/// (and an open detail with it), Enter opens the detail and then runs its action, Ctrl+Enter inspects the
/// source. The session's row follows the selection, so the footer's actions are the selected plugin's.
/// </summary>
public sealed partial class LauncherWindow
{
    private bool StoreSurfaceKey(KeyRoutedEventArgs e, bool control)
    {
        if (_store is not { } store
            || _session is not { Scope: SearchScope.Store, Composing: false } session
            || ActionsOpen?.Invoke() == true
            || Down(VirtualKey.Shift)
            || Down(VirtualKey.Menu))
        {
            return false;
        }
        StoreKey? key = e.Key switch
        {
            VirtualKey.Up => StoreKey.Up,
            VirtualKey.Down => StoreKey.Down,
            VirtualKey.PageUp => StoreKey.PageUp,
            VirtualKey.PageDown => StoreKey.PageDown,
            VirtualKey.Enter => StoreKey.Enter,
            _ => null,
        };
        if (key is not { } storeKey)
        {
            return false;
        }
        var result = store.Key(storeKey, control);
        if (!result.Handled)
        {
            return false;
        }
        e.Handled = true;
        _timing.Line($"key name=store key={storeKey.ToString().ToLowerInvariant()}");
        if (result.ActivateRow >= 0 && !session.IsUnselected)
        {
            session.Select(result.ActivateRow);
            session.Activate(result.Alternate ? Pick.Alternate : Pick.Primary);
        }
        else if (store.SelectedItem is { } selected)
        {
            session.Select(selected.RowIndex);
        }
        return true;
    }
}
