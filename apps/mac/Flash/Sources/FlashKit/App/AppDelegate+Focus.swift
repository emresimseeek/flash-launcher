import AppKit
import Foundation

extension AppDelegate {
    /// Flash Focus, stored on `model` like the other tools.
    public var focus: FocusController? {
        get { model.focus }
        set { model.focus = newValue }
    }

    /// Starts Focus and Dictation once the watchers run: Focus listens to front-app changes there.
    func startFocusAndDictation(core: CoreClient, paths: DataPaths) {
        wireFocus(core: core, paths: paths)
        wireDictation(core: core, paths: paths)
    }

    func wireFocus(core: CoreClient, paths: DataPaths) {
        let record = paths.switches.recordsSystemCommands
        let apps: FocusAppControl = record ? RecordingFocusAppControl() : WorkspaceFocusAppControl()
        let focus = FocusController(
            core: core, apps: apps, timers: timers, statusHost: statusItemHost, log: services.log,
            pairing: makeFocusPairing())
        focus.onStatus = { [weak self] text in self?.showToolStatus(text) }
        focus.onMenuSnapshot = { [weak self] snapshot in self?.model.focusMenu = snapshot }
        focus.onOpenSettings = { [weak self] in self?.openSettings(.focus) }
        hub?.activationObservers.append { [weak focus] bundleID in focus?.appActivated(bundleID) }
        model.focusFilterObserver = NotificationCenter.default.addObserver(
            forName: FocusFilterBridge.notification, object: nil, queue: .main
        ) { [weak focus] note in
            guard let request = FocusFilterBridge.request(from: note) else { return }
            MainActor.assumeIsolated { focus?.applyFilter(request) }
        }
        self.focus = focus
        focus.adoptPersistedSession()
    }

    /// Dimmer, Ambient Noise and the floating Pomodoro countdown, as Focus pairs them.
    private func makeFocusPairing() -> FocusPairing {
        FocusPairing(
            isDimmerOn: { [weak self] in self?.focusDim?.isEnabled == true },
            setDimmer: { [weak self] on in
                if on { self?.focusDim?.enable() } else { self?.focusDim?.disable() }
            },
            isAmbientOn: { [weak self] in self?.ambientNoise?.isPlaying == true },
            setAmbient: { [weak self] on in
                guard let ambient = self?.ambientNoise else { return }
                if on, !ambient.isPlaying {
                    _ = ambient.togglePlayPause()
                } else if !on {
                    ambient.stop()
                }
            },
            isPomodoroOn: { [weak self] in self?.floatingTimer?.isTicking == true },
            setPomodoro: { [weak self] on in
                guard let timer = self?.floatingTimer else { return }
                if on {
                    timer.startPreset(.focus25)
                } else {
                    timer.reset()
                    timer.hideHud()
                }
            })
    }

    /// A Focus or Dictation line: in the launcher when it is open, else as a quiet notification
    /// (only if Flash already may post one), so "Focus closed Mail" is seen when it happens.
    func showToolStatus(_ text: String) {
        if controller?.isShown == true {
            controller?.showTransientMessage(text)
            return
        }
        notifier?.postIfAuthorized(title: "Flash", body: text) { [weak self] in
            self?.controller?.showTransientMessage(text)
        }
    }

    /// `[focus]` changed: the countdown may have been switched off or on.
    func focusSettingsChanged() {
        focus?.syncStatusItem()
    }

    public func startFocus() {
        controller?.hide(.action)
        if focus?.isRunning == true {
            controller?.showTransientMessage("A Focus session is already running")
            return
        }
        focus?.start()
    }

    public func toggleFocus() {
        controller?.hide(.action)
        focus?.toggle()
    }

    public func pauseOrResumeFocus() {
        guard focus?.isRunning == true else {
            controller?.showTransientMessage("No Focus session is running")
            return
        }
        focus?.pauseOrResume()
    }

    public func completeFocus() {
        guard focus?.isRunning == true else {
            controller?.showTransientMessage("No Focus session is running")
            return
        }
        focus?.complete()
    }

    func shutdownFocus() {
        if let observer = model.focusFilterObserver {
            NotificationCenter.default.removeObserver(observer)
            model.focusFilterObserver = nil
        }
        focus?.shutdown()
        focus = nil
        model.focusMenu = nil
    }
}

extension AppDelegate {
    /// The Settings window's Focus and Dictation pages drive the live controllers, so a session
    /// started there pairs tools and reopens apps exactly as one started from the launcher.
    func wireFocusAndDictationSettings(_ model: SettingsModel) {
        model.focusSettings.hooks = FocusSessionHooks(
            start: { [weak self] category, minutes in self?.focus?.start(categoryID: category, durationMinutes: minutes)
            },
            pauseOrResume: { [weak self] in self?.focus?.pauseOrResume() },
            snooze: { [weak self] minutes in self?.focus?.snooze(minutes: minutes) },
            complete: { [weak self] in self?.focus?.complete() })
        model.dictationSettings.models = self.model.whisperModels
        model.dictationSettings.onPaste = { [weak self] text in
            guard let self, let paster = self.paster else { return }
            self.settingsWindow?.close()
            self.services.scheduler.schedule(after: DictationMetrics.pasteDelay) {
                paster.paste(text, restore: true)
            }
        }
    }
}
