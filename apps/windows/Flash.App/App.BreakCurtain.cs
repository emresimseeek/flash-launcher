using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Calm Break &amp; Guided Breathing Curtain action wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private Win32BreakCurtainOverlay? _breakCurtain;

    private void AppendBreakCurtainActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(BreakCurtainAction.CreateRowActions());
    }

    private bool TryRunBreakCurtainShortcut(Shortcut shortcut)
    {
        var start = BreakCurtainAction.CreateRowActions()[0];
        if (start.Shortcut != shortcut)
        {
            return false;
        }
        RunBreakCurtainAction(BreakCurtainActionKind.StartCalmBreak);
        return true;
    }

    private bool TryRunBreakCurtainAction(RowAction action)
    {
        if (BreakCurtainAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunBreakCurtainAction(kind);
        return true;
    }

    private void RunBreakCurtainAction(BreakCurtainActionKind kind)
    {
        _breakCurtain ??= new Win32BreakCurtainOverlay(
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case BreakCurtainActionKind.StartCalmBreak:
                _ = _breakCurtain.Toggle(BreakCurtainPreset.EyeRest20s);
                break;
            case BreakCurtainActionKind.EyeRest20s:
                _ = _breakCurtain.Start(BreakCurtainPreset.EyeRest20s);
                break;
            case BreakCurtainActionKind.Stretch2m:
                _ = _breakCurtain.Start(BreakCurtainPreset.Stretch2m);
                break;
            case BreakCurtainActionKind.Pause5m:
                _ = _breakCurtain.Start(BreakCurtainPreset.Pause5m);
                break;
        }
    }

    private void DisposeBreakCurtain()
    {
        _breakCurtain?.Dispose();
        _breakCurtain = null;
    }
}
