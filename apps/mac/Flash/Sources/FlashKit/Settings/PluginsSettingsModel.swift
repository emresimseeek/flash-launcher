import AppKit
import FlashCore
import Foundation
import Observation

/// Active plugin trust review sheet state.
public struct PluginReviewPresentation: Identifiable, Equatable, Sendable {
    public let id = UUID()
    public let folderPath: String
    public let items: [PluginReviewItem]
    public let hash: String
    public let title: String
    public let confirmLabel: String
    public var isApproving = false
    public var error: String?

    public init(folderPath: String, items: [PluginReviewItem]) {
        self.folderPath = folderPath
        self.items = items
        self.hash = items.first { $0.part == .hash }?.text ?? ""
        self.title = items.first { $0.part == .title }?.text ?? "Review Plugin"
        self.confirmLabel = items.first { $0.part == .confirm }?.text ?? "Install"
    }
}

/// State and actions for the Settings > Plugins page, review sheet, and git fetch sheet.
@MainActor
@Observable
public final class PluginsSettingsModel {
    private var core: CoreClient
    private let secretsResponder: SecretsResponder?
    private let onPluginsChanged: @MainActor () -> Void

    public private(set) var installed: [InstalledPlugin] = []
    public let signIn: PluginSignInModel
    public var selectedId: String?
    public var focusedFieldKey: String?
    public private(set) var settings: [PluginSetting] = []
    public private(set) var entries: [PluginEntry] = []
    public private(set) var helpRuns: [DocRun] = []
    public private(set) var storedSecretKeys: Set<String> = []
    public var settingErrors: [String: String] = [:]
    public var review: PluginReviewPresentation?
    public var isGitFetchOpen = false {
        didSet {
            if !isGitFetchOpen && oldValue {
                gitFetchSheetGeneration &+= 1
            }
        }
    }
    public var gitURL = ""
    public var isGitFetching = false
    public var gitError: String?
    public var gitNote: String?
    public var bannerError: String?
    private var gitFetchSheetGeneration: UInt64 = 0
    private var activeGitFetchToken: UInt64 = 0
    /// A successful `reload()` has run; `ensureLoaded` then keeps the opened page from
    /// re-reading the core on every appearance.
    private var hasLoaded = false
    /// The plugin whose detail (settings/entries) was last read, so re-selecting it does
    /// not read the same detail twice in one open.
    private var detailLoadedId: String?

    public init(
        core: CoreClient,
        secretsResponder: SecretsResponder? = nil,
        openURL: @escaping PluginSignInModel.URLOpener = AccountModel.liveOpenURL,
        copyTransient: @escaping PluginSignInModel.TransientCopy = AccountModel.liveCopyTransient,
        onPluginsChanged: @escaping @MainActor () -> Void = {}
    ) {
        self.core = core
        self.secretsResponder = secretsResponder
        self.signIn = PluginSignInModel(core: core, openURL: openURL, copyTransient: copyTransient)
        self.onPluginsChanged = onPluginsChanged
    }

    public func handleOAuthChanged(plugin: String) {
        signIn.handleOAuthChanged(plugin: plugin)
    }

    public var selectedPlugin: InstalledPlugin? {
        guard let selectedId else { return nil }
        return installed.first { $0.id == selectedId || ($0.id.isEmpty && $0.folder == selectedId) }
    }

    public func reload() {
        do {
            installed = try core.plugins()
            bannerError = nil
        } catch {
            bannerError = error.message
            return
        }
        hasLoaded = true
        if let current = selectedId, installed.contains(where: { $0.id == current }) {
            loadDetail(for: current, force: true)
        } else if let first = installed.first(where: { !$0.id.isEmpty }) {
            selectedId = first.id
            loadDetail(for: first.id, force: true)
        } else {
            selectedId = nil
            detailLoadedId = nil
            settings = []
            entries = []
            storedSecretKeys = []
        }
    }

    /// Loads the plugin list only if this model has not loaded it yet.
    public func ensureLoaded() {
        if !hasLoaded {
            reload()
        }
    }

    public func select(_ id: String?, field: String? = nil) {
        selectedId = id
        focusedFieldKey = field
        settingErrors = [:]
        if let id, !id.isEmpty {
            loadDetail(for: id)
            if focusedFieldKey == nil,
                let firstMissing = settings.first(where: { $0.isMissing })?.key
            {
                focusedFieldKey = firstMissing
            }
            let plugin = installed.first { $0.id == id }
            signIn.select(
                pluginId: id,
                hasSignIn: plugin?.hasSignIn ?? false,
                focusSignIn: focusedFieldKey == nil && (plugin?.state == .needsSetup)
            )
        } else {
            settings = []
            entries = []
            helpRuns = []
            storedSecretKeys = []
            signIn.select(pluginId: "", hasSignIn: false)
        }
    }

