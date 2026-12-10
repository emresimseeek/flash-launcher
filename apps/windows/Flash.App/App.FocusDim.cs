using Flash.App.FocusDim;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.FocusDim;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Focus Dimmer (Dim Inactive Windows) action wiring and shutdown cleanup.</summary>
public partial class App
{
    private Win32FocusDimOverlay? _focusDim;

    private void AppendFocusDimActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(FocusDimAction.CreateRowActions());
    }

    private bool TryRunFocusDimShortcut(Shortcut shortcut)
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
        var toggle = FocusDimAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunFocusDimAction(FocusDimActionKind.Toggle);
        return true;
    }

    private bool TryRunFocusDimAction(RowAction action)
    {
        if (FocusDimAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunFocusDimAction(kind);
        return true;
    }

    private void RunFocusDimAction(FocusDimActionKind kind)
    {
        _focusDim ??= new Win32FocusDimOverlay();
        switch (kind)
        {
            case FocusDimActionKind.Toggle:
                _ = _focusDim.Toggle();
                break;
            case FocusDimActionKind.PresetSubtle:
                _ = _focusDim.ApplyPreset(FocusDimMetrics.PresetSubtle);
                break;
            case FocusDimActionKind.PresetFocus:
                _ = _focusDim.ApplyPreset(FocusDimMetrics.PresetFocus);
                break;
            case FocusDimActionKind.PresetDeep:
                _ = _focusDim.ApplyPreset(FocusDimMetrics.PresetDeep);
                break;
        }
        ((IActionHost)this).SetActionStatus(_focusDim.Summary);
    }

    private void DisposeFocusDimmer()
    {
        _focusDim?.Dispose();
        _focusDim = null;
    }
}
