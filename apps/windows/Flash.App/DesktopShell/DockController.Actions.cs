using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Support;
using Microsoft.UI.Dispatching;

namespace Flash.App.DesktopShell;

/// <summary>What the dock does when it is used: clicks, right-click menus, drops, reordering, the window preview (a
/// click on an app with several windows opens it; hovering only shows the name pill) and the folder stacks.</summary>
internal sealed partial class DockController
{
    private readonly DispatcherQueueTimer _previewTimer;
    private DockPreviewWindow? _preview;
    private DockSurface? _previewDock;
    private (DockSurface Dock, int Index, ShellRect Slot)? _hover;
    private bool _previewInside;

    private void Wire(DockSurface dock)
    {
        var window = dock.Window;
        window.Clicked += (index, slot) => OnClicked(dock, index, slot);
        window.MenuPicked += (index, command) => OnMenu(dock, index, command);
        window.PointerInsideChanged += inside =>
        {
            dock.PointerInside = inside;
            if (inside)
            {
                _leaveTimer.Stop();
                QueryRecycleBin(force: false);
                Arrange();
            }
            else
            {
                // A short grace keeps an auto-hiding dock out while the pointer slips off its edge and back.
                _leaveTimer.Stop();
                _leaveTimer.Start();
                Show(dock, dock.Presence);
            }
        };
        window.HoldingChanged += _ => Arrange();
        window.Hovered += (index, slot) => OnHovered(dock, index, slot);
        window.Reordered += OnReordered;
        window.Dropped += OnDropped;
        window.StackEntryPicked += path => _ = Win32DockSystem.Open(path);
    }

    private void OnClicked(DockSurface dock, int index, ShellRect slot)
    {
        if (index < 0 || index >= _items.Count)
        {
            return;
        }
        var item = _items[index];
        var click = DockActions.Click(item, Win32DockSystem.Foreground());
        switch (click.Kind)
        {
            case DockClickKind.Launch:
                _ = Win32DockSystem.Open(item.Target);
                break;
            case DockClickKind.Focus:
                HidePreview();
                Win32DockSystem.Focus(click.Window);
                break;
            case DockClickKind.Minimize:
                Win32DockSystem.Minimize(click.Window);
                break;
            case DockClickKind.Preview:
                if (_preview?.ShownKey == item.Key)
                {
                    HidePreview();
                }
                else
                {
                    ShowPreview(dock, item, slot);
                }
                break;
            case DockClickKind.OpenStack:
                dock.Window.ShowStack(index, StackEntries(item.Target), item.Target);
                break;
            case DockClickKind.OpenRecycleBin:
                _ = Win32DockSystem.Open(item.Target);
                break;
        }
    }

    private void OnMenu(DockSurface dock, int index, DockMenuCommand command)
    {
        if (index < 0 || index >= _items.Count)
        {
            return;
        }
        var item = _items[index];
        AppLog.Info($"dock menu command={command}");
        switch (command)
        {
            case DockMenuCommand.Pin when item.Windows.Count > 0 && DockKeys.PinFor(item.Windows[0]) is { } pin:
                _host.Session.Pin(pin with { Label = item.Label });
                break;
            case DockMenuCommand.Unpin:
                _host.Session.Unpin(item.Key);
                break;
            case DockMenuCommand.NewWindow:
                _ = Win32DockSystem.Open(item.Target);
                break;
            case DockMenuCommand.RunAsAdministrator:
                _ = Win32DockSystem.Open(item.Target, elevated: true);
                break;
            case DockMenuCommand.OpenFileLocation:
                _host.Reveal(item.Target);
                break;
            case DockMenuCommand.CloseWindow:
            case DockMenuCommand.CloseAllWindows:
                foreach (var window in item.Windows)
                {
                    Win32DockSystem.Close(window.Handle);
                }
                break;
            case DockMenuCommand.OpenFolder:
                _ = Win32DockSystem.Open(item.Target);
                break;
            case DockMenuCommand.RemoveStack:
                _host.Session.RemoveStack(item.Target);
                break;
            case DockMenuCommand.OpenRecycleBin:
                _ = Win32DockSystem.Open(item.Target);
                break;
            case DockMenuCommand.EmptyRecycleBin:
                Win32DockSystem.EmptyRecycleBin(dock.Window.Handle);
                QueryRecycleBin(force: true);
                break;
            case DockMenuCommand.DockSettings:
                _host.OpenSettings();
                break;
        }
    }

    private void OnReordered(int from, int to)
    {
        if (from < 0 || from >= _items.Count || !_items[from].Pinned)
        {
            return;
        }
        _host.Session.MovePin(DockModel.PinIndexAt(_items, from), DockModel.PinIndexAt(_items, to));
    }

    private void OnDropped(string path, bool isFolder, int slot)
    {
        switch (DockActions.Drop(path, isFolder))
        {
            case DockDrop.Pin when _host.PinForPath(path) is { } pin:
                _host.Session.Pin(pin, DockModel.PinIndexAt(_items, slot));
                break;
            case DockDrop.Stack:
                _host.Session.AddStack(path);
                break;
            default:
                AppLog.Info("dock drop ignored");
                break;
        }
    }

