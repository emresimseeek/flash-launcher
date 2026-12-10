import FlashCore

extension SettingsModel {
    /// In a batch reload the window rows are rebuilt once at the end; outside one they
    /// reload at once, as before.
    func reloadWindowsOnce() {
        if isBatchReload {
            batchNeedsWindows = true
        } else {
            windows.reload()
        }
    }

    func invalidatePluginTitleCache() {
        cachedPlugins = nil
        cachedPluginEntries = [:]
    }

    /// Reads the keyboard-layout list the first time a page that shows it appears.
    public func ensureInputSources() {
        guard !inputSourcesLoaded else { return }
        inputSourcesLoaded = true
        availableInputSources = inputSourcesProvider()
    }

    func cachedPluginList() -> [InstalledPlugin] {
        if let cachedPlugins {
            return cachedPlugins
        }
        let list = (try? core.plugins()) ?? []
        cachedPlugins = list
        return list
    }

    func cachedPluginEntriesList(_ folderId: String) -> [PluginEntry] {
        if let entries = cachedPluginEntries[folderId] {
            return entries
        }
        let entries = (try? core.pluginEntries(folderId)) ?? []
        cachedPluginEntries[folderId] = entries
        return entries
    }
}
