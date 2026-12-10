import FlashCore

extension SettingsModel {
    /// Records the launcher shortcut, or the hotkey of `key`.
    public func startRecording(_ control: SettingsControl) {
        guard let recorder else { return }
        recordingTarget = control
        errors[control] = nil
        warnings[control] = nil
        recorder.start { [weak self] outcome in
            self?.finishRecording(control, outcome)
        }
    }

    public func cancelRecording() {
        recorder?.cancel()
        recordingTarget = nil
    }

    /// Removes the assigned hotkey for `key` immediately and re-applies global hotkeys.
    public func clearHotkey(for key: String) {
        if recordingTarget == .hotkey(key) {
            cancelRecording()
        }
        let control: SettingsControl = .hotkey(key)
        warnings[control] = nil
        write(control) { () throws(FlashError) in try core.removeHotkey(for: key) }
        reload(section: "commands")
        onHotkeysChanged?()
    }

    private func finishRecording(_ control: SettingsControl, _ outcome: RecorderOutcome) {
        recordingTarget = nil
        var hotkeysUpdated = false
        switch outcome {
        case .cancelled:
            return
        case .refused(let refusal):
            errors[control] = refusal.text
        case .cleared:
            switch control {
            case .launcherShortcut:
                let fallback = defaultString("commands.launcher_hotkey")
                write(control) { () throws(FlashError) in
                    try core.setSetting(
                        "commands.launcher_hotkey",
                        Self.tomlString(fallback.isEmpty ? defaultLauncherCombo : fallback))
                }
            case .hotkey(let key):
                write(control) { () throws(FlashError) in try core.removeHotkey(for: key) }
                hotkeysUpdated = true
            default:
                break
            }
        case .combo(let combo, let warning):
            switch control {
            case .launcherShortcut:
                write(control) { () throws(FlashError) in
                    try core.setSetting("commands.launcher_hotkey", Self.tomlString(combo))
                }
            case .hotkey(let key):
                do {
                    try core.setHotkey(combo, for: key)
                    errors[control] = nil
                    hotkeysUpdated = true
                } catch {
                    errors[control] =
                        error.kind == .invalidArgument && error.message == "invalid argument: combo"
                        ? "Already assigned to another shortcut"
                        : (error.kind == .configInvalid ? LauncherController.text(for: error) : error.message)
                }
            default:
                break
            }
            if errors[control] == nil {
                warnings[control] = warning
            }
        }
        reload(section: "commands")
        if hotkeysUpdated {
            onHotkeysChanged?()
        }
    }

    /// The window lost key or closed: a running recording is cancelled.
    public func windowWillGoAway() {
        cancelRecording()
    }
}
