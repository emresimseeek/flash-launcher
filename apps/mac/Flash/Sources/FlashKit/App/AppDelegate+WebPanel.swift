import AppKit
import FlashCore

extension AppDelegate {
    /// Installs the in-app web panel controller on `controller` when running with a live `Core`.
    func setupWebPanel(liveCore: Core, controller: LauncherController, paths: DataPaths) {
        let webPanel = WebPanelController(
            core: liveCore,
            scheduler: services.scheduler,
            keepOverrideMs: paths.switches.webKeepMs
        )
        webPanel.onOpenExternalURL = { [weak self] url in
            self?.executor?.perform(.openURL(url), row: nil, origin: .panel)
        }
        webPanel.onCopyURL = { [weak self] url in
            self?.services.pasteboard.copyMarked(url)
        }
        webPanel.onSaveAsQuicklink = { [weak self] title, url in
            guard let self else { return }
            self.openSettings(.quicklinks(itemKey: nil))
            self.settingsModel?.pendingQuicklinkDraft = QuicklinkDraft(
                id: nil, name: title, url: url, opensInFlash: true)
        }
        controller.webPanel = webPanel
    }

    func wireWebPanelExecutor(_ executor: ActionExecutor, controller: LauncherController) {
        executor.onOpenWebPanel = { [weak controller] url, title, _ in
            controller?.openWebPanel(url: url, initialTitle: title)
        }
    }

    /// Builds the `ActionPerformer`, wrapping with `RecordingPerformer` when system or URL recording is enabled.
    func makeActionPerformer(paths: DataPaths) -> ActionPerformer {
        (paths.switches.recordsSystemCommands || paths.switches.recordsUrlOpens)
            ? RecordingPerformer(
                inner: services.performer, probe: probe, recordAllUrlOpens: paths.switches.recordsUrlOpens)
            : services.performer
    }
}
