import AppKit
import FlashCore

extension AppDelegate {
    var timers: RepeatingTimers {
        services.watcherServices?.timers ?? MainRunLoopTimers()
    }

    func makeWindow(_ spec: HostedWindowSpec, withProbe: Bool) -> HostedWindowController {
        let window = HostedWindowController(
            spec: spec, activator: services.activator, scheduler: services.scheduler,
            probe: withProbe && probe.isEnabled ? probe : nil, registry: hostedWindows)
        window.orderFront = services.orderWindow
        return window
    }

    func openLogFolder() {
        guard let logs = paths?.logs else { return }
        _ = services.performer.open(logs)
    }

    func openFullDiskAccessPane() {
        _ = services.performer.open(PaneNames.current.fullDiskAccessURL)
    }

    func setExpand(_ on: Bool) {
        hub?.setExpand(on)
        model.isExpandOn = on
    }

    // MARK: menu

    public var menuActions: MenuActions {
        var actions = MenuActions(
            open: { [weak self] in self?.controller?.show() },
            settings: { [weak self] in self?.openSettings(.general) },
            openLogFolder: { [weak self] in self?.openLogFolder() },
            quit: { [weak self] in self?.services.terminate() },
            setExpand: { [weak self] on in self?.setExpand(on) },
            welcome: { [weak self] in self?.openWelcome() },
            permission: { [weak self] in self?.openPermissionSheet(trigger: .menu) },
            filesSettings: { [weak self] in self?.openSettings(.files) },
            appActionsSettings: { [weak self] in self?.openSettings(.appActions) },
            accountSettings: { [weak self] in self?.openSettings(.account) },
            installPlugin: { [weak self] in self?.openPluginFolderReview() },
            installGitPlugin: { [weak self] in self?.openPluginGitFetch() },
            installCli: { [weak self] in self?.installFlashCli() },
            installBoxPlugin: { [weak self] in self?.chooseBoxPluginFolder() },
            installScripts: { [weak self] in self?.chooseScriptsFolder() },
            setPluginEnabled: { [weak self] id, on in self?.setPluginEnabled(id, on) },
            removePlugin: { [weak self] id in self?.removePlugin(id) },
            openScope: { [weak self] name in
                guard let controller = self?.controller else { return }
                controller.show()
                controller.enterScope(named: name)
            },
            toggleActiveTimer: { [weak self] id in self?.timerReconciler?.toggleTimer(id: id) },
            copyLatestClipboard: { text in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            },
            openScreenRuler: { [weak self] in self?.openScreenRuler() },
            toggleFocusDim: { [weak self] in self?.toggleFocusDim() },
            stepFocusDim: { [weak self] up in self?.stepFocusDim(up: up) },
            applyFocusDimPreset: { [weak self] preset in self?.applyFocusDimPreset(preset) },
            toggleMenuBarMonitor: { [weak self] in self?.toggleMenuBarMonitor() },
            setMenuBarMonitorMode: { [weak self] mode in self?.setMenuBarMonitorMode(mode) },
            openSnapZones: { [weak self] in self?.openSnapZones() },
            toggleMicMute: { [weak self] in self?.toggleMicMute() },
            setMicMuted: { [weak self] wanted in self?.setMicMuted(wanted) },
            refreshMicMute: { [weak self] in self?.refreshMicMute() },
            readAloud: { [weak self] in self?.readAloudSelectedOrClipboard() },
            stopReadAloud: { [weak self] in self?.stopReadAloud() },
            toggleNightDim: { [weak self] in self?.toggleNightDim() },
            applyNightDimPreset: { [weak self] preset in self?.applyNightDimPreset(preset) },
            stepNightDim: { [weak self] dimmer in self?.stepNightDim(dimmer: dimmer) },
            stepNightWarmth: { [weak self] warmer in self?.stepNightWarmth(warmer: warmer) },
            resetNightDim: { [weak self] in self?.resetNightDim() },
            toggleCursorSpotlight: { [weak self] in self?.toggleCursorSpotlight() },
            cycleCursorSpotlightStyle: { [weak self] in self?.cycleCursorSpotlightStyle() },
            setCursorSpotlightStyle: { [weak self] style in self?.setCursorSpotlightStyle(style) },
            adjustCursorSpotlightRadius: { [weak self] larger in self?.adjustCursorSpotlightRadius(larger: larger) },
            toggleFloatingTimer: { [weak self] in self?.toggleFloatingTimer() },
            startFloatingTimerPreset: { [weak self] preset in self?.startFloatingTimerPreset(preset) },
            startFloatingStopwatch: { [weak self] in self?.startFloatingStopwatch() },
            toggleFloatingTimerPlayPause: { [weak self] in self?.toggleFloatingTimerPlayPause() },
            extendFloatingTimer: { [weak self] seconds in self?.extendFloatingTimer(seconds: seconds) },
            resetFloatingTimer: { [weak self] in self?.resetFloatingTimer() },
            toggleColorLoupe: { [weak self] in self?.toggleColorLoupe() },
            pickColorLoupe: { [weak self] target in self?.pickColorLoupe(target: target) },
            cycleColorLoupeFormat: { [weak self] in self?.cycleColorLoupeFormat() },
            swapColorLoupePair: { [weak self] in self?.swapColorLoupePair() },
            toggleDisplayInspector: { [weak self] in self?.toggleDisplayInspector() },
            teleportWindowNextDisplay: { [weak self] in self?.teleportActiveWindowToNextDisplay() },
            copyDisplaySpecs: { [weak self] in self?.copyDisplaySpecs() },
            toggleKeyVisualizer: { [weak self] in self?.toggleKeyVisualizer() },
            toggleKeyVisualizerMode: { [weak self] in self?.toggleKeyVisualizerMode() },
            startBreakCurtain: { [weak self] preset in self?.startBreakCurtain(preset: preset) },
            skipBreakCurtain: { [weak self] in self?.skipBreakCurtain() },
            toggleTeleprompter: { [weak self] in self?.toggleTeleprompter() },
            pasteTeleprompterScript: { [weak self] in self?.pasteTeleprompterScript() },
            toggleScreenDraw: { [weak self] in self?.toggleScreenDraw() },
            startQuickScreenshot: { [weak self] in self?.startQuickScreenshot() },
            toggleAmbientNoisePanel: { [weak self] in self?.toggleAmbientNoisePanel() },
            toggleAmbientNoisePlayback: { [weak self] in self?.toggleAmbientNoisePlayback() },
            selectAmbientNoisePreset: { [weak self] preset in self?.selectAmbientNoisePreset(preset) },
            toggleWorldClock: { [weak self] in self?.toggleWorldClock() },
            copyWorldClockTimes: { [weak self] in self?.copyWorldClockTimes() },
            selectWorldClockPreset: { [weak self] preset in self?.selectWorldClockPreset(preset) },
            toggleQuickChecklist: { [weak self] in self?.toggleQuickChecklist() },
            copyQuickChecklistMarkdown: { [weak self] in self?.copyQuickChecklistMarkdown() },
            clearQuickChecklistDone: { [weak self] in self?.clearQuickChecklistDone() },
            toggleAutoThemePanel: { [weak self] in self?.toggleAutoThemePanel() },
            toggleAutoThemeSchedule: { [weak self] in self?.toggleAutoThemeSchedule() },
            applyAutoThemeLight: { [weak self] in self?.applyAutoThemeLight() },
            applyAutoThemeDark: { [weak self] in self?.applyAutoThemeDark() },
            toggleBluetoothHud: { [weak self] in self?.toggleBluetoothHud() },
            refreshBluetoothHud: { [weak self] in self?.refreshBluetoothHud() },
            toggleVideoTools: { [weak self] in self?.toggleVideoTools() },
            openVideoToolsCompress: { [weak self] in self?.openVideoToolsCompress() },
            openVideoToolsExtractAudio: { [weak self] in self?.openVideoToolsExtractAudio() },
            toggleBatteryHealth: { [weak self] in self?.toggleBatteryHealth() },
            refreshBatteryHealth: { [weak self] in self?.refreshBatteryHealth() },
            selectBatteryChargeTarget: { [weak self] target in self?.selectBatteryChargeTarget(target) },
            toggleCameraMirror: { [weak self] in self?.toggleCameraMirror() },
            toggleCameraMirrorRingLight: { [weak self] in self?.toggleCameraMirrorRingLight() },
            toggleVisualSwitcher: { [weak self] in self?.toggleVisualSwitcher() },
            openOrAdvanceVisualSwitcher: { [weak self] in self?.openOrAdvanceVisualSwitcher() },
            toggleFileLocksmith: { [weak self] in self?.toggleFileLocksmith() },
            inspectClipboardPathInFileLocksmith: { [weak self] in self?.inspectClipboardPathInFileLocksmith() },
            toggleAudioMixer: { [weak self] in self?.toggleAudioMixer() },
            openAudioMixerTab: { [weak self] tab in self?.openAudioMixerTab(tab) },
            toggleMonitorBrightness: { [weak self] in self?.toggleMonitorBrightness() },
            toggleMonitorBrightnessSync: { [weak self] in self?.toggleMonitorBrightnessSync() },
            applyMonitorBrightnessPreset: { [weak self] preset in self?.applyMonitorBrightnessPreset(preset) },
            resetMonitorBrightnessAll: { [weak self] in self?.resetMonitorBrightnessAll() },
            toggleMenuBarOrganizerHud: { [weak self] in self?.toggleMenuBarOrganizerHud() },
            toggleMenuBarOrganizerEnabled: { [weak self] in self?.toggleMenuBarOrganizerEnabled() },
            toggleMenuBarOrganizerCollapsed: { [weak self] in self?.toggleMenuBarOrganizerCollapsed() },
            toggleScreenRecorderHud: { [weak self] in self?.toggleScreenRecorderHud() },
            toggleScreenRecorderCapture: { [weak self] in self?.toggleScreenRecorderCapture() },
            toggleVoiceNoteHud: { [weak self] in self?.toggleVoiceNoteHud() },
            toggleVoiceNoteDictation: { [weak self] in self?.toggleVoiceNoteDictation() },
            checkForUpdates: { [weak self] in self?.checkForUpdates() },
            installUpdate: { [weak self] in self?.installReadyUpdate() },
            openUpdateNotes: { [weak self] in self?.openUpdateNotes() },
            openWhatsNew: { [weak self] in self?.openWhatsNew() })
        actions.openMcpHub = { [weak self] in self?.openMcpHub() }
        actions.toggleMcpGateway = { [weak self] in self?.toggleMcpGateway() }
        actions.openSparks = { [weak self] in self?.openSparks(threadId: self?.model.sparksPrimaryThreadId) }
        actions.approveTopSparks = { [weak self] in self?.approveTopSparksRequest(decision: "allow_once") }
        actions.denyTopSparks = { [weak self] in self?.approveTopSparksRequest(decision: "deny") }
        actions.switchToNightlyRecovery = { [weak self] in self?.switchToNightlyToRecover() }
        return actions
    }

