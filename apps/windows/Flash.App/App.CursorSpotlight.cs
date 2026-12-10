using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Presentation Cursor Spotlight action wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private Win32CursorSpotlightOverlay? _cursorSpotlight;

    private void AppendCursorSpotlightActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(CursorSpotlightAction.CreateRowActions());
    }

    private bool TryRunCursorSpotlightShortcut(Shortcut shortcut)
    {
        var toggle = CursorSpotlightAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunCursorSpotlightAction(CursorSpotlightActionKind.Toggle);
        return true;
    }

    private bool TryRunCursorSpotlightAction(RowAction action)
    {
        if (CursorSpotlightAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunCursorSpotlightAction(kind);
        return true;
    }

    private void RunCursorSpotlightAction(CursorSpotlightActionKind kind)
    {
        _cursorSpotlight ??= new Win32CursorSpotlightOverlay();
        switch (kind)
        {
            case CursorSpotlightActionKind.Toggle:
                _ = _cursorSpotlight.Toggle();
                break;
            case CursorSpotlightActionKind.CycleStyle:
                _ = _cursorSpotlight.CycleStyle();
                break;
            case CursorSpotlightActionKind.IncreaseRadius:
                _ = _cursorSpotlight.StepRadius(CursorSpotlightMetrics.RadiusStepPx);
                break;
            case CursorSpotlightActionKind.DecreaseRadius:
                _ = _cursorSpotlight.StepRadius(-CursorSpotlightMetrics.RadiusStepPx);
                break;
        }
        ((IActionHost)this).SetActionStatus(_cursorSpotlight.Summary);
    }

    private void DisposeCursorSpotlight()
    {
        _cursorSpotlight?.Dispose();
        _cursorSpotlight = null;
    }
}
