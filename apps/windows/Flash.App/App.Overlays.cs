using Flash.Core;

namespace Flash.App;

/// <summary>Centralized lifecycle, appearance, shortcut, and actions-panel dispatch for Windows native overlays and HUDs.</summary>
public partial class App
{
    private void StartSavedOverlays()
    {
        if (_quitting || Program.Switches.MemoryStores)
        {
            return;
        }
        RestoreAutoThemeOnStartup();
        RestoreBatteryHealthOnStartup();
        RestoreTrayOrganizerOnStartup();
    }

    private void OnOverlaySessionLocked()
    {
        OnScreenRecorderSessionLocked();
    }

    private void OnOverlayDisplayChanged()
    {
        OnMonitorBrightnessDisplayChanged();
        OnDesktopShellDisplayChanged();
    }

    private void ApplyOverlayAppearances(string? appearance)
    {
        ApplyDesktopShellAppearance(appearance);
        ApplyScreenRulerAppearance(appearance);
        ApplyFilePeekAppearance(appearance);
        ApplySnapZonesAppearance(appearance);
        ApplyTrayMonitorAppearance(appearance);
        ApplyMicMuteAppearance(appearance);
        ApplyReadAloudAppearance(appearance);
        ApplyFloatingTimerAppearance(appearance);
        ApplyDisplayInspectorAppearance(appearance);
        ApplyTeleprompterAppearance(appearance);
        ApplyAmbientNoiseAppearance(appearance);
        ApplyWorldClockAppearance(appearance);
        ApplyQuickChecklistAppearance(appearance);
        ApplyAutoThemeAppearance(appearance);
        ApplyBluetoothHudAppearance(appearance);
        ApplyVideoToolsAppearance(appearance);
        ApplyBatteryHealthAppearance(appearance);
        ApplyCameraMirrorAppearance(appearance);
        ApplyVisualSwitcherAppearance(appearance);
        ApplyFileLocksmithAppearance(appearance);
        ApplyAudioMixerAppearance(appearance);
        ApplyMonitorBrightnessAppearance(appearance);
        ApplyTrayOrganizerAppearance(appearance);
        ApplyScrollStitcherAppearance(appearance);
        ApplyScreenRecorderAppearance(appearance);
        ApplyVoiceNoteAppearance(appearance);
        ApplyNotesAppearance(appearance);
        ApplyDictationAppearance(appearance);
        ApplyAiAppearance(appearance);
        ApplyMcpAppearance(appearance);
    }

    private void DisposeAllOverlays()
    {
        DisposeMcp();
        DisposeBrowserExtension();
        DisposeAi();
        DisposeDictation();
        RestoreWindowPinOpacity();
        DisposeFocusDimmer();
        CloseScreenRuler();
        CloseFilePeek();
        CloseSnapZones();
        CloseTrayMonitor();
        CloseMicMute();
        DisposeReadAloud();
        DisposeNightDim();
        DisposeCursorSpotlight();
        DisposeColorLoupe();
        DisposeQuickCapture();
        DisposeFloatingTimer();
        DisposeKeyVisualizer();
        DisposeDisplayInspector();
        DisposeCleanKeyboard();
        DisposeBreakCurtain();
        DisposeTeleprompter();
        DisposeScreenDraw();
        DisposeAmbientNoise();
        DisposeWorldClock();
        DisposeQuickChecklist();
        DisposeAutoTheme();
        DisposeBluetoothHud();
        DisposeVideoTools();
        DisposeBatteryHealth();
        DisposeCameraMirror();
        DisposeVisualSwitcher();
        DisposeFileLocksmith();
        DisposeAudioMixer();
        DisposeMonitorBrightness();
        DisposeSpaceQuickLook();
        DisposeDesktopShell();
        DisposeGameModeGuard();
        EndMenuItems();
        CancelWindowLayoutRestore();
        DisposeTrayOrganizer();
        DisposeScrollStitcher();
        DisposeScreenRecorder();
        DisposeVoiceNote();
        DisposeNotes();
        DisposeWebPanel();
    }