    private func loadDetail(for id: String, force: Bool = false) {
        if !force, detailLoadedId == id {
            return
        }
        detailLoadedId = id
        settings = (try? core.pluginSettings(id)) ?? []
        entries = (try? core.pluginEntries(id)) ?? []
        helpRuns = []
        let coreRef = core
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let runs = (try? coreRef.pluginHelp(id)) ?? []
            Task { @MainActor in
                guard let self, self.selectedId == id else { return }
                self.helpRuns = runs
            }
        }
        refreshStoredSecretKeys(for: id, settings: settings)
    }

    private func refreshStoredSecretKeys(for id: String, settings: [PluginSetting]) {
        let secretKeys = settings.filter { $0.kind == .secret }.map(\.key)
        guard !secretKeys.isEmpty, let store = secretsResponder?.store else {
            storedSecretKeys = []
            return
        }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let present = Set(secretKeys.filter { store.contains(pluginId: id, key: $0) })
            Task { @MainActor in
                guard let self, self.selectedId == id else { return }
                self.storedSecretKeys = present
            }
        }
    }

    public func setEnabled(_ id: String, _ isEnabled: Bool) {
        do {
            try core.setPluginEnabled(id, isEnabled)
            bannerError = nil
            reload()
            onPluginsChanged()
        } catch {
            bannerError = error.message
        }
    }

    public func setMenuBarEnabled(_ id: String, _ isEnabled: Bool) {
        let client = core
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                try client.setPluginMenuEnabled(plugin: id, isEnabled: isEnabled)
                Task { @MainActor [weak self] in
                    self?.bannerError = nil
                    self?.reload()
                    self?.onPluginsChanged()
                }
            } catch {
                let msg = (error as? FlashError)?.message ?? error.localizedDescription
                Task { @MainActor [weak self] in
                    self?.bannerError = msg
                }
            }
        }
    }

    public func setInputAllowed(_ id: String, _ isAllowed: Bool) {
        let client = core
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                try client.allowPluginInput(plugin: id, isAllowed: isAllowed)
                Task { @MainActor [weak self] in
                    self?.bannerError = nil
                    self?.reload()
                    self?.onPluginsChanged()
                }
            } catch {
                let msg = (error as? FlashError)?.message ?? error.localizedDescription
                Task { @MainActor [weak self] in
                    self?.bannerError = msg
                }
            }
        }
    }

    public func remove(_ id: String) {
        let core = self.core
        bannerError = nil
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let failure: FlashError?
            do {
                try core.removePlugin(id)
                failure = nil
            } catch let error as FlashError {
                failure = error
            } catch {
                failure = FlashError(kind: .io, message: error.localizedDescription)
            }
            Task { @MainActor in
                guard let self else { return }
                if let failure {
                    self.bannerError = failure.message
                } else {
                    self.secretsResponder?.removeSecrets(pluginId: id)
                    self.bannerError = nil
                    if self.selectedId == id { self.selectedId = nil }
                    self.reload()
                    self.onPluginsChanged()
                }
            }
        }
    }

    public func saveTextSetting(pluginId: String, key: String, text: String) {
        let fragment = text.isEmpty ? "" : TomlList.encodeString(text)
        saveNonSecret(pluginId: pluginId, key: key, fragment: fragment)
    }

    public func saveNumberSetting(pluginId: String, key: String, text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            saveNonSecret(pluginId: pluginId, key: key, fragment: "")
            return
        }
        guard let num = Double(trimmed), num.isFinite else {
            settingErrors[key] = "Enter a finite number."
            return
        }
        saveNonSecret(pluginId: pluginId, key: key, fragment: trimmed)
    }

    public func saveToggleSetting(pluginId: String, key: String, isOn: Bool) {
        saveNonSecret(pluginId: pluginId, key: key, fragment: isOn ? "true" : "false")
    }

    public func saveChoiceSetting(pluginId: String, key: String, choice: String) {
        saveNonSecret(pluginId: pluginId, key: key, fragment: TomlList.encodeString(choice))
    }

    private func saveNonSecret(pluginId: String, key: String, fragment: String) {
        do {
            try core.setPluginSetting(pluginId, key: key, value: fragment)
            settingErrors[key] = nil
            reload()
            onPluginsChanged()
        } catch {
            settingErrors[key] = error.message
        }
    }

    public func saveSecretSetting(pluginId: String, key: String, value: String) {
        guard let secretsResponder else {
            do {
                try core.providePluginSecret(pluginId, key: key, value: value)
                settingErrors[key] = nil
                reload()
                onPluginsChanged()
            } catch {
                settingErrors[key] = error.message
            }
            return
        }
        secretsResponder.saveSecret(pluginId: pluginId, key: key, value: value, core: core) { [weak self] error in
            guard let self else { return }
            if let error {
                self.settingErrors[key] = Self.readableErrorMessage(error)
            } else {
                self.settingErrors[key] = nil
                if value.isEmpty {
                    self.storedSecretKeys.remove(key)
                } else {
                    self.storedSecretKeys.insert(key)
                }
                self.reload()
                self.onPluginsChanged()
            }
        }
    }

    private static func readableErrorMessage(_ error: Error) -> String {
        if let flashError = error as? FlashError {
            return flashError.message
        }
        if let secretError = error as? PluginSecretStoreError {
            return secretError.message
        }
        return error.localizedDescription
    }

    /// Opens an `NSOpenPanel` to choose a local plugin, box, or script folder and opens the review sheet.
    public func chooseFolderToReview() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Review"
        panel.begin { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                self?.beginReview(folder: url)
            }
        }
    }

    public func beginReview(folder: URL) {
        var path = folder.path(percentEncoded: false)
        while path.count > 1 && path.hasSuffix("/") { path.removeLast() }
        beginReview(folderPath: path)
    }

    public func beginReview(folderPath: String) {
        let core = self.core
        bannerError = nil
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result: Result<[PluginReviewItem], FlashError>
            do {
                result = .success(try core.reviewPlugin(folderPath: folderPath))
            } catch let error as FlashError {
                result = .failure(error)
            } catch {
                result = .failure(FlashError(kind: .io, message: error.localizedDescription))
            }
            Task { @MainActor in
                guard let self else { return }
                switch result {
                case .success(let items):
                    self.review = PluginReviewPresentation(folderPath: folderPath, items: items)
                case .failure(let error):
                    self.bannerError = error.message
                }
            }
        }
    }

    public func confirmReview() {
        guard var current = review, !current.isApproving else { return }
        current.isApproving = true
        current.error = nil
        review = current
        let folderPath = current.folderPath
        let hash = current.hash
        let reviewedId = current.items.first { $0.part == .id }?.text
        let core = self.core
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let failure: FlashError?
            do {
                try core.approvePlugin(folderPath: folderPath, hash: hash)
                failure = nil
            } catch let error as FlashError {
                failure = error
            } catch {
                failure = FlashError(kind: .io, message: error.localizedDescription)
            }
            Task { @MainActor in
                guard let self else { return }
                if let failure {
                    self.review?.isApproving = false
                    self.review?.error = failure.message
                } else {
                    self.review = nil
                    self.reload()
                    if let reviewedId, !reviewedId.isEmpty {
                        self.select(reviewedId)
                    }
                    self.onPluginsChanged()
                }
            }
        }
    }

    public func cancelReview() {
        review = nil
    }

    public func detach() {
        core = UnavailableCore()
        hasLoaded = false
        detailLoadedId = nil
        signIn.detach()
    }

    public func openGitFetchSheet() {
        gitURL = ""
        gitError = nil
        gitNote = nil
        isGitFetchOpen = true
    }

    public func fetchGitRepository(url: String? = nil) {
        let target = (url ?? gitURL).trimmingCharacters(in: .whitespacesAndNewlines)
        guard !target.isEmpty, !isGitFetching else { return }
        let fromSheet = (url == nil)
        let generation = gitFetchSheetGeneration
        activeGitFetchToken &+= 1
        let token = activeGitFetchToken
        isGitFetching = true
        gitError = nil
        gitNote = nil
        let core = self.core
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let result: Result<String, FlashError>
            do {
                result = .success(try core.gitFetchPlugin(url: target))
            } catch let error as FlashError {
                result = .failure(error)
            } catch {
                result = .failure(FlashError(kind: .io, message: error.localizedDescription))
            }
            Task { @MainActor in
                guard let self else { return }
                if self.activeGitFetchToken == token {
                    self.isGitFetching = false
                }
                if fromSheet && (!self.isGitFetchOpen || self.gitFetchSheetGeneration != generation) {
                    return
                }
                switch result {
                case .success(let stagedFolder):
                    if stagedFolder.isEmpty {
                        self.gitNote = "Already up to date."
                        self.bannerError = nil
                    } else {
                        if fromSheet {
                            self.isGitFetchOpen = false
                        }
                        self.beginReview(folderPath: stagedFolder)
                    }
                case .failure(let error):
                    if fromSheet && self.isGitFetchOpen {
                        self.gitError = error.message
                    } else {
                        self.bannerError = error.message
                    }
                }
            }
        }
    }
}
