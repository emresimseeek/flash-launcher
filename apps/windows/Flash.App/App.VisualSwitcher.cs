using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Visual Window Switcher (AltTab Card Overlay) host wiring and shutdown cleanup.</summary>
public partial class App
{
    private VisualSwitcherController? _visualSwitcher;

    private void AppendVisualSwitcherActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(VisualSwitcherAction.CreateRowActions());
    }

    private bool TryRunVisualSwitcherShortcut(Shortcut shortcut)
    {
        if (VisualSwitcherAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunVisualSwitcherAction(VisualSwitcherActionKind.ToggleOverlay);
        return true;
    }

    private bool TryRunVisualSwitcherAction(RowAction action)
    {
        if (VisualSwitcherAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunVisualSwitcherAction(kind);
        return true;
    }

    private void RunVisualSwitcherAction(VisualSwitcherActionKind kind)
    {
        _visualSwitcher ??= new VisualSwitcherController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case VisualSwitcherActionKind.ToggleOverlay:
                _visualSwitcher.ToggleOverlay();
                break;
            case VisualSwitcherActionKind.NextWindow:
                _visualSwitcher.OpenNextWindow();
                break;
        }
    }

    private void ApplyVisualSwitcherAppearance(string? appearance) =>
        _visualSwitcher?.ApplyAppearance(appearance);

    private void DisposeVisualSwitcher()
    {
        _visualSwitcher?.Dispose();
        _visualSwitcher = null;
    }
}