    // ---- the window preview ----

    // Hovering never opens the preview (the name pill names the app); it only lets an open preview go once the
    // pointer has been off both its icon and the preview for the grace period.
    private void OnHovered(DockSurface dock, int index, ShellRect? slot)
    {
        _hover = index < 0 || slot is null || index >= _items.Count ? null : (dock, index, slot.Value);
        if (_preview?.ShownKey is null)
        {
            return;
        }
        _previewTimer.Stop();
        _previewTimer.Start();
    }

    private void OnPreviewTimer()
    {
        var hovered = _hover is { } hover && hover.Index < _items.Count ? _items[hover.Index].Key : null;
        if (_preview?.ShownKey is not { } shown || DockSlotRules.KeepPreview(shown, hovered, _previewInside))
        {
            return;
        }
        HidePreview();
        // The preview held an auto-hiding dock out; without it the dock may slide away again.
        Arrange();
    }

    private void ShowPreview(DockSurface dock, DockItem item, ShellRect slot)
    {
        if (_preview is null)
        {
            _preview = new DockPreviewWindow(_host.Appearance());
            _preview.FocusRequested += window => Guard("preview focus", () =>
            {
                HidePreview();
                Win32DockSystem.Focus(window);
            });
            _preview.CloseRequested += window => Guard("preview close", () => Win32DockSystem.Close(window));
            _preview.PointerInsideChanged += inside => Guard("preview pointer", () =>
            {
                _previewInside = inside;
                if (!inside)
                {
                    _previewTimer.Stop();
                    _previewTimer.Start();
                }
            });
        }
        if (!ReferenceEquals(_previewDock, dock))
        {
            _previewDock?.Window.SetPreviewOpen(false);
        }
        _previewDock = dock;
        _preview.Show(item, PreviewBounds(dock, item, slot));
        // Only a preview that really shows takes the name pills away.
        dock.Window.SetPreviewOpen(_preview.ShownKey is not null);
    }

    private void RefreshPreview()
    {
        if (_preview?.ShownKey is not { } key || _previewDock is not { } dock)
        {
            return;
        }
        var index = _items.ToList().FindIndex(i => i.Key == key);
        if (index < 0 || !_items[index].Running)
        {
            HidePreview();
        }
    }

    private void HidePreview()
    {
        _previewTimer.Stop();
        _previewInside = false;
        _previewDock?.Window.SetPreviewOpen(false);
        _previewDock = null;
        _preview?.HidePreview();
    }

    // Beside the hovered icon on the dock's inner side, centred on it and kept on the monitor.
    private ShellRect PreviewBounds(DockSurface dock, DockItem item, ShellRect slot)
    {
        var scale = dock.Monitor.Scale;
        var (wDip, hDip) = DockPreviewWindow.SizeDip(Math.Min(item.Windows.Count, (int)FlashTokens.Dock.PreviewMaxWindows));
        var width = ShellLayout.Px(wDip, scale);
        var height = ShellLayout.Px(hDip, scale);
        var gap = ShellLayout.Px(FlashTokens.Dock.EdgeMargin, scale);
        var centerX = slot.X + (slot.Width / 2);
        var centerY = slot.Y + (slot.Height / 2);
        var shown = dock.Frame.Shown;
        // Clear of a fully magnified icon, and on a bottom dock of the name pill over it too.
        var grow = _settings.Magnify ? (int)Math.Ceiling(dock.Frame.IconPx * _settings.Magnification) : 0;
        var tip = ShellLayout.Px(FlashTokens.Dock.TooltipHeight, scale) + (2 * ShellLayout.Px(FlashTokens.Dock.TooltipGap, scale));
        var (x, y) = _settings.Edge switch
        {
            DockEdge.Left => (shown.Right + grow + gap, centerY - (height / 2)),
            DockEdge.Right => (shown.X - grow - gap - width, centerY - (height / 2)),
            _ => (centerX - (width / 2), shown.Y - grow - tip - height),
        };
        // Wholly inside the work area (the monitor when the taskbar is hidden), shrunk if it is wider than that.
        var area = dock.Monitor.Work is { Width: > 0, Height: > 0 } work && !_settings.HideNativeTaskbar ? work : dock.Monitor.Bounds;
        return DockSlotRules.ClampInto(new ShellRect(x, y, width, height), area);
    }

    // ---- folder stacks ----

    private static List<DockStackEntry> StackEntries(string folder)
    {
        try
        {
            var dir = new DirectoryInfo(folder);
            var entries = dir.EnumerateFileSystemInfos()
                .Where(e => (e.Attributes & (FileAttributes.Hidden | FileAttributes.System)) == 0)
                .Select(e => new DockStackEntry(e.FullName, e.Name, e is DirectoryInfo, e.LastWriteTimeUtc));
            return [.. DockStacks.Arrange(entries, (int)FlashTokens.Dock.StackMaxItems)];
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException or ArgumentException)
        {
            AppLog.Info($"dock stack not read kind={e.GetType().Name}");
            return [];
        }
    }
}
