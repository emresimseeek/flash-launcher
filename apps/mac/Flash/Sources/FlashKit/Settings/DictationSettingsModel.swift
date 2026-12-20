import AppKit
import FlashCore
import Foundation
import Observation

/// One per-app style rule row.
public struct DictationStyleRule: Equatable, Identifiable, Sendable {
    public var bundleID: String
    public var style: DictationStyle
    public var id: String { bundleID }
}

/// One custom `heard -> replacement` correction rule.
public struct DictationReplacementRule: Equatable, Identifiable, Sendable {
    public var heard: String
    public var replacement: String
    public var id: String { heard }
}

/// Settings > Dictation: `[dictation]`, `[dictation_locale]`, live locale/permission readiness,
/// the whisper.cpp models, vocabulary, per-app styles and history.
@MainActor
@Observable
public final class DictationSettingsModel {
    public static let systemDictationURL = URL(
        string: "x-apple.systempreferences:com.apple.Keyboard-Settings.extension")!
    public static let microphonePrivacyURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")!
    public static let speechPrivacyURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_SpeechRecognition")!
    public static let accessibilityPrivacyURL = URL(
        string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")!

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored public var openURL: @MainActor (URL) -> Void = { NSWorkspace.shared.open($0) }
    /// The whisper.cpp models; nil until the app hands them over (tests use a scratch folder).
    @ObservationIgnored public var models: WhisperModelManager? {
        didSet {
            models?.onStateChange = { [weak self] in self?.refreshModels() }
            refreshModels()
        }
    }
    /// The warm local whisper-server, stopped on model changes, deletes and app shutdown.
    @ObservationIgnored public var whisperServer: WhisperServerManager?
    /// Pastes a history entry into the front app; the app wires it to the dictation inserter.
    @ObservationIgnored public var onPaste: (@MainActor (String) -> Void)?

    public var isEnabled = true
    public var engine: DictationEngineKind = .appleSpeech
    public var language = "auto"
    public var localeStatus: DictationLocaleStatus = .installedOnDevice
    public var localeOptions: [DictationLocaleOption] = DictationLocaleCapabilities.staticOptions()
    public var microphoneAuthorized = false
    public var speechAuthorized = false
    public var accessibilityAuthorized = false
    public var whisperModel: WhisperModelSize = .base
    public var triggerMode: DictationTriggerMode = .toggle
    public var duckMode: DictationDuckMode = .duck
    public var keepHistory = true
    public var autoStyling = true
    public var liveTyping = true
    public var phoneticCorrection = true
    public var autoContext = true
    public var aiCleanupMode: DictationAICleanupMode = .auto
    public var autoDownloadTurbo = true
    public var cleanupAvailability: DictationCleanupAvailability?
    public var vocabulary: [String] = []
    public var defaultVocabulary: [String] = []
    public var vocabularyInput = ""
    public var replacements: [DictationReplacementRule] = []
    public var replacementHeardInput = ""
    public var replacementTargetInput = ""
    public var styleRules: [DictationStyleRule] = []
    public var styleBundleInput = ""
    public var styleInput: DictationStyle = .formal
    public var history: [DictationHistoryItem] = []
    public var editingHistoryID: String?
    public var editingHistoryHeard = ""
    public var editingHistoryReplacement = ""
    public var installedModels: Set<WhisperModelSize> = []
    public var downloadingModels: Set<WhisperModelSize> = []
    public var modelProgress: [WhisperModelSize: Double] = [:]
    public var hasWhisperBinary = false
    public var isWhisperBundled = false
    public var errorText: String?
    public var noticeText: String?

    public init(core: CoreClient) {
        self.core = core
        reload()
    }

    public func detach() {
        models?.onStateChange = nil
        core = UnavailableCore()
        onPaste = nil
    }

    public var selectedLanguageLabel: String {
        DictationLocaleCapabilities.displayLabel(for: language)
    }

    public var selectedLanguageBadge: String {
        DictationLocaleCapabilities.shortLanguageBadge(for: language)
    }

    public var needsOfflinePackAttention: Bool {
        engine == .appleOnDevice && localeStatus != .installedOnDevice
    }

    public func reload() {
        isEnabled = core.boolSetting("dictation.enabled") ?? true
        engine = DictationEngineKind(rawValue: core.stringSetting("dictation.engine") ?? "") ?? .appleSpeech
        language = core.stringSetting("dictation_locale.language") ?? "auto"
        whisperModel = WhisperModelSize(rawValue: core.stringSetting("dictation.whisper_model") ?? "") ?? .base
        triggerMode = DictationTriggerMode(rawValue: core.stringSetting("dictation.hotkey_mode") ?? "") ?? .toggle
        duckMode = DictationDuckMode(rawValue: core.stringSetting("dictation.duck_audio") ?? "") ?? .duck
        keepHistory = core.boolSetting("dictation.keep_history") ?? true
        autoStyling = core.boolSetting("dictation.auto_styling") ?? true
        liveTyping = core.boolSetting("dictation.live_typing") ?? true
        phoneticCorrection = core.boolSetting("dictation_smart.phonetic_correction") ?? true
        autoContext = core.boolSetting("dictation_smart.auto_context") ?? true
        aiCleanupMode =
            DictationAICleanupMode(rawValue: core.stringSetting("dictation_smart.ai_cleanup") ?? "") ?? .auto
        autoDownloadTurbo = core.boolSetting("dictation_smart.auto_download_turbo") ?? true
        vocabulary = core.stringListSetting("dictation.vocabulary")
        replacements = core.stringMapSetting("dictation_smart.replacements")
            .map { DictationReplacementRule(heard: $0.key, replacement: $0.value) }
            .sorted { $0.heard.localizedCaseInsensitiveCompare($1.heard) == .orderedAscending }
        styleRules = core.stringMapSetting("dictation.app_styles")
            .map { DictationStyleRule(bundleID: $0.key, style: DictationStyle(rawValue: $0.value) ?? .raw) }
            .sorted { $0.bundleID < $1.bundleID }
        if defaultVocabulary.isEmpty,
            let json = try? core.dictationCommandJSON(FocusJSON.command("default_vocabulary"))
        {
            defaultVocabulary = FocusJSON.decode([String].self, json) ?? []
        }
        reloadHistory()
        refreshModels()
    }

    /// Probes live Speech locale and permission status; called lazily when Settings > Dictation
    /// appears or when the user changes language / presses Refresh (zero XPC at Settings launch).
    public func refreshCapabilities() {
        localeStatus = DictationLocaleCapabilities.probe(setting: language)
        localeOptions = DictationLocaleCapabilities.staticOptions()
        microphoneAuthorized = DictationPermissions.isMicrophoneAuthorized
        speechAuthorized = DictationPermissions.isSpeechAuthorized
        accessibilityAuthorized = CGPreflightPostEventAccess()
        cleanupAvailability = SmartDictationCleanupService { [core] in core }.availability(
            core: core, language: language)
    }

    public func reloadHistory() {
        guard let json = try? core.dictationCommandJSON(FocusJSON.command("history_list", ["limit": 200])) else {
            return
        }
        history = FocusJSON.decode([DictationHistoryItem].self, json) ?? []
    }

    // MARK: Options

    public func setEnabled(_ on: Bool) {
        if write("dictation.enabled", TomlList.encodeBool(on)) { isEnabled = on }
    }

    public func setEngine(_ kind: DictationEngineKind) {
        if write("dictation.engine", TomlList.encodeString(kind.rawValue)) { engine = kind }
    }

    public func setLanguage(_ tag: String) {
        let trimmed = tag.trimmingCharacters(in: .whitespacesAndNewlines)
        let normalized = trimmed.isEmpty ? "auto" : trimmed
        if write("dictation_locale.language", TomlList.encodeString(normalized)) {
            language = normalized
            localeStatus = DictationLocaleCapabilities.probe(setting: normalized)
            cleanupAvailability = SmartDictationCleanupService { [core] in core }.availability(
                core: core, language: normalized)
        }
    }

    public func setWhisperModel(_ size: WhisperModelSize) {
        if write("dictation.whisper_model", TomlList.encodeString(size.rawValue)) {
            whisperModel = size
            whisperServer?.modelChanged(to: size)
        }
    }

    public func switchToWhisperMultilingual() {
        setEngine(.whisperLocal)
        if whisperModel == .tiny {
            setWhisperModel(.base)
        }
    }

    public func openSystemDictationSettings() {
        openURL(Self.systemDictationURL)
    }

    public func openMicrophonePrivacySettings() {
        openURL(Self.microphonePrivacyURL)
    }

    public func openSpeechPrivacySettings() {
        openURL(Self.speechPrivacyURL)
    }

    public func openAccessibilityPrivacySettings() {
        openURL(Self.accessibilityPrivacyURL)
    }

    public func setTriggerMode(_ mode: DictationTriggerMode) {
        if write("dictation.hotkey_mode", TomlList.encodeString(mode.rawValue)) { triggerMode = mode }
    }

    public func setDuckMode(_ mode: DictationDuckMode) {
        if write("dictation.duck_audio", TomlList.encodeString(mode.rawValue)) { duckMode = mode }
    }

    public func setKeepHistory(_ on: Bool) {
        if write("dictation.keep_history", TomlList.encodeBool(on)) { keepHistory = on }
    }

    public func setAutoStyling(_ on: Bool) {
        if write("dictation.auto_styling", TomlList.encodeBool(on)) { autoStyling = on }
    }

    public func setLiveTyping(_ on: Bool) {
        if write("dictation.live_typing", TomlList.encodeBool(on)) { liveTyping = on }
    }

    public func setPhoneticCorrection(_ on: Bool) {
        if write("dictation_smart.phonetic_correction", TomlList.encodeBool(on)) {
            phoneticCorrection = on
        }
    }

    public func setAutoContext(_ on: Bool) {
        if write("dictation_smart.auto_context", TomlList.encodeBool(on)) {
            autoContext = on
        }
    }

    public func setAICleanupMode(_ mode: DictationAICleanupMode) {
        if write("dictation_smart.ai_cleanup", TomlList.encodeString(mode.rawValue)) {
            aiCleanupMode = mode
        }
    }

    public func setAutoDownloadTurbo(_ on: Bool) {
        if write("dictation_smart.auto_download_turbo", TomlList.encodeBool(on)) {
            autoDownloadTurbo = on
        }
    }

    // MARK: Custom Replacements

    public func addReplacement() {
        let heard = replacementHeardInput.trimmingCharacters(in: .whitespacesAndNewlines)
        let target = replacementTargetInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !heard.isEmpty, !target.isEmpty else { return }
        if addReplacementRule(heard: heard, replacement: target) {
            replacementHeardInput = ""
            replacementTargetInput = ""
        }
    }

    @discardableResult
    public func addReplacementRule(heard: String, replacement: String) -> Bool {
        let h = heard.trimmingCharacters(in: .whitespacesAndNewlines)
        let r = replacement.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !h.isEmpty, !r.isEmpty else { return false }
        var map = Dictionary(uniqueKeysWithValues: replacements.map { ($0.heard, $0.replacement) })
        map[h] = r
        guard write("dictation_smart.replacements", TomlMap.encode(map)) else { return false }
        replacements = map.map { DictationReplacementRule(heard: $0.key, replacement: $0.value) }
            .sorted { $0.heard.localizedCaseInsensitiveCompare($1.heard) == .orderedAscending }
        noticeText = "Learned replacement: \(h) \u{2192} \(r)"
        return true
    }

    public func removeReplacement(_ heard: String) {
        var map = Dictionary(uniqueKeysWithValues: replacements.map { ($0.heard, $0.replacement) })
        map[heard] = nil
        guard write("dictation_smart.replacements", TomlMap.encode(map)) else { return }
        replacements = map.map { DictationReplacementRule(heard: $0.key, replacement: $0.value) }
            .sorted { $0.heard.localizedCaseInsensitiveCompare($1.heard) == .orderedAscending }
    }

    public func beginFixAndLearn(_ item: DictationHistoryItem) {
        editingHistoryID = item.id
        editingHistoryHeard = ""
        editingHistoryReplacement = ""
    }

    public func cancelFixAndLearn() {
        editingHistoryID = nil
        editingHistoryHeard = ""
        editingHistoryReplacement = ""
    }

    public func saveFixAndLearn() {
        if addReplacementRule(heard: editingHistoryHeard, replacement: editingHistoryReplacement) {
            cancelFixAndLearn()
        }
    }

    // MARK: Vocabulary

    public func addTerm() {
        let term = vocabularyInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !term.isEmpty, !vocabulary.contains(where: { $0.caseInsensitiveCompare(term) == .orderedSame }) else {
            vocabularyInput = ""
            return
        }
        let next = vocabulary + [term]
        if write("dictation.vocabulary", TomlList.encode(next)) {
            vocabulary = next
            vocabularyInput = ""
        }
    }

    public func removeTerm(_ term: String) {
        let next = vocabulary.filter { $0 != term }
        if write("dictation.vocabulary", TomlList.encode(next)) { vocabulary = next }
    }

    // MARK: Per-app styles

    public func addStyleRule() {
        let id = styleBundleInput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !id.isEmpty else { return }
        var map = Dictionary(uniqueKeysWithValues: styleRules.map { ($0.bundleID, $0.style.rawValue) })
        map[id] = styleInput.rawValue
        if writeStyles(map) { styleBundleInput = "" }
    }

    public func removeStyleRule(_ bundleID: String) {
        var map = Dictionary(uniqueKeysWithValues: styleRules.map { ($0.bundleID, $0.style.rawValue) })
        map[bundleID] = nil
        _ = writeStyles(map)
    }

    private func writeStyles(_ map: [String: String]) -> Bool {
        guard write("dictation.app_styles", TomlMap.encode(map)) else { return false }
        styleRules = map.map { DictationStyleRule(bundleID: $0.key, style: DictationStyle(rawValue: $0.value) ?? .raw) }
            .sorted { $0.bundleID < $1.bundleID }
        return true
    }

    // MARK: History

    public func copy(_ item: DictationHistoryItem) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(item.text, forType: .string)
        noticeText = "Copied"
    }

