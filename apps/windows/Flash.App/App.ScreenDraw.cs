using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Live Screen Annotation &amp; Quick Drawing Overlay wiring, shortcut dispatch, and shutdown cleanup.</summary>
public partial class App
{
    private Win32ScreenDrawOverlay? _screenDraw;

    private void AppendScreenDrawActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(ScreenDrawAction.CreateRowActions());
    }

    private bool TryRunScreenDrawShortcut(Shortcut shortcut)
    {
        var toggle = ScreenDrawAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunScreenDrawAction();
        return true;
    }

    private bool TryRunScreenDrawAction(RowAction action)
    {
        if (ScreenDrawAction.Match(action) is null)
        {
            return false;
        }
        HideActionsPanel();
        RunScreenDrawAction();
        return true;
    }

    private void RunScreenDrawAction()
    {
        _screenDraw ??= new Win32ScreenDrawOverlay(
            line => ((IActionHost)this).SetActionStatus(line));
        _ = _screenDraw.Toggle();
    }

    private void DisposeScreenDraw()
    {
        _screenDraw?.Dispose();
        _screenDraw = null;
    }
}
