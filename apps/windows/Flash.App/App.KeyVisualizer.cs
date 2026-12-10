using Flash.App.Display;
using Flash.App.Platform;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Privacy-first Keystroke and Shortcut Visualizer HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private Win32KeyVisualizerOverlay? _keyVisualizer;

    private void AppendKeyVisualizerActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(KeyVisualizerAction.CreateRowActions());
    }

    private bool TryRunKeyVisualizerShortcut(Shortcut shortcut)
    {
        var toggle = KeyVisualizerAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunKeyVisualizerAction(KeyVisualizerActionKind.Toggle);
        return true;
    }

    private bool TryRunKeyVisualizerAction(RowAction action)
    {
        if (KeyVisualizerAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunKeyVisualizerAction(kind);
        return true;
    }

    private void RunKeyVisualizerAction(KeyVisualizerActionKind kind)
    {
        // The shield asks the automation thread the snippet expansion also uses; it is made on first need.
        _uia ??= new UiaThread();
        _keyVisualizer ??= new Win32KeyVisualizerOverlay(new UiaFocusProbe(_uia));
        switch (kind)
        {
            case KeyVisualizerActionKind.Toggle:
                _ = _keyVisualizer.Toggle();
                break;
            case KeyVisualizerActionKind.ToggleMode:
                _ = _keyVisualizer.ToggleMode();
                break;
        }
        ((IActionHost)this).SetActionStatus(_keyVisualizer.Summary);
    }

    private void DisposeKeyVisualizer()
    {
        _keyVisualizer?.Dispose();
        _keyVisualizer = null;
    }
}
