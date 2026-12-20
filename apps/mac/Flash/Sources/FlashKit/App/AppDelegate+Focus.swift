import AppKit
import Foundation

extension AppDelegate {
    /// Starts Dictation once the watchers are ready.
    func startFocusAndDictation(core: CoreClient, paths: DataPaths) {
        wireDictation(core: core, paths: paths)
    }

    /// A Dictation or tool status line: shown in the launcher when open, else as a quiet
    /// notification (only if Flash already may post one).
    func showToolStatus(_ text: String) {
        if controller?.isShown == true {
            controller?.showTransientMessage(text)
            return
        }
        notifier?.postIfAuthorized(title: "Flash", body: text) { [weak self] in
            self?.controller?.showTransientMessage(text)
        }
    }

    func shutdownFocus() {}
}

extension AppDelegate {
    /// Connects the Settings Dictation page to the live model manager and paste action.
    func wireFocusAndDictationSettings(_ model: SettingsModel) {
        model.dictationSettings.models = self.model.whisperModels
        model.dictationSettings.whisperServer = self.model.whisperServer
        model.dictationSettings.onPaste = { [weak self] text in
            guard let self, let paster = self.paster else { return }
            self.settingsWindow?.close()
            self.services.scheduler.schedule(after: DictationMetrics.pasteDelay) {
                paster.paste(text, restore: true)
            }
        }
    }
}
