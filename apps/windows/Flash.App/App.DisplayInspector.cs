using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Multi-Monitor Display Inspector and Window Teleport HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private DisplayInspectorController? _displayInspector;

    private void AppendDisplayInspectorActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(DisplayInspectorAction.CreateRowActions());
    }

    private bool TryRunDisplayInspectorShortcut(Shortcut shortcut)
    {
        var toggle = DisplayInspectorAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunDisplayInspectorAction(DisplayInspectorActionKind.ToggleHud);
        return true;
    }

    private bool TryRunDisplayInspectorAction(RowAction action)
    {
        if (DisplayInspectorAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunDisplayInspectorAction(kind);
        return true;
    }

    private void RunDisplayInspectorAction(DisplayInspectorActionKind kind)
    {
        _displayInspector ??= new DisplayInspectorController(
            Appearance,
            text => ((IActionPerformers)this).CopyText(text, _ => { }),
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case DisplayInspectorActionKind.ToggleHud:
                _displayInspector.ToggleHud();
                break;
            case DisplayInspectorActionKind.SendToNextDisplay:
                _displayInspector.SendActiveToNextDisplay();
                break;
            case DisplayInspectorActionKind.CopySpecs:
                _displayInspector.CopySpecs();
                break;
        }
    }

    private void ApplyDisplayInspectorAppearance(string? appearance) =>
        _displayInspector?.ApplyAppearance(appearance);

    private void DisposeDisplayInspector()
    {
        _displayInspector?.Dispose();
        _displayInspector = null;
    }
}
