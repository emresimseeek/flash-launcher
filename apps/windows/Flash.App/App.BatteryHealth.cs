using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Battery Health, Capacity, and Charge-Target Alert HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private BatteryHealthController? _batteryHealth;

    private void AppendBatteryHealthActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(BatteryHealthAction.CreateRowActions());
    }

    private bool TryRunBatteryHealthShortcut(Shortcut shortcut)
    {
        if (BatteryHealthAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunBatteryHealthAction(BatteryHealthActionKind.ToggleHud);
        return true;
    }

    private bool TryRunBatteryHealthAction(RowAction action)
    {
        if (BatteryHealthAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunBatteryHealthAction(kind);
        return true;
    }

    private void RunBatteryHealthAction(BatteryHealthActionKind kind)
    {
        _batteryHealth ??= new BatteryHealthController(
            CreateBatteryHealthStore(),
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case BatteryHealthActionKind.ToggleHud:
                _batteryHealth.ToggleHud();
                break;
            case BatteryHealthActionKind.RefreshNow:
                _batteryHealth.RefreshNow();
                break;
            case BatteryHealthActionKind.SetTarget80:
                _batteryHealth.SetChargeTarget(BatteryChargeTarget.Pct80);
                break;
            case BatteryHealthActionKind.DisableTarget:
                _batteryHealth.SetChargeTarget(BatteryChargeTarget.Off);
                break;
        }
    }

    private IBatteryHealthStore CreateBatteryHealthStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryBatteryHealthStore()
            : new FileBatteryHealthStore(Path.Combine(_paths.Data, "battery-health.json"));

    private void RestoreBatteryHealthOnStartup()
    {
        if (_batteryHealth is not null || Program.Switches.MemoryStores)
        {
            return;
        }
        var path = Path.Combine(_paths.Data, "battery-health.json");
        if (!File.Exists(path))
        {
            return;
        }
        var store = new FileBatteryHealthStore(path);
        var config = store.Load();
        if (config.ChargeTarget == BatteryChargeTarget.Off)
        {
            return;
        }
        _batteryHealth = new BatteryHealthController(
            store,
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
    }

    private void ApplyBatteryHealthAppearance(string? appearance) =>
        _batteryHealth?.ApplyAppearance(appearance);

    private void DisposeBatteryHealth()
    {
        _batteryHealth?.Dispose();
        _batteryHealth = null;
    }
}