    // MARK: windows

    public func openSettings(_ target: SettingsTarget) {
        let settingsCore: CoreClient = core ?? UnavailableCore()
        controller?.hide(.action)
        if settingsWindow == nil {
            let window = makeWindow(
                HostedWindowSpec(
                    title: "Flash Settings", identifier: "flash.settings",
                    size: NSSize(width: SettingsMetrics.width, height: SettingsMetrics.height),
                    autosaveName: nil,
                    borderless: false,
                    unifiedToolbar: true,
                    cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                    showsInDock: true),
                withProbe: true)
            window.fallbackDelay = SettingsMetrics.activationDelay
            window.onClose = { [weak self] in
                self?.settingsModel?.windowWillGoAway()
                self?.settingsModel?.detach()
                self?.settingsModel = nil
                self?.updateFilesPagePoll()
            }
            window.onResignKey = { [weak self] in self?.settingsModel?.windowWillGoAway() }
            window.onCancel = { [weak self] in
                guard let model = self?.settingsModel, model.recordingTarget != nil else { return false }
                model.windowWillGoAway()
                return true
            }
            settingsWindow = window
        }
        if settingsModel == nil {
            if let core {
                flashShortcutCombos = Set(((try? core.rowActionShortcuts()) ?? []).map(\.combo))
            }
            let icons = self.icons
            let commands = commandHotKeys
            let account = AccountModel(core: settingsCore, notifier: notifier)
            account.onAttentionChanged = { [weak self] needs in
                self?.model.accountNeedsAttention = needs
            }
            let pluginOpenURL: PluginSignInModel.URLOpener
            if paths?.switches.loopbackFollowUrlOpens == true {
                let opener = LoopbackFollowOpener()
                pluginOpenURL = { opener.open($0) }
            } else {
                pluginOpenURL = AccountModel.liveOpenURL
            }
            let model = SettingsModel(
                core: settingsCore, loginItem: loginItem ?? FakeLoginItem(), store: store, recorder: recorder,
                sources: SettingsSources(
                    appTitle: { [weak icons] id in icons?.appTitle(forIconKey: id) },
                    hotkeyProblems: { [weak commands] in commands?.problems ?? [:] },
                    inputSources: { SystemInputSourceAPI.listEnabledKeyboardSources() },
                    secretsResponder: secretsResponder,
                    onPluginsChanged: { [weak self] in self?.refreshPlugins() },
                    pluginOpenURL: pluginOpenURL,
                    deferInputSources: true),
                account: account)
            model.onOpenLogFolder = { [weak self] in self?.openLogFolder() }
            model.onOpenConfig = { [weak self] in
                if let dataFolder = self?.paths?.dataFolder {
                    _ = self?.services.performer.open(dataFolder.appending(path: "config.toml"))
                }
            }
            model.onHomeChanged = { [weak self] in self?.controller?.homeInputsChanged() }
            model.calendar.onOpenCalendarWindow = { [weak self] in self?.openCalendarWindow() }
            model.mcpSettings.onOpenMcpHub = { [weak self] in self?.openMcpHub() }
            model.announcer = services.announcer
            model.web.log = services.log
            model.onAppearance = { [weak self] _ in self?.applyUISettings() }
            model.onHotkeysChanged = { [weak self] in self?.applyCommandHotkeys() }
            model.onPageChange = { [weak self] _ in self?.updateFilesPagePoll() }
            model.updateState = self.model.updateState
            if let updater {
                model.updateTrack = updater.selectedTrack
            } else {
                model.updateTrack = AppReleaseChannel.selectedTrack(store: store, installed: self.model.releaseChannel)
            }
            model.onUpdateTrackChanged = { [weak self] track in self?.setUpdateTrack(track) }
            model.onCheckForUpdates = { [weak self] in self?.checkForUpdatesFromSettings() }
            model.onInstallReadyUpdate = { [weak self] in self?.installReadyUpdate() }
            model.isCoreUnavailable = (self.core == nil)
            model.coreStartError = self.model.startError
            model.isDatabaseTooNew = (self.model.startErrorKind == .databaseTooNew)
            model.onSwitchToNightly = { [weak self] in self?.switchToNightlyToRecover() }
            if let dangling = self.model.dangling { model.updateDangling(dangling) }
            if self.core != nil {
                wireSnippets(model)
                wireClipboard(model)
                wireFiles(model.files)
                wireAppActions(model)
                wireErgonomics(model)
                wireFocusAndDictationSettings(model)
                model.windows.installedApps = { [weak self] in
                    self?.discovery?.installedApps ?? []
                }
                model.windows.reload()
                model.windows.onHotkeysChanged = { [weak self] in
                    self?.applyCommandHotkeys()
                }
                model.windows.captureWindows = { [weak self] in
                    guard let applier = self?.layoutApplier else {
                        return LayoutCaptureResult(screens: [], windows: [], totalFound: 0)
                    }
                    return await applier.captureCurrentWindows()
                }
            }
            settingsModel = model
        }
        guard let model = settingsModel, let window = settingsWindow else { return }
        model.isCoreUnavailable = (self.core == nil)
        model.coreStartError = self.model.startError
        model.isDatabaseTooNew = (self.model.startErrorKind == .databaseTooNew)
        model.focus(self.core == nil ? .general : target)
        window.show(
            SettingsView(model: model, onClose: { [weak window] in window?.close() }),
            model: model
        )
        updateFilesPagePoll()
    }

