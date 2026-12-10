using Flash.App.SnapZones;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.SnapZones;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Custom Snap Zones overlay action wiring and shutdown cleanup.</summary>
public partial class App
{
    private SnapZonesController? _snapZones;

    private void AppendSnapZonesAction(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.Add(SnapZonesAction.CreateRowAction());
    }

    private bool TryRunSnapZonesShortcut(Shortcut shortcut)
    {
        if (shortcut != SnapZonesAction.CreateRowAction().Shortcut)
        {
            return false;
        }
        OpenSnapZones();
        return true;
    }

    private bool TryRunSnapZonesAction(RowAction action)
    {
        if (!SnapZonesAction.IsMatch(action))
        {
            return false;
        }
        HideActionsPanel();
        OpenSnapZones();
        return true;
    }

    private void OpenSnapZones()
    {
        nint targetHwnd = 0;
        if (TryResolveSelectedWindowHandle(out var selectedHwnd))
        {
            targetHwnd = selectedHwnd;
        }
        ((IActionHost)this).HideForAction();
        _snapZones ??= new SnapZonesController(
            _paths.Data,
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        _snapZones.Show(targetHwnd);
    }

    private void ApplySnapZonesAppearance(string? appearance) =>
        _snapZones?.ApplyAppearance(appearance);

    private void CloseSnapZones()
    {
        _snapZones?.Close();
        _snapZones = null;
    }
}
