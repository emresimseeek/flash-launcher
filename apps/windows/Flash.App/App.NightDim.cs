using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Night Warmth and Extra Dim overlay action wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private Win32NightDimOverlay? _nightDim;

    private void AppendNightDimActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(NightDimAction.CreateRowActions());
    }

    private bool TryRunNightDimShortcut(Shortcut shortcut)
    {
        var toggle = NightDimAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunNightDimAction(NightDimActionKind.Toggle);
        return true;
    }

    private bool TryRunNightDimAction(RowAction action)
    {
        if (NightDimAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunNightDimAction(kind);
        return true;
    }

    private void RunNightDimAction(NightDimActionKind kind)
    {
        _nightDim ??= new Win32NightDimOverlay();
        switch (kind)
        {
            case NightDimActionKind.Toggle:
                _ = _nightDim.Toggle();
                break;
            case NightDimActionKind.WarmEvening:
                _ = _nightDim.ApplyPreset(NightDimModel.WarmEvening);
                break;
            case NightDimActionKind.AmberNight:
                _ = _nightDim.ApplyPreset(NightDimModel.AmberNight);
                break;
            case NightDimActionKind.ExtraDim:
                _ = _nightDim.ApplyPreset(NightDimModel.ExtraDim);
                break;
            case NightDimActionKind.DeepNight:
                _ = _nightDim.ApplyPreset(NightDimModel.DeepNight);
                break;
        }
        ((IActionHost)this).SetActionStatus(_nightDim.Summary);
    }

    private void DisposeNightDim()
    {
        _nightDim?.Dispose();
        _nightDim = null;
    }
}
