using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>External DDC/CI and Per-Display Monitor Brightness HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private MonitorBrightnessController? _monitorBrightness;

    private void AppendMonitorBrightnessActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(MonitorBrightnessAction.CreateRowActions());
    }

    private bool TryRunMonitorBrightnessShortcut(Shortcut shortcut)
    {
        if (MonitorBrightnessAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunMonitorBrightnessAction(MonitorBrightnessActionKind.ToggleHud);
        return true;
    }

    private bool TryRunMonitorBrightnessAction(RowAction action)
    {
        if (MonitorBrightnessAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunMonitorBrightnessAction(kind);
        return true;
    }

    private void RunMonitorBrightnessAction(MonitorBrightnessActionKind kind)
    {
        _monitorBrightness ??= new MonitorBrightnessController(
            CreateMonitorBrightnessStore(),
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case MonitorBrightnessActionKind.ToggleHud:
                _monitorBrightness.ToggleHud();
                break;
            case MonitorBrightnessActionKind.ResetAll100:
                _monitorBrightness.ResetAll();
                break;
            case MonitorBrightnessActionKind.PresetEvening:
                _monitorBrightness.ApplyPreset(MonitorBrightnessPreset.Evening60);
                break;
        }
    }

    private IMonitorBrightnessStore CreateMonitorBrightnessStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryMonitorBrightnessStore()
            : new FileMonitorBrightnessStore(Path.Combine(_paths.Data, "monitor-brightness.json"));

    private void OnMonitorBrightnessDisplayChanged() =>
        _monitorBrightness?.OnDisplayChanged();

    private void ApplyMonitorBrightnessAppearance(string? appearance) =>
        _monitorBrightness?.ApplyAppearance(appearance);

    private void DisposeMonitorBrightness()
    {
        _monitorBrightness?.Dispose();
        _monitorBrightness = null;
    }
}
