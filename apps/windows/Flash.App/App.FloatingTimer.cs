using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Always-on-top Floating Timer and Stopwatch Pill HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private FloatingTimerController? _floatingTimer;

    private void AppendFloatingTimerActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(FloatingTimerAction.CreateRowActions());
    }

    private bool TryRunFloatingTimerShortcut(Shortcut shortcut)
    {
        var toggle = FloatingTimerAction.CreateRowActions()[0];
        if (toggle.Shortcut != shortcut)
        {
            return false;
        }
        RunFloatingTimerAction(FloatingTimerActionKind.ToggleHud);
        return true;
    }

    private bool TryRunFloatingTimerAction(RowAction action)
    {
        if (FloatingTimerAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunFloatingTimerAction(kind);
        return true;
    }

    private void RunFloatingTimerAction(FloatingTimerActionKind kind)
    {
        if (_floatingTimer is null)
        {
            _floatingTimer = new FloatingTimerController(
                Appearance,
                line => ((IActionHost)this).SetActionStatus(line));
            _floatingTimer.Changed += OnShellTimerChanged;
        }
        switch (kind)
        {
            case FloatingTimerActionKind.ToggleHud:
                _floatingTimer.ToggleHud();
                break;
            case FloatingTimerActionKind.Focus25:
                _floatingTimer.StartPreset(1_500, "Focus 25m");
                break;
            case FloatingTimerActionKind.Break5:
                _floatingTimer.StartPreset(300, "Break 5m");
                break;
            case FloatingTimerActionKind.Sprint15:
                _floatingTimer.StartPreset(900, "Sprint 15m");
                break;
            case FloatingTimerActionKind.Deep45:
                _floatingTimer.StartPreset(2_700, "Deep 45m");
                break;
            case FloatingTimerActionKind.Stopwatch:
                _floatingTimer.StartStopwatch();
                break;
        }
    }

    private void ApplyFloatingTimerAppearance(string? appearance) =>
        _floatingTimer?.ApplyAppearance(appearance);

    private void DisposeFloatingTimer()
    {
        _floatingTimer?.Dispose();
        _floatingTimer = null;
    }
}
