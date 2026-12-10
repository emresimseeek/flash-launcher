using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Bluetooth Audio Quick-Connect and Battery HUD host wiring and shutdown cleanup.</summary>
public partial class App
{
    private BluetoothHudController? _bluetoothHud;

    private void AppendBluetoothHudActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(BluetoothHudAction.CreateRowActions());
    }

    private bool TryRunBluetoothHudShortcut(Shortcut shortcut)
    {
        if (BluetoothHudAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunBluetoothHudAction(BluetoothHudActionKind.ToggleHud);
        return true;
    }

    private bool TryRunBluetoothHudAction(RowAction action)
    {
        if (BluetoothHudAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunBluetoothHudAction(kind);
        return true;
    }

    private void RunBluetoothHudAction(BluetoothHudActionKind kind)
    {
        _bluetoothHud ??= new BluetoothHudController(
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line));
        switch (kind)
        {
            case BluetoothHudActionKind.ToggleHud:
                _bluetoothHud.ToggleHud();
                break;
            case BluetoothHudActionKind.RefreshDevices:
                _bluetoothHud.RefreshNow();
                break;
            case BluetoothHudActionKind.FilterAudio:
                _bluetoothHud.ShowAudioOnly();
                break;
        }
    }

    private void ApplyBluetoothHudAppearance(string? appearance) =>
        _bluetoothHud?.ApplyAppearance(appearance);

    private void DisposeBluetoothHud()
    {
        _bluetoothHud?.Dispose();
        _bluetoothHud = null;
    }
}