    /// The Files page probes Full Disk Access every second while it is shown, so a grant in System
    /// Settings shows there without a relaunch; no timer runs otherwise.
    func updateFilesPagePoll() {
        let shown = settingsModel?.page == .files && files != nil
        if shown, filesPagePoll == nil {
            filesPagePoll = timers.start(interval: GrantPoller.interval, tolerance: GrantPoller.tolerance) {
                [weak self] in
                self?.files?.refreshAccess(fresh: true)
            }
        } else if !shown {
            filesPagePoll?.cancel()
            filesPagePoll = nil
        }
    }

    public func openWhatsNew(overrideNotes: String? = nil) {
        controller?.hide(.action)
        if overrideNotes == nil {
            whatsNew?.markSeen()
        }
        if whatsNewWindow == nil {
            whatsNewWindow = makeWindow(
                HostedWindowSpec(
                    title: "What's New in Flash", identifier: "flash.whats-new",
                    size: NSSize(width: SettingsMetrics.notesWidth, height: SettingsMetrics.notesHeight),
                    autosaveName: nil,
                    borderless: true),
                withProbe: false)
        }
        let window = whatsNewWindow
        let notesText = overrideNotes ?? whatsNew?.notes ?? WhatsNew.placeholder
        window?.show(
            WhatsNewView(notes: notesText) { [weak window] in
                window?.close()
            },
            model: nil
        )
    }

