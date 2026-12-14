using System.Globalization;
using Flash.Design;
using Flash.Kit.DesktopShell;
using Flash.Kit.Shell;
using Windows.Win32;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Flash.App.DesktopShell;

/// <summary>The pointer over the dock: hover and magnification, clicks with their bounce, dragging a pinned icon
/// into a new place, dropped files, and the right-click and folder-stack menus (system popup menus, dark when the
/// system allows it) on <see cref="DockMenuThread"/>.</summary>
internal sealed unsafe partial class DockBarWindow
{
    private bool _inside;
    private int _hover = -1;
    private double _pointerAlong;
    private (int Slot, double Along, bool Pinned)? _press;
    private bool _dragging;
    private int _holds;

    /// <inheritdoc />
    public bool IsContent(int x, int y)
    {
        if (_closed)
        {
            return false;
        }
        if (_hidden || _dragging || _press is not null)
        {
            return true;
        }
        var (along, across) = _frame.ToLocal(x, y);
        return DockFrames.IsContent(_frame, _scene, along, across, Gap);
    }

    /// <inheritdoc />
    public void PointerMoved(int x, int y)
    {
        var (along, across) = _frame.ToLocal(x, y);
        _pointerAlong = along;
        if (_press is { } press)
        {
            var threshold = Math.Max(1, PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CXDRAG));
            if (!_dragging && press.Pinned && Math.Abs(along - press.Along) >= threshold)
            {
                _dragging = true;
                SetHover(-1);
                SetHolding(true);
            }
            if (_dragging)
            {
                Retarget();
                Apply();
                return;
            }
        }
        if (_hidden)
        {
            // The reveal strip: the controller brings the dock back.
            SetInside(true);
            return;
        }
        if (!DockFrames.IsContent(_frame, _scene, along, across, Gap) && _press is null)
        {
            PointerLeft();
            return;
        }
        SetInside(true);
        SetHover(DockFrames.HitSlot(_frame, _scene, along, across, Gap));
        Retarget();
    }

    /// <inheritdoc />
    public void PointerLeft()
    {
        if (_press is not null || _holds > 0)
        {
            return;
        }
        SetHover(-1);
        SetInside(false);
        Retarget();
    }

    /// <inheritdoc />
    public void Button(bool left, bool down, int x, int y)
    {
        var (along, across) = _frame.ToLocal(x, y);
        var slot = DockFrames.HitSlot(_frame, _scene, along, across, Gap);
        if (left && down)
        {
            if (slot >= 0 && slot < _items.Count)
            {
                _press = (slot, along, _items[slot].Pinned);
                _host?.Capture(true);
            }
            return;
        }
        if (left)
        {
            var press = _press;
            _press = null;
            _host?.Capture(false);
            if (press is not { } p)
            {
                return;
            }
            if (_dragging)
            {
                _dragging = false;
                SetHolding(false);
                // Let go near where it started: it stays; otherwise it takes the nearest other icon's place.
                var target = Math.Abs(along - p.Along) < _frame.IconPx / 2.0 ? p.Slot : NearestIcon(along, p.Slot);
                if (target >= 0 && target != p.Slot)
                {
                    Reordered?.Invoke(p.Slot, target);
                }
                Retarget();
                return;
            }
            if (slot == p.Slot)
            {
                Click(slot);
            }
            return;
        }
        if (!down && slot >= 0)
        {
            ShowMenu(slot);
        }
    }

    /// <inheritdoc />
    public void CaptureLost()
    {
        if (_press is null)
        {
            return;
        }
        _press = null;
        if (_dragging)
        {
            _dragging = false;
            SetHolding(false);
        }
        Retarget();
    }

    /// <inheritdoc />
    public void FilesDropped(IReadOnlyList<string> paths, int x, int y)
    {
        var (along, _) = _frame.ToLocal(x, y);
        var before = _scene.Slots.Count(s => s.Center < along);
        foreach (var path in paths)
        {
            Dropped?.Invoke(path, Directory.Exists(path), before);
        }
    }

    /// <summary>Shows the entries of the stack in slot <paramref name="index"/> as a menu beside it.</summary>
    public void ShowStack(int index, IReadOnlyList<DockStackEntry> entries, string folder)
    {
        if (_closed || index < 0 || index >= _items.Count)
        {
            return;
        }
        var rows = new List<TrayMenuItem>(entries.Count + 2);
        rows.AddRange(entries.Select(e => new TrayMenuItem(e.Name, TrayCommand.None, true, false, e.Path)));
        if (entries.Count > 0)
        {
            rows.Add(new TrayMenuItem(null, TrayCommand.None, false));
        }
        rows.Add(new TrayMenuItem(DockActions.Text(DockMenuCommand.OpenFolder), TrayCommand.None, true, false, folder));
        Popup(index, rows, picked =>
        {
            if (picked is not null)
            {
                StackEntryPicked?.Invoke(picked.Argument);
            }
        });
    }

    private void Click(int slot)
    {
        if (slot < 0 || slot >= _items.Count)
        {
            return;
        }
        var item = _items[slot];
        // An app that is not running yet bounces while it starts; anything else answers with a small hop.
        _animator.Bounce(IconIndex(slot), item.Kind == DockItemKind.App && !item.Running, Now);
        Kick();
        Clicked?.Invoke(slot, SlotOnScreen(slot) ?? default);
    }

    private void ShowMenu(int slot)
    {
        if (slot < 0 || slot >= _items.Count || _items[slot].Kind == DockItemKind.Divider)
        {
            return;
        }
        var rows = new List<TrayMenuItem>();
        foreach (var command in DockActions.Menu(_items[slot]))
        {
            if (command == DockMenuCommand.DockSettings && rows.Count > 0)
            {
                rows.Add(new TrayMenuItem(null, TrayCommand.None, false));
            }
            rows.Add(new TrayMenuItem(DockActions.Text(command), TrayCommand.None, true, false, ((int)command).ToString(CultureInfo.InvariantCulture)));
        }
        Popup(slot, rows, picked =>
        {
            if (picked is not null && int.TryParse(picked.Argument, NumberStyles.None, CultureInfo.InvariantCulture, out var chosen))
            {
                MenuPicked?.Invoke(slot, (DockMenuCommand)chosen);
            }
        });
    }

    // A popup menu just off the pill's inner edge, centred on the slot, run on the menu thread; the dock holds open
    // until the choice comes back.
    private void Popup(int slot, IReadOnlyList<TrayMenuItem> rows, Action<TrayMenuItem?> picked)
    {
        if (_host is null || SlotOnScreen(slot) is not { } icon || _holds > 0)
        {
            return;
        }
        var (ox, oy) = _host.Origin;
        var pill = _frame.ToWindow(_scene.PillStart, _scene.PillEnd, _frame.Margin, _frame.Margin + _frame.Thickness);
        var gap = ShellLayout.Px(FlashTokens.Dock.TooltipGap, _scale);
        var (x, y, align) = _frame.Edge switch
        {
            DockEdge.Left => (ox + pill.Right + gap, icon.Y + (icon.Height / 2), TRACK_POPUP_MENU_FLAGS.TPM_LEFTALIGN | TRACK_POPUP_MENU_FLAGS.TPM_VCENTERALIGN),
            DockEdge.Right => (ox + pill.X - gap, icon.Y + (icon.Height / 2), TRACK_POPUP_MENU_FLAGS.TPM_RIGHTALIGN | TRACK_POPUP_MENU_FLAGS.TPM_VCENTERALIGN),
            _ => (icon.X + (icon.Width / 2), oy + pill.Y - gap, TRACK_POPUP_MENU_FLAGS.TPM_CENTERALIGN | TRACK_POPUP_MENU_FLAGS.TPM_BOTTOMALIGN),
        };
        SetHover(-1);
        SetHolding(true);
        Retarget();
        // The menu's owner comes to the front so an outside click closes it; the app that was in front gets it back.
        var before = PInvoke.GetForegroundWindow();
        DockMenuThread.Show(rows, x, y, align, _ui, chosen => Guard("menu", () =>
        {
            var owner = DockMenuThread.Owner;
            if (!before.IsNull && before != owner && PInvoke.GetForegroundWindow() == owner && PInvoke.IsWindow(before))
            {
                _ = PInvoke.SetForegroundWindow(before);
            }
            SetHolding(false);
            if (!_closed && _host is not null)
            {
                // The menu took the pointer's leave; look where it is now.
                var (wx, wy) = _host.Origin;
                if (PInvoke.GetCursorPos(out var cursor) && !IsContent(cursor.X - wx, cursor.Y - wy))
                {
                    PointerLeft();
                }
                else
                {
                    Retarget();
                }
            }
            picked(chosen);
        }));
    }

    // A point in the empty headroom gets no mouse message (the hit test lets it through), so while the pointer is
    // in, the slow pointer watch looks where it really is.
    private void PollPointer()
    {
        if (_host is null || _press is not null || _holds > 0 || !PInvoke.GetCursorPos(out var cursor))
        {
            return;
        }
        var (ox, oy) = _host.Origin;
        if (!IsContent(cursor.X - ox, cursor.Y - oy))
        {
            PointerLeft();
        }
    }

    private void SetInside(bool inside)
    {
        if (inside == _inside)
        {
            return;
        }
        _inside = inside;
        if (inside)
        {
            _pointerWatch?.Start();
        }
        else
        {
            _pointerWatch?.Stop();
        }
        PointerInsideChanged?.Invoke(inside);
    }

    private void SetHover(int slot)
    {
        if (slot >= 0 && (slot >= _items.Count || _items[slot].Kind == DockItemKind.Divider))
        {
            slot = -1;
        }
        if (slot == _hover)
        {
            return;
        }
        _hover = slot;
        Hovered?.Invoke(slot, slot >= 0 ? SlotOnScreen(slot) : null);
    }

    private void SetHolding(bool on)
    {
        _holds = Math.Max(0, _holds + (on ? 1 : -1));
        HoldingChanged?.Invoke(_holds > 0);
    }

    private int IconIndex(int slot)
    {
        var index = 0;
        for (var i = 0; i < slot && i < _items.Count; i++)
        {
            index += _items[i].Kind == DockItemKind.Divider ? 0 : 1;
        }
        return index;
    }

    private int NearestIcon(double along, int except)
    {
        var best = -1;
        var distance = double.MaxValue;
        foreach (var s in _scene.Slots)
        {
            if (!s.Divider && s.Item != except && Math.Abs(s.Center - along) < distance)
            {
                distance = Math.Abs(s.Center - along);
                best = s.Item;
            }
        }
        return best;
    }
}
