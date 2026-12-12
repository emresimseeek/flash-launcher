import AppKit
import FlashCore
import Foundation

/// v0.1.4 ergonomics: the Hyper key, Auto-Quit, Quicklink favicons and selection prefill, per-app
/// paste keys, Stage Manager awareness and the daily-note and save-layout commands. Nothing here
/// runs a timer, a tap or a network request while its setting is off.
extension AppDelegate {
    /// Set while Flash's Caps Lock mapping may be live, so a launch after a crash can remove it.
    static let hyperRemapStoreKey = "hyperkey.remapped"

    func startErgonomics(core: CoreClient, paths: DataPaths) {
        let log = services.log
        let access = self.access ?? services.postEventAccess

        let hyper = HyperKeyController(
            tap: LiveHyperKeyTap(log: log), remapper: HIDUtilRemapper(),
            environment: .live(access: access), log: log)
        hyper.onDiagnostics = { [weak self] diagnostics in
            guard let self else { return }
            self.settingsModel?.ergonomics.hyperDiagnostics = diagnostics
            self.store.set(diagnostics.remap == .applied ? "1" : nil, forKey: Self.hyperRemapStoreKey)
        }
        hyperKey = hyper
        hyper.apply(HyperKeySettings(core: core))
        if !hyper.settings.isEnabled, store.string(forKey: Self.hyperRemapStoreKey) != nil {
            store.set(nil, forKey: Self.hyperRemapStoreKey)
            hyper.clearStaleRemap()
        }

        let idle = IdleAppMonitor(source: WorkspaceRunningApps(), scheduler: services.scheduler, log: log)
        idle.apply(AutoQuitSettings(core: core))
        idleApps = idle

        hub?.activationObservers.append { [weak hyper, weak idle] bundleID in
            hyper?.activated(bundleID)
            idle?.activated(bundleID)
        }
        hub?.accessObservers.append { [weak hyper] in hyper?.accessMayHaveChanged() }

        let favicons = FaviconCache(folder: paths.cache.appending(path: "favicons", directoryHint: .isDirectory))
        favicons.onImageReady = { [weak self] in self?.controller?.reloadTable() }
        self.favicons = favicons
        icons?.favicons = favicons

        if let paster = paster as? EventPaster {
            paster.typer = services.watcherServices?.injectorPoster
            paster.pasteModeResolver = { [weak self] in
                AppPasteMode.resolve(rules: self?.pasteRules ?? [:], bundleID: self?.pasteTargetBundleID())
            }
        }

        for section in ["quicklinks", "paste", "windows"] {
            ergonomicsSettingsChanged(section)
        }
    }

    /// `.settingsChanged` for the sections this file owns.
    func ergonomicsSettingsChanged(_ section: String) {
        guard let core else { return }
        switch section {
        case "hyperkey":
            hyperKey?.apply(HyperKeySettings(core: core))
        case "auto_quit":
            idleApps?.apply(AutoQuitSettings(core: core))
        case "focus":
            focusSettingsChanged()
        case "notes":
            notesWindow?.settingsChanged()
        case "quicklinks":
            favicons?.provider = FaviconProvider(setting: core.stringSetting("quicklinks.favicon_provider"))
            controller?.readSelectionForArgument = makeSelectionPrefill(core: core)
        case "paste":
            pasteRules = core.stringMapSetting("paste.app_shortcuts")
        case "windows":
            StageManagerState.respect = core.boolSetting("windows.respect_stage_manager") ?? true
        default:
            break
        }
    }

    func shutdownErgonomics() {
        hyperKey?.shutdown()
        if hyperKey != nil { store.set(nil, forKey: Self.hyperRemapStoreKey) }
        hyperKey = nil
        idleApps?.stop()
        idleApps = nil
        favicons = nil
        icons?.favicons = nil
    }

