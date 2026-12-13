import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Connects M7 Studio (Custom Theme recoloring, Opt-In Root Search Widgets, Encrypted Backups,
    /// BYO-Folder Sync, and Cloud Sync E2EE) once Core and LauncherController are ready.
    func wireStudio(core: CoreClient) {
        CustomThemeStore.shared.onPaletteChanged = { [weak self] in
            self?.recolorAllWindowsForStudioTheme()
        }
        controller?.wireWidgetStripCallbacks()
        controller?.onWidgetAction = { [weak self] outcome in
            self?.handleWidgetActionOutcome(outcome)
        }
        syncStudioThemeAndWidgets(from: core)
    }

    func shutdownStudio() {
        CustomThemeStore.shared.onPaletteChanged = nil
        CustomThemeStore.shared.clearLivePreview()
    }

    /// `.studioChanged`: refreshes active custom `.flashtheme`, opt-in Root Search widgets, and open
    /// Studio / Import & Export / Account settings models.
    func studioCoreChanged() {
        if let core {
            syncStudioThemeAndWidgets(from: core)
        }
        settingsModel?.studioChanged()
    }

    /// Refreshes the opt-in widget strip only when `[widgets] enabled == true`.
    func refreshWidgetsIfEnabled() {
        guard controller?.widgetsSnapshot?.enabled == true else { return }
        controller?.refreshWidgets()
    }

    private func syncStudioThemeAndWidgets(from core: CoreClient) {
        if let snap = StudioJSON.state(from: core) {
            CustomThemeStore.shared.applyActive(snap.themes.activeResolved)
            controller?.widgetsSnapshot = snap.widgets
            controller?.content.widgetStrip.update(snapshot: snap.widgets)
            controller?.refreshContent()
        } else {
            controller?.refreshWidgets()
        }
    }

    /// Repaints every open Flash AppKit panel and hosted window immediately when a custom
    /// `.flashtheme` is activated, cleared, or live-previewed in Theme Studio.
    func recolorAllWindowsForStudioTheme() {
        let themeStore = FlashThemeStore.shared
        NSApp.appearance = themeStore.preferredNSAppearance
        for window in NSApp.windows where window is FloatingPanel || window is HostedWindow {
            window.appearance = themeStore.preferredNSAppearance
            window.contentView?.needsDisplay = true
            window.invalidateShadow()
        }
        controller?.content.refreshThemeColors()
        controller?.content.widgetStrip.resolveColors()
    }

    /// Routes all 5 built-in `studio_*` launcher commands (`studio.*`).
    func runStudioCommand(_ name: String) {
        switch name {
        case "studio_themes", "studio_widgets":
            openSettings(.themeStudio)
        case "studio_backup_now":
            runStudioBackupNowCommand()
        case "studio_byo_sync_now":
            runStudioByoSyncNowCommand()
        case "studio_e2ee_settings":
            if let model = settingsModel, !model.account.isServerConfigured {
                openSettings(.importExport)
            } else {
                openSettings(.account)
            }
        default:
            break
        }
    }

    /// Dispatches a `WidgetActionOutcomeDTO` returned by Rust `widgets_action`.
    public func handleWidgetActionOutcome(_ outcome: WidgetActionOutcomeDTO) {
        switch outcome.dispatch {
        case "open_url":
            guard let url = URL(string: outcome.target),
                let scheme = url.scheme?.lowercased(),
                scheme == "http" || scheme == "https" || scheme == "zoommtg" || scheme == "msteams"
            else {
                return
            }
            controller?.hide(.action)
            NSWorkspace.shared.open(url)
        case "flash_command":
            switch outcome.target {
            case "calendar":
                controller?.hide(.action)
                openCalendarWindow()
            case "notes":
                controller?.enter(.flashNotes)
            case "ai_chat":
                runAiCommand("ai_chat")
            case "focus_toggle":
                runFlashCommand("focus_toggle")
            default:
                runFlashCommand(outcome.target)
            }
        case "show_scope":
            if outcome.target.hasPrefix("plugin:") {
                let pluginId = String(outcome.target.dropFirst("plugin:".count))
                if !pluginId.isEmpty {
                    controller?.enter(.plugin(pluginId))
                }
            }
        case "system":
            executor?.perform(.system(outcome.target), row: nil, origin: .panel)
        default:
            break
        }
    }

    private func runStudioBackupNowCommand() {
        controller?.hide(.action)
        guard let core else {
            openSettings(.importExport)
            return
        }
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("backup_now"))
            if let reply = StudioJSON.decode(BackupNowReplyDTO.self, raw) {
                showStudioHud("Encrypted snapshot saved: \(reply.fileName)", isSuccess: true)
            } else {
                showStudioHud("Encrypted snapshot saved", isSuccess: true)
            }
            settingsModel?.backupSync.reload()
        } catch {
            openSettings(.importExport)
            showStudioHud("Set a backup passphrase in Import & Export first", isSuccess: false)
        }
    }

    private func runStudioByoSyncNowCommand() {
        controller?.hide(.action)
        guard let core else {
            openSettings(.importExport)
            return
        }
        do {
            let raw = try core.studioCommandJSON(StudioJSON.command("byo_sync_now"))
            if let reply = StudioJSON.decode(ByoSyncNowReplyDTO.self, raw) {
                showStudioHud(
                    "Folder sync complete (\(reply.pushed) pushed, \(reply.pulled) pulled)", isSuccess: true)
            } else {
                showStudioHud("Local folder sync complete", isSuccess: true)
            }
            settingsModel?.backupSync.reload()
        } catch {
            openSettings(.importExport)
            showStudioHud("Configure a local sync folder in Import & Export first", isSuccess: false)
        }
    }

    private func showStudioHud(_ message: String, isSuccess: Bool) {
        if let controller {
            controller.handlePluginToast(
                PluginToastEvent(
                    plugin: "native.studio",
                    style: isSuccess ? .success : .failure,
                    isHud: true,
                    title: message,
                    icon: isSuccess ? "check" : "exclamation"
                ))
        } else {
            showToolStatus(message)
        }
    }
}