    public func checkForUpdates() {
        if let updater {
            updater.checkNow(userInitiated: true)
        } else {
            _ = services.performer.open(model.selectedUpdateTrack.releasesPageURL)
        }
    }

    public func checkForUpdatesFromSettings() {
        if let updater {
            updater.checkNow(userInitiated: true, reportManualCompletion: false)
        } else {
            _ = services.performer.open(model.selectedUpdateTrack.releasesPageURL)
        }
    }

    public func setUpdateTrack(_ track: AppReleaseChannel) {
        AppReleaseChannel.setSelectedTrack(track, store: store)
        model.selectedUpdateTrack = track
        if let updater {
            updater.setSelectedTrack(track, triggerCheck: true, reportManualCompletion: false)
        }
    }

    public func installReadyUpdate() {
        updater?.installReadyUpdate()
    }

    func presentManualUpdateResult(_ state: UpdateState) {
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        switch state {
        case .ready(let update):
            alert.alertStyle = .informational
            alert.messageText = update.summaryTitle
            alert.informativeText =
                update.isChannelSwitch
                ? "The verified \(update.channel.trackTitle) build is downloaded and ready. Flash will restart to finish switching while keeping all permissions and settings."
                : "The verified update is downloaded and ready. Flash will restart to finish installing."
            alert.addButton(withTitle: update.isChannelSwitch ? "Switch & Restart" : "Install & Restart")
            if !update.releaseNotes.isEmpty {
                alert.addButton(withTitle: "Release Notes")
            }
            alert.addButton(withTitle: "Later")
            let response = alert.runModal()
            if response == .alertFirstButtonReturn {
                installReadyUpdate()
            } else if !update.releaseNotes.isEmpty, response == .alertSecondButtonReturn {
                openUpdateNotes()
            }
        case .upToDate:
            alert.alertStyle = .informational
            alert.messageText = "You're up to date"
            alert.informativeText = "Flash \(AppReleaseChannel.appVersion()) is the latest version."
            alert.addButton(withTitle: "OK")
            alert.runModal()
        case .failed(let message):
            alert.alertStyle = .warning
            alert.messageText = "Update check failed"
            alert.informativeText = message
            alert.addButton(withTitle: "OK")
            alert.addButton(withTitle: "Open Releases")
            if alert.runModal() == .alertSecondButtonReturn {
                _ = services.performer.open(model.selectedUpdateTrack.releasesPageURL)
            }
        case .idle, .checking, .downloading, .installing:
            break
        }
    }