    /// The Settings window's hooks into the live controllers.
    func wireErgonomics(_ model: SettingsModel) {
        model.ergonomics.onRestartHyperKey = { [weak self] in self?.hyperKey?.restart() }
        if let hyperKey {
            hyperKey.refreshDiagnostics()
            model.ergonomics.hyperDiagnostics = hyperKey.diagnostics
        }
    }

    /// The app a paste lands in: the front app, or the one the launcher was shown over while Flash
    /// itself is still in front.
    func pasteTargetBundleID() -> String? {
        let front = NSWorkspace.shared.frontmostApplication?.bundleIdentifier
        if front == nil || front == Bundle.main.bundleIdentifier {
            return controller?.appObjects.shownOverBundleID
        }
        return front
    }

    /// Accessibility-only selection read for Quicklink argument prefill; nil while the setting is
    /// off and in the timing harness, where the front app is not the user's.
    private func makeSelectionPrefill(
        core: CoreClient
    ) -> (@MainActor (pid_t, @escaping @MainActor (String?) -> Void) -> Void)? {
        guard core.boolSetting("quicklinks.pass_selected_text") ?? true, paths?.timingFile == nil else { return nil }
        let reader = AXSelectionReader()
        return { pid, done in
            reader.read(front: FrontApp(pid: pid, name: "")) { read in
                if case .text(let text, _, _) = read {
                    done(text)
                } else {
                    done(nil)
                }
            }
        }
    }

    // MARK: commands

    /// `notes.daily`: today's note, created when missing.
    func openDailyNote() {
        controller?.hide(.action)
        notesWindow?.showDailyNote()
    }

    /// `apps.auto_quit`: Settings on the Advanced page, where Auto-Quit lives.
    func openAutoQuitSettings() {
        openSettings(.advanced)
    }

    /// `windows.save_layout`: captures every visible window into a new numbered layout.
    func saveCurrentWindowLayout() {
        controller?.hide(.action)
        guard let core, let applier = layoutApplier else { return }
        guard access?.canListen ?? services.postEventAccess.canListen else {
            showErgonomicsStatus("Allow Accessibility to save window layouts", ok: false)
            openPermissionSheet(trigger: .pastePick)
            return
        }
        Task { @MainActor [weak self] in
            let captured = await applier.captureCurrentWindows()
            guard let self else { return }
            guard !captured.windows.isEmpty, !captured.screens.isEmpty else {
                self.showErgonomicsStatus("No windows to save", ok: false)
                return
            }
            let existing = ((try? core.windowLayouts()) ?? []).map(\.name)
            let name = WindowLayoutNaming.nextName(existing: existing)
            do {
                let saved = try core.saveWindowLayout(
                    WindowLayoutDraft(name: name, screens: captured.screens, windows: captured.windows))
                let kept = captured.windows.count - Int(saved.dropped)
                self.showErgonomicsStatus(WindowLayoutNaming.savedMessage(windows: kept))
                self.settingsModel?.windows.reload()
            } catch {
                self.showErgonomicsStatus((error as? FlashError)?.message ?? "Could not save the layout", ok: false)
            }
        }
    }

    /// A HUD pill (the launcher is already hidden) plus the menu's status line.
    private func showErgonomicsStatus(_ text: String, ok: Bool = true) {
        controller?.handlePluginToast(
            PluginToastEvent(
                plugin: "native.windows", style: ok ? .success : .failure, isHud: true, title: text,
                icon: ok ? "check" : ""))
        model.actionFinished(text, kind: .window)
        refreshStatus()
    }
}

/// Names and messages for layouts saved from the command.
public enum WindowLayoutNaming {
    public static let prefix = "Saved Layout "

    /// "Saved Layout N" with N one past the highest number already used.
    public static func nextName(existing: [String]) -> String {
        let used = existing.compactMap { name -> Int? in
            guard name.hasPrefix(prefix) else { return nil }
            return Int(name.dropFirst(prefix.count))
        }
        return prefix + String((used.max() ?? 0) + 1)
    }

    public static func savedMessage(windows: Int) -> String {
        "Saved layout with \(windows) window\(windows == 1 ? "" : "s")"
    }
}
