using System.Globalization;
using Flash.App.Windowing;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Switch Windows Always On Top and Window Opacity wiring and shutdown cleanup.</summary>
public partial class App
{
    private Win32WindowPinOpacity? _windowPinOpacity;

    private void AppendWindowOpacityActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(WindowPinOpacityAction.CreateRowActions());
    }

    private bool TryRunWindowOpacityShortcut(Shortcut shortcut)
    {
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return false;
        }
        var row = block.Record(_session.Selection);
        if (!WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return false;
        }
        var toggle = WindowPinOpacityAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunWindowOpacityAction(WindowPinOpacityActionKind.ToggleAlwaysOnTop);
        return true;
    }

    private bool TryRunWindowOpacityAction(RowAction action)
    {
        if (WindowPinOpacityAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunWindowOpacityAction(kind);
        return true;
    }

    private void RunWindowOpacityAction(WindowPinOpacityActionKind kind)
    {
        if (!TryResolveSelectedWindowHandle(out var hwnd))
        {
            ((IActionHost)this).SetActionStatus("That window is no longer open");
            return;
        }

        _windowPinOpacity ??= new Win32WindowPinOpacity();
        switch (kind)
        {
            case WindowPinOpacityActionKind.ToggleAlwaysOnTop:
                {
                    var (ok, pinned) = _windowPinOpacity.ToggleAlwaysOnTop(hwnd);
                    ((IActionHost)this).SetActionStatus(
                        ok ? (pinned ? "Window pinned on top" : "Window unpinned") : "Could not modify that window");
                    break;
                }
            case WindowPinOpacityActionKind.DecreaseOpacity:
                {
                    var (ok, opacity) = _windowPinOpacity.StepOpacity(hwnd, -WindowPinOpacityMetrics.OpacityStep);
                    var pct = (int)Math.Round(opacity * 100.0, MidpointRounding.AwayFromZero);
                    ((IActionHost)this).SetActionStatus(
                        ok ? $"Opacity {pct.ToString(CultureInfo.InvariantCulture)}%" : "Could not modify that window");
                    break;
                }
            case WindowPinOpacityActionKind.IncreaseOpacity:
                {
                    var (ok, opacity) = _windowPinOpacity.StepOpacity(hwnd, WindowPinOpacityMetrics.OpacityStep);
                    var pct = (int)Math.Round(opacity * 100.0, MidpointRounding.AwayFromZero);
                    ((IActionHost)this).SetActionStatus(
                        ok ? $"Opacity {pct.ToString(CultureInfo.InvariantCulture)}%" : "Could not modify that window");
                    break;
                }
            case WindowPinOpacityActionKind.ResetOpacity:
                {
                    var ok = _windowPinOpacity.ResetOpacity(hwnd);
                    ((IActionHost)this).SetActionStatus(ok ? "Opacity 100%" : "Could not modify that window");
                    break;
                }
        }
    }

    private bool TryResolveSelectedWindowHandle(out nint hwnd)
    {
        hwnd = 0;
        if (_session?.Block is not { Count: > 0 } block || _session.Selection >= block.Count)
        {
            return false;
        }
        var row = block.Record(_session.Selection);
        if (!WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return false;
        }
        if (_core is not null)
        {
            try
            {
                var itemKey = _core.RowItemKey(block.QueryNo, block.BlockNo, (uint)_session.Selection);
                if (WindowPinOpacityAction.TryParseHandle(itemKey, out hwnd))
                {
                    return true;
                }
            }
            catch (FlashException)
            {
                // Fall back to icon key if the row has no item key.
            }
        }
        return WindowPinOpacityAction.TryParseHandle(row.IconKey, out hwnd);
    }

    private void RestoreWindowPinOpacity()
    {
        _ = _windowPinOpacity?.RestoreAll();
        _windowPinOpacity = null;
    }
}