    private bool TryRunOverlayShortcut(Shortcut shortcut) =>
        TryRunWindowOpacityShortcut(shortcut)
        || TryRunFocusDimShortcut(shortcut)
        || TryRunScreenRulerShortcut(shortcut)
        || TryRunFilePeekShortcut(shortcut)
        || TryRunSnapZonesShortcut(shortcut)
        || TryRunTrayMonitorShortcut(shortcut)
        || TryRunMicMuteShortcut(shortcut)
        || TryRunReadAloudShortcut(shortcut)
        || TryRunNightDimShortcut(shortcut)
        || TryRunCursorSpotlightShortcut(shortcut)
        || TryRunColorLoupeShortcut(shortcut)
        || TryRunFloatingTimerShortcut(shortcut)
        || TryRunKeyVisualizerShortcut(shortcut)
        || TryRunDisplayInspectorShortcut(shortcut)
        || TryRunCleanKeyboardShortcut(shortcut)
        || TryRunBreakCurtainShortcut(shortcut)
        || TryRunTeleprompterShortcut(shortcut)
        || TryRunScreenDrawShortcut(shortcut)
        || TryRunAmbientNoiseShortcut(shortcut)
        || TryRunWorldClockShortcut(shortcut)
        || TryRunQuickChecklistShortcut(shortcut)
        || TryRunAutoThemeShortcut(shortcut)
        || TryRunBluetoothHudShortcut(shortcut)
        || TryRunVideoToolsShortcut(shortcut)
        || TryRunBatteryHealthShortcut(shortcut)
        || TryRunCameraMirrorShortcut(shortcut)
        || TryRunVisualSwitcherShortcut(shortcut)
        || TryRunFileLocksmithShortcut(shortcut)
        || TryRunAudioMixerShortcut(shortcut)
        || TryRunMonitorBrightnessShortcut(shortcut)
        || TryRunTrayOrganizerShortcut(shortcut)
        || TryRunScrollStitcherShortcut(shortcut)
        || TryRunScreenRecorderShortcut(shortcut)
        || TryRunVoiceNoteShortcut(shortcut)
        || TryRunMediaControllerShortcut(shortcut);

    private void AppendOverlayActions(
        ResultRecord row,
        ref List<RowAction>? extended,
        IReadOnlyList<RowAction> actions)
    {
        AppendWindowOpacityActions(row, ref extended, actions);
        AppendFocusDimActions(row, ref extended, actions);
        AppendScreenRulerAction(row, ref extended, actions);
        AppendFilePeekAction(row, ref extended, actions);
        AppendSnapZonesAction(row, ref extended, actions);
        AppendTrayMonitorAction(row, ref extended, actions);
        AppendMicMuteAction(row, ref extended, actions);
        AppendReadAloudActions(row, ref extended, actions);
        AppendNightDimActions(row, ref extended, actions);
        AppendCursorSpotlightActions(row, ref extended, actions);
        AppendColorLoupeActions(row, ref extended, actions);
        AppendFloatingTimerActions(row, ref extended, actions);
        AppendKeyVisualizerActions(row, ref extended, actions);
        AppendDisplayInspectorActions(row, ref extended, actions);
        AppendCleanKeyboardActions(row, ref extended, actions);
        AppendBreakCurtainActions(row, ref extended, actions);
        AppendTeleprompterActions(row, ref extended, actions);
        AppendScreenDrawActions(row, ref extended, actions);
        AppendAmbientNoiseActions(row, ref extended, actions);
        AppendWorldClockActions(row, ref extended, actions);
        AppendQuickChecklistActions(row, ref extended, actions);
        AppendAutoThemeActions(row, ref extended, actions);
        AppendBluetoothHudActions(row, ref extended, actions);
        AppendVideoToolsActions(row, ref extended, actions);
        AppendBatteryHealthActions(row, ref extended, actions);
        AppendCameraMirrorActions(row, ref extended, actions);
        AppendVisualSwitcherActions(row, ref extended, actions);
        AppendFileLocksmithActions(row, ref extended, actions);
        AppendAudioMixerActions(row, ref extended, actions);
        AppendMonitorBrightnessActions(row, ref extended, actions);
        AppendTrayOrganizerActions(row, ref extended, actions);
        AppendScrollStitcherActions(row, ref extended, actions);
        AppendScreenRecorderActions(row, ref extended, actions);
        AppendVoiceNoteActions(row, ref extended, actions);
        AppendMediaControllerActions(ref extended);
    }

    private bool TryRunOverlayAction(RowAction action) =>
        TryRunWindowOpacityAction(action)
        || TryRunFocusDimAction(action)
        || TryRunScreenRulerAction(action)
        || TryRunFilePeekAction(action)
        || TryRunSnapZonesAction(action)
        || TryRunTrayMonitorAction(action)
        || TryRunMicMuteAction(action)
        || TryRunReadAloudAction(action)
        || TryRunNightDimAction(action)
        || TryRunCursorSpotlightAction(action)
        || TryRunColorLoupeAction(action)
        || TryRunFloatingTimerAction(action)
        || TryRunKeyVisualizerAction(action)
        || TryRunDisplayInspectorAction(action)
        || TryRunCleanKeyboardAction(action)
        || TryRunBreakCurtainAction(action)
        || TryRunTeleprompterAction(action)
        || TryRunScreenDrawAction(action)
        || TryRunAmbientNoiseAction(action)
        || TryRunWorldClockAction(action)
        || TryRunQuickChecklistAction(action)
        || TryRunAutoThemeAction(action)
        || TryRunBluetoothHudAction(action)
        || TryRunVideoToolsAction(action)
        || TryRunBatteryHealthAction(action)
        || TryRunCameraMirrorAction(action)
        || TryRunVisualSwitcherAction(action)
        || TryRunFileLocksmithAction(action)
        || TryRunAudioMixerAction(action)
        || TryRunMonitorBrightnessAction(action)
        || TryRunTrayOrganizerAction(action)
        || TryRunScrollStitcherAction(action)
        || TryRunScreenRecorderAction(action)
        || TryRunVoiceNoteAction(action)
        || TryRunMediaControllerAction(action);
}
