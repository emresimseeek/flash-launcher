import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    func runFlashCommand(_ name: String) {
        switch name {
        case "settings":
            openSettings(.general)
        case "settings:integrations":
            openSettings(.integrations)
        case "files_access":
            openSettings(.files)
        case "app_actions":
            openSettings(.appActions)
        case "whats_new":
            openWhatsNew()
        case "quit":
            services.terminate()
        case "reload_apps":
            discovery?.reloadApps(model: model, log: services.log) { [weak self] in self?.refreshStatus() }
        case "screen_ruler":
            openScreenRuler()
        case "focus_dim":
            toggleFocusDim()
        case "menubar_monitor":
            toggleMenuBarMonitor()
        case "snap_zones":
            openSnapZones()
        case "mic_mute":
            toggleMicMute()
        case "read_aloud":
            readAloudSelectedOrClipboard()
        case "read_aloud_stop":
            stopReadAloud()
        case "night_dim":
            toggleNightDim()
        case "night_dim_reset":
            resetNightDim()
        case "cursor_spotlight":
            toggleCursorSpotlight()
        case "cursor_spotlight_style":
            cycleCursorSpotlightStyle()
        case "floating_timer":
            toggleFloatingTimer()
        case "floating_stopwatch":
            startFloatingStopwatch()
        case "color_loupe":
            toggleColorLoupe()
        case "color_loupe_pick":
            pickColorLoupe()
        case "color_loupe_swap":
            swapColorLoupePair()
        case "display_inspector":
            toggleDisplayInspector()
        case "display_next_window":
            teleportActiveWindowToNextDisplay()
        case "display_copy_specs":
            copyDisplaySpecs()
        case "key_visualizer":
            toggleKeyVisualizer()
        case "key_visualizer_mode":
            toggleKeyVisualizerMode()
        case "break_curtain":
            toggleBreakCurtain()
        case "break_eye_rest":
            startBreakCurtain(preset: .eyeRest20s)
        case "break_stretch":
            startBreakCurtain(preset: .stretch2m)
        case "break_pause":
            startBreakCurtain(preset: .pause5m)
        case "teleprompter":
            toggleTeleprompter()
        case "teleprompter_paste":
            pasteTeleprompterScript()
        case "screen_draw":
            toggleScreenDraw()
        case "ambient_noise":
            toggleAmbientNoisePanel()
        case "ambient_toggle":
            toggleAmbientNoisePlayback()
        case "world_clock":
            toggleWorldClock()
        case "world_clock_copy":
            copyWorldClockTimes()
        case "quick_checklist":
            toggleQuickChecklist()
        case "quick_checklist_copy":
            copyQuickChecklistMarkdown()
        case "quick_checklist_clear_done":
            clearQuickChecklistDone()
        case "auto_theme":
            toggleAutoThemePanel()
        case "auto_theme_toggle":
            toggleAutoThemeSchedule()
        case "auto_theme_apply_light":
            applyAutoThemeLight()
        case "auto_theme_apply_dark":
            applyAutoThemeDark()
        case "bluetooth_hud":
            toggleBluetoothHud()
        case "bluetooth_hud_refresh":
            refreshBluetoothHud()
        case "video_tools":
            toggleVideoTools()
        case "video_tools_compress":
            openVideoToolsCompress()
        case "video_tools_extract_audio":
            openVideoToolsExtractAudio()
        case "battery_health":
            toggleBatteryHealth()
        case "battery_health_refresh":
            refreshBatteryHealth()
        case "battery_target_80":
            toggleBatteryTarget80()
        case "camera_mirror":
            toggleCameraMirror()
        case "camera_mirror_ring":
            toggleCameraMirrorRingLight()
        case "visual_switcher":
            toggleVisualSwitcher()
        case "visual_switcher_next":
            openOrAdvanceVisualSwitcher()
        case "file_locksmith":
            toggleFileLocksmith()
        case "file_locksmith_paste":
            inspectClipboardPathInFileLocksmith()
        case "audio_mixer":
            toggleAudioMixer()
        case "audio_mixer_outputs":
            openAudioMixerTab(.outputs)
        case "audio_mixer_inputs":
            openAudioMixerTab(.inputs)
        case "monitor_brightness":
            toggleMonitorBrightness()
        case "monitor_brightness_sync":
            toggleMonitorBrightnessSync()
        case "monitor_brightness_reset":
            resetMonitorBrightnessAll()
        case "menubar_organizer":
            toggleMenuBarOrganizerHud()
        case "menubar_organizer_toggle":
            toggleMenuBarOrganizerCollapsed()
        case "scroll_stitcher":
            toggleScrollStitcher()
        case "scroll_stitcher_paste":
            pasteFrameIntoScrollStitcher()
        case "screen_recorder":
            toggleScreenRecorderHud()
        case "screen_recorder_toggle":
            toggleScreenRecorderCapture()
        case "voice_note":
            toggleVoiceNoteHud()
        case "voice_note_toggle":
            toggleVoiceNoteDictation()
        case "file_shelf":
            fileShelf?.toggle()
        case "pin_overlay":
            pinClipboardImage()
        case "notes_daily":
            openDailyNote()
        case "windows_save_layout":
            saveCurrentWindowLayout()
        case "auto_quit_settings":
            openAutoQuitSettings()
        case "focus_start":
            startFocus()
        case "focus_toggle":
            toggleFocus()
        case "focus_pause":
            pauseOrResumeFocus()
        case "focus_complete":
            completeFocus()
        case "focus_edit", "focus_categories":
            openSettings(.focus)
        case "dictate":
            runDictation(toNote: false)
        case "dictate_to_note":
            runDictation(toNote: true)
        case "dictation_history", "dictation_vocabulary":
            openSettings(.dictation)
        case "ai_quick", "ai_chat", "ai_commands", "ai_quick_fix", "ai_models", "ai_dictate", "ai_improve_writing",
            "ai_summarize", "ai_explain", "ai_find_bugs":
            runAiCommand(name)
        case "mcp_hub", "mcp_toggle_gateway", "mcp_sync_clients", "mcp_watch", "mcp_acl", "mcp_doctor",
            "mcp_add_server", "mcp_settings":
            runMcpCommand(name)
        case "browser_settings", "browser_copy_url", "browser_copy_markdown", "browser_ask_ai",
            "browser_install_host":
            runBrowserExtensionCommand(name)
        case "studio_themes", "studio_widgets", "studio_backup_now", "studio_byo_sync_now",
            "studio_e2ee_settings":
            runStudioCommand(name)
        case "migrator_open":
            openSettings(.importExport)
        default:
            services.log.write(.info, "an unknown Flash command was asked for")
        }
    }

    /// Filters `commands:` hotkeys against `core.commandList()` so absent optional commands
    /// hold no system hotkey, while other prefixes (`apps:`, `quicklinks:`, `windows:`) register
    /// unchanged.
    public static func filterHotkeys(
        _ hotkeys: [(combo: String, itemKey: String)],
        presentCommandKeys: Set<String>
    ) -> [(combo: String, itemKey: String)] {
        hotkeys.filter { record in
            if record.itemKey.hasPrefix("commands:") {
                return presentCommandKeys.contains(record.itemKey)
            }
            return true
        }
    }
}

/// Single Obsidian Dark appearance for the macOS app.
@MainActor
func appearanceObject(_ value: String) -> NSAppearance? {
    NSAppearance(named: .darkAqua)
}
