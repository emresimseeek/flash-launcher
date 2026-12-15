import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Exposes the zero-idle Root Search widget live data coordinator stored on `model`.
    public var widgetLiveCoordinator: WidgetLiveCoordinator? {
        get { model.widgetLiveCoordinator }
        set { model.widgetLiveCoordinator = newValue }
    }

    /// Connects M7 Studio (Custom Theme recoloring, Opt-In Root Search Bento Widgets,
    /// live data coordinator, and Cloud Sync E2EE) once Core and LauncherController are ready.
    func wireStudio(core: CoreClient) {
        CustomThemeStore.shared.onPaletteChanged = { [weak self] in
            self?.recolorAllWindowsForStudioTheme()
        }
        let coordinator = WidgetLiveCoordinator()
        coordinator.pullCurrentTrack = { [weak self] in
            self?.nowPlayingMenuBar?.activeTrack
        }
        coordinator.refreshMediaPlayers = { [weak self] in
            self?.nowPlayingMenuBar?.refreshFromPlayers()
        }
        coordinator.pullCurrentTimer = { [weak self] in
            self?.floatingTimer?.model.snapshot()
        }
        widgetLiveCoordinator = coordinator
        controller?.content.widgetStrip.liveCoordinator = coordinator

        nowPlayingMenuBar?.onTrackUpdated = { [weak self] track in
            self?.widgetLiveCoordinator?.syncMedia(track: track)
        }
        if let existingTrack = nowPlayingMenuBar?.activeTrack {
            coordinator.syncMedia(track: existingTrack)
        }

        controller?.wireWidgetStripCallbacks()
        controller?.onWidgetAction = { [weak self] outcome in
            self?.handleWidgetActionOutcome(outcome)
        }
        controller?.onWidgetCardEvent = { [weak self] event in
            self?.handleWidgetCardEvent(event)
        }
        controller?.onWidgetVisibilityChanged = { [weak self] visible, snapshot in
            self?.widgetLiveCoordinator?.setActive(visible, snapshot: snapshot)
        }
        syncStudioThemeAndWidgets(from: core)
    }

    func shutdownStudio() {
        widgetLiveCoordinator?.shutdown()
        widgetLiveCoordinator = nil
        nowPlayingMenuBar?.onTrackUpdated = nil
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

    /// Routes the built-in `studio_*` launcher commands (`studio.*`).
    func runStudioCommand(_ name: String) {
        switch name {
        case "studio_themes":
            openSettings(.themeStudio)
        case "studio_widgets":
            openSettings(.widgets)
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

    /// Handles direct native card interactions (media scrubber seek, weather unit toggle & refresh).
    public func handleWidgetCardEvent(_ event: WidgetCardEvent) {
        switch event {
        case .mediaSeek(_, let fraction):
            guard let live = widgetLiveCoordinator?.media, !live.token.isEmpty, live.durationSeconds > 0 else {
                return
            }
            let targetSec = max(0, min(live.durationSeconds, fraction * live.durationSeconds))
            controller?.appObjects.playerActions?.seek(token: live.token, positionSeconds: targetSec) { _ in }
        case .toggleWeatherUnit(let card, let nextUnit):
            guard let core else { return }
            let city = card.payload["city"]?.stringValue ?? ""
            let cmd = StudioJSON.command(
                "widgets_set_config",
                ["id": "weather", "config": ["city": city, "unit": nextUnit]]
            )
            if let raw = try? core.studioCommandJSON(cmd),
                let snap = StudioJSON.decode(WidgetsSnapshotDTO.self, raw)
            {
                controller?.widgetsSnapshot = snap
                controller?.content.widgetStrip.update(snapshot: snap)
            }
        case .refreshWeather(let city):
            widgetLiveCoordinator?.refreshWeather(city: city, force: true)
        case .primary, .inlineAction:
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
            dispatchWidgetFlashCommand(target: outcome.target, arg: outcome.arg)
        case "show_scope":
            if outcome.target == "clipboard" {
                controller?.enter(.clipboard)
            } else if outcome.target.hasPrefix("plugin:") {
                let pluginId = String(outcome.target.dropFirst("plugin:".count))
                if !pluginId.isEmpty {
                    controller?.enter(.plugin(pluginId))
                }
            }
        case "system":
            dispatchWidgetSystemAction(target: outcome.target, arg: outcome.arg)
        case "widget_inline":
            dispatchWidgetInlineAction(target: outcome.target, arg: outcome.arg)
        default:
            break
        }
    }

    private func dispatchWidgetFlashCommand(target: String, arg: String) {
        switch target {
        case "calendar", "new_calendar_event":
            controller?.hide(.action)
            openCalendarWindow()
        case "notes":
            if !arg.isEmpty {
                openFlashNotesWindow(target: arg)
            } else {
                controller?.enter(.flashNotes)
            }
        case "quick_note":
            openFlashNotesWindow(target: "new")
        case "ai_chat":
            openAiChat(chatID: arg.isEmpty ? nil : arg)
        case "new_ai_chat":
            openQuickAi()
        case "system_monitor":
            controller?.enter(.monitor)
        case "battery_health":
            toggleBatteryHealth()
        case "world_clock":
            toggleWorldClock()
        case "widget_config":
            settingsModel?.themeStudio.focusedConfigWidgetId = arg.isEmpty ? nil : arg
            openSettings(.widgets)
        default:
            runFlashCommand(target)
        }
    }

    private func dispatchWidgetSystemAction(target: String, arg: String) {
        let activeToken = widgetLiveCoordinator?.media.token ?? ""
        let token = arg.isEmpty ? activeToken : arg
        if !token.isEmpty, let playerActions = controller?.appObjects.playerActions {
            switch target {
            case "play_pause":
                playerActions.togglePlayback(token: token, keepPanelOpen: true) { [weak self] _ in
                    self?.nowPlayingMenuBar?.refreshFromPlayers()
                }
                return
            case "next_track":
                playerActions.nextTrack(token: token, keepPanelOpen: true) { [weak self] _ in
                    self?.nowPlayingMenuBar?.refreshFromPlayers()
                }
                return
            case "previous_track":
                playerActions.previousTrack(token: token, keepPanelOpen: true) { [weak self] _ in
                    self?.nowPlayingMenuBar?.refreshFromPlayers()
                }
                return
            default:
                break
            }
        }
        executor?.perform(.system(target), row: nil, origin: .panel)
    }

    private func dispatchWidgetInlineAction(target: String, arg: String) {
        switch target {
        case "timer_preset":
            let secs = Int(arg) ?? FloatingTimerMetrics.focus25Seconds
            if let preset = FloatingTimerPreset.allCases.first(where: { $0.seconds == secs }) {
                floatingTimer?.startPreset(preset)
            } else {
                let mins = max(1, secs / Int(FloatingTimerMetrics.secondsPerMinute))
                floatingTimer?.startCountdown(seconds: secs, label: "\(mins)m")
            }
            if let snap = floatingTimer?.model.snapshot() {
                widgetLiveCoordinator?.syncTimer(snapshot: snap)
            }
        case "timer_toggle":
            floatingTimer?.togglePlayPause()
            if let snap = floatingTimer?.model.snapshot() {
                widgetLiveCoordinator?.syncTimer(snapshot: snap)
            }
        case "timer_extend":
            let delta = Int(arg) ?? FloatingTimerMetrics.break5Seconds
            floatingTimer?.extend(seconds: delta)
            if let snap = floatingTimer?.model.snapshot() {
                widgetLiveCoordinator?.syncTimer(snapshot: snap)
            }
        case "timer_reset":
            floatingTimer?.reset()
            if let snap = floatingTimer?.model.snapshot() {
                widgetLiveCoordinator?.syncTimer(snapshot: snap)
            }
        case "toggle_task":
            guard let core, !arg.isEmpty else { return }
            let cmd = StudioJSON.command("widgets_toggle_task", ["task_id": arg])
            if let raw = try? core.studioCommandJSON(cmd),
                let reply = StudioJSON.decode(WidgetToggleTaskReplyDTO.self, raw)
            {
                controller?.widgetsSnapshot = reply.widgets
                controller?.content.widgetStrip.update(snapshot: reply.widgets)
            }
        case "copy_clip":
            guard !arg.isEmpty else { return }
            executor?.perform(.copyClip(arg), row: nil, origin: .panel)
        default:
            break
        }
    }
}
