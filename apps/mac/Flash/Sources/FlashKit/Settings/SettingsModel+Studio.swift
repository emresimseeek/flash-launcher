import Foundation

extension SettingsModel {
    func wireStudioCallbacks() {
        backupSync.onDataRestored = { [weak self] in
            self?.reloadAll()
            if let list = try? self?.core.snippetList() {
                self?.snippetEditor.replace(list)
            }
        }
    }

    func reloadStudio(section: String) {
        switch section {
        case "theme_studio", "widgets":
            themeStudio.reload()
        case "backup", "byo_sync", "sync_e2ee":
            backupSync.reload()
        default:
            themeStudio.reload()
            backupSync.reload()
        }
    }

    /// Refreshes Theme Studio, Widgets, Encrypted Backups, BYO-Folder Sync, and Cloud E2EE state.
    public func studioChanged() {
        themeStudio.reload()
        backupSync.reload()
    }

    func detachStudio() {
        themeStudio.detach()
        backupSync.detach()
    }
}
