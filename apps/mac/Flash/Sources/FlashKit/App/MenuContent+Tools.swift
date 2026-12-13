import FlashCore
import SwiftUI

/// The Tools submenu: one submenu per category, and inside it one row per tool. A tool with
/// options gets its own submenu that starts with its live status line.
extension MenuContent {
    @ViewBuilder
    var toolsMenu: some View {
        Menu {
            Menu {
                displayAndFocusTools
            } label: {
                Label("Display & Focus", systemImage: "sun.max")
            }
            Menu {
                windowTools
            } label: {
                Label("Windows & Menu Bar", systemImage: "macwindow.on.rectangle")
            }
            Menu {
                audioTools
            } label: {
                Label("Audio & Voice", systemImage: "waveform")
            }
            Menu {
                captureTools
            } label: {
                Label("Capture & Timers", systemImage: "camera.viewfinder")
            }
            Menu {
                utilityTools
            } label: {
                Label("Utilities", systemImage: "square.grid.2x2")
            }
            Divider()
            Menu {
                Text(model.mcpGatewaySummary)
                Divider()
                Button("Open MCP Hub") { actions.openMcpHub() }
                toggleRow("MCP Gateway", model.isMcpGatewayRunning, actions.toggleMcpGateway)
            } label: {
                Label("MCP Hub", systemImage: "server.rack")
            }
            if let plugins = localPlugins {
                Divider()
                Menu {
                    localPluginItems(plugins)
                } label: {
                    Label("Local Plugins", systemImage: "puzzlepiece.extension")
                }
            }
        } label: {
            Label("Tools", systemImage: "wrench.and.screwdriver")
        }
    }

    private var localPlugins: [InstalledPlugin]? {
        for item in model.menuItems {
            if case .localPlugins(let plugins) = item { return plugins }
        }
        return nil
    }

    /// A check-marked menu row bound to a model flag; the setter ignores the wanted value because
    /// every tool action toggles.
    private func toolToggle(
        _ title: String, systemImage: String, isOn: Bool, toggle: @escaping @MainActor () -> Void
    ) -> some View {
        Toggle(isOn: Binding(get: { isOn }, set: { _ in toggle() })) {
            Label(title, systemImage: systemImage)
        }
    }

    // MARK: Display & Focus

