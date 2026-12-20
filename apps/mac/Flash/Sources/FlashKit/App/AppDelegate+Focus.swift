import AppKit
import Foundation

extension AppDelegate {
    /// Starts Dictation once the watchers are ready.
    func startFocusAndDictation(core: CoreClient, paths: DataPaths) {
        wireDictation(core: core, paths: paths)
    }

    /// A Dictation or tool status line: shown inside the launcher when open, or as a brief
    /// non-activating floating HUD pill when hidden so it never lingers on the launcher.
    func showToolStatus(_ text: String) {
        guard !text.isEmpty else { return }
        controller?.showTransientMessage(text)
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
