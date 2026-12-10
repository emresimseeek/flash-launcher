import FlashCore
import Foundation

/// A core that never started: every call fails, so the panel shows the start error only.
final class UnavailableCore: CoreClient {
    private func fail() -> FlashError { FlashError(kind: .internal, message: "the core did not start") }
    func setting(_ key: String) throws(FlashError) -> String { throw fail() }
    func setSetting(_ key: String, _ value: String) throws(FlashError) { throw fail() }
    func settingDescriptors() throws(FlashError) -> [SettingDescriptor] { throw fail() }
    func appsSync(_ apps: [AppRecord]) throws(FlashError) { throw fail() }
    func appsChanged(added: [AppRecord], removed: [String]) throws(FlashError) { throw fail() }
    func rootSearch(_ text: String) throws(FlashError) -> UInt64 { throw fail() }
    func search(_ text: String, scope: SearchScope) throws(FlashError) -> UInt64 { throw fail() }
    func search(_ text: String, scope: SearchScope, clipKinds: ClipKinds) throws(FlashError) -> UInt64 {
        throw fail()
    }
    func activate(queryNo: UInt64, blockNo: UInt64, row: UInt32, pick: Pick) throws(FlashError) -> FlashAction {
        throw fail()
    }
    @MainActor func homeBlock(_ request: HomeRequest) throws(FlashError) -> (any RowBlock, HomeSections) {
        throw fail()
    }
    func blockSections(queryNo: UInt64, blockNo: UInt64) throws(FlashError) -> BlockSections { throw fail() }
    func fallbackList() throws(FlashError) -> [FallbackEntry] { throw fail() }
    func editFallback(_ itemKey: String, _ edit: FallbackEdit) throws(FlashError) { throw fail() }
    func rowItemKey(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> String { throw fail() }
    func hotkeyFired(_ combo: String) throws(FlashError) -> FlashAction { throw fail() }
    func hotkeys() throws(FlashError) -> [(combo: String, itemKey: String)] { throw fail() }
    func setHotkey(_ combo: String, for itemKey: String) throws(FlashError) { throw fail() }
    func removeHotkey(for itemKey: String) throws(FlashError) { throw fail() }
    func aliases() throws(FlashError) -> [(alias: String, itemKey: String)] { throw fail() }
    func addAlias(_ alias: String, for itemKey: String) throws(FlashError) { throw fail() }
    func removeAlias(_ alias: String) throws(FlashError) { throw fail() }
    func quicklinks() throws(FlashError) -> [Quicklink] { throw fail() }
    func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64 { throw fail() }
    func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError) { throw fail() }
    func removeQuicklink(id: Int64) throws(FlashError) { throw fail() }
    func danglingShortcuts() throws(FlashError) -> DanglingShortcuts { throw fail() }
    func clearLearnedHistory() throws(FlashError) { throw fail() }
    func queryHistory() throws(FlashError) -> [String] { throw fail() }
    func parseLink(_ url: String) throws(FlashError) -> FlashLink { throw fail() }
    @MainActor func linkItemRowBlock(itemKey: String, text: String) throws(FlashError) -> any RowBlock { throw fail() }
    func link(for itemKey: String) throws(FlashError) -> String { throw fail() }
    func setPin(_ itemKey: String, at position: UInt32) throws(FlashError) { throw fail() }
    func removePin(_ itemKey: String) throws(FlashError) { throw fail() }
    func pins() throws(FlashError) -> [String] { throw fail() }
    func hideSuggestion(_ itemKey: String) throws(FlashError) { throw fail() }
    func unhideAllSuggestions() throws(FlashError) { throw fail() }
    func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision { throw fail() }
    func clipboardChanged(_ content: ClipContent, sourceApp: String?) throws(FlashError) { throw fail() }
    func clipPayload(id: String) throws(FlashError) -> ClipPayload { throw fail() }
    func deleteClip(id: String) throws(FlashError) { throw fail() }
    func setClipPinned(id: String, pinned: Bool) throws(FlashError) { throw fail() }
    func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64 { throw fail() }
    func deleteCalcHistoryEntry(itemKey: String) throws(FlashError) { throw fail() }
    @discardableResult
    func clearCalcHistory() throws(FlashError) -> UInt64 { throw fail() }
    func snippetList() throws(FlashError) -> [Snippet] { throw fail() }
    func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64 { throw fail() }
    func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError) { throw fail() }
    func removeSnippet(id: Int64) throws(FlashError) { throw fail() }
    func renderSnippet(_ text: String, request: SnippetRenderRequest) throws(FlashError) -> RenderedSnippet {
        throw fail()
    }
    func commandList() throws(FlashError) -> [CommandEntry] { throw fail() }
    func rowActionShortcuts() throws(FlashError) -> [RowShortcut] { throw fail() }
    func rowActions(queryNo: UInt64, blockNo: UInt64, row: UInt32) throws(FlashError) -> [RowAction] {
        throw fail()
    }
    func scanFiles() throws(FlashError) { throw fail() }
    func filesChanged(_ changes: [FileChange], cursor: UInt64) throws(FlashError) -> Int { throw fail() }
    func indexStatus() throws(FlashError) -> IndexStatus { throw fail() }
    func indexRoots() throws(FlashError) -> [IndexRoot] { throw fail() }
    func setBlockedPaths(_ paths: [String]) throws(FlashError) { throw fail() }
    func setIndexPriority(_ priority: IndexPriority) throws(FlashError) { throw fail() }
    func pluginSearch(_ text: String, plugin: String) throws(FlashError) -> UInt64 { throw fail() }
    func plugins() throws(FlashError) -> [InstalledPlugin] { throw fail() }
    func installPlugin(folder: URL) throws(FlashError) { throw fail() }
    func installBoxPlugin(folder: URL) throws(FlashError) { throw fail() }
    func installScripts(folder: URL) throws(FlashError) { throw fail() }
    func removePlugin(_ id: String) throws(FlashError) { throw fail() }
    func setPluginEnabled(_ id: String, _ isEnabled: Bool) throws(FlashError) { throw fail() }
}
