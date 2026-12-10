using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Clean Keyboard Lock action wiring, shortcut dispatch, and forced shutdown unlock.</summary>
public partial class App
{
    private Win32CleanKeyboardOverlay? _cleanKeyboard;

    private void AppendCleanKeyboardActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(CleanKeyboardAction.CreateRowActions());
    }

    private bool TryRunCleanKeyboardShortcut(Shortcut shortcut)
    {
        var toggle = CleanKeyboardAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunCleanKeyboardAction(CleanKeyboardActionKind.Toggle60s);
        return true;
    }

    private bool TryRunCleanKeyboardAction(RowAction action)
    {
        if (CleanKeyboardAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunCleanKeyboardAction(kind);
        return true;
    }

    private void RunCleanKeyboardAction(CleanKeyboardActionKind kind)
    {
        _cleanKeyboard ??= new Win32CleanKeyboardOverlay(
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case CleanKeyboardActionKind.Toggle60s:
                _ = _cleanKeyboard.Toggle(60);
                break;
            case CleanKeyboardActionKind.Lock30s:
                _ = _cleanKeyboard.Engage(30);
                break;
            case CleanKeyboardActionKind.Lock120s:
                _ = _cleanKeyboard.Engage(120);
                break;
        }
    }

    private void DisposeCleanKeyboard()
    {
        _cleanKeyboard?.Dispose();
        _cleanKeyboard = null;
    }
}