    public func openUpdateNotes() {
        if let notes = model.updateState.readyUpdate?.releaseNotes, !notes.isEmpty {
            openWhatsNew(overrideNotes: notes)
        } else {
            openWhatsNew()
        }
    }

    /// The first-use sheet. A snippet save asks once per launch; a paste pick every time.
    public func openPermissionSheet(trigger: PermissionTrigger) {
        guard let prompts else { return }
        if trigger == .snippetSave {
            guard !hasAskedOnSnippetSave else { return }
            hasAskedOnSnippetSave = true
        }
        // Clipboard step shows when prompts.isGranted already passes; Screen Recording shows when
        // screenRecordingGranted is false.
        if trigger != .clipboard, trigger != .screenRecording, prompts.isGranted {
            return
        }
        if trigger == .screenRecording, prompts.isScreenRecordingGranted {
            return
        }
        if onboarding == nil {
            let presenter = OnboardingPresenter(prompts: prompts, timers: timers) { [weak self] in
                guard let self else {
                    return HostedWindowController(
                        spec: HostedWindowSpec(
                            title: "Flash", identifier: "flash.onboarding",
                            size: NSSize(
                                width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight),
                            autosaveName: nil),
                        activator: SystemActivator(), scheduler: MainScheduler(), probe: nil, registry: HostedWindows())
                }
                return self.makeWindow(
                    HostedWindowSpec(
                        title: "Flash", identifier: "flash.onboarding",
                        size: NSSize(width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight),
                        autosaveName: nil,
                        borderless: true),
                    withProbe: true)
            }
            presenter.onGranted = { [weak self] in
                self?.hub?.accessMayHaveChanged()
                self?.refreshStatus()
            }
            presenter.onQuit = { [weak self] in self?.services.terminate() }
            onboarding = presenter
        }
        let parent = trigger == .snippetSave ? settingsWindow?.window : nil
        let state = hub?.privacy.state
        onboarding?.show(
            on: parent,
            clipboardStep: trigger == .clipboard && state?.offersPane == true,
            screenRecordingStep: trigger == .screenRecording)
        probe.write("onboarding shown trigger=\(trigger)")
    }

