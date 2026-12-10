import SwiftUI

extension MenuContent {
    /// Tools and utilities submenu rendered under the footer "More Options" ellipsis button.
    @ViewBuilder
    func moreOptionsMenuItems(dismiss: DismissAction) -> some View {
        Button(updateMenuTitle) {
            actions.checkForUpdates()
        }
        if case .ready = model.updateState {
            Button("Install Update & Restart") {
                dismiss()
                actions.installUpdate()
            }
        }
        Divider()
        Toggle(
            "Expand Snippets",
            isOn: Binding(get: { model.isExpandOn }, set: { actions.setExpand($0) })
        )
        Button("Screen Ruler") {
            dismiss()
            actions.openScreenRuler()
        }
        Button("Custom Snap Zones") {
            dismiss()
            actions.openSnapZones()
        }
        Toggle(
            "Mute Microphone",
            isOn: Binding(
                get: { model.isMicMuted },
                set: { wanted in actions.setMicMuted(wanted) }
            )
        )
        Button("Read Aloud") {
            dismiss()
            actions.readAloud()
        }
        if model.isReadingAloud {
            Button("Stop Reading") {
                dismiss()
                actions.stopReadAloud()
            }
        }
        Toggle(
            "Dim Inactive Windows",
            isOn: Binding(
                get: { model.isFocusDimEnabled },
                set: { _ in actions.toggleFocusDim() }
            )
        )
        Toggle(
            "Night Warmth & Dim",
            isOn: Binding(
                get: { model.isNightDimEnabled },
                set: { _ in actions.toggleNightDim() }
            )
        )
        Menu("Night Dim (\(model.nightDimSummary))") {
            Button("Dimmer (+10%)") {
                actions.stepNightDim(true)
            }
            Button("Brighter (-10%)") {
                actions.stepNightDim(false)
            }
            Button("Warmer (-400K)") {
                actions.stepNightWarmth(true)
            }
            Button("Cooler (+400K)") {
                actions.stepNightWarmth(false)
            }
            Divider()
            ForEach(NightDimPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.applyNightDimPreset(preset)
                }
            }
            Divider()
            Button("Reset") {
                actions.resetNightDim()
            }
        }
        Toggle(
            "Toggle Cursor Spotlight",
            isOn: Binding(
                get: { model.isCursorSpotlightEnabled },
                set: { _ in actions.toggleCursorSpotlight() }
            )
        )
        Menu(model.cursorSpotlightSummary) {
            Button("Next Style") {
                actions.cycleCursorSpotlightStyle()
            }
            Button("Larger Ring (+12pt)") {
                actions.adjustCursorSpotlightRadius(true)
            }
            Button("Smaller Ring (-12pt)") {
                actions.adjustCursorSpotlightRadius(false)
            }
            Divider()
            ForEach(CursorSpotlightStyle.allCases, id: \.self) { style in
                Button(style.title) {
                    actions.setCursorSpotlightStyle(style)
                }
            }
        }
        Toggle(
            "Floating Timer HUD",
            isOn: Binding(
                get: { model.isFloatingTimerVisible },
                set: { _ in actions.toggleFloatingTimer() }
            )
        )
        Menu("Floating Timer (\(model.floatingTimerSummary))") {
            ForEach(FloatingTimerPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.startFloatingTimerPreset(preset)
                }
            }
            Button("Stopwatch") {
                actions.startFloatingStopwatch()
            }
            Divider()
            Button("Start / Pause") {
                actions.toggleFloatingTimerPlayPause()
            }
            Button("Add +1m") {
                actions.extendFloatingTimer(FloatingTimerMetrics.extend1mSeconds)
            }
            Button("Add +5m") {
                actions.extendFloatingTimer(FloatingTimerMetrics.extend5mSeconds)
            }
            Button("Reset") {
                actions.resetFloatingTimer()
            }
        }
        Toggle(
            "Color Loupe & Contrast",
            isOn: Binding(
                get: { model.isColorLoupeVisible },
                set: { _ in actions.toggleColorLoupe() }
            )
        )
        Menu("Color Loupe (\(model.colorLoupeSummary))") {
            Button("Pick Screen Color") {
                actions.pickColorLoupe(.active)
            }
            Button("Pick Foreground") {
                actions.pickColorLoupe(.foreground)
            }
            Button("Pick Background") {
                actions.pickColorLoupe(.background)
            }
            Divider()
            Button("Swap FG / BG") {
                actions.swapColorLoupePair()
            }
            Button("Next Format (HEX / RGB / HSL)") {
                actions.cycleColorLoupeFormat()
            }
        }
        Toggle(
            "Display Inspector & Teleport",
            isOn: Binding(
                get: { model.isDisplayInspectorVisible },
                set: { _ in actions.toggleDisplayInspector() }
            )
        )
        Menu(model.displayInspectorSummary) {
            Button("Send Active Window to Next Display") {
                actions.teleportWindowNextDisplay()
            }
            Button("Copy Display Specs") {
                actions.copyDisplaySpecs()
            }
        }
        Toggle(
            "Toggle Keystroke Visualizer HUD",
            isOn: Binding(
                get: { model.isKeyVisualizerEnabled },
                set: { _ in actions.toggleKeyVisualizer() }
            )
        )
        Menu(model.keyVisualizerSummary) {
            let nextModeTitle =
                model.keyVisualizerMode == .shortcutsOnly ? "All Keys" : "Shortcuts Only"
            Button("Switch Mode (\(nextModeTitle))") {
                actions.toggleKeyVisualizerMode()
            }
        }
        Menu("Start Calm Break") {
            ForEach(BreakPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    dismiss()
                    actions.startBreakCurtain(preset)
                }
            }
            if model.isBreakCurtainActive {
                Divider()
                Button("Skip Break") {
                    actions.skipBreakCurtain()
                }
            }
        }
        Toggle(
            "Floating Teleprompter",
            isOn: Binding(
                get: { model.isTeleprompterVisible },
                set: { _ in actions.toggleTeleprompter() }
            )
        )
        Menu(model.teleprompterSummary) {
            Button("Paste Script from Clipboard") {
                dismiss()
                actions.pasteTeleprompterScript()
            }
        }
        Button("Quick Screenshot & Annotate") {
            dismiss()
            actions.startQuickScreenshot()
        }
        Toggle(
            "Screen Draw Annotation",
            isOn: Binding(
                get: { model.isScreenDrawActive },
                set: { _ in actions.toggleScreenDraw() }
            )
        )
        Toggle(
            "Ambient Focus Noise",
            isOn: Binding(
                get: { model.isAmbientNoiseVisible },
                set: { _ in actions.toggleAmbientNoisePanel() }
            )
        )
        Menu(model.ambientNoiseSummary) {
            Button(model.isAmbientNoisePlaying ? "Pause Audio" : "Play Audio") {
                actions.toggleAmbientNoisePlayback()
            }
            Divider()
            ForEach(AmbientPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.selectAmbientNoisePreset(preset)
                }
            }
        }
        Toggle(
            "World Clock Strip",
            isOn: Binding(
                get: { model.isWorldClockVisible },
                set: { _ in actions.toggleWorldClock() }
            )
        )
        Menu(model.worldClockSummary) {
            Button("Copy Team Times") {
                actions.copyWorldClockTimes()
            }
            Divider()
            ForEach(WorldClockPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.selectWorldClockPreset(preset)
                }
            }
        }
        Toggle(
            "Quick Checklist",
            isOn: Binding(
                get: { model.isQuickChecklistVisible },
                set: { _ in actions.toggleQuickChecklist() }
            )
        )
        Menu(model.quickChecklistSummary) {
            Button("Copy as Markdown") {
                actions.copyQuickChecklistMarkdown()
            }
            Button("Clear Completed") {
                actions.clearQuickChecklistDone()
            }
        }
        Toggle(
            "Auto Day/Night Theme",
            isOn: Binding(
                get: { model.isAutoThemeVisible },
                set: { _ in actions.toggleAutoThemePanel() }
            )
        )
        Menu(model.autoThemeSummary) {
            Toggle(
                "Auto Schedule",
                isOn: Binding(
                    get: { model.isAutoThemeEnabled },
                    set: { _ in actions.toggleAutoThemeSchedule() }
                )
            )
            Divider()
            Button("Apply Light Now") {
                actions.applyAutoThemeLight()
            }
            Button("Apply Dark Now") {
                actions.applyAutoThemeDark()
            }
        }
        Toggle(
            "Bluetooth Audio HUD",
            isOn: Binding(
                get: { model.isBluetoothHudVisible },
                set: { _ in actions.toggleBluetoothHud() }
            )
        )
        Menu(model.bluetoothHudSummary) {
            Button("Refresh Devices") {
                actions.refreshBluetoothHud()
            }
        }
        Toggle(
            "Video Compressor & Trimmer",
            isOn: Binding(
                get: { model.isVideoToolsVisible },
                set: { _ in actions.toggleVideoTools() }
            )
        )
        Menu(model.videoToolsSummary) {
            Button("Compress Video...") {
                dismiss()
                actions.openVideoToolsCompress()
            }
            Button("Extract Audio (.m4a)...") {
                dismiss()
                actions.openVideoToolsExtractAudio()
            }
        }
        Toggle(
            "Battery Health & Charge Alert",
            isOn: Binding(
                get: { model.isBatteryHealthVisible },
                set: { _ in actions.toggleBatteryHealth() }
            )
        )
        Menu(model.batteryHealthSummary) {
            Button("Refresh Telemetry") {
                actions.refreshBatteryHealth()
            }
            Divider()
            ForEach(BatteryChargeTarget.allCases, id: \.self) { target in
                Button("Charge Target: \(target.title)") {
                    actions.selectBatteryChargeTarget(target)
                }
            }
        }
        Toggle(
            "Quick Camera Mirror",
            isOn: Binding(
                get: { model.isCameraMirrorVisible },
                set: { _ in actions.toggleCameraMirror() }
            )
        )
        Menu(model.cameraMirrorSummary) {
            Toggle(
                "Ring Light Rim",
                isOn: Binding(
                    get: { model.isCameraMirrorRingLightOn },
                    set: { _ in actions.toggleCameraMirrorRingLight() }
                )
            )
        }
        Toggle(
            "Visual Window Switcher",
            isOn: Binding(
                get: { model.isVisualSwitcherVisible },
                set: { _ in actions.toggleVisualSwitcher() }
            )
        )
        Menu(model.visualSwitcherSummary) {
            Button("Next Window") {
                dismiss()
                actions.openOrAdvanceVisualSwitcher()
            }
        }
        Toggle(
            "File Locksmith",
            isOn: Binding(
                get: { model.isFileLocksmithVisible },
                set: { _ in actions.toggleFileLocksmith() }
            )
        )
        Menu(model.fileLocksmithSummary) {
            Button("Inspect Clipboard Path") {
                dismiss()
                actions.inspectClipboardPathInFileLocksmith()
            }
        }
        Toggle(
            "Audio Device Mixer",
            isOn: Binding(
                get: { model.isAudioMixerVisible },
                set: { _ in actions.toggleAudioMixer() }
            )
        )
        Menu(model.audioMixerSummary) {
            Button("Outputs") {
                dismiss()
                actions.openAudioMixerTab(.outputs)
            }
            Button("Inputs") {
                dismiss()
                actions.openAudioMixerTab(.inputs)
            }
        }
        Toggle(
            "Monitor Brightness",
            isOn: Binding(
                get: { model.isMonitorBrightnessVisible },
                set: { _ in actions.toggleMonitorBrightness() }
            )
        )
        Menu(model.monitorBrightnessSummary) {
            Toggle(
                "Sync All Displays",
                isOn: Binding(
                    get: { model.isMonitorBrightnessSynced },
                    set: { _ in actions.toggleMonitorBrightnessSync() }
                )
            )
            Divider()
            ForEach(MonitorBrightnessPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.applyMonitorBrightnessPreset(preset)
                }
            }
            Divider()
            Button("Reset All (100%)") {
                actions.resetMonitorBrightnessAll()
            }
        }
        Toggle(
            "Menu Bar Organizer",
            isOn: Binding(
                get: { model.isMenuBarOrganizerVisible },
                set: { _ in actions.toggleMenuBarOrganizerHud() }
            )
        )
        Menu(model.menuBarOrganizerSummary) {
            Toggle(
                "Enable Divider",
                isOn: Binding(
                    get: { model.isMenuBarOrganizerEnabled },
                    set: { _ in actions.toggleMenuBarOrganizerEnabled() }
                )
            )
            Button(model.isMenuBarOrganizerCollapsed ? "Expand Hidden Icons" : "Collapse Left Icons") {
                actions.toggleMenuBarOrganizerCollapsed()
            }
        }
        Toggle(
            "Scrolling Capture Stitcher",
            isOn: Binding(
                get: { model.isScrollStitcherVisible },
                set: { _ in actions.toggleScrollStitcher() }
            )
        )
        Menu(model.scrollStitcherSummary) {
            Button("Add Clipboard Frame") {
                dismiss()
                actions.pasteFrameIntoScrollStitcher()
            }
        }
        Toggle(
            "Quick GIF Screen Recorder",
            isOn: Binding(
                get: { model.isScreenRecorderVisible },
                set: { _ in actions.toggleScreenRecorderHud() }
            )
        )
        Menu(model.screenRecorderSummary) {
            Button(model.isScreenRecordingActive ? "Stop Recording" : "Start Recording") {
                dismiss()
                actions.toggleScreenRecorderCapture()
            }
        }
        Toggle(
            "Local Voice Note",
            isOn: Binding(
                get: { model.isVoiceNoteVisible },
                set: { _ in actions.toggleVoiceNoteHud() }
            )
        )
        Menu(model.voiceNoteSummary) {
            Button(model.isVoiceNoteListening ? "Stop Dictation" : "Start Dictation") {
                dismiss()
                actions.toggleVoiceNoteDictation()
            }
        }
        Menu("Focus Dim (\(model.focusDimSummary))") {
            Button("Dimmer (+10%)") {
                actions.stepFocusDim(true)
            }
            Button("Brighter (-10%)") {
                actions.stepFocusDim(false)
            }
            Divider()
            ForEach(FocusDimPreset.allCases, id: \.self) { preset in
                Button(preset.title) {
                    actions.applyFocusDimPreset(preset)
                }
            }
        }
        Toggle(
            "Menu Bar System Monitor",
            isOn: Binding(
                get: { model.isMenuBarMonitorEnabled },
                set: { _ in actions.toggleMenuBarMonitor() }
            )
        )
        Menu("System Monitor Mode (\(model.menuBarMonitorMode.title))") {
            ForEach(MenuBarMonitorMode.allCases, id: \.self) { mode in
                Button(mode.title) {
                    actions.setMenuBarMonitorMode(mode)
                }
            }
        }
        Button("Welcome to Flash…") {
            dismiss()
            actions.welcome()
        }
        Divider()
        Button("Open Log Folder") {
            dismiss()
            actions.openLogFolder()
        }
    }

    private var updateMenuTitle: String {
        switch model.updateState {
        case .checking: "Checking for Updates\u{2026}"
        case .downloading(let version): "Downloading \(version)\u{2026}"
        case .ready(let update): "Update Ready (\(update.shortLabel))"
        case .installing: "Installing Update\u{2026}"
        case .upToDate: "Up to Date \u{2014} Check Again"
        case .failed: "Update Check Failed \u{2014} Retry"
        case .idle: "Check for Updates\u{2026}"
        }
    }
}
