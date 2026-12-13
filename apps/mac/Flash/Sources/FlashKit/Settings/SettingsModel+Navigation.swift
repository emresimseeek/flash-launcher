import FlashCore
import Foundation

extension SettingsModel {
    public func setProxyMode(_ mode: String) {
        proxyMode = mode
        switch mode {
        case "system", "off":
            write(.networkProxy) { () throws(FlashError) in
                try core.setSetting("network.proxy", Self.tomlString(mode))
            }
        case "manual":
            if !manualProxy.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                setManualProxy(manualProxy)
            } else {
                errors[.networkProxy] = nil
            }
        default:
            break
        }
    }

    public func setManualProxy(_ hostPort: String) {
        manualProxy = hostPort
        let trimmed = hostPort.trimmingCharacters(in: .whitespacesAndNewlines)
        let value = trimmed.contains("://") ? trimmed : "http://\(trimmed)"
        write(.networkProxy) { () throws(FlashError) in
            try core.setSetting("network.proxy", Self.tomlString(value))
        }
    }

    public func refreshSystemProxySummary() {
        systemProxySummary = proxyReader.displaySummary()
    }

    public func accountChanged() {
        account.reload()
        if page == .account && !account.isServerConfigured {
            page = .general
        }
    }

    func reloadNetworkProxy() {
        let raw = core.stringSetting("network.proxy") ?? defaultString("network.proxy")
        if raw.isEmpty || raw.caseInsensitiveCompare("system") == .orderedSame {
            proxyMode = "system"
        } else if raw.caseInsensitiveCompare("off") == .orderedSame {
            proxyMode = "off"
        } else {
            proxyMode = "manual"
            if raw.lowercased().hasPrefix("http://") {
                manualProxy = String(raw.dropFirst("http://".count))
            } else {
                manualProxy = raw
            }
        }
    }

    /// Opens on an item: its page, its row selected, a transient row when it has none yet.
    public func focus(_ target: SettingsTarget) {
        switch target {
        case .general:
            page = .general
        case .account:
            page = account.isServerConfigured ? .account : .general
        case .commands(let key):
            page = .commands
            selectedKey = key
            if let key, !commandRows.contains(where: { $0.key == key }) {
                transientKey = key
                reloadCommands()
            }
        case .quicklinks(let key):
            page = .quicklinks
            selectedKey = key
        case .files:
            page = .files
        case .calendar:
            page = .calendar
            calendar.reload()
        case .integrations:
            page = .integrations
        case .appActions:
            page = .appActions
        case .advanced:
            page = .advanced
        case .widgets:
            page = .widgets
            themeStudio.reload()
        case .dictation:
            page = .dictation
        case .ai:
            page = .ai
        case .mcpHub:
            page = .mcpHub
        case .browserExtension:
            page = .browserExtension
        case .themeStudio:
            page = .themeStudio
            themeStudio.reload()
        case .importExport:
            page = .importExport
            backupSync.reload()
            migrator.loadFormatsIfNeeded()
        case .plugins(let id, let field):
            if id == "native.calendar" {
                page = .calendar
                calendar.reload()
                return
            }
            page = .plugins
            plugins.ensureLoaded()
            if let id, !id.isEmpty {
                plugins.select(id, field: field)
            }
        }
    }
}
