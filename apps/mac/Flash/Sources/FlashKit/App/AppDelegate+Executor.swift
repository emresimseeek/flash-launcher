import AppKit
import FlashCore

extension AppDelegate {
    // MARK: actions

    func makeExecutor(paths: DataPaths, controller: LauncherController) {
        let services = self.services
        let log = services.log
        let layout = KeyLayout()
        let access: PostEventAccess = paths.switches.isAccessDenied ? DeniedAccess() : services.postEventAccess
        self.access = access
        let gate = PostEventGate(access: access)
        self.gate = gate
        let paster = EventPaster(
            services: PasteServices(
                pasteboard: services.pasteboard, poster: services.poster, layout: layout, gate: gate,
                scheduler: services.scheduler, probe: probe.isEnabled ? probe : nil, log: log))
        self.paster = paster
        let channel = AppleEventChannel(platform: services.appleEventPlatform, scheduler: services.scheduler)
        appleEventChannel = channel
        consentReader = ConsentReader(
            platform: services.appleEventPlatform, scheduler: services.scheduler, log: log,
            override: paths.switches.automationOverride)
        let runner: SystemCommandRunner =
            paths.switches.recordsSystemCommands
            ? RecordingRunner(probe: probe)
            : LiveSystemRunner(
                platform: services.systemPlatform, gate: gate,
                lockKeys: LockKeyServices(poster: services.poster, layout: layout, scheduler: services.scheduler),
                log: log, channel: channel)
        let performer: ActionPerformer = makeActionPerformer(paths: paths)
        let executor = ActionExecutor(
            performer: performer, runner: runner, paster: paster, pasteboard: services.pasteboard, log: log)
        executor.runProgram = { [weak self] itemKey throws(FlashError) in
            guard let core = self?.core else { return 0 }
            return try core.runProgram(itemKey)
        }
        wireRecordProgramFilter(executor: executor, paths: paths)
        let imageRunner = ImageToolRunner(
            recordMode: paths.switches.recordsSystemCommands,
            recordHook: { [weak probe] line in Task { @MainActor in probe?.write(line) } }
        )
        executor.onRunImageTool = { [weak self, weak controller] itemKey, origin in
            guard let job = ImageToolJob.parse(programKey: itemKey) else {
                self?.model.actionFinished("Invalid image job", kind: .program)
                self?.refreshStatus()
                return
            }
            controller?.showTransientMessage("Processing image\u{2026}")
            DispatchQueue.global(qos: .userInitiated).async { [weak self, weak controller] in
                let outcome = imageRunner.run(job)
                Task { @MainActor [weak self, weak controller] in
                    let message: String
                    switch outcome {
                    case .succeeded(let count, _):
                        message = count == 1 ? "Saved processed image" : "Saved \(count) processed images"
                    case .recorded(_, let count):
                        message = count == 1 ? "Recorded image tool" : "Recorded image tool (\(count))"
                    case .failed(let text):
                        message = text
                    }
                    self?.model.actionFinished(message, kind: .program)
                    self?.refreshStatus()
                    if origin == .panel {
                        controller?.showTransientMessage(message)
                    }
                }
            }
        }
        executor.loadClip = { [weak self] id in
            do throws(FlashError) {
                return try self?.core?.clipPayload(id: id)
            } catch {
                self?.services.log.write(.error, "paste: the clip could not be read: \(error.kind)")
                return nil
            }
        }
        executor.onOpenResult = { [weak self] path, error in self?.openFinished(path: path, error: error) }
        executor.onAutomationDenied = { [weak self] targetID, commandName in
            self?.openAutomationDeniedSheet(targetID: targetID, commandName: commandName)
        }
        executor.onFlashCommand = { [weak self] name in self?.runFlashCommand(name) }
        executor.onShowList = { [weak self, weak controller] name, origin in
            if name == "text" {
                self?.openSelectedText(origin: origin == .hotkey ? .hotkey : .panel)
            } else if name == "now_playing" {
                controller?.enterNowPlayingScope()
            } else {
                _ = controller?.enterScope(named: name)
            }
        }
        if let core {
            setupSelection(core: core, paster: paster, layout: layout, gate: gate, controller: controller)
            setupIntegrations(core: core, controller: controller, paths: paths)
        }
        executor.onOpenPlugin = { [weak self, weak controller] id, text in
            if text.isEmpty, let self, let plugin = controller?.plugin(id: id),
                plugin.inputSelection || plugin.inputClipboard, plugin.inputAllowed
            {
                self.openPluginWithInput(plugin, origin: controller?.isShown == true ? .panel : .hotkey)
            } else {
                controller?.enterPluginScope(id, carrying: text)
            }
        }
        executor.onCreatePlugin = { [weak self, weak controller] template, name in
            guard let self, let core = self.core else { return }
            controller?.showTransientMessage("Creating\u{2026}")
            DispatchQueue.global(qos: .userInitiated).async { [weak self, weak controller] in
                do {
                    let action = try core.createPlugin(template: template, name: name)
                    Task { @MainActor [weak self, weak controller] in
                        controller?.hide(.action)
                        self?.executor?.perform(action, row: nil, origin: .panel)
                    }
                } catch {
                    let msg = (error as? FlashError)?.message ?? error.localizedDescription
                    Task { @MainActor [weak controller] in
                        controller?.showTransientMessage(msg)
                    }
                }
            }
        }
        let coreClient = self.core
        let windowMover = WindowMover(
            place: { [weak coreClient] req throws(FlashError) in
                guard let coreClient else {
                    throw FlashError(kind: .internal, message: "core not started", details: "")
                }
                return try coreClient.windowPlace(req)
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: { [weak probe] line in Task { @MainActor in probe?.write(line) } }
        )
        windowMover.onMissingAccessibility = { [weak self] in
            self?.openPermissionSheet(trigger: .pastePick)
        }
        windowMover.onStatus = { [weak self] (text: String?, origin: ActionOrigin) in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
            if text != nil, origin == .panel {
                self.controller?.showMessage()
            }
        }
        let layoutApplier = LayoutApplier(
            layouts: { [weak coreClient] () throws(FlashError) in
                guard let coreClient else { return [] }
                return try coreClient.windowLayouts()
            },
            place: { [weak coreClient] req throws(FlashError) in
                guard let coreClient else {
                    throw FlashError(kind: .internal, message: "core not started", details: "")
                }
                return try coreClient.windowPlace(req)
            },
            recordMode: paths.switches.recordsSystemCommands,
            targetFileURL: paths.switches.windowTestTargetFile,
            log: log,
            timingLine: { [weak probe] line in Task { @MainActor in probe?.write(line) } }
        )
        layoutApplier.onMissingAccessibility = { [weak self] in
            self?.openPermissionSheet(trigger: .pastePick)
        }
        layoutApplier.onStatus = { [weak self] (text: String?, origin: ActionOrigin) in
            guard let self else { return }
            self.model.actionFinished(text, kind: .window)
            self.refreshStatus()
            if text != nil, origin == .panel {
                self.controller?.showMessage()
            }
        }
        self.windowMover = windowMover
        self.layoutApplier = layoutApplier
        executor.onWindowCommand = { [weak windowMover, weak controller] id, origin in
            let waitForHandover = WindowMover.needsHandover(origin: origin, strategy: controller?.strategy)
            windowMover?.place(id, origin: origin, waitForHandover: waitForHandover)
        }
        executor.onWindowLayout = { [weak layoutApplier] id, origin in
            layoutApplier?.apply(layoutID: id, origin: origin)
        }
        let guardState = paster.guardState
        let secretClearer = SecretClipboardClearer(
            pasteboard: services.pasteboard,
            rememberOwnWrite: { [weak guardState] count in guardState?.rememberStaying(count) },
            log: log,
            probe: probe.isEnabled ? probe : nil)
        guardState.onBeforeRestore = { [weak secretClearer] from in
            secretClearer?.clearInsteadOfRestore(from: from) ?? false
        }
        guardState.onRestored = { [weak secretClearer] from, to in
            secretClearer?.noteRestored(from: from, to: to)
        }
        let colorPicker = ColorPickerCoordinator(
            hidePanel: { [weak controller] in controller?.hide(.action) },
            colorPicked: { [weak core] rgba throws(FlashError) in
                guard let core else { return .none }
                return try core.colorPicked(rgba: rgba)
            },
            performAction: { [weak executor, weak controller] action in
                executor?.perform(action, row: nil, origin: .panel)
                if case .copyText(let text) = action, !text.isEmpty {
                    controller?.handlePluginToast(
                        PluginToastEvent(
                            plugin: "native.color",
                            style: .success,
                            isHud: true,
                            title: "Copied \(text)",
                            icon: "check"
                        ))
                }
            },
            log: log,
            probe: probe.isEnabled ? probe : nil)
        self.secretClearer = secretClearer
        self.colorPicker = colorPicker
        executor.onConcealedCopy = { [weak secretClearer, weak guardState] count in
            guardState?.rememberStaying(count)
            secretClearer?.arm(changeCount: count)
        }
        executor.renderSnippet = { [weak self] template, done in
            guard let hub = self?.hub else {
                done(.failure(FlashError(kind: .cancelled, message: "watchers unavailable")))
                return
            }
            hub.renderTemplateAsync(template, done: done)
        }
        executor.stepCaretLeft = { [weak self] count in
            self?.hub?.stepCaretLeft(count)
        }
        executor.onPickColor = { [weak colorPicker] in
            colorPicker?.pick()
        }
        executor.isBlockedPath = { [weak self] path in self?.files?.isBlocked(path) ?? false }
        executor.fileRoots = { [weak self] in self?.files?.roots ?? [] }
        executor.onFileGone = { [weak self] path in self?.files?.fileGone(path) }
        executor.onStatus = { [weak self] text, kind, origin in
            guard let self else { return }
            self.model.actionFinished(text, kind: kind)
            self.refreshStatus()
            // A failed action started in the panel shows the panel again with its line.
            if text != nil, origin == .panel {
                self.controller?.showMessage()
            }
        }
        self.executor = executor
        controller.executor = executor
        controller.core = core
        controller.onOpenSettings = { [weak self] target in self?.openSettings(target) }
        controller.onDismissWhatsNew = { [weak self] in self?.whatsNew?.markSeen() }
        controller.isReleaseNotesPending = { [weak self] in self?.whatsNew?.showsRow ?? false }
        wireLinks(controller: controller)
        controller.onActionStatus = { [weak self] text in
            self?.model.actionFinished(text, kind: .pins)
            self?.refreshStatus()
        }
        let runningApps = SystemRunningApps()
        let fileOperations = WorkspaceFileOperations()
        controller.runningApps = runningApps
        controller.fileOperations = fileOperations
        let appActions: AppActionPerformer =
            paths.switches.recordsSystemCommands
            ? RecordingAppActions(runningApps: runningApps, probe: probe)
            : LiveAppActions(
                runningApps: runningApps, performer: services.performer, fileOperations: fileOperations,
                scheduler: services.scheduler, log: log)
        controller.appActions = appActions
        if let core {
            wireSystemTools(
                core: core, controller: controller, executor: executor, runningApps: runningApps,
                appActions: appActions, paths: paths)
            wireMonitorAndNetwork(
                core: core, controller: controller, executor: executor, paths: paths)
            wireNavigation(
                coreClient: core, controller: controller, executor: executor,
                appActions: appActions, paths: paths)
            wireAppObjects(
                coreClient: core, controller: controller, executor: executor, paths: paths)
            pluginHostCallCoordinator = PluginHostCallCoordinator(
                core: core,
                recordMode: paths.switches.recordsSystemCommands,
                log: log,
                timingLine: { [weak probe] line in probe?.write(line) },
                frontAppProvider: { [weak controller] in
                    if let controller,
                        let bundleID = controller.appObjects.frontAppOverride
                            ?? controller.appObjects.shownOverBundleID,
                        !bundleID.isEmpty
                    {
                        return PluginHostCallCoordinator.FrontAppSnapshot(
                            id: bundleID,
                            name: controller.shownOverApp ?? bundleID,
                            pid: controller.shownOverPid ?? 0)
                    }
                    if let front = FrontApp.frontmost(), let bundleID = front.bundleID, !bundleID.isEmpty {
                        return PluginHostCallCoordinator.FrontAppSnapshot(
                            id: bundleID, name: front.name, pid: front.pid)
                    }
                    return nil
                },
                panelWindowProvider: { [weak controller] in controller?.panel },
                appObjectReader: appObjectReader,
                windowMover: windowMover,
                audioDevices: audioDevices,
                mediaKeys: MediaKeys(gate: gate, poster: services.poster, log: log),
                notifier: notifier,
                contactSource: makeContactSource(paths: paths),
                reminderStore: makeReminderStore(paths: paths),
                makeLookupServices: { [weak self] in
                    guard let self else { return RecordedLookups() }
                    return self.paths?.switches.recordsSystemCommands == true ? RecordedLookups() : AppleLookups()
                })
            wirePasswords(
                core: core, controller: controller, executor: executor, secretClearer: secretClearer,
                guardState: guardState, paths: paths)
            wireTextTools(executor: executor, controller: controller)
            wireCleanKeyboard(access: access, executor: executor, paths: paths)
            executor.onOpenPluginSettings = { [weak self] id in
                self?.openSettings(id == "native.calendar" ? .calendar : .plugins(id: id, field: nil))
            }
            wireWebPanelExecutor(executor, controller: controller)
        }
        wireIntegrations(controller: controller, executor: executor, paths: paths)
        controller.fileActions =
            paths.switches.recordsSystemCommands
            ? RecordingFileActions(probe: probe)
            : LiveFileActions(operations: fileOperations, log: log)
        controller.appRevealPath = { [weak self] bundleID in
            self?.discovery?.catalog?.revealPath(for: bundleID)
        }
        controller.onFileGone = { [weak self] path in self?.files?.fileGone(path) }
        controller.onRowActionStatus = { [weak self] text, kind in
            guard let self else { return }
            self.model.actionFinished(text, kind: kind)
            self.refreshStatus()
            if text != nil, kind != .reload {
                self.controller?.showMessage()
            }
        }
        controller.onShown = { [weak self] in
            guard let self else { return }
            self.discovery?.panelShown(controller: self.controller, store: self.store, model: self.model)
            try? self.core?.requestSync(.shown)
            self.panelShownForCalendar()
        }
        controller.onHidden = { [weak self] in
            self?.model.actionFinished(nil, kind: .reload)
            self?.refreshStatus()
        }
    }

    /// A command hotkey: the action of its item, the panel hidden first if it was up.
    func commandHotkeyFired(_ combo: String) {
        guard let core else { return }
        let wasHidden = controller?.isShown != true
        let frontID =
            wasHidden ? (paths?.switches.frontAppOverride ?? FrontApp.frontmost()?.bundleID ?? "") : ""
        do {
            let action = try Self.lookupHiddenPanelHotkey(
                core: core, combo: combo, wasHidden: wasHidden, frontID: frontID)
            model.actionFinished(nil, kind: .hotkey)
            // Window commands and layouts never appear in Suggested or Pins, so a hotkey press
            // skips rebuilding the empty window.
            switch action {
            case .window, .windowLayout:
                break
            default:
                controller?.homeInputsChanged()
            }
            if case .showList = action {
                executor?.perform(action, row: nil, origin: .hotkey)
                return
            }
            if case .openPlugin = action {
                executor?.perform(action, row: nil, origin: .hotkey)
                return
            }
            if case .openAppObjects = action {
                executor?.perform(action, row: nil, origin: .hotkey)
                return
            }
            controller?.hide(.action)
            executor?.perform(action, row: nil, origin: .hotkey)
        } catch  where error.kind == .notFound {
            model.actionFinished(StatusText.shortcutItemGone, kind: .hotkey)
        } catch {
            services.log.write(.error, "command hotkey failed: \(error.kind)")
        }
        refreshStatus()
    }

    /// `[ui]`: the window mode, size, theme, accent, and appearance.
    func applyUISettings() {
        applyAppearanceAndLayoutSettings()
    }

    /// `[launcher]`: screen placement, pop-to-root delay, input source switch and navigation keys.
    func applyLauncherSettings() {
        guard let core else { return }
        let nav = core.stringSetting("launcher.navigation_keys") ?? "standard"
        let showOnRaw = core.stringSetting("launcher.show_on") ?? "mouse"
        let popSeconds = core.intSetting("launcher.pop_to_root_seconds") ?? 0
        let inputSource = core.stringSetting("launcher.input_source_macos") ?? ""
        let escape = core.stringSetting("launcher.escape_behavior") ?? "back"
        controller?.applyLauncherOptions(
            LauncherOptions(
                showOn: ShowOnPolicy(rawValue: showOnRaw) ?? .mouse,
                popToRootSeconds: max(popSeconds, 0),
                inputSourceMacOS: inputSource,
                vimNavigationKeys: nav == "vim",
                escapeCloses: escape == "close"
            ))
    }

    func applyCommandHotkeys() {
        guard let core, let commandHotKeys else { return }
        let list = (try? core.hotkeys()) ?? []
        let presentCommands = Set(((try? core.commandList()) ?? []).map(\.itemKey))
        let filtered = Self.filterHotkeys(list, presentCommandKeys: presentCommands)
        commandHotKeys.apply(filtered)
        model.menuShortcuts = Self.menuShortcutHints(from: filtered)
        probe.write(
            "command hotkeys registered=\(commandHotKeys.registered.count) problems=\(commandHotKeys.problems.count)")
    }

    private static func menuShortcutHints(from hotkeys: [(combo: String, itemKey: String)]) -> MenuShortcutHints {
        var hints = MenuShortcutHints()
        for entry in hotkeys {
            guard let display = (try? Combo(parsing: entry.combo))?.display else { continue }
            if hints.clipboard == nil, entry.itemKey.hasPrefix("commands:clipboard.") {
                hints.clipboard = display
            } else if hints.files == nil, entry.itemKey.hasPrefix("commands:files.") {
                hints.files = display
            } else if hints.quicklinks == nil, entry.itemKey.hasPrefix("commands:quicklinks.") {
                hints.quicklinks = display
            }
        }
        return hints
    }
}
