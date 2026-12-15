import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    func wireAppObjects(
        coreClient: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        paths: DataPaths
    ) {
        let timing: (@Sendable (String) -> Void) = { [weak probe] line in
            Task { @MainActor in probe?.write(line) }
        }
        let channel =
            appleEventChannel
            ?? AppleEventChannel(platform: services.appleEventPlatform, scheduler: services.scheduler)
        let consent =
            consentReader
            ?? ConsentReader(
                platform: services.appleEventPlatform,
                scheduler: services.scheduler,
                log: services.log,
                override: paths.switches.automationOverride)

        let reader: AppObjectReading
        if let fixtureURL = paths.switches.appObjectsFixture {
            reader = FixtureAppObjectReader(fixtureURL: fixtureURL)
        } else if paths.timingFile != nil {
            reader = SkippedAppObjectReader(timingLine: timing)
        } else {
            reader = LiveAppObjectReader(
                channel: channel, consentReader: consent, scheduler: services.scheduler, log: services.log)
        }

        self.appObjectReader = reader
        let showInfo = ShowInfoPerformer(
            channel: channel,
            recordMode: paths.switches.recordsSystemCommands,
            hidePanel: { [weak controller] in controller?.hide(.action) },
            timingLine: timing
        )
        let selectionActions = SelectionActions(
            showInfo: showInfo,
            recordMode: paths.switches.recordsSystemCommands,
            openInTerminal: Self.makeTerminalOpener(coreClient: coreClient, controller: controller),
            timingLine: timing
        )
        let readingList = ReadingListPerformer(
            channel: channel,
            recordMode: paths.switches.recordsSystemCommands,
            timingLine: timing
        )
        let playerActions = PlayerActionPerformer(
            channel: channel,
            recordMode: paths.switches.recordsSystemCommands,
            hidePanel: { [weak controller] in controller?.hide(.action) },
            timingLine: timing
        )
        let tabCommands = TabCommands(
            channel: channel,
            consentReader: consent,
            recordMode: paths.switches.recordsSystemCommands,
            hidePanel: { [weak controller] in controller?.hide(.action) },
            hideHandingOver: { [weak controller] pid in controller?.hideHandingOver(pid: pid) },
            onRefreshTabs: { [weak controller] in controller?.appObjects.onBrowserTabsReRead?() },
            onStatus: { [weak executor] text, kind, origin in executor?.onStatus?(text, kind, origin) },
            onAutomationDenied: { [weak self] targetID, title in
                self?.openAutomationDeniedSheet(
                    targetID: targetID, commandName: "browsers.tabs", commandTitle: title)
            },
            timingLine: timing,
            log: services.log
        )

        controller.appObjects.frontAppOverride = paths.switches.frontAppOverride
        controller.appObjects.showInfoPerformer = showInfo
        controller.appObjects.selectionActions = selectionActions
        controller.appObjects.readingListPerformer = readingList
        controller.appObjects.playerActions = playerActions
        controller.appObjects.tabCommands = tabCommands
        controller.appObjects.onAutomationDenied = { [weak self] _, target, title in
            let commandName: String
            switch target {
            case AutomationTarget.musicID, AutomationTarget.spotifyID:
                commandName = "now_playing"
            default:
                commandName = title == "Add to Reading List" ? "add_to_reading_list" : "show_info"
            }
            self?.openAutomationDeniedSheet(
                targetID: target, commandName: commandName, commandTitle: title)
        }

        wireFileSelectionScope(
            coreClient: coreClient, controller: controller, reader: reader, paths: paths, timing: timing)
        wireFrontTabScope(
            coreClient: coreClient, controller: controller, reader: reader, paths: paths, timing: timing)
        wireNowPlayingScope(
            coreClient: coreClient, controller: controller, reader: reader, channel: channel, paths: paths,
            timing: timing)
        if paths.timingFile == nil, let statusHost = statusItemHost {
            let npMenuBar = NowPlayingMenuBarController(
                host: statusHost,
                reader: reader,
                channel: channel,
                playerActions: playerActions,
                openMediaController: { [weak controller] in
                    guard let controller else { return }
                    controller.show()
                    controller.enterNowPlayingScope()
                }
            )
            npMenuBar.onPlaybackChanged = { [weak controller] in
                guard let controller, controller.isShown, controller.session.scope == .nowPlaying else { return }
                controller.appObjects.onNowPlayingScope?()
            }
            self.nowPlayingMenuBar = npMenuBar
            npMenuBar.start()
        }
        if paths.timingFile == nil, Bundle.main.bundleURL.pathExtension == "app" {
            let service = UpdateService(store: store, timers: timers)
            self.model.selectedUpdateTrack = service.selectedTrack
            service.onStateChange = { [weak self, weak controller] newState in
                self?.model.updateState = newState
                self?.settingsModel?.updateState = newState
                controller?.setUpdateReady(newState.readyUpdate)
            }
            service.onTrackChange = { [weak self] newTrack in
                self?.model.selectedUpdateTrack = newTrack
                self?.settingsModel?.updateTrack = newTrack
            }
            service.onManualCheckFinished = { [weak self] finalState in
                self?.presentManualUpdateResult(finalState)
            }
            service.onRelaunch = { [weak self] url in
                self?.relaunchApp(at: url)
            }
            controller.onInstallUpdate = { [weak service] in
                service?.installReadyUpdate()
            }
            self.updater = service
            service.start()
        }
        wireBrowserTabsScope(
            coreClient: coreClient, controller: controller, reader: reader, paths: paths, timing: timing)

        executor.onTogglePlayback = { [weak controller] token in
            controller?.appObjects.playerActions?.togglePlayback(token: token) { [weak controller] outcome in
                controller?.handlePlayerActionOutcome(outcome)
            }
        }
        executor.onBrowserTab = { [weak controller] arg, origin in
            controller?.appObjects.tabCommands?.perform(arg: arg, origin: origin)
        }

        executor.onOpenAppObjects = { [weak controller] list, route, origin in
            guard let controller else { return }
            if list == "selection" {
                if origin == .hotkey && !controller.isShown {
                    controller.show()
                }
                controller.enterFileSelectionScope(route: route)
            } else if list == "tab" {
                if origin == .hotkey && !controller.isShown {
                    controller.show()
                }
                controller.enterFrontTabScope(route: route)
            }
        }
    }

    private static func makeTerminalOpener(
        coreClient: CoreClient,
        controller: LauncherController
    ) -> @MainActor (String) -> String? {
        { [weak coreClient, weak controller] folder in
            if let coreClient, let terminalOpener = controller?.terminalOpener,
                case .openTerminal(let id, let kind, let resolved, let profile, let cmd) =
                    (try? coreClient.terminalOpenAction(folder: folder))
            {
                terminalOpener.open(
                    terminalID: id, kind: kind, folder: resolved, profile: profile, command: cmd
                ) { _ in }
                return nil
            }
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.apple.Terminal") {
                let config = NSWorkspace.OpenConfiguration()
                config.activates = true
                NSWorkspace.shared.open(
                    [URL(fileURLWithPath: folder)], withApplicationAt: url, configuration: config)
                return nil
            }
            return "Could not open Terminal"
        }
    }

    private func wireFileSelectionScope(
        coreClient: CoreClient,
        controller: LauncherController,
        reader: AppObjectReading,
        paths: DataPaths,
        timing: @escaping @Sendable (String) -> Void
    ) {
        let log = services.log
        let session = NavigationSession<[String]>(makeEmpty: { [] })
        controller.appObjects.keptSelectionPaths = { session.readTable { $0 } }

        let startRead: @MainActor (String, FrontApp?) -> Void = {
            [weak coreClient, weak controller] route, front in
            guard let controller else { return }
            let generation = session.open()
            if route.isEmpty {
                controller.appObjects.fileSelectionEmptyText = "Finder is not in front"
                controller.refreshContent()
                return
            }
            controller.appObjects.fileSelectionEmptyText = "Reading the Finder selection\u{2026}"
            controller.refreshContent()
            reader.readSelection(route: route, front: front) { result in
                guard !session.shouldStop(generation: generation) else { return }
                Self.handleSelectionResult(
                    result, route: route, generation: generation, session: session,
                    coreClient: coreClient, controller: controller, log: log,
                    hasTimingFile: paths.timingFile != nil, timing: timing)
            }
        }

        controller.appObjects.onFileSelectionScope = { route, front in startRead(route, front) }
        controller.appObjects.onFileSelectionReRead = { [weak controller] in
            guard let controller else { return }
            startRead(controller.appObjects.pendingSelectionRoute, nil)
        }
        controller.appObjects.onLeaveFileSelectionScope = { [weak coreClient] in
            session.close { try? coreClient?.setFileSelection([]) }
        }
    }

    private static func handleSelectionResult(
        _ result: SelectionReadResult,
        route: String,
        generation: UInt64,
        session: NavigationSession<[String]>,
        coreClient: CoreClient?,
        controller: LauncherController,
        log: LogSink,
        hasTimingFile: Bool,
        timing: @escaping @Sendable (String) -> Void
    ) {
        switch result {
        case .items(let items, let skipped, let durationMs):
            log.write(
                .info,
                "app_objects read list=selection items=\(items.count) skipped=\(skipped) ms=\(durationMs) status=0"
            )
            if hasTimingFile {
                timing(
                    "app_objects read list=selection route=\(route) items=\(items.count) skipped=\(skipped) ms=\(durationMs) status=0"
                )
            }
            let coreRecords = items.map { $0.toCoreRecord() }
            let pathsList = items.map(\.path)
            session.commitFeed(
                generation: generation,
                update: { $0 = pathsList },
                feed: { _ in try? coreClient?.setFileSelection(coreRecords) }
            )
            if items.isEmpty {
                controller.appObjects.fileSelectionEmptyText = "Finder gave no files for this selection"
                controller.refreshContent()
            }
        case .emptyRoute:
            controller.appObjects.fileSelectionEmptyText = "Finder is not in front"
            controller.refreshContent()
        case .tooMany:
            controller.appObjects.fileSelectionEmptyText =
                "More than 1,000 items are selected. Select fewer to use them here."
            controller.refreshContent()
        case .noFiles:
            controller.appObjects.fileSelectionEmptyText = "Finder gave no files for this selection"
            controller.refreshContent()
        case .denied:
            if let target = AutomationTarget.byID(AutomationTarget.finderID) {
                controller.appObjects.fileSelectionEmptyText = AutomationText.deniedStatus(
                    target: target, panes: .current)
            } else {
                controller.appObjects.fileSelectionEmptyText = "Flash needs permission to control Finder."
            }
            controller.refreshContent()
        case .notRunning:
            controller.appObjects.fileSelectionEmptyText = "Finder is not running"
            controller.refreshContent()
        case .timedOut:
            controller.appObjects.fileSelectionEmptyText = "Finder did not answer"
            controller.refreshContent()
        case .failed(let code):
            log.write(.info, "app_objects read list=selection items=0 skipped=0 ms=0 status=\(code)")
            controller.appObjects.fileSelectionEmptyText = "Could not read the Finder selection (error \(code))"
            controller.refreshContent()
        }
    }

    private func wireFrontTabScope(
        coreClient: CoreClient,
        controller: LauncherController,
        reader: AppObjectReading,
        paths: DataPaths,
        timing: @escaping @Sendable (String) -> Void
    ) {
        let log = services.log
        let tabSession = NavigationSession<FrontTabReadItem?>(makeEmpty: { nil })
        controller.appObjects.keptFrontTab = { tabSession.readTable { $0 } }

        controller.appObjects.onFrontTabScope = { [weak coreClient, weak controller] route, front in
            guard let controller else { return }
            let generation = tabSession.open()
            if route.isEmpty {
                controller.appObjects.frontTabEmptyText = "No browser is in front"
                controller.refreshContent()
                return
            }
            controller.appObjects.frontTabEmptyText = "Reading the current tab\u{2026}"
            controller.refreshContent()
            reader.readFrontTab(route: route, front: front) { result in
                guard !tabSession.shouldStop(generation: generation) else { return }
                Self.handleFrontTabResult(
                    result, route: route, generation: generation, session: tabSession,
                    coreClient: coreClient, controller: controller, log: log,
                    hasTimingFile: paths.timingFile != nil, timing: timing)
            }
        }

        controller.appObjects.onLeaveFrontTabScope = { [weak coreClient] in
            tabSession.close { try? coreClient?.setFrontTab(nil) }
        }
    }

    private static func handleFrontTabResult(
        _ result: FrontTabReadResult,
        route: String,
        generation: UInt64,
        session: NavigationSession<FrontTabReadItem?>,
        coreClient: CoreClient?,
        controller: LauncherController,
        log: LogSink,
        hasTimingFile: Bool,
        timing: @escaping @Sendable (String) -> Void
    ) {
        switch result {
        case .tab(let item, let durationMs):
            log.write(.info, "app_objects read list=tab items=1 ms=\(durationMs) status=0")
            if hasTimingFile {
                timing("app_objects read list=tab route=\(route) items=1 ms=\(durationMs) status=0")
            }
            let record = item.toCoreRecord()
            session.commitFeed(
                generation: generation,
                update: { $0 = item },
                feed: { _ in try? coreClient?.setFrontTab(record) }
            )
        case .emptyRoute:
            controller.appObjects.frontTabEmptyText = "No browser is in front"
            controller.refreshContent()
        case .noWindow(let browserName):
            controller.appObjects.frontTabEmptyText = "\(browserName) has no window open"
            controller.refreshContent()
        case .denied(let browserName):
            controller.appObjects.frontTabEmptyText = AutomationText.deniedStatus(
                appName: browserName, panes: .current)
            controller.refreshContent()
        case .notRunning(let browserName):
            controller.appObjects.frontTabEmptyText = "\(browserName) is not running"
            controller.refreshContent()
        case .timedOut(let browserName):
            controller.appObjects.frontTabEmptyText = "\(browserName) did not answer"
            controller.refreshContent()
        case .urlTooLong:
            controller.appObjects.frontTabEmptyText = "This tab's address is too long to copy"
            controller.refreshContent()
        case .failed(let code):
            log.write(.info, "app_objects read list=tab items=0 ms=0 status=\(code)")
            controller.appObjects.frontTabEmptyText = "Could not read the current tab (error \(code))"
            controller.refreshContent()
        }
    }

    private func wireNowPlayingScope(
        coreClient: CoreClient,
        controller: LauncherController,
        reader: AppObjectReading,
        channel: AppleEventChannel,
        paths: DataPaths,
        timing: @escaping @Sendable (String) -> Void
    ) {
        let log = services.log
        let tracksSession = NavigationSession<[NowPlayingTrackItem]>(makeEmpty: { [] })
        controller.appObjects.keptTracks = { tracksSession.readTable { $0 } }

        controller.appObjects.onNowPlayingScope = { [weak self, weak coreClient, weak controller] in
            guard let controller else { return }
            let generation = tracksSession.open()
            controller.appObjects.nowPlayingEmptyText = "Reading players\u{2026}"
            controller.refreshContent()
            reader.readPlayers { [weak self] result in
                guard !tracksSession.shouldStop(generation: generation) else { return }
                if case .tracks(let items, _) = result {
                    self?.nowPlayingMenuBar?.update(with: items.first)
                }
                Self.handleNowPlayingResult(
                    result, generation: generation, session: tracksSession,
                    coreClient: coreClient, controller: controller, log: log,
                    hasTimingFile: paths.timingFile != nil, timing: timing)
                if paths.timingFile == nil, paths.switches.appObjectsFixture == nil,
                    case .tracks(let items, _) = result, let primary = items.first
                {
                    NowPlayingReader.readTrackExtras(for: primary, channel: channel) { enriched in
                        guard !tracksSession.shouldStop(generation: generation) else { return }
                        var updated = items
                        updated[0] = enriched
                        controller.syncMediaController(tracks: updated, isReading: false, statusMessage: nil)
                    }
                }
            }
        }

        controller.appObjects.onLeaveNowPlayingScope = { [weak coreClient] in
            tracksSession.close { try? coreClient?.setNowPlaying([]) }
        }
    }

    private static func handleNowPlayingResult(
        _ result: NowPlayingReadResult,
        generation: UInt64,
        session: NavigationSession<[NowPlayingTrackItem]>,
        coreClient: CoreClient?,
        controller: LauncherController,
        log: LogSink,
        hasTimingFile: Bool,
        timing: @escaping @Sendable (String) -> Void
    ) {
        switch result {
        case .tracks(let items, let durationMs):
            log.write(.info, "app_objects read list=now_playing items=\(items.count) ms=\(durationMs) status=0")
            if hasTimingFile {
                timing("app_objects read list=now_playing items=\(items.count) ms=\(durationMs) status=0")
            }
            let records = items.map { $0.toCoreRecord() }
            session.commitFeed(
                generation: generation,
                update: { $0 = items },
                feed: { _ in try? coreClient?.setNowPlaying(records) }
            )
            if items.isEmpty {
                controller.appObjects.nowPlayingEmptyText = "Nothing is playing"
            }
            controller.syncMediaController(tracks: items, isReading: false, statusMessage: nil)
            controller.refreshContent()
        case .denied(let appName):
            let status = AutomationText.deniedStatus(appName: appName, panes: .current)
            controller.appObjects.nowPlayingEmptyText = status
            controller.syncMediaController(tracks: [], isReading: false, statusMessage: status)
            controller.refreshContent()
        case .timedOut(let appName):
            let status = "\(appName) did not answer"
            controller.appObjects.nowPlayingEmptyText = status
            controller.syncMediaController(tracks: [], isReading: false, statusMessage: status)
            controller.refreshContent()
        case .failed(let code):
            log.write(.info, "app_objects read list=now_playing items=0 ms=0 status=\(code)")
            let status = "Could not read players (error \(code))"
            controller.appObjects.nowPlayingEmptyText = status
            controller.syncMediaController(tracks: [], isReading: false, statusMessage: status)
            controller.refreshContent()
        }
    }

    private func wireBrowserTabsScope(
        coreClient: CoreClient,
        controller: LauncherController,
        reader: AppObjectReading,
        paths: DataPaths,
        timing: @escaping @Sendable (String) -> Void
    ) {
        let log = services.log
        let tabsSession = NavigationSession<[KeptBrowserTab]>(makeEmpty: { [] })
        var activeCancel: (@MainActor () -> Void)?
        controller.appObjects.keptBrowserTabs = { tabsSession.readTable { $0 } }

        let startRead: @MainActor () -> Void = { [weak coreClient, weak controller] in
            guard let controller else { return }
            activeCancel?()
            activeCancel = nil
            let generation = tabsSession.open()
            controller.appObjects.browserTabsEmptyText = "Reading tabs\u{2026}"
            controller.refreshContent()
            activeCancel = reader.readTabs { [weak coreClient, weak controller] update in
                guard !tabsSession.shouldStop(generation: generation) else { return }
                if update.isFinal {
                    activeCancel = nil
                    log.write(
                        .info,
                        "app_objects read list=browser_tabs items=\(update.tabs.count) states=\(update.states.count) ms=\(update.durationMs) status=0"
                    )
                    if paths.timingFile != nil {
                        timing(
                            "scope_entry browser_tabs first_feed_ms=\(update.firstFeedMs) read_ms=\(update.durationMs) tabs=\(update.tabs.count) browsers=\(update.states.count) listed=\(update.listedCount)"
                        )
                    }
                }
                tabsSession.commitFeed(
                    generation: generation,
                    update: { $0 = update.keptTabs },
                    feed: { _ in
                        try? coreClient?.setBrowserTabs(tabs: update.tabs, states: update.states)
                    }
                )
                if update.isFinal, update.tabs.isEmpty, update.states.allSatisfy({ $0.state == .listed }) {
                    controller?.appObjects.browserTabsEmptyText = "No open tabs"
                    controller?.refreshContent()
                }
            }
        }

        controller.appObjects.onBrowserTabsScope = startRead
        controller.appObjects.onBrowserTabsReRead = startRead
        controller.appObjects.onLeaveBrowserTabsScope = { [weak coreClient] in
            activeCancel?()
            activeCancel = nil
            tabsSession.close { try? coreClient?.setBrowserTabs(tabs: [], states: []) }
        }
    }
}
