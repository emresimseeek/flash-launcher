using Flash.App.Display;
using Flash.Core;
using Flash.Kit.Actions;
using Flash.Kit.Display;
using Flash.Kit.Windowing;

namespace Flash.App;

/// <summary>Collapsible Quick-Tools Tray Organizer and Auto-Hide Strip HUD wiring and shutdown cleanup.</summary>
public partial class App
{
    private TrayOrganizerController? _trayOrganizer;

    private void AppendTrayOrganizerActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> baseActions)
    {
        if (_session is null || !WindowPinOpacityAction.IsEligibleWindowRow(row.Kind, _session.Scope))
        {
            return;
        }
        extended ??= new List<RowAction>(baseActions);
        extended.AddRange(TrayOrganizerAction.CreateRowActions());
    }

    private bool TryRunTrayOrganizerShortcut(Shortcut shortcut)
    {
        if (TrayOrganizerAction.ToggleShortcut != shortcut)
        {
            return false;
        }
        RunTrayOrganizerAction(TrayOrganizerActionKind.ToggleHud);
        return true;
    }

    private bool TryRunTrayOrganizerAction(RowAction action)
    {
        if (TrayOrganizerAction.Match(action) is not { } kind)
        {
            return false;
        }
        HideActionsPanel();
        RunTrayOrganizerAction(kind);
        return true;
    }

    private void RunTrayOrganizerAction(TrayOrganizerActionKind kind)
    {
        _trayOrganizer ??= new TrayOrganizerController(
            CreateTrayOrganizerStore(),
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line),
            LaunchTrayOrganizerTool);
        switch (kind)
        {
            case TrayOrganizerActionKind.ToggleHud:
                _trayOrganizer.ToggleHud();
                break;
            case TrayOrganizerActionKind.ToggleStripEnabled:
                _trayOrganizer.ToggleStripEnabled();
                break;
            case TrayOrganizerActionKind.ToggleExpandCollapse:
                _trayOrganizer.ToggleExpandCollapse();
                break;
        }
    }

    private void LaunchTrayOrganizerTool(TrayQuickToolKind tool)
    {
        switch (tool)
        {
            case TrayQuickToolKind.AudioMixer:
                RunAudioMixerAction(AudioMixerActionKind.ToggleHud);
                break;
            case TrayQuickToolKind.MonitorBrightness:
                RunMonitorBrightnessAction(MonitorBrightnessActionKind.ToggleHud);
                break;
            case TrayQuickToolKind.MicMute:
                ToggleMicMute();
                break;
            case TrayQuickToolKind.VisualSwitcher:
                RunVisualSwitcherAction(VisualSwitcherActionKind.ToggleOverlay);
                break;
            case TrayQuickToolKind.FileLocksmith:
                RunFileLocksmithAction(FileLocksmithActionKind.ToggleHud);
                break;
            case TrayQuickToolKind.ColorLoupe:
                RunColorLoupeAction(ColorLoupeActionKind.Toggle);
                break;
            case TrayQuickToolKind.BatteryHealth:
                RunBatteryHealthAction(BatteryHealthActionKind.ToggleHud);
                break;
            case TrayQuickToolKind.CameraMirror:
                RunCameraMirrorAction(CameraMirrorActionKind.ToggleHud);
                break;
            case TrayQuickToolKind.TrayMonitor:
                ToggleTrayMonitor();
                break;
            case TrayQuickToolKind.QuickChecklist:
                RunQuickChecklistAction(QuickChecklistActionKind.ToggleHud);
                break;
        }
    }

    private ITrayOrganizerStore CreateTrayOrganizerStore() =>
        Program.Switches.MemoryStores
            ? new InMemoryTrayOrganizerStore()
            : new FileTrayOrganizerStore(Path.Combine(_paths.Data, "tray-organizer.json"));

    private void RestoreTrayOrganizerOnStartup()
    {
        if (_trayOrganizer is not null || Program.Switches.MemoryStores)
        {
            return;
        }
        var path = Path.Combine(_paths.Data, "tray-organizer.json");
        if (!File.Exists(path))
        {
            return;
        }
        var store = new FileTrayOrganizerStore(path);
        var config = store.Load();
        if (!config.IsEnabled)
        {
            return;
        }
        _trayOrganizer = new TrayOrganizerController(
            store,
            Appearance,
            line => ((IActionHost)this).SetActionStatus(line),
            LaunchTrayOrganizerTool);
    }

    private void ApplyTrayOrganizerAppearance(string? appearance) =>
        _trayOrganizer?.ApplyAppearance(appearance);

    private void DisposeTrayOrganizer()
    {
        _trayOrganizer?.Dispose();
        _trayOrganizer = null;
    }
}
