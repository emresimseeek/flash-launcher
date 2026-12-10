import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    func setupSelection(
        core: CoreClient,
        paster: EventPaster,
        layout: KeyLayout,
        gate: PostEventGate,
        controller: LauncherController
    ) {
        let ax = AXSelectionReader()
        let copy = CopySelectionReader(
            pasteboard: services.pasteboard,
            guardState: paster.guardState,
            poster: services.poster,
            layout: layout,
            gate: gate,
            scheduler: services.scheduler
        )
        copy.privacy = paster.privacy
        copy.beforeSave = paster.beforeSave

        let reader = SelectionReader(ax: ax, copy: copy)
        reader.forcedRoute = paths?.switches.selectionRoute
        reader.prepareForCopy = { [weak self] front, proceed in
            self?.preparePanelForCopyRoute(front: front, proceed: proceed)
        }

        let store = CoreClientTextStore(core: core)
        let entry = SelectionEntry(
            reader: reader,
            store: store,
            scheduler: services.scheduler,
            probe: probe.isEnabled ? probe : nil
        )
        copy.onMetrics = { [weak entry] metrics in
            entry?.recordCopyMetrics(metrics)
        }
        entry.onOpenScope = { [weak controller] state, front in
            controller?.openTextScope(state, front: front)
        }
        entry.onUpdateEmptyMessage = { [weak controller] message in
            controller?.updateTextScopeEmptyMessage(message)
        }
        entry.onNoAccess = { [weak self] in
            self?.openPermissionSheet(trigger: .pastePick)
        }
        selectionEntry = entry
        lookupSelectionReader = reader
        axProbeReader = paths?.switches.probeSelection == "ax" ? ax : nil
        reloadTextSettings()

        controller.onOpenSelectedText = { [weak self] origin in
            self?.openSelectedText(origin: origin)
        }
        controller.onCancelSelection = { [weak entry] in
            entry?.cancel()
        }
    }

    func reloadTextSettings() {
        let raw = (try? core?.setting("text.copy_fallback")) ?? "false"
        selectionEntry?.copyFallbackEnabled = raw.trimmingCharacters(in: .whitespacesAndNewlines) == "true"
    }

    func openSelectedText(origin: SelectionOrigin) {
        let front: FrontApp?
        switch origin {
        case .hotkey:
            front = FrontApp.frontmost()
        case .panel:
            if let pid = controller?.shownOverPid {
                front = FrontApp(pid: pid, name: controller?.shownOverApp ?? "")
            } else {
                front = FrontApp.frontmost()
            }
        }
        selectionEntry?.openSelectedText(front: front, origin: origin)
    }

    /// Reads selection (or falls back to clipboard history) for a plugin declaring `permissions.input`
    /// and allowed in `[plugins] input`, then opens the plugin's scope.
    func openPluginWithInput(_ plugin: InstalledPlugin, origin: SelectionOrigin) {
        guard let core else {
            controller?.enterPluginScope(plugin.id, carrying: "")
            return
        }
        if !plugin.inputSelection && plugin.inputClipboard {
            loadClipboardInputAndOpenPlugin(plugin, core: core)
            return
        }
        let front: FrontApp?
        switch origin {
        case .hotkey:
            front = FrontApp.frontmost()
        case .panel:
            if let pid = controller?.shownOverPid {
                front = FrontApp(pid: pid, name: controller?.shownOverApp ?? "")
            } else {
                front = FrontApp.frontmost()
            }
        }
        guard let front, let reader = lookupSelectionReader else {
            if plugin.inputClipboard {
                loadClipboardInputAndOpenPlugin(plugin, core: core)
            } else {
                controller?.enterPluginScope(plugin.id, carrying: "")
            }
            return
        }
        let started = uptimeNanoseconds()
        let allowCopy = selectionEntry?.copyFallbackEnabled == true
        reader.read(front: front, allowCopy: allowCopy) { [weak self] (result: SelectionRead) in
            guard let self else { return }
            let ms = Int((uptimeNanoseconds() - started) / 1_000_000)
            switch result {
            case .text(let text, let route, let editable):
                self.probe.write("selection route=\(route) result=text read_ms=\(ms) target=plugin")
                if text.utf8.count > 262_144 {
                    self.controller?.enterPluginScope(plugin.id, carrying: "")
                    let label = plugin.name.isEmpty ? plugin.id : plugin.name
                    self.controller?.showTransientMessage(
                        "The selection is over 256 KB, so \(label) did not get it.")
                    return
                }
                let flags: TextInputFlags = editable == false ? [.notEditable] : []
                try? core.setPluginInput(plugin: plugin.id, text: text, source: .selection, flags: flags)
                self.controller?.enterPluginScope(plugin.id, carrying: "")
            case .miss(let miss):
                self.probe.write("selection route=ax result=\(miss.rawValue) read_ms=\(ms) target=plugin")
                if miss == .nothingSelected && plugin.inputClipboard {
                    self.loadClipboardInputAndOpenPlugin(plugin, core: core)
                    return
                }
                self.controller?.enterPluginScope(plugin.id, carrying: "")
                let label = plugin.name.isEmpty ? plugin.id : plugin.name
                let message: String? =
                    switch miss {
                    case .tooLong: "The selection is over 256 KB, so \(label) did not get it."
                    case .secure: "Cannot read selected text from a secure field."
                    case .noAccess: "Grant Accessibility access in System Settings to read selected text."
                    default: nil
                    }
                if let message {
                    self.controller?.showTransientMessage(message)
                }
            }
        }
    }

    private func loadClipboardInputAndOpenPlugin(_ plugin: InstalledPlugin, core: CoreClient) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            try? core.setPluginInput(plugin: plugin.id, text: "", source: .clipboardHistory, flags: [])
            Task { @MainActor [weak self] in
                self?.controller?.enterPluginScope(plugin.id, carrying: "")
            }
        }
    }

    func completeOnboardingWithConfetti(press: HotKeyPress?) {
        let screen = welcomeWindow?.window?.screen ?? NSScreen.main ?? NSScreen.screens.first
        store.set("1", forKey: WelcomeModel.storeKey)
        store.set("", forKey: WelcomeModel.resumeStepKey)
        welcomeFilesAnswered()
        welcomeWindow?.close()
        controller?.show(press: press)
        if !probe.isEnabled || !CommandLine.arguments.contains("--no-confetti") {
            OnboardingConfetti.fire(on: screen)
        }
    }

    func handleLauncherHotKey(press: HotKeyPress, frontOverride: FrontApp? = nil) {
        if welcomeWindow?.isOpen == true {
            completeOnboardingWithConfetti(press: press)
            return
        }
        let wasShown = controller?.isShown == true
        let probeFront = (!wasShown && axProbeReader != nil) ? (frontOverride ?? FrontApp.frontmost()) : nil
        if !wasShown, axProbeReader != nil {
            runSelectionAXProbe(phase: "hidden", front: probeFront)
        }
        controller?.toggle(press: press)
        if !wasShown, axProbeReader != nil {
            _ = services.scheduler.schedule(after: .zero) { [weak self] in
                self?.runSelectionAXProbe(phase: "shown", front: probeFront)
            }
        }
    }

    public func runSelectionAXProbe(phase: String, front: FrontApp? = FrontApp.frontmost()) {
        guard let axProbeReader, probe.isEnabled else { return }
        let started = uptimeNanoseconds()
        let writeLine: @MainActor (SelectionRead) -> Void = { [weak self] result in
            guard let self else { return }
            let ms = Int((uptimeNanoseconds() - started) / 1_000_000)
            let resultName: String
            let editableStr: String
            switch result {
            case .text(_, _, let editable):
                resultName = "text"
                editableStr = editable.map { $0 ? "1" : "0" } ?? "-"
            case .miss(let miss):
                resultName = miss.rawValue
                editableStr = "-"
            }
            self.probe.write(
                "selection probe=\(phase) route=ax result=\(resultName) read_ms=\(ms) editable=\(editableStr)")
        }
        guard let front else {
            writeLine(.miss(.unavailable))
            return
        }
        axProbeReader.read(front: front, done: writeLine)
    }

    private func preparePanelForCopyRoute(front: FrontApp, proceed: @escaping @MainActor (Bool) -> Void) {
        guard let controller, controller.isShown else {
            proceed(true)
            return
        }
        controller.hide(.action, cancelSelection: false)
        let deadline = ContinuousClock.now + SelectionEntry.readCeiling
        func waitFront() {
            if NSWorkspace.shared.frontmostApplication?.processIdentifier == front.pid {
                proceed(true)
                return
            }
            if ContinuousClock.now >= deadline {
                proceed(false)
                return
            }
            _ = services.scheduler.schedule(after: .milliseconds(5)) {
                waitFront()
            }
        }
        _ = services.scheduler.schedule(after: .zero) {
            waitFront()
        }
    }
}

/// Adapts `CoreClient` to `TextInputStore` so `SelectionEntry` stays decoupled from `Core`.
private final class CoreClientTextStore: TextInputStore, @unchecked Sendable {
    private let core: CoreClient
    init(core: CoreClient) { self.core = core }
    func setTextInput(_ text: String, source: TextSource, flags: TextInputFlags) throws(FlashError) {
        try core.setTextInput(text, source: source, flags: flags)
    }
    func clearTextInput() throws(FlashError) {
        try core.clearTextInput()
    }
}