    /// Opens the Automation refused window for `targetID` and `commandName`.
    public func openAutomationDeniedSheet(
        targetID: String, commandName: String, commandTitle: String? = nil
    ) {
        guard let target = AutomationTarget.byID(targetID) else { return }
        let commandID = "commands:system.\(commandName)"
        let fallbackTitle =
            commandName == "add_to_reading_list"
            ? "Add to Reading List"
            : commandName.replacingOccurrences(of: "_", with: " ").capitalized
        let title =
            commandTitle
            ?? ((try? core?.commandList()) ?? []).first(where: { $0.itemKey == commandID })?.title
            ?? fallbackTitle
        ensureAutomationDeniedPresenter()
        automationDenied?.show(target: target, commandTitle: title)
        probe.write("automation denied shown target=\(targetID)")
    }

    func openPersonalDeniedSheet(title: String, bodyText: String, settingsURL: URL, targetID: String) {
        ensureAutomationDeniedPresenter()
        automationDenied?.showCustom(title: title, bodyText: bodyText, settingsURL: settingsURL)
        probe.write("personal denied shown target=\(targetID)")
    }

    private func ensureAutomationDeniedPresenter() {
        guard automationDenied == nil else { return }
        automationDenied = AutomationDeniedPresenter(
            panes: PaneNames.current,
            openURL: { [weak self] url in _ = self?.services.performer.open(url) },
            makeWindow: { [weak self] in
                guard let self else {
                    return HostedWindowController(
                        spec: HostedWindowSpec(
                            title: "Flash", identifier: "flash.automation.denied",
                            size: NSSize(
                                width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight),
                            autosaveName: nil),
                        activator: SystemActivator(), scheduler: MainScheduler(), probe: nil,
                        registry: HostedWindows())
                }
                return self.makeWindow(
                    HostedWindowSpec(
                        title: "Flash", identifier: "flash.automation.denied",
                        size: NSSize(
                            width: SettingsMetrics.onboardingWidth, height: SettingsMetrics.onboardingHeight),
                        autosaveName: nil,
                        borderless: true),
                    withProbe: true)
            })
    }

