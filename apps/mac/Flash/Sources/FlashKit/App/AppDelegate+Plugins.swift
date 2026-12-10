import AppKit
import FlashCore

// MARK: local plugins

extension AppDelegate {
    /// Reads `core.developer_mode` and updates the menu bar's Local Plugins visibility.
    func applyDeveloperMode() {
        guard let core else {
            model.developerMode = false
            return
        }
        let raw = (try? core.setting("core.developer_mode"))?.trimmingCharacters(in: .whitespacesAndNewlines)
        model.developerMode = raw == "true"
    }

    /// Re-reads the installed plugins list from the core and updates the menu, launcher and icon cache.
    public func refreshPlugins() {
        guard let core else { return }
        do {
            let list = try core.plugins()
            model.installedPlugins = list
            icons?.updatePlugins(list)
            controller?.updatePlugins(list)
            secretsResponder?.observePlugins(list)
            settingsModel?.pluginsChanged()
        } catch {
            services.log.write(.error, "plugin list failed: \(error.kind)")
        }
    }

    /// Applies timing-mode test flags (`--plugin-node`, `--install-plugin`) before `ready` is written.
    func applyTestPluginFlags(core: CoreClient, paths: DataPaths) {
        if let node = paths.switches.pluginNode, !node.isEmpty {
            let escaped =
                node
                .replacingOccurrences(of: "\\", with: "\\\\")
                .replacingOccurrences(of: "\"", with: "\\\"")
            do {
                try core.setSetting("plugins.node", "\"\(escaped)\"")
            } catch {
                services.log.write(.error, "setting plugins.node failed: \(error.kind)")
            }
        }
        if let folder = paths.switches.installPlugin {
            do {
                try core.installPlugin(folder: folder)
            } catch {
                services.log.write(.error, "test plugin install failed: \(error.kind)")
            }
        }
        if let folder = paths.switches.installBoxPlugin {
            do {
                try core.installBoxPlugin(folder: folder)
            } catch {
                services.log.write(.error, "test box plugin install failed: \(error.kind)")
            }
        }
        if let folder = paths.switches.installScripts {
            do {
                try core.installScripts(folder: folder)
            } catch {
                services.log.write(.error, "test script folder install failed: \(error.kind)")
            }
        }
        if let fixture = paths.switches.storeFixture, let rootHex = paths.switches.storeFixtureRoot,
            let liveCore = core as? Core
        {
            do {
                try liveCore.testSetStoreSource(folder: fixture, rootKeyHex: rootHex)
            } catch {
                services.log.write(.error, "test store fixture failed: \(error.kind)")
            }
        }
        if let folder = paths.switches.reviewPlugin {
            DispatchQueue.main.async { [weak self] in
                guard let self else { return }
                self.openSettings(.plugins(id: nil, field: nil))
                self.settingsModel?.plugins.beginReview(folder: folder)
            }
        }
    }

    func runKeychainProbeIfNeeded(paths: DataPaths) -> Bool {
        guard paths.switches.probeKeychain else { return false }
        let statuses = PluginKeychainSecretStore.probeKeychain()
        probe.write("keychain probe=\(statuses.map(String.init).joined(separator: ","))")
        probe.flush()
        services.terminate()
        return true
    }

    func handlePluginSecretsWanted(_ id: String) {
        guard let core else { return }
        secretsResponder?.handleSecretsWanted(pluginId: id, core: core)
    }

    public func openPluginFolderReview() {
        openSettings(.plugins(id: nil, field: nil))
        settingsModel?.plugins.chooseFolderToReview()
    }

    public func openPluginGitFetch() {
        openSettings(.plugins(id: nil, field: nil))
        settingsModel?.plugins.openGitFetchSheet()
    }

    /// Links `Contents/Helpers/flash` into `/usr/local/bin` or `~/.local/bin` and shows the result.
    public func installFlashCli() {
        let helper = CliInstaller.bundledHelperURL()
        let outcome = CliInstaller.install(helperURL: helper)
        let alert = NSAlert()
        switch outcome {
        case .installed(let linkURL, _, let onPath):
            alert.alertStyle = .informational
            alert.messageText = "Installed flash CLI"
            if onPath {
                alert.informativeText = "Linked at \(linkURL.path). Run `flash --help` in your terminal."
            } else {
                let dir = linkURL.deletingLastPathComponent().path
                alert.informativeText =
                    "Linked at \(linkURL.path).\n\nAdd \(dir) to your PATH to run `flash` from any shell."
            }
        case .failed(let message):
            alert.alertStyle = .warning
            alert.messageText = "Install flash CLI"
            alert.informativeText = message
        }
        alert.runModal()
    }