    @ViewBuilder
    private var displayAndFocusTools: some View {
        Menu {
            Text(model.focusDimSummary)
            Divider()
            toggleRow("Dim Inactive Windows", model.isFocusDimEnabled, actions.toggleFocusDim)
            Button("Dimmer (+10%)") { actions.stepFocusDim(true) }
            Button("Brighter (-10%)") { actions.stepFocusDim(false) }
            Divider()
            ForEach(FocusDimPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.applyFocusDimPreset(preset) }
            }
        } label: {
            Label("Dim Inactive Windows", systemImage: "rectangle.on.rectangle")
        }
        Menu {
            Text(model.nightDimSummary)
            Divider()
            toggleRow("Night Warmth & Dim", model.isNightDimEnabled, actions.toggleNightDim)
            Button("Dimmer (+10%)") { actions.stepNightDim(true) }
            Button("Brighter (-10%)") { actions.stepNightDim(false) }
            Button("Warmer (-400K)") { actions.stepNightWarmth(true) }
            Button("Cooler (+400K)") { actions.stepNightWarmth(false) }
            Divider()
            ForEach(NightDimPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.applyNightDimPreset(preset) }
            }
            Divider()
            Button("Reset") { actions.resetNightDim() }
        } label: {
            Label("Night Warmth & Dim", systemImage: "moon")
        }
        Menu {
            Text(model.cursorSpotlightSummary)
            Divider()
            toggleRow("Cursor Spotlight", model.isCursorSpotlightEnabled, actions.toggleCursorSpotlight)
            Button("Next Style") { actions.cycleCursorSpotlightStyle() }
            Button("Larger Ring (+12pt)") { actions.adjustCursorSpotlightRadius(true) }
            Button("Smaller Ring (-12pt)") { actions.adjustCursorSpotlightRadius(false) }
            Divider()
            ForEach(CursorSpotlightStyle.allCases, id: \.self) { style in
                Button(style.title) { actions.setCursorSpotlightStyle(style) }
            }
        } label: {
            Label("Cursor Spotlight", systemImage: "cursorarrow.rays")
        }
        Menu {
            Text(model.monitorBrightnessSummary)
            Divider()
            toggleRow("Monitor Brightness", model.isMonitorBrightnessVisible, actions.toggleMonitorBrightness)
            toggleRow("Sync All Displays", model.isMonitorBrightnessSynced, actions.toggleMonitorBrightnessSync)
            Divider()
            ForEach(MonitorBrightnessPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.applyMonitorBrightnessPreset(preset) }
            }
            Divider()
            Button("Reset All (100%)") { actions.resetMonitorBrightnessAll() }
        } label: {
            Label("Monitor Brightness", systemImage: "sun.max")
        }
        Menu {
            Text(model.autoThemeSummary)
            Divider()
            toggleRow("Auto Day/Night Theme", model.isAutoThemeVisible, actions.toggleAutoThemePanel)
            toggleRow("Auto Schedule", model.isAutoThemeEnabled, actions.toggleAutoThemeSchedule)
            Divider()
            Button("Apply Light Now") { actions.applyAutoThemeLight() }
            Button("Apply Dark Now") { actions.applyAutoThemeDark() }
        } label: {
            Label("Auto Day/Night Theme", systemImage: "circle.lefthalf.filled")
        }
        Menu {
            ForEach(BreakPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.startBreakCurtain(preset) }
            }
            if model.isBreakCurtainActive {
                Divider()
                Button("Skip Break") { actions.skipBreakCurtain() }
            }
        } label: {
            Label("Start Calm Break", systemImage: "cup.and.saucer")
        }
    }

    // MARK: Windows & Menu Bar

    @ViewBuilder
    private var windowTools: some View {
        Button {
            actions.openSnapZones()
        } label: {
            Label("Custom Snap Zones", systemImage: "rectangle.split.2x2")
        }
        Menu {
            Text(model.visualSwitcherSummary)
            Divider()
            toggleRow("Visual Window Switcher", model.isVisualSwitcherVisible, actions.toggleVisualSwitcher)
            Button("Next Window") { actions.openOrAdvanceVisualSwitcher() }
        } label: {
            Label("Visual Window Switcher", systemImage: "rectangle.stack")
        }
        Menu {
            Text(model.displayInspectorSummary)
            Divider()
            toggleRow(
                "Display Inspector & Teleport", model.isDisplayInspectorVisible, actions.toggleDisplayInspector)
            Button("Send Active Window to Next Display") { actions.teleportWindowNextDisplay() }
            Button("Copy Display Specs") { actions.copyDisplaySpecs() }
        } label: {
            Label("Display Inspector & Teleport", systemImage: "display.2")
        }
        Menu {
            Text(model.menuBarOrganizerSummary)
            Divider()
            toggleRow("Menu Bar Organizer", model.isMenuBarOrganizerVisible, actions.toggleMenuBarOrganizerHud)
            toggleRow("Enable Divider", model.isMenuBarOrganizerEnabled, actions.toggleMenuBarOrganizerEnabled)
            Button(model.isMenuBarOrganizerCollapsed ? "Expand Hidden Icons" : "Collapse Left Icons") {
                actions.toggleMenuBarOrganizerCollapsed()
            }
        } label: {
            Label("Menu Bar Organizer", systemImage: "menubar.rectangle")
        }
        Menu {
            toggleRow("Menu Bar System Monitor", model.isMenuBarMonitorEnabled, actions.toggleMenuBarMonitor)
            Divider()
            ForEach(MenuBarMonitorMode.allCases, id: \.self) { mode in
                Button(mode.title) { actions.setMenuBarMonitorMode(mode) }
            }
        } label: {
            Label("System Monitor (\(model.menuBarMonitorMode.title))", systemImage: "gauge.with.dots.needle.33percent")
        }
    }

    // MARK: Audio & Voice

    @ViewBuilder
    private var audioTools: some View {
        Toggle(isOn: Binding(get: { model.isMicMuted }, set: { actions.setMicMuted($0) })) {
            Label("Mute Microphone", systemImage: "mic.slash")
        }
        Button {
            actions.readAloud()
        } label: {
            Label("Read Aloud", systemImage: "speaker.wave.2")
        }
        if model.isReadingAloud {
            Button {
                actions.stopReadAloud()
            } label: {
                Label("Stop Reading", systemImage: "stop.fill")
            }
        }
        Menu {
            Text(model.audioMixerSummary)
            Divider()
            toggleRow("Audio Device Mixer", model.isAudioMixerVisible, actions.toggleAudioMixer)
            Button("Outputs") { actions.openAudioMixerTab(.outputs) }
            Button("Inputs") { actions.openAudioMixerTab(.inputs) }
        } label: {
            Label("Audio Device Mixer", systemImage: "slider.vertical.3")
        }
        Menu {
            Text(model.bluetoothHudSummary)
            Divider()
            toggleRow("Bluetooth Audio HUD", model.isBluetoothHudVisible, actions.toggleBluetoothHud)
            Button("Refresh Devices") { actions.refreshBluetoothHud() }
        } label: {
            Label("Bluetooth Audio HUD", systemImage: "headphones")
        }
        Menu {
            Text(model.ambientNoiseSummary)
            Divider()
            toggleRow("Ambient Focus Noise", model.isAmbientNoiseVisible, actions.toggleAmbientNoisePanel)
            Button(model.isAmbientNoisePlaying ? "Pause Audio" : "Play Audio") {
                actions.toggleAmbientNoisePlayback()
            }
            Divider()
            ForEach(AmbientPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.selectAmbientNoisePreset(preset) }
            }
        } label: {
            Label("Ambient Focus Noise", systemImage: "leaf")
        }
        Menu {
            Text(model.voiceNoteSummary)
            Divider()
            toggleRow("Local Voice Note", model.isVoiceNoteVisible, actions.toggleVoiceNoteHud)
            Button(model.isVoiceNoteListening ? "Stop Dictation" : "Start Dictation") {
                actions.toggleVoiceNoteDictation()
            }
        } label: {
            Label("Local Voice Note", systemImage: "mic.badge.plus")
        }
    }

    // MARK: Capture & Timers

    @ViewBuilder
    private var captureTools: some View {
        Button {
            actions.startQuickScreenshot()
        } label: {
            Label("Quick Screenshot & Annotate", systemImage: "camera")
        }
        toolToggle(
            "Screen Draw Annotation", systemImage: "pencil.tip.crop.circle", isOn: model.isScreenDrawActive,
            toggle: actions.toggleScreenDraw)
        Menu {
            Text(model.scrollStitcherSummary)
            Divider()
            toggleRow("Scrolling Capture Stitcher", model.isScrollStitcherVisible, actions.toggleScrollStitcher)
            Button("Add Clipboard Frame") { actions.pasteFrameIntoScrollStitcher() }
        } label: {
            Label("Scrolling Capture Stitcher", systemImage: "rectangle.stack.badge.plus")
        }
        Menu {
            Text(model.screenRecorderSummary)
            Divider()
            toggleRow("Quick GIF Screen Recorder", model.isScreenRecorderVisible, actions.toggleScreenRecorderHud)
            Button(model.isScreenRecordingActive ? "Stop Recording" : "Start Recording") {
                actions.toggleScreenRecorderCapture()
            }
        } label: {
            Label("Quick GIF Screen Recorder", systemImage: "record.circle")
        }
        Menu {
            Text(model.videoToolsSummary)
            Divider()
            toggleRow("Video Compressor & Trimmer", model.isVideoToolsVisible, actions.toggleVideoTools)
            Button("Compress Video...") { actions.openVideoToolsCompress() }
            Button("Extract Audio (.m4a)...") { actions.openVideoToolsExtractAudio() }
        } label: {
            Label("Video Compressor & Trimmer", systemImage: "film")
        }
        Menu {
            Text(model.cameraMirrorSummary)
            Divider()
            toggleRow("Quick Camera Mirror", model.isCameraMirrorVisible, actions.toggleCameraMirror)
            toggleRow("Ring Light Rim", model.isCameraMirrorRingLightOn, actions.toggleCameraMirrorRingLight)
        } label: {
            Label("Quick Camera Mirror", systemImage: "web.camera")
        }
        Menu {
            Text(model.keyVisualizerSummary)
            Divider()
            toggleRow("Keystroke Visualizer HUD", model.isKeyVisualizerEnabled, actions.toggleKeyVisualizer)
            let nextModeTitle = model.keyVisualizerMode == .shortcutsOnly ? "All Keys" : "Shortcuts Only"
            Button("Switch Mode (\(nextModeTitle))") { actions.toggleKeyVisualizerMode() }
        } label: {
            Label("Keystroke Visualizer", systemImage: "keyboard")
        }
        Divider()
        Menu {
            Text(model.floatingTimerSummary)
            Divider()
            toggleRow("Floating Timer HUD", model.isFloatingTimerVisible, actions.toggleFloatingTimer)
            Divider()
            ForEach(FloatingTimerPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.startFloatingTimerPreset(preset) }
            }
            Button("Stopwatch") { actions.startFloatingStopwatch() }
            Divider()
            Button("Start / Pause") { actions.toggleFloatingTimerPlayPause() }
            Button("Add +1m") { actions.extendFloatingTimer(FloatingTimerMetrics.extend1mSeconds) }
            Button("Add +5m") { actions.extendFloatingTimer(FloatingTimerMetrics.extend5mSeconds) }
            Button("Reset") { actions.resetFloatingTimer() }
        } label: {
            Label("Floating Timer", systemImage: "timer")
        }
        Menu {
            Text(model.teleprompterSummary)
            Divider()
            toggleRow("Floating Teleprompter", model.isTeleprompterVisible, actions.toggleTeleprompter)
            Button("Paste Script from Clipboard") { actions.pasteTeleprompterScript() }
        } label: {
            Label("Floating Teleprompter", systemImage: "text.alignleft")
        }
    }

    // MARK: Utilities

    @ViewBuilder
    private var utilityTools: some View {
        Button {
            actions.openScreenRuler()
        } label: {
            Label("Screen Ruler", systemImage: "ruler")
        }
        Menu {
            Text(model.colorLoupeSummary)
            Divider()
            toggleRow("Color Loupe & Contrast", model.isColorLoupeVisible, actions.toggleColorLoupe)
            Button("Pick Screen Color") { actions.pickColorLoupe(.active) }
            Button("Pick Foreground") { actions.pickColorLoupe(.foreground) }
            Button("Pick Background") { actions.pickColorLoupe(.background) }
            Divider()
            Button("Swap FG / BG") { actions.swapColorLoupePair() }
            Button("Next Format (HEX / RGB / HSL)") { actions.cycleColorLoupeFormat() }
        } label: {
            Label("Color Loupe & Contrast", systemImage: "eyedropper")
        }
        Menu {
            Text(model.worldClockSummary)
            Divider()
            toggleRow("World Clock Strip", model.isWorldClockVisible, actions.toggleWorldClock)
            Button("Copy Team Times") { actions.copyWorldClockTimes() }
            Divider()
            ForEach(WorldClockPreset.allCases, id: \.self) { preset in
                Button(preset.title) { actions.selectWorldClockPreset(preset) }
            }
        } label: {
            Label("World Clock Strip", systemImage: "globe")
        }
        Menu {
            Text(model.quickChecklistSummary)
            Divider()
            toggleRow("Quick Checklist", model.isQuickChecklistVisible, actions.toggleQuickChecklist)
            Button("Copy as Markdown") { actions.copyQuickChecklistMarkdown() }
            Button("Clear Completed") { actions.clearQuickChecklistDone() }
        } label: {
            Label("Quick Checklist", systemImage: "checklist")
        }
        Menu {
            Text(model.fileLocksmithSummary)
            Divider()
            toggleRow("File Locksmith", model.isFileLocksmithVisible, actions.toggleFileLocksmith)
            Button("Inspect Clipboard Path") { actions.inspectClipboardPathInFileLocksmith() }
        } label: {
            Label("File Locksmith", systemImage: "lock.doc")
        }
        Menu {
            Text(model.batteryHealthSummary)
            Divider()
            toggleRow("Battery Health & Charge Alert", model.isBatteryHealthVisible, actions.toggleBatteryHealth)
            Button("Refresh Telemetry") { actions.refreshBatteryHealth() }
            Divider()
            ForEach(BatteryChargeTarget.allCases, id: \.self) { target in
                Button("Charge Target: \(target.title)") { actions.selectBatteryChargeTarget(target) }
            }
        } label: {
            Label("Battery Health", systemImage: "battery.75percent")
        }
    }

    /// A plain check-marked row for inside a tool's own submenu, where rows carry no icons.
    private func toggleRow(_ title: String, _ isOn: Bool, _ toggle: @escaping @MainActor () -> Void) -> some View {
        Toggle(title, isOn: Binding(get: { isOn }, set: { _ in toggle() }))
    }

    // MARK: Local Plugins

    @ViewBuilder
    private func localPluginItems(_ plugins: [InstalledPlugin]) -> some View {
        Button("Install Folder…") { actions.installPlugin() }
        Button("Install from Git…") { actions.installGitPlugin() }
        Button("Install flash CLI…") { actions.installCli() }
        if !plugins.isEmpty {
            Divider()
            ForEach(Array(plugins.enumerated()), id: \.offset) { _, plugin in
                let label = plugin.name.isEmpty ? (plugin.id.isEmpty ? plugin.folder : plugin.id) : plugin.name
                if !plugin.id.isEmpty {
                    Toggle(
                        label,
                        isOn: Binding(
                            get: { plugin.state != .off && plugin.state != .crashed },
                            set: { actions.setPluginEnabled(plugin.id, $0) }))
                } else {
                    Text(label)
                }
            }
            let removable = Self.removablePlugins(plugins)
            if !removable.isEmpty {
                Menu("Remove") {
                    ForEach(removable, id: \.id) { plugin in
                        Button("\(plugin.name.isEmpty ? plugin.id : plugin.name)…") {
                            actions.removePlugin(plugin.id)
                        }
                    }
                }
            }
        }
    }
}