    private func wireAppActions(_ model: SettingsModel) {
        let reader =
            consentReader
            ?? ConsentReader(
                platform: services.appleEventPlatform, scheduler: services.scheduler, log: services.log,
                override: paths?.switches.automationOverride)
        let channel =
            appleEventChannel
            ?? AppleEventChannel(platform: services.appleEventPlatform, scheduler: services.scheduler)
        model.appActions = AppActionsSettingsModel(
            listedCommands: { [weak model] in model?.commands ?? [] },
            reader: reader,
            channel: channel,
            prompts: prompts,
            contactSource: makeContactSource(paths: paths),
            reminderStore: makeReminderStore(paths: paths),
            panes: PaneNames.current,
            probe: probe.isEnabled ? probe : nil,
            openURL: { [weak self] url in _ = self?.services.performer.open(url) },
            deferRowBuild: true)
        model.web.freeWebPanel = { [weak self] in self?.controller?.freeWebPanel() }
    }

    /// The first-launch welcome window; "Done" and "Skip all" both store that it was seen.
    public func openWelcome() {
        guard let prompts, let hub else { return }
        controller?.hide(.action)
        let welcome = WelcomeModel(
            prompts: prompts, clipboard: hub.welcomeClipboard, privacy: hub.privacy,
            ownWrites: paster as? EventPaster, probe: probe.isEnabled ? probe : nil)
        welcome.onDone = { [weak self] in
            self?.store.set("1", forKey: WelcomeModel.storeKey)
            self?.store.set("", forKey: WelcomeModel.resumeStepKey)
            self?.welcomeFilesAnswered()
            self?.welcomeWindow?.close()
        }
        welcome.onOpenLauncher = { [weak self] in
            self?.completeOnboardingWithConfetti(press: nil)
        }
        welcome.onStepChanged = { [weak self] step in
            if step == .permissions {
                self?.store.set(String(step.rawValue), forKey: WelcomeModel.resumeStepKey)
            } else {
                self?.store.set("", forKey: WelcomeModel.resumeStepKey)
            }
        }
        if let saved = store.string(forKey: WelcomeModel.resumeStepKey),
            let raw = Int(saved),
            let resumed = WelcomeModel.Step(rawValue: raw)
        {
            welcome.restoreStep(resumed)
        }
        welcome.onSelectHotkey = { [weak self] combo in
            guard let self else { return }
            let toml = "\"\(combo)\""
            try? self.core?.setSetting("commands.launcher_hotkey", toml)
            self.hotkeys?.apply(settingFragment: toml)
        }
        if let current = try? core?.setting("commands.launcher_hotkey") {
            let trimmed = current.trimmingCharacters(in: .whitespacesAndNewlines).trimmingCharacters(
                in: CharacterSet(charactersIn: "\""))
            welcome.syncInitialHotkey(trimmed)
        }
        welcome.openFilesPane = { [weak self] in
            self?.store.set(String(WelcomeModel.Step.permissions.rawValue), forKey: WelcomeModel.resumeStepKey)
            self?.openFullDiskAccessPane()
        }
        welcome.onFilesAnswered = { [weak self] in self?.welcomeFilesAnswered() }
        welcome.filesSteps = PaneNames.current.fullDiskAccessSteps
        welcome.filesAccess = { [weak self] in
            if let files = self?.files {
                files.refreshAccess(fresh: true)
                return files.accessState.isGranted
            }
            self?.standaloneAccess?.refresh(fresh: true)
            return self?.standaloneAccess?.accessState.isGranted
        }
        welcome.refresh()
        if files != nil {
            files?.scans.waitsForWelcome = welcome.isFilesUnanswered
        }
        welcome.onQuit = { [weak self] in self?.services.terminate() }
        welcome.onRelaunch = { [weak self] in self?.relaunchCurrentApp() }
        welcomeModel = welcome
        if welcomeWindow == nil {
            let window = makeWindow(
                HostedWindowSpec(
                    title: "Welcome to Flash", identifier: "flash.welcome",
                    size: NSSize(width: OnboardingMetrics.width, height: OnboardingMetrics.height),
                    autosaveName: nil,
                    borderless: true),
                withProbe: true)
            window.onClose = { [weak self] in
                self?.welcomePoller?.stop()
                self?.welcomePoller = nil
                self?.files?.scans.waitsForWelcome = false
            }
            welcomeWindow = window
        }
        let poller = WelcomePermissionPoller(timers: timers) { [weak self, weak welcome] in
            welcome?.refresh()
            self?.hub?.accessMayHaveChanged()
        }
        welcomePoller?.stop()
        welcomePoller = poller
        poller.start()
        welcomeWindow?.show(WelcomeView(model: welcome), model: welcome)
        probe.write("welcome shown")
    }

