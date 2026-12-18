using Flash.App.FileShelf;
using Flash.Kit.Actions;
using Flash.Kit.Audio;
using Flash.Kit.Display;
using Flash.Kit.FocusDim;
using Flash.Kit.Support;

namespace Flash.App;

public partial class App
{
    void IActionPerformers.StartQuickCapture(bool isInstantCopy) => StartQuickCapture(isInstantCopy);

    void IActionPerformers.RunHostTool(string name)
    {
        if (name.StartsWith(CustomAiCommandPrefix, StringComparison.Ordinal))
        {
            RunCustomAiCommand(name[CustomAiCommandPrefix.Length..]);
            return;
        }
        switch (name)
        {
            case "screen_recorder":
                RunScreenRecorderAction(ScreenRecorderActionKind.ToggleHud);
                break;
            case "screen_ruler":
                OpenScreenRuler();
                break;
            case "screen_draw":
                RunScreenDrawAction();
                break;
            case "pin_overlay":
                ((IActionHost)this).ShowScope(Flash.Core.SearchScope.Screenshots, openPanel: true);
                break;
            case "camera_mirror":
                RunCameraMirrorAction(CameraMirrorActionKind.ToggleHud);
                break;
            case "file_shelf":
                _fileShelf ??= new FileShelfController(
                    Appearance,
                    text => ((IActionPerformers)this).CopyText(text, _ => { }),
                    path => ((IActionPerformers)this).RevealFile(path));
                _fileShelf.Toggle();
                break;
            case "audio_mixer":
                RunAudioMixerAction(AudioMixerActionKind.ToggleHud);
                break;
            case "screen_ocr":
                StartScreenOcr();
                break;
            case "game_mode_guard":
                ToggleGameModeGuard();
                break;
            case "space_quick_look":
                ToggleSpaceQuickLook();
                break;
            case "flash_island":
                ToggleFlashIsland();
                break;
            case "flash_top_bar":
                ToggleFlashTopBar();
                break;
            case "flash_dock":
                ToggleFlashDock();
                break;
            case "monitor_brightness":
                RunMonitorBrightnessAction(MonitorBrightnessActionKind.ToggleHud);
                break;
            case "night_dim":
                RunNightDimAction(NightDimActionKind.Toggle);
                break;
            case "bluetooth_hud":
                RunBluetoothHudAction(BluetoothHudActionKind.ToggleHud);
                break;
            case "battery_health":
                RunBatteryHealthAction(BatteryHealthActionKind.ToggleHud);
                break;
            case "video_tools":
                RunVideoToolsAction(VideoToolsActionKind.ToggleHud);
                break;
            case "cursor_spotlight":
                RunCursorSpotlightAction(CursorSpotlightActionKind.Toggle);
                break;
            case "key_visualizer":
                RunKeyVisualizerAction(KeyVisualizerActionKind.Toggle);
                break;
            case "teleprompter":
                RunTeleprompterAction(TeleprompterActionKind.ToggleHud);
                break;
            case "ambient_noise":
                RunAmbientNoiseAction(AmbientNoiseActionKind.OpenMixer);
                break;
            case "world_clock":
                RunWorldClockAction(WorldClockActionKind.ToggleStrip);
                break;
            case "quick_checklist":
                RunQuickChecklistAction(QuickChecklistActionKind.ToggleHud);
                break;
            case "auto_theme":
                RunAutoThemeAction(AutoThemeActionKind.OpenHud);
                break;
            case "visual_switcher":
                RunVisualSwitcherAction(VisualSwitcherActionKind.ToggleOverlay);
                break;
            case "file_locksmith":
                RunFileLocksmithAction(FileLocksmithActionKind.ToggleHud);
                break;
            case "menubar_organizer":
                RunTrayOrganizerAction(TrayOrganizerActionKind.ToggleHud);
                break;
            case "menubar_monitor":
                ToggleTrayMonitor();
                break;
            case "voice_note":
                RunVoiceNoteAction(VoiceNoteActionKind.ToggleHud);
                break;
            case "read_aloud":
                _ = SpeakSelectedRowText();
                break;
            case "snap_zones":
                OpenSnapZones();
                break;
            case "focus_dim":
                RunFocusDimAction(FocusDimActionKind.Toggle);
                break;
            case "break_curtain":
                RunBreakCurtainAction(BreakCurtainActionKind.StartCalmBreak);
                break;
            case "floating_timer":
                RunFloatingTimerAction(FloatingTimerActionKind.ToggleHud);
                break;
            case "display_inspector":
                RunDisplayInspectorAction(DisplayInspectorActionKind.ToggleHud);
                break;
            case "mic_mute":
                ToggleMicMute();
                break;
            case "color_loupe":
                RunColorLoupeAction(ColorLoupeActionKind.Toggle);
                break;
            case "dictate" or "dictate_to_note" or "dictation_history" or "dictation_vocabulary":
                RunDictationCommand(name);
                break;
            case "ai_quick" or "ai_chat" or "ai_commands" or "ai_quick_fix" or "ai_models" or "ai_dictate"
                or "ai_improve_writing" or "ai_summarize" or "ai_explain" or "ai_find_bugs" or "ai_translate"
                or "ai_professional_tone" or "ai_friendly_tone" or "ai_make_concise" or "ai_selection_palette":
                RunAiCommand(name);
                break;
            case "mcp_hub" or "mcp_toggle_gateway" or "mcp_sync_clients" or "mcp_watch"
                or "mcp_acl" or "mcp_doctor" or "mcp_add_server" or "mcp_settings":
                RunMcpCommand(name);
                break;
            case "studio_themes" or "studio_widgets" or "studio_e2ee_settings":
                RunStudioCommand(name);
                break;
            case "sparks_open" or "sparks_new" or "sparks_automations" or "sparks_mcp":
                RunSparksCommand(name);
                break;
            case "migrator_open":
                OpenSettingsWindow(new Flash.Kit.Settings.SettingsTarget(
                    Flash.Kit.Settings.SettingsTarget.AdvancedPage,
                    "migrator",
                    Flash.Kit.Settings.SettingsFocus.Plugin));
                break;
            default:
                AppLog.Info("flash command not known");
                break;
        }
    }
}
