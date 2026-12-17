import AppKit
import FlashCore

/// The Tools submenu: one submenu per category, and inside it one row per tool. A tool with
/// options gets its own submenu that starts with its live status line.
extension MainMenuBarController {
    func populateToolsMenu(_ menu: NSMenu, actions: MenuActions) {
        menu.removeAllItems()
        menu.addItem(
            submenuItem("Display & Focus", symbol: "sun.max") { sub in
                appendDisplayAndFocusTools(to: sub, actions: actions)
            })
        menu.addItem(
            submenuItem("Windows & Menu Bar", symbol: "macwindow.on.rectangle") { sub in
                appendWindowTools(to: sub, actions: actions)
            })
        menu.addItem(
            submenuItem("Audio & Voice", symbol: "waveform") { sub in
                appendAudioTools(to: sub, actions: actions)
            })
        menu.addItem(
            submenuItem("Capture & Timers", symbol: "camera.viewfinder") { sub in
                appendCaptureTools(to: sub, actions: actions)
            })
        menu.addItem(
            submenuItem("Utilities", symbol: "square.grid.2x2") { sub in
                appendUtilityTools(to: sub, actions: actions)
            })
        menu.addItem(.separator())
        menu.addItem(
            submenuItem("Flash Sparks", symbol: "sparkles") { sub in
                sub.addItem(infoItem(model.sparksPresenceLabel))
                sub.addItem(.separator())
                sub.addItem(actionItem("Open Flash Sparks", action: actions.openSparks))
                if let tool = model.sparksTopApprovalTool {
                    sub.addItem(.separator())
                    sub.addItem(infoItem("Approval Needed: \(tool)"))
                    sub.addItem(actionItem("Allow Once", action: actions.approveTopSparks))
                    sub.addItem(actionItem("Deny", action: actions.denyTopSparks))
                }
            })
        menu.addItem(
            submenuItem("MCP Hub", symbol: "server.rack") { sub in
                sub.addItem(infoItem(model.mcpGatewaySummary))
                sub.addItem(.separator())
                sub.addItem(actionItem("Open MCP Hub", action: actions.openMcpHub))
                sub.addItem(
                    toggleItem("MCP Gateway", isOn: model.isMcpGatewayRunning, action: actions.toggleMcpGateway))
            })
        if let plugins = localPlugins {
            menu.addItem(.separator())
            menu.addItem(
                submenuItem("Local Plugins", symbol: "puzzlepiece.extension") { sub in
                    appendLocalPluginItems(plugins, to: sub, actions: actions)
                })
        }
    }

    private var localPlugins: [InstalledPlugin]? {
        for item in model.menuItems {
            if case .localPlugins(let plugins) = item { return plugins }
        }
        return nil
    }

    // MARK: Display & Focus