    func relaunchCurrentApp() {
        relaunchApp(at: Bundle.main.bundleURL)
    }

    func relaunchApp(at bundleURL: URL) {
        guard !probe.isEnabled, bundleURL.pathExtension == "app" else {
            services.terminate()
            return
        }
        let pid = String(ProcessInfo.processInfo.processIdentifier)
        let proc = Process()
        proc.executableURL = URL(filePath: "/bin/sh")
        proc.arguments = [
            "-c",
            "while kill -0 \"$1\" 2>/dev/null; do sleep 0.1; done; exec /usr/bin/open -a \"$2\"",
            "_",
            pid,
            bundleURL.path(percentEncoded: false),
        ]
        try? proc.run()
        services.terminate()
    }

    func welcomeFilesAnswered() {
        store.set("1", forKey: WelcomeModel.filesShownKey)
        files?.scans.waitsForWelcome = false
    }

    /// The Snippets page: its writes reach the watcher, and the first expandable save without the
    /// grant opens the sheet on the settings window.
    private func wireSnippets(_ model: SettingsModel) {
        model.snippetStatus = self.model.snippetStatus
        model.isPasteRefused = self.model.isPasteRefused
        // The hub read the list at start and after every write; the page takes that copy.
        model.snippetsLoaded(hub?.snippetList ?? [])
        let editor = model.snippetEditor
        editor.onSaved = { [weak self] list in
            guard let self else { return }
            self.hub?.applySnippets(list)
            let expandable = list.contains { !$0.isDisabled }
            if expandable, self.hub?.isExpandOn == true, self.prompts?.isGranted == false {
                self.openPermissionSheet(trigger: .snippetSave)
            }
        }
        editor.onExpandChanged = { [weak self] on in self?.setExpand(on) }
        editor.onOpenPermission = { [weak self] in self?.openPermissionSheet(trigger: .menu) }
        editor.onOpenPasteboardPane = { [weak self] in self?.prompts?.openPasteboardPane() }
    }

    /// The Clipboard page: links its status, pane action and app picker.
    private func wireClipboard(_ model: SettingsModel) {
        model.pasteboardState = self.model.pasteboardState
        model.clipboard.onOpenPasteboardPane = { [weak self] in self?.prompts?.openPasteboardPane() }
        model.clipboard.onClipHistoryRemoved = { [weak self] removal in self?.clipHistoryRemoved(removal) }
        let fileSystem = services.fileSystem
        model.clipboard.pickApp = {
            let panel = NSOpenPanel()
            panel.allowedContentTypes = [.applicationBundle]
            panel.directoryURL = URL(filePath: "/Applications", directoryHint: .isDirectory)
            panel.canChooseDirectories = false
            panel.allowsMultipleSelection = false
            guard panel.runModal() == .OK, let url = panel.url else { return nil }
            guard case .success(let bundle) = fileSystem.read(url.path(percentEncoded: false)) else { return nil }
            return bundle.record.stableID
        }
    }

    private func wireFiles(_ page: FilesSettingsModel) {
        page.snapshot = { [weak self] in
            guard let files = self?.files else { return nil }
            return FilesSnapshot(
                isAccessGranted: files.accessState.isGranted, status: files.status, blocked: files.blocked,
                nonLocal: files.nonLocal, unreachable: files.unreachableRoots, expired: files.expiredRoots)
        }
        page.onGrant = { [weak self] in self?.openFullDiskAccessPane() }
        page.onRebuild = { [weak self] in self?.files?.rebuild() }
        page.pickFolder = {
            let panel = NSOpenPanel()
            // On macOS 27 the two choose switches follow `allowedContentTypes` once it is set, and an
            // empty list keeps the explicit choice, so it is set first.
            panel.allowedContentTypes = []
            panel.canChooseDirectories = true
            panel.canChooseFiles = false
            panel.allowsMultipleSelection = false
            return panel.runModal() == .OK ? panel.url?.path(percentEncoded: false) : nil
        }
        page.refresh()
    }
}