    /// Opens an `NSOpenPanel` for one folder and installs it off the main thread.
    public func choosePluginFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Install"
        panel.begin { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                self?.installPlugin(from: url)
            }
        }
    }

    /// Opens an `NSOpenPanel` for one sandboxed box plugin folder and installs it off the main thread.
    public func chooseBoxPluginFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Install"
        panel.begin { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                self?.installBoxPlugin(from: url)
            }
        }
    }

    /// Opens an `NSOpenPanel` for one script-command folder and installs it off the main thread.
    public func chooseScriptsFolder() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.prompt = "Install"
        panel.begin { [weak self] response in
            guard response == .OK, let url = panel.url else { return }
            MainActor.assumeIsolated {
                self?.installScripts(from: url)
            }
        }
    }

    /// Installs `folder` off the main thread because hashing may read up to 256 MiB. Calls `onError`
    /// (or shows an alert) back on the main thread if installation fails.
    public func installPlugin(from folder: URL, onError: (@MainActor (String) -> Void)? = nil) {
        installLocalFolder(
            from: folder, logPrefix: "plugin install failed", onError: onError,
            install: { try $0.installPlugin(folder: folder) })
    }

    /// Installs a sandboxed box plugin folder off the main thread. Calls `onError` (or shows an
    /// alert) back on the main thread if installation fails.
    public func installBoxPlugin(from folder: URL, onError: (@MainActor (String) -> Void)? = nil) {
        installLocalFolder(
            from: folder, logPrefix: "box plugin install failed", onError: onError,
            install: { try $0.installBoxPlugin(folder: folder) })
    }

    /// Installs a script-command folder off the main thread. Calls `onError` (or shows an alert)
    /// back on the main thread if installation fails.
    public func installScripts(from folder: URL, onError: (@MainActor (String) -> Void)? = nil) {
        installLocalFolder(
            from: folder, logPrefix: "script folder install failed", onError: onError,
            install: { try $0.installScripts(folder: folder) })
    }

    private func installLocalFolder(
        from folder: URL, logPrefix: String, onError: (@MainActor (String) -> Void)?,
        install: @escaping @Sendable (CoreClient) throws -> Void
    ) {
        guard let core else { return }
        let log = services.log
        let report = onError ?? { [weak self] message in self?.showPluginAlert(message) }
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let failure: FlashError?
            do {
                try install(core)
                failure = nil
            } catch let error as FlashError {
                failure = error
            } catch {
                failure = FlashError(kind: .io, message: error.localizedDescription)
            }
            Task { @MainActor in
                if let failure {
                    log.write(.error, "\(logPrefix): \(failure.kind)")
                    report(failure.message)
                } else {
                    self?.refreshPlugins()
                }
            }
        }
    }

    /// Turns an installed plugin on or off from the Local Plugins menu.
    public func setPluginEnabled(_ id: String, _ isEnabled: Bool) {
        guard let core else { return }
        do {
            try core.setPluginEnabled(id, isEnabled)
            refreshPlugins()
        } catch {
            services.log.write(.error, "plugin toggle failed: \(error.kind)")
            showPluginAlert(error.message)
        }
    }

    /// Removes an installed plugin from the Local Plugins menu.
    public func removePlugin(_ id: String) {
        guard let core else { return }
        do {
            try core.removePlugin(id)
            secretsResponder?.removeSecrets(pluginId: id)
            refreshPlugins()
        } catch {
            services.log.write(.error, "plugin remove failed: \(error.kind)")
            showPluginAlert(error.message)
        }
    }

    private func showPluginAlert(_ message: String) {
        let alert = NSAlert()
        alert.alertStyle = .warning
        alert.messageText = "Local Plugin"
        alert.informativeText = message
        alert.runModal()
    }
}