    public func paste(_ item: DictationHistoryItem) {
        onPaste?(item.text)
    }

    public func delete(_ item: DictationHistoryItem) {
        guard command(FocusJSON.command("history_delete", ["id": item.id])) else { return }
        history.removeAll { $0.id == item.id }
    }

    public func clearHistory() {
        guard command(FocusJSON.command("history_clear")) else { return }
        history = []
    }

    // MARK: Models

    public func refreshModels() {
        guard let models else {
            installedModels = []
            hasWhisperBinary = false
            isWhisperBundled = false
            modelProgress = [:]
            return
        }
        installedModels = Set(models.installed)
        hasWhisperBinary = models.binaryURL() != nil
        isWhisperBundled = models.isBundledBinary
        downloadingModels = models.downloading
        modelProgress = models.downloadProgress
    }

    public func cancelDownload(_ size: WhisperModelSize) {
        models?.cancelDownload(size)
        refreshModels()
    }

    /// Started only by the user's Download button; dictation never fetches anything.
    public func download(_ size: WhisperModelSize) {
        guard let models else { return }
        downloadingModels.insert(size)
        noticeText = "Downloading the \(size.rawValue) model\u{2026}"
        Task { @MainActor [weak self] in
            let failure = await models.download(size)
            guard let self else { return }
            self.refreshModels()
            guard !self.downloadingModels.contains(size) else { return }
            self.errorText = failure?.message
            self.noticeText = failure == nil ? "The \(size.rawValue) model is ready" : nil
        }
    }

    public func deleteModel(_ size: WhisperModelSize) {
        do {
            try models?.delete(size)
            whisperServer?.modelDeleted(size)
            errorText = nil
        } catch {
            errorText = "The \(size.rawValue) model could not be deleted"
        }
        refreshModels()
    }

    // MARK: Core

    private func command(_ json: String) -> Bool {
        do {
            _ = try core.dictationCommandJSON(json)
            errorText = nil
            return true
        } catch {
            errorText = error.message
            return false
        }
    }

    private func write(_ key: String, _ fragment: String) -> Bool {
        do {
            try core.setSetting(key, fragment)
            errorText = nil
            return true
        } catch {
            errorText = error.message
            return false
        }
    }
}
