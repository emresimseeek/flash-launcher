import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Starts the channel-aware auto-updater even when `core` failed to start so users on a
    /// newer `flash.db` can switch tracks or install a compatible build without a soft-lock.
    func startUpdater(paths: DataPaths) {
        guard updater == nil, paths.timingFile == nil, Bundle.main.bundleURL.pathExtension == "app" else {
            return
        }
        let service = UpdateService(store: store, timers: timers)
        self.model.selectedUpdateTrack = service.selectedTrack
        service.onStateChange = { [weak self] newState in
            self?.model.updateState = newState
            self?.settingsModel?.updateState = newState
            self?.controller?.setUpdateReady(newState.readyUpdate)
        }
        service.onTrackChange = { [weak self] newTrack in
            self?.model.selectedUpdateTrack = newTrack
            self?.settingsModel?.updateTrack = newTrack
        }
        service.onManualCheckFinished = { [weak self] finalState in
            self?.presentManualUpdateResult(finalState)
        }
        service.onBeforeInstall = { [weak self] update in
            self?.prepareForUpdateInstall(update) ?? .proceed
        }
        service.onRelaunch = { [weak self] url in
            self?.relaunchApp(at: url)
        }
        controller?.onInstallUpdate = { [weak service] in
            service?.installReadyUpdate()
        }
        self.updater = service
        service.start()
    }

    /// Switches the update track to Nightly so a Stable build encountering a newer `flash.db`
    /// can recover cleanly in-place without losing permissions or data.
    public func switchToNightlyToRecover() {
        AppReleaseChannel.setSelectedTrack(.nightly, store: store)
        model.selectedUpdateTrack = .nightly
        settingsModel?.updateTrack = .nightly
        if let updater {
            if updater.selectedTrack == .nightly {
                updater.checkNow(userInitiated: true, reportManualCompletion: true)
            } else {
                updater.setSelectedTrack(.nightly, triggerCheck: true, reportManualCompletion: true)
            }
        } else {
            _ = services.performer.open(AppReleaseChannel.nightly.releasesPageURL)
        }
    }

    /// Confirms and prepares `flash.db` before swapping to an older schema version.
    func prepareForUpdateInstall(_ update: ReadyUpdate) -> BeforeInstallResult {
        guard let paths else { return .proceed }
        let targetSchema =
            update.targetSchemaVersion ?? AppReleaseChannel.fallbackSchemaVersion(for: update.version)
        guard let targetSchema,
            let localSchema = (try? Flash.schemaVersion())?.known,
            targetSchema < localSchema
        else {
            return .proceed
        }
        let bundleURL = Bundle.main.bundleURL
        guard bundleURL.pathExtension == "app",
            FileManager.default.isWritableFile(
                atPath: bundleURL.deletingLastPathComponent().path(percentEncoded: false))
        else {
            return .failed("Move Flash to Applications (writable folder) to install updates automatically.")
        }
        NSApp.activate(ignoringOtherApps: true)
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Downgrade database for \(update.shortLabel)?"
        alert.informativeText =
            "Flash will save an automatic backup of your current database before rolling back Nightly-only tables. Your Stable items and settings will be preserved."
        alert.addButton(withTitle: "Back Up, Downgrade & Restart")
        alert.addButton(withTitle: "Cancel")
        guard alert.runModal() == .alertFirstButtonReturn else {
            return .cancelled
        }
        if core != nil {
            releaseCoreHolders()
        }
        do {
            try Flash.prepareDowngrade(dataFolder: paths.dataFolder, targetVersion: targetSchema)
            return .proceed
        } catch {
            services.log.write(.error, "database downgrade failed: \(error.kind)")
            let message = "Could not prepare database for downgrade: \(error.message)"
            model.startError = message
            settingsModel?.isCoreUnavailable = true
            settingsModel?.coreStartError = message
            return .failed(message)
        }
    }
}