    private func appendDisplayAndFocusTools(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(
            submenuItem("Dim Inactive Windows", symbol: "rectangle.on.rectangle") { sub in
                sub.addItem(infoItem(model.focusDimSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem("Dim Inactive Windows", isOn: model.isFocusDimEnabled, action: actions.toggleFocusDim))
                sub.addItem(actionItem("Dimmer (+10%)") { actions.stepFocusDim(true) })
                sub.addItem(actionItem("Brighter (-10%)") { actions.stepFocusDim(false) })
                sub.addItem(.separator())
                for preset in FocusDimPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.applyFocusDimPreset(preset) })
                }
            })
        menu.addItem(
            submenuItem("Night Warmth & Dim", symbol: "moon") { sub in
                sub.addItem(infoItem(model.nightDimSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem("Night Warmth & Dim", isOn: model.isNightDimEnabled, action: actions.toggleNightDim))
                sub.addItem(actionItem("Dimmer (+10%)") { actions.stepNightDim(true) })
                sub.addItem(actionItem("Brighter (-10%)") { actions.stepNightDim(false) })
                sub.addItem(actionItem("Warmer (-400K)") { actions.stepNightWarmth(true) })
                sub.addItem(actionItem("Cooler (+400K)") { actions.stepNightWarmth(false) })
                sub.addItem(.separator())
                for preset in NightDimPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.applyNightDimPreset(preset) })
                }
                sub.addItem(.separator())
                sub.addItem(actionItem("Reset", action: actions.resetNightDim))
            })
        menu.addItem(
            submenuItem("Cursor Spotlight", symbol: "cursorarrow.rays") { sub in
                sub.addItem(infoItem(model.cursorSpotlightSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Cursor Spotlight", isOn: model.isCursorSpotlightEnabled,
                        action: actions.toggleCursorSpotlight))
                sub.addItem(actionItem("Next Style", action: actions.cycleCursorSpotlightStyle))
                sub.addItem(actionItem("Larger Ring (+12pt)") { actions.adjustCursorSpotlightRadius(true) })
                sub.addItem(actionItem("Smaller Ring (-12pt)") { actions.adjustCursorSpotlightRadius(false) })
                sub.addItem(.separator())
                for style in CursorSpotlightStyle.allCases {
                    sub.addItem(actionItem(style.title) { actions.setCursorSpotlightStyle(style) })
                }
            })
        menu.addItem(
            submenuItem("Monitor Brightness", symbol: "sun.max") { sub in
                sub.addItem(infoItem(model.monitorBrightnessSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Monitor Brightness", isOn: model.isMonitorBrightnessVisible,
                        action: actions.toggleMonitorBrightness))
                sub.addItem(
                    toggleItem(
                        "Sync All Displays", isOn: model.isMonitorBrightnessSynced,
                        action: actions.toggleMonitorBrightnessSync))
                sub.addItem(.separator())
                for preset in MonitorBrightnessPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.applyMonitorBrightnessPreset(preset) })
                }
                sub.addItem(.separator())
                sub.addItem(actionItem("Reset All (100%)", action: actions.resetMonitorBrightnessAll))
            })
        menu.addItem(
            submenuItem("Auto Day/Night Theme", symbol: "circle.lefthalf.filled") { sub in
                sub.addItem(infoItem(model.autoThemeSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Auto Day/Night Theme", isOn: model.isAutoThemeVisible,
                        action: actions.toggleAutoThemePanel))
                sub.addItem(
                    toggleItem(
                        "Auto Schedule", isOn: model.isAutoThemeEnabled,
                        action: actions.toggleAutoThemeSchedule))
                sub.addItem(.separator())
                sub.addItem(actionItem("Apply Light Now", action: actions.applyAutoThemeLight))
                sub.addItem(actionItem("Apply Dark Now", action: actions.applyAutoThemeDark))
            })
        menu.addItem(
            submenuItem("Start Calm Break", symbol: "cup.and.saucer") { sub in
                for preset in BreakPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.startBreakCurtain(preset) })
                }
                if model.isBreakCurtainActive {
                    sub.addItem(.separator())
                    sub.addItem(actionItem("Skip Break", action: actions.skipBreakCurtain))
                }
            })
    }

    // MARK: Windows & Menu Bar

    private func appendWindowTools(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(
            actionItem("Custom Snap Zones", symbol: "rectangle.split.2x2", action: actions.openSnapZones))
        menu.addItem(
            submenuItem("Visual Window Switcher", symbol: "rectangle.stack") { sub in
                sub.addItem(infoItem(model.visualSwitcherSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Visual Window Switcher", isOn: model.isVisualSwitcherVisible,
                        action: actions.toggleVisualSwitcher))
                sub.addItem(actionItem("Next Window", action: actions.openOrAdvanceVisualSwitcher))
            })
        menu.addItem(
            submenuItem("Display Inspector & Teleport", symbol: "display.2") { sub in
                sub.addItem(infoItem(model.displayInspectorSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Display Inspector & Teleport", isOn: model.isDisplayInspectorVisible,
                        action: actions.toggleDisplayInspector))
                sub.addItem(
                    actionItem("Send Active Window to Next Display", action: actions.teleportWindowNextDisplay))
                sub.addItem(actionItem("Copy Display Specs", action: actions.copyDisplaySpecs))
            })
        menu.addItem(
            submenuItem("Menu Bar Organizer", symbol: "menubar.rectangle") { sub in
                sub.addItem(infoItem(model.menuBarOrganizerSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Menu Bar Organizer", isOn: model.isMenuBarOrganizerVisible,
                        action: actions.toggleMenuBarOrganizerHud))
                sub.addItem(
                    toggleItem(
                        "Enable Divider", isOn: model.isMenuBarOrganizerEnabled,
                        action: actions.toggleMenuBarOrganizerEnabled))
                let collapseTitle = model.isMenuBarOrganizerCollapsed ? "Expand Hidden Icons" : "Collapse Left Icons"
                sub.addItem(actionItem(collapseTitle, action: actions.toggleMenuBarOrganizerCollapsed))
            })
        menu.addItem(
            submenuItem(
                "System Monitor (\(model.menuBarMonitorMode.title))",
                symbol: "gauge.with.dots.needle.33percent"
            ) { sub in
                sub.addItem(
                    toggleItem(
                        "Menu Bar System Monitor", isOn: model.isMenuBarMonitorEnabled,
                        action: actions.toggleMenuBarMonitor))
                sub.addItem(.separator())
                for mode in MenuBarMonitorMode.allCases {
                    sub.addItem(actionItem(mode.title) { actions.setMenuBarMonitorMode(mode) })
                }
            })
    }

    // MARK: Audio & Voice

    private func appendAudioTools(to menu: NSMenu, actions: MenuActions) {
        let micMuted = model.isMicMuted
        menu.addItem(
            toggleItem("Mute Microphone", symbol: "mic.slash", isOn: micMuted) {
                actions.setMicMuted(!micMuted)
            })
        menu.addItem(actionItem("Read Aloud", symbol: "speaker.wave.2", action: actions.readAloud))
        if model.isReadingAloud {
            menu.addItem(actionItem("Stop Reading", symbol: "stop.fill", action: actions.stopReadAloud))
        }
        menu.addItem(
            submenuItem("Audio Device Mixer", symbol: "slider.vertical.3") { sub in
                sub.addItem(infoItem(model.audioMixerSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem("Audio Device Mixer", isOn: model.isAudioMixerVisible, action: actions.toggleAudioMixer))
                sub.addItem(actionItem("Outputs") { actions.openAudioMixerTab(.outputs) })
                sub.addItem(actionItem("Inputs") { actions.openAudioMixerTab(.inputs) })
            })
        menu.addItem(
            submenuItem("Bluetooth Audio HUD", symbol: "headphones") { sub in
                sub.addItem(infoItem(model.bluetoothHudSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Bluetooth Audio HUD", isOn: model.isBluetoothHudVisible,
                        action: actions.toggleBluetoothHud))
                sub.addItem(actionItem("Refresh Devices", action: actions.refreshBluetoothHud))
            })
        menu.addItem(
            submenuItem("Ambient Focus Noise", symbol: "leaf") { sub in
                sub.addItem(infoItem(model.ambientNoiseSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Ambient Focus Noise", isOn: model.isAmbientNoiseVisible,
                        action: actions.toggleAmbientNoisePanel))
                sub.addItem(
                    actionItem(
                        model.isAmbientNoisePlaying ? "Pause Audio" : "Play Audio",
                        action: actions.toggleAmbientNoisePlayback))
                sub.addItem(.separator())
                for preset in AmbientPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.selectAmbientNoisePreset(preset) })
                }
            })
        menu.addItem(
            submenuItem("Local Voice Note", symbol: "mic.badge.plus") { sub in
                sub.addItem(infoItem(model.voiceNoteSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Local Voice Note", isOn: model.isVoiceNoteVisible, action: actions.toggleVoiceNoteHud))
                sub.addItem(
                    actionItem(
                        model.isVoiceNoteListening ? "Stop Dictation" : "Start Dictation",
                        action: actions.toggleVoiceNoteDictation))
            })
    }

    // MARK: Capture & Timers

    private func appendCaptureTools(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(
            actionItem("Quick Screenshot & Annotate", symbol: "camera", action: actions.startQuickScreenshot))
        menu.addItem(
            toggleItem(
                "Screen Draw Annotation", symbol: "pencil.tip.crop.circle", isOn: model.isScreenDrawActive,
                action: actions.toggleScreenDraw))
        menu.addItem(
            submenuItem("Quick GIF Screen Recorder", symbol: "record.circle") { sub in
                sub.addItem(infoItem(model.screenRecorderSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Quick GIF Screen Recorder", isOn: model.isScreenRecorderVisible,
                        action: actions.toggleScreenRecorderHud))
                sub.addItem(
                    actionItem(
                        model.isScreenRecordingActive ? "Stop Recording" : "Start Recording",
                        action: actions.toggleScreenRecorderCapture))
            })
        menu.addItem(
            submenuItem("Video Compressor & Trimmer", symbol: "film") { sub in
                sub.addItem(infoItem(model.videoToolsSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Video Compressor & Trimmer", isOn: model.isVideoToolsVisible,
                        action: actions.toggleVideoTools))
                sub.addItem(actionItem("Compress Video...", action: actions.openVideoToolsCompress))
                sub.addItem(actionItem("Extract Audio (.m4a)...", action: actions.openVideoToolsExtractAudio))
            })
        menu.addItem(
            submenuItem("Quick Camera Mirror", symbol: "web.camera") { sub in
                sub.addItem(infoItem(model.cameraMirrorSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Quick Camera Mirror", isOn: model.isCameraMirrorVisible, action: actions.toggleCameraMirror))
                sub.addItem(
                    toggleItem(
                        "Ring Light Rim", isOn: model.isCameraMirrorRingLightOn,
                        action: actions.toggleCameraMirrorRingLight))
            })
        menu.addItem(
            submenuItem("Keystroke Visualizer", symbol: "keyboard") { sub in
                sub.addItem(infoItem(model.keyVisualizerSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Keystroke Visualizer HUD", isOn: model.isKeyVisualizerEnabled,
                        action: actions.toggleKeyVisualizer))
                let nextModeTitle = model.keyVisualizerMode == .shortcutsOnly ? "All Keys" : "Shortcuts Only"
                sub.addItem(actionItem("Switch Mode (\(nextModeTitle))", action: actions.toggleKeyVisualizerMode))
            })
        menu.addItem(.separator())
        menu.addItem(
            submenuItem("Floating Timer", symbol: "timer") { sub in
                sub.addItem(infoItem(model.floatingTimerSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Floating Timer HUD", isOn: model.isFloatingTimerVisible,
                        action: actions.toggleFloatingTimer))
                sub.addItem(.separator())
                for preset in FloatingTimerPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.startFloatingTimerPreset(preset) })
                }
                sub.addItem(actionItem("Stopwatch", action: actions.startFloatingStopwatch))
                sub.addItem(.separator())
                sub.addItem(actionItem("Start / Pause", action: actions.toggleFloatingTimerPlayPause))
                sub.addItem(actionItem("Add +1m") { actions.extendFloatingTimer(FloatingTimerMetrics.extend1mSeconds) })
                sub.addItem(actionItem("Add +5m") { actions.extendFloatingTimer(FloatingTimerMetrics.extend5mSeconds) })
                sub.addItem(actionItem("Reset", action: actions.resetFloatingTimer))
            })
        menu.addItem(
            submenuItem("Floating Teleprompter", symbol: "text.alignleft") { sub in
                sub.addItem(infoItem(model.teleprompterSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Floating Teleprompter", isOn: model.isTeleprompterVisible,
                        action: actions.toggleTeleprompter))
                sub.addItem(actionItem("Paste Script from Clipboard", action: actions.pasteTeleprompterScript))
            })
    }

    // MARK: Utilities

    private func appendUtilityTools(to menu: NSMenu, actions: MenuActions) {
        menu.addItem(actionItem("Screen Ruler", symbol: "ruler", action: actions.openScreenRuler))
        menu.addItem(
            submenuItem("Color Loupe & Contrast", symbol: "eyedropper") { sub in
                sub.addItem(infoItem(model.colorLoupeSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Color Loupe & Contrast", isOn: model.isColorLoupeVisible, action: actions.toggleColorLoupe))
                sub.addItem(actionItem("Pick Screen Color") { actions.pickColorLoupe(.active) })
                sub.addItem(actionItem("Pick Foreground") { actions.pickColorLoupe(.foreground) })
                sub.addItem(actionItem("Pick Background") { actions.pickColorLoupe(.background) })
                sub.addItem(.separator())
                sub.addItem(actionItem("Swap FG / BG", action: actions.swapColorLoupePair))
                sub.addItem(actionItem("Next Format (HEX / RGB / HSL)", action: actions.cycleColorLoupeFormat))
            })
        menu.addItem(
            submenuItem("World Clock Strip", symbol: "globe") { sub in
                sub.addItem(infoItem(model.worldClockSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem("World Clock Strip", isOn: model.isWorldClockVisible, action: actions.toggleWorldClock))
                sub.addItem(actionItem("Copy Team Times", action: actions.copyWorldClockTimes))
                sub.addItem(.separator())
                for preset in WorldClockPreset.allCases {
                    sub.addItem(actionItem(preset.title) { actions.selectWorldClockPreset(preset) })
                }
            })
        menu.addItem(
            submenuItem("Quick Checklist", symbol: "checklist") { sub in
                sub.addItem(infoItem(model.quickChecklistSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Quick Checklist", isOn: model.isQuickChecklistVisible, action: actions.toggleQuickChecklist))
                sub.addItem(actionItem("Copy as Markdown", action: actions.copyQuickChecklistMarkdown))
                sub.addItem(actionItem("Clear Completed", action: actions.clearQuickChecklistDone))
            })
        menu.addItem(
            submenuItem("File Locksmith", symbol: "lock.doc") { sub in
                sub.addItem(infoItem(model.fileLocksmithSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "File Locksmith", isOn: model.isFileLocksmithVisible, action: actions.toggleFileLocksmith))
                sub.addItem(
                    actionItem("Inspect Clipboard Path", action: actions.inspectClipboardPathInFileLocksmith))
            })
        menu.addItem(
            submenuItem("Battery Health", symbol: "battery.75percent") { sub in
                sub.addItem(infoItem(model.batteryHealthSummary))
                sub.addItem(.separator())
                sub.addItem(
                    toggleItem(
                        "Battery Health & Charge Alert", isOn: model.isBatteryHealthVisible,
                        action: actions.toggleBatteryHealth))
                sub.addItem(actionItem("Refresh Telemetry", action: actions.refreshBatteryHealth))
                sub.addItem(.separator())
                for target in BatteryChargeTarget.allCases {
                    sub.addItem(
                        actionItem("Charge Target: \(target.title)") {
                            actions.selectBatteryChargeTarget(target)
                        })
                }
            })
    }

    // MARK: Local Plugins

    private func appendLocalPluginItems(
        _ plugins: [InstalledPlugin], to menu: NSMenu, actions: MenuActions
    ) {
        menu.addItem(actionItem("Install Folder\u{2026}", action: actions.installPlugin))
        menu.addItem(actionItem("Install from Git\u{2026}", action: actions.installGitPlugin))
        menu.addItem(actionItem("Install flash CLI\u{2026}", action: actions.installCli))
        if !plugins.isEmpty {
            menu.addItem(.separator())
            for plugin in plugins {
                let label = plugin.name.isEmpty ? (plugin.id.isEmpty ? plugin.folder : plugin.id) : plugin.name
                if !plugin.id.isEmpty {
                    let isOn = plugin.state != .off && plugin.state != .crashed
                    let pluginID = plugin.id
                    menu.addItem(toggleItem(label, isOn: isOn) { actions.setPluginEnabled(pluginID, !isOn) })
                } else {
                    menu.addItem(infoItem(label))
                }
            }
            let removable = MenuContent.removablePlugins(plugins)
            if !removable.isEmpty {
                menu.addItem(
                    submenuItem("Remove") { sub in
                        for plugin in removable {
                            let pluginID = plugin.id
                            let title = "\(plugin.name.isEmpty ? plugin.id : plugin.name)\u{2026}"
                            sub.addItem(actionItem(title) { actions.removePlugin(pluginID) })
                        }
                    })
            }
        }
    }
}
