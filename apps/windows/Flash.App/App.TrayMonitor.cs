using Flash.App.SystemMonitor;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.SystemMonitor;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Mini System Monitor floating pill action wiring and shutdown cleanup.</summary>
public partial class App
{
    private TrayMonitorController? _trayMonitor;

    private void AppendTrayMonitorAction(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null)
        {
            return;
        }
        if (_session.Scope != SearchScope.Monitor
            && !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.Add(TrayMonitorAction.CreateRowAction());
    }

    private bool TryRunTrayMonitorShortcut(Shortcut shortcut)
    {
        if (shortcut != TrayMonitorAction.CreateRowAction().Shortcut)
        {
            return false;
        }
        ToggleTrayMonitor();
        return true;
    }

    private bool TryRunTrayMonitorAction(RowAction action)
    {
        if (!TrayMonitorAction.IsMatch(action))
        {
            return false;
        }
        HideActionsPanel();
        ToggleTrayMonitor();
        return true;
    }

    private void ToggleTrayMonitor()
    {
        _trayMonitor ??= new TrayMonitorController(Appearance);
        var enabled = _trayMonitor.Toggle();
        ((IActionHost)this).SetActionStatus(enabled ? "Mini System Monitor on" : "Mini System Monitor off");
    }

    private void ApplyTrayMonitorAppearance(string? appearance) =>
        _trayMonitor?.ApplyAppearance(appearance);

    private void CloseTrayMonitor()
    {
        _trayMonitor?.Close();
        _trayMonitor = null;
    }
}
