using Flash.App.ScreenRuler;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.ScreenRuler;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Screen Ruler overlay action wiring and shutdown cleanup.</summary>
public partial class App
{
    private ScreenRulerController? _screenRuler;

    private void AppendScreenRulerAction(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null)
        {
            return;
        }
        if (!WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope)
            && row.Kind != RecordKinds.Screenshot)
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.Add(ScreenRulerAction.CreateRowAction());
    }

    private bool TryRunScreenRulerShortcut(Shortcut shortcut)
    {
        if (shortcut != ScreenRulerAction.CreateRowAction().Shortcut)
        {
            return false;
        }
        OpenScreenRuler();
        return true;
    }

    private bool TryRunScreenRulerAction(RowAction action)
    {
        if (!ScreenRulerAction.IsMatch(action))
        {
            return false;
        }
        HideActionsPanel();
        OpenScreenRuler();
        return true;
    }

    private void OpenScreenRuler()
    {
        ((IActionHost)this).HideForAction();
        _screenRuler ??= new ScreenRulerController(
            Appearance,
            text => ((IActionPerformers)this).CopyText(text, _ => { }));
        _screenRuler.Show();
    }

    private void ApplyScreenRulerAppearance(string? appearance) =>
        _screenRuler?.ApplyAppearance(appearance);

    private void CloseScreenRuler()
    {
        _screenRuler?.Close();
        _screenRuler = null;
    }
}
