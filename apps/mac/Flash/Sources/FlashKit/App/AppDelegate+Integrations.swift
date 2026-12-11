import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Wires integration hooks: `--integration-home` in timing mode and the Xcode recents supplier.
    func setupIntegrations(core: CoreClient, controller: LauncherController, paths: DataPaths) {
        if let integrationHome = paths.switches.integrationHome, let live = core as? Core {
            do {
                try live.testSetIntegrationHome(integrationHome.path(percentEncoded: false))
            } catch {
                services.log.write(.warn, "integration home could not be set: \(error.kind)")
            }
        }
        let homeURL =
            paths.switches.integrationHome
            ?? services.fileServices.map { URL(filePath: $0.home, directoryHint: .isDirectory) }
            ?? FileManager.default.homeDirectoryForCurrentUser
        controller.onProjectsScope = { [weak self, weak core] in
            guard let self, let core else { return }
            self.supplyXcodeRecentsIfInstalled(core: core, home: homeURL)
        }
        controller.onBookmarksScope = { [weak self, weak core] in
            guard let self, let core else { return }
            self.supplySafariBookmarksIfAllowed(core: core, home: homeURL)
        }
    }

    /// Reads Safari's `Bookmarks.plist` on a utility queue and supplies it to the core, only when
    /// `[browsers] enabled` is on and `~/Library/Safari` is not in the blocked list.
    func supplySafariBookmarksIfAllowed(core: CoreClient, home: URL) {
        guard core.boolSetting("browsers.enabled") == true else { return }
        let currentAccessState: AccessState
        let currentBlocked: [String]
        if let files {
            currentAccessState = files.accessState
            currentBlocked = files.blocked
        } else if let standaloneAccess {
            currentAccessState = standaloneAccess.accessState
            currentBlocked = standaloneAccess.blocked
        } else {
            return
        }
        let safariDir = cleanAbsoluteHomePath(
            home.appendingPathComponent("Library/Safari", isDirectory: true).path(percentEncoded: false))
        let isAllowed =
            currentAccessState == .granted
            && !currentBlocked.contains(where: { isAtOrBelow(safariDir, $0) })
        guard isAllowed else { return }
        let plistURL = SafariBookmarks.plistURL(home: home)
        let log = services.log
        DispatchQueue.global(qos: .utility).async {
            let result = SafariBookmarks.read(at: plistURL)
            log.write(
                .info, "browsers safari_bookmarks result=\(result.outcome.rawValue) count=\(result.records.count)")
            guard result.outcome == .ok, !result.records.isEmpty else { return }
            do {
                try core.bookmarksSupply(source: .safari, records: result.records)
            } catch let error as FlashError {
                log.write(.info, "browsers safari_bookmarks supply_failed=\(error.kind)")
            } catch {
                log.write(.info, "browsers safari_bookmarks supply_failed")
            }
        }
    }

    /// Reads Xcode's shared-file-list on a utility queue and supplies it to the core, only when
    /// Xcode is in the current app catalog.
    func supplyXcodeRecentsIfInstalled(core: CoreClient, home: URL) {
        let hasXcode = discovery?.installedApps.contains { $0.id == "com.apple.dt.Xcode" } == true
        guard hasXcode else { return }
        let folder = XcodeRecents.sharedFileListFolder(home: home)
        let log = services.log
        Task.detached(priority: .utility) {
            let paths = XcodeRecents.recentPaths(in: folder)
            guard !paths.isEmpty else { return }
            await MainActor.run {
                do {
                    try core.projectsSupply(source: .xcode, paths: paths)
                } catch let error as FlashError {
                    log.write(.info, "xcode supply skipped: \(error.kind)")
                } catch {
                    log.write(.info, "xcode supply skipped")
                }
            }
        }
    }

    /// Re-applies command hotkeys, refreshes Settings > Commands, clears disabled personal caches,
    /// and closes an open integration scope if its command became absent.
    func handleIntegrationPresenceChanged() {
        applyCommandHotkeys()
        settingsModel?.reloadCommandList()
        guard let controller, let core else { return }
        let commands = (try? core.commandList()) ?? []
        if !commands.contains(where: { $0.itemKey == "commands:contacts.search" }) {
            controller.personal.onDisableContacts?()
        }
        if !commands.contains(where: { $0.itemKey == "commands:reminders.search" }) {
            controller.personal.onDisableReminders?()
        }
        if !commands.contains(where: { $0.itemKey == "commands:app_notes.search" }) {
            controller.personal.onDisableAppNotes?()
        }
        let scope = controller.session.scope
        let wantedKey: String? =
            switch scope {
            case .projects: "commands:projects.search"
            case .obsidian: "commands:obsidian.search"
            case .browserHistory: "commands:browsers.history"
            case .bookmarks: "commands:browsers.bookmarks"
            case .contacts: "commands:contacts.search"
            case .reminders: "commands:reminders.search"
            case .reminderAdd: "commands:reminders.add"
            case .appNotes: "commands:app_notes.search"
            case .appNoteCreate: "commands:app_notes.create"
            default: nil
            }
        guard let wantedKey else { return }
        if !commands.contains(where: { $0.itemKey == wantedKey }) {
            controller.leaveScope()
        }
    }

    func startAppleShortcuts(paths: DataPaths) {
        guard let core else { return }
        let isTiming = paths.timingFile != nil
        if let listURL = paths.switches.appleShortcutsList {
            do {
                let data = try Data(contentsOf: listURL)
                try core.testSetAppleShortcutsFake(data)
            } catch {
                services.log.write(.warn, "apple shortcuts fake list could not be installed")
                return
            }
        } else if isTiming {
            return
        }
        refreshAppleShortcuts(trigger: "start")
        appleShortcutsWatcher = AppleShortcutsWatcher(
            notificationCenter: services.workspaceCenter,
            log: services.log
        ) { [weak self] in
            self?.refreshAppleShortcuts(trigger: "workspace")
        }
    }

    func refreshAppleShortcuts(trigger: String) {
        guard let core else { return }
        do throws(FlashError) {
            try core.refreshAppleShortcuts()
        } catch {
            services.log.write(.info, "apple shortcuts refresh skipped (\(trigger)): \(error.kind)")
        }
    }

    /// Installs timing-mode fake runners for Capture, Shell, and Homebrew before any search or run.
    func startIntegrationFakes(paths: DataPaths) {
        startCaptureFake(paths: paths)
        guard let core else { return }
        if let shellURL = paths.switches.shellFake {
            do {
                let data = try Data(contentsOf: shellURL)
                try core.testSetShellFake(data, exitCode: 0)
            } catch {
                services.log.write(.warn, "shell fake could not be installed")
            }
        }
        if let packagesURL = paths.switches.packagesFake {
            do {
                let data = try Data(contentsOf: packagesURL)
                try core.testSetPackagesFake(data)
            } catch {
                services.log.write(.warn, "packages fake could not be installed")
            }
        }
    }

    /// Filters recorded program runs under `--system-runner record`.
    func wireRecordProgramFilter(executor: ActionExecutor, paths: DataPaths) {
        guard paths.switches.recordsSystemCommands else { return }
        executor.onRecordProgram = { [weak self] prefix in
            if prefix == "capture" { return false }
            if prefix == "apple_shortcuts", paths.switches.appleShortcutsList != nil { return false }
            if prefix == "shell", paths.switches.shellFake != nil { return false }
            if prefix == "packages", paths.switches.packagesFake != nil { return false }
            self?.probe.write("program \(prefix)")
            return true
        }
    }

    /// Wires terminal opening and Shell/Homebrew program completion handling.
    func wireIntegrations(controller: LauncherController, executor: ActionExecutor, paths: DataPaths) {
        wireCapture(controller: controller, executor: executor, paths: paths)
        wirePersonal(controller: controller, executor: executor, paths: paths)
        let opener: TerminalOpener
        if paths.switches.recordsSystemCommands {
            opener = RecordingTerminalOpener(probe: probe)
        } else {
            let live = LiveTerminalOpener(
                dataDirectory: paths.dataFolder,
                log: services.log)
            live.cleanupScripts()
            opener = live
        }
        terminalOpener = opener
        controller.terminalOpener = opener
        executor.onOpenTerminal = { [weak self] id, kind, folder, profile, command, origin in
            self?.terminalOpener?.open(
                terminalID: id, kind: kind, folder: folder, profile: profile, command: command
            ) { [weak self] failure in
                guard let self else { return }
                self.model.actionFinished(failure, kind: .program)
                self.refreshStatus()
                if failure != nil, origin == .panel {
                    self.controller?.showMessage()
                }
            }
        }
        executor.onProgramFinished = { [weak self] itemKey, done, _ in
            guard let self else { return false }
            if itemKey.hasPrefix("shell:") {
                return true
            }
            if itemKey.hasPrefix("packages:") {
                self.handlePackagesProgramDone(done)
                return true
            }
            return false
        }
    }

    private func handlePackagesProgramDone(_ done: ProgramDone) {
        let succeeded = done.outcome == .exited && done.exitCode == 0
        let message = done.message.isEmpty ? nil : done.message
        if controller?.isShown == true {
            if succeeded, controller?.session.scope == .packages {
                try? core?.scopeShown(.packages)
            }
            if let message {
                model.actionFinished(message, kind: .program)
                refreshStatus()
                controller?.showTransientMessage(message)
            }
        } else if let message {
            if let notifier {
                notifier.postIfAuthorized(title: "Homebrew", body: message) { [weak self] in
                    guard let self else { return }
                    self.model.actionFinished(message, kind: .program)
                    self.refreshStatus()
                }
            } else {
                model.actionFinished(message, kind: .program)
                refreshStatus()
            }
        }
    }
}
