import AppKit
import CoreGraphics
import Foundation

extension AppDelegate {
    /// Offline dictation, stored on `model` like the other tools.
    public var dictation: DictationController? {
        get { model.dictation }
        set { model.dictation = newValue }
    }

    /// The whisper.cpp models live under the data folder, beside `flash.db`.
    static func whisperModelsRoot(dataFolder: URL) -> URL {
        dataFolder.appending(path: "models", directoryHint: .isDirectory)
            .appending(path: "whisper", directoryHint: .isDirectory)
    }

    func wireDictation(core: CoreClient, paths: DataPaths) {
        let record = paths.switches.recordsSystemCommands
        let models = WhisperModelManager(root: Self.whisperModelsRoot(dataFolder: paths.dataFolder))
        let scheduler = services.scheduler
        let engineFor: @MainActor (DictationEngineKind) -> DictationEngine
        if record {
            let scripted = RecordingDictationEngine()
            engineFor = { _ in scripted }
        } else {
            engineFor = { kind in
                let langProvider: @MainActor () -> String = {
                    core.stringSetting("dictation_locale.language") ?? "auto"
                }
                switch kind {
                case .appleSpeech:
                    return AppleSpeechDictationEngine(
                        scheduler: scheduler, strictlyOnDevice: false, languageProvider: langProvider)
                case .appleOnDevice:
                    return AppleSpeechDictationEngine(
                        scheduler: scheduler, strictlyOnDevice: true, languageProvider: langProvider)
                case .hybridWhisper:
                    return HybridWhisperDictationEngine(
                        models: models,
                        modelSize: {
                            WhisperModelSize(rawValue: core.stringSetting("dictation.whisper_model") ?? "") ?? .turbo
                        },
                        scheduler: scheduler,
                        languageProvider: langProvider,
                        autoDownloadTurbo: {
                            core.boolSetting("dictation_smart.auto_download_turbo") ?? true
                        })
                case .whisperLocal:
                    return WhisperLocalDictationEngine(
                        models: models,
                        modelSize: {
                            WhisperModelSize(rawValue: core.stringSetting("dictation.whisper_model") ?? "") ?? .base
                        },
                        languageProvider: langProvider)
                }
            }
        }
        let access = self.access ?? services.postEventAccess
        let inserter: DictationInserting
        let liveStreamer: LiveDictationStreamer?
        if record || paster == nil {
            inserter = RecordingDictationInserter()
            liveStreamer = nil
        } else if let paster {
            inserter = PasteDictationInserter(paster: paster, scheduler: scheduler) { access.isGranted }
            let poster = services.watcherServices?.injectorPoster ?? TaggedEventSource()
            let typer = SystemLiveDictationTyper(poster: poster, access: access)
            liveStreamer = LiveDictationStreamer(typer: typer, scheduler: scheduler)
        } else {
            inserter = RecordingDictationInserter()
            liveStreamer = nil
        }
        let cleanupService: DictationCleanupService =
            record
            ? NoOpDictationCleanupService()
            : SmartDictationCleanupService { [weak self] in self?.core }
        let pill = DictationOverlayPanel(model: DictationPillModel(), ordersOnScreen: !record)
        let ducker = DictationAudioDucker(volume: AudioVolumeController(output: CoreAudioOutput()))
        let log: LogSink = services.log
        let repeating: RepeatingTimers = timers
        let dictation = DictationController(
            core: core, engineFor: engineFor, ducker: ducker, pill: pill, inserter: inserter, timers: repeating,
            log: log, liveStreamer: liveStreamer, cleanupService: cleanupService)
        dictation.onStatus = { [weak self] text in self?.showToolStatus(text) }
        dictation.onActiveChange = { [weak self] active in self?.model.isDictating = active }
        if !record {
            dictation.onClipboardFallback = { text in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        }
        model.whisperModels = models
        self.dictation = dictation
    }

    /// Hold mode needs the key-up, and the hotkey center only reports presses, so the pressed
    /// command's own key is looked up once here and then read from the event system while held.
    func dictationKeyProbe(itemKey: String) -> (@MainActor () -> Bool)? {
        guard let core, paths?.switches.recordsSystemCommands != true,
            let combo = ((try? core.hotkeys()) ?? []).first(where: { $0.itemKey == itemKey })?.combo,
            let parsed = try? Combo(parsing: combo), case .key(let code) = parsed.key
        else { return nil }
        let key = CGKeyCode(code)
        return { CGEventSource.keyState(.combinedSessionState, key: key) }
    }

    /// The `dictate` and `dictate_to_note` commands: the text goes to the app that was in front
    /// before Flash, captured now, before the launcher hides.
    public func runDictation(toNote: Bool) {
        let fromHotkey = executor?.lastFlashCommandOrigin == .hotkey
        let target: DictationTarget = toNote ? .note : .cursor(bundleID: pasteTargetBundleID())
        if fromHotkey, dictation?.isActive == false {
            dictation?.isTriggerHeld = dictationKeyProbe(
                itemKey: toNote ? "commands:dictation.to_note" : "commands:dictation.dictate")
        }
        controller?.hide(.action)
        dictation?.commandInvoked(target, fromHotkey: fromHotkey)
    }

    func shutdownDictation() {
        dictation?.shutdown()
        dictation = nil
        model.isDictating = false
    }
}
