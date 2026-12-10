import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Enters the Finder Selection scope for `route`, starting an object read when `route` is non-empty.
    public func enterFileSelectionScope(route: String) {
        appObjects.pendingSelectionRoute = route
        enter(.fileSelection)
    }

    /// Enters the Current Tab scope for `route`, starting a browser tab read when `route` is non-empty.
    public func enterFrontTabScope(route: String) {
        appObjects.pendingTabRoute = route
        enter(.frontTab)
    }

    /// Enters the Now Playing scope, reading currently running music players.
    public func enterNowPlayingScope() {
        enter(.nowPlaying)
    }

    /// Connects `content.mediaController` actions to live playback and CoreAudio controls.
    func wireMediaControllerIfNeeded() {
        let mc = content.mediaController
        guard mc.onRefresh == nil else { return }
        mc.onTogglePlayPause = { [weak self] track in
            self?.performMediaTransport(.togglePlayPause, track: track)
        }
        mc.onNextTrack = { [weak self] track in
            self?.performMediaTransport(.next, track: track)
        }
        mc.onPreviousTrack = { [weak self] track in
            self?.performMediaTransport(.previous, track: track)
        }
        mc.onToggleFavorite = { [weak self] track in
            self?.performMediaTransport(.toggleFavorite, track: track)
        }
        mc.onSeek = { [weak self] track, seconds in
            self?.appObjects.playerActions?.seek(token: track.token, positionSeconds: seconds) { [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        }
        mc.onShowInApp = { [weak self] track in
            self?.appObjects.playerActions?.showTrackInApp(token: track.token, trackURL: track.trackURL) {
                [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        }
        mc.onLaunchApp = { [weak self] bundleID in
            if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: bundleID) {
                let config = NSWorkspace.OpenConfiguration()
                config.activates = true
                NSWorkspace.shared.openApplication(at: url, configuration: config)
            }
            self?.hide(.action)
        }
        mc.onRefresh = { [weak self] in
            self?.refreshMediaAudio()
            self?.appObjects.onNowPlayingScope?()
        }
        mc.onVolumeChange = { [weak self] value in
            let vol = AudioVolumeController(output: CoreAudioOutput())
            _ = vol.setAbsoluteVolume(value)
            self?.refreshMediaAudio()
        }
        mc.onToggleMute = { [weak self] in
            let vol = AudioVolumeController(output: CoreAudioOutput())
            _ = vol.toggleMute()
            self?.refreshMediaAudio()
        }
        mc.onSelectOutputDevice = { [weak self] uid, name in
            guard let self else { return }
            let controller = AudioDevices(log: self.log)
            _ = controller.setDefault(direction: "output", uid: uid, name: name)
            self.refreshMediaAudio()
        }
    }

    private enum MediaTransportVerb {
        case togglePlayPause
        case next
        case previous
        case toggleFavorite
    }

    private func performMediaTransport(_ verb: MediaTransportVerb, track: NowPlayingTrackItem) {
        let completion: @MainActor (PlayerActionOutcome) -> Void = { [weak self] outcome in
            guard let self else { return }
            self.handlePlayerActionOutcome(outcome)
            if case .succeeded = outcome {
                self.scheduleMediaReRead()
            }
        }
        switch verb {
        case .togglePlayPause:
            appObjects.playerActions?.togglePlayback(token: track.token, keepPanelOpen: true, done: completion)
        case .next:
            appObjects.playerActions?.nextTrack(token: track.token, keepPanelOpen: true, done: completion)
        case .previous:
            appObjects.playerActions?.previousTrack(token: track.token, keepPanelOpen: true, done: completion)
        case .toggleFavorite:
            appObjects.playerActions?.setFavorite(
                token: track.token, favorited: !track.isFavorited, keepPanelOpen: true, done: completion)
        }
    }

    private func scheduleMediaReRead() {
        scheduler.schedule(after: SurfaceCraftMetrics.mediaRefreshDelay) { [weak self] in
            guard let self, self.session.scope == .nowPlaying, self.isShown else { return }
            self.appObjects.onNowPlayingScope?()
        }
    }

    /// Updates the native Media Controller view with current tracks and status text.
    public func syncMediaController(tracks: [NowPlayingTrackItem], isReading: Bool, statusMessage: String?) {
        wireMediaControllerIfNeeded()
        content.mediaController.configure(tracks: tracks, isReading: isReading, statusMessage: statusMessage)
        refreshMediaAudio()
    }

    /// Reads live CoreAudio output volume, mute state, and available output devices into the Media Controller.
    public func refreshMediaAudio() {
        let volController = AudioVolumeController(output: CoreAudioOutput())
        let volume = volController.currentVolumeScalar()
        let muted = volController.isMuted()
        let devices = AudioDevices(log: log).listDevices()
            .filter { $0.directions.contains(.output) }
            .map {
                MediaControllerSurfaceView.AudioOutputItem(
                    uid: $0.uid, name: $0.name, isDefault: $0.flags.contains(.defaultOutput))
            }
        content.mediaController.configureAudio(volume: volume, isMuted: muted, devices: devices)
    }

    /// Handles arrow, Enter, and Tab keys when the native Media Controller is visible and the field is empty.
    func handleMediaControllerCommand(_ commandSelector: Selector) -> Bool {
        guard session.scope == .nowPlaying, content.showsMediaController, !actionsAreOpen,
            content.field.stringValue.isEmpty
        else { return false }
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            guard let track = content.mediaController.selectedTrack else { return false }
            performMediaTransport(.togglePlayPause, track: track)
            return true
        case #selector(NSResponder.moveLeft(_:)):
            guard let track = content.mediaController.selectedTrack else { return true }
            performMediaTransport(.previous, track: track)
            return true
        case #selector(NSResponder.moveRight(_:)):
            guard let track = content.mediaController.selectedTrack else { return true }
            performMediaTransport(.next, track: track)
            return true
        case #selector(NSResponder.moveUp(_:)):
            let vol = AudioVolumeController(output: CoreAudioOutput())
            _ = vol.volumeUp()
            refreshMediaAudio()
            return true
        case #selector(NSResponder.moveDown(_:)):
            let vol = AudioVolumeController(output: CoreAudioOutput())
            _ = vol.volumeDown()
            refreshMediaAudio()
            return true
        case #selector(NSResponder.insertTab(_:)):
            return content.mediaController.selectNextPlayer()
        default:
            return false
        }
    }

    /// Actions exposed in Flash's native `⌘K` menu while Media Controller (`mc`) is active.
    func mediaControllerActionSpecs() -> [PdfStudioSurfaceView.StudioActionSpec] {
        let track = content.mediaController.selectedTrack
        let playTitle = track?.isPlaying == true ? "Pause" : "Play"
        let lyricsTitle = NowPlayingPreferences.showLyrics ? "Hide Synced Lyrics" : "Show Synced Lyrics"
        let barTitle = NowPlayingPreferences.isMenuBarEnabled ? "Hide Menu Bar Widget" : "Show Menu Bar Widget"
        return [
            PdfStudioSurfaceView.StudioActionSpec(
                id: "play-pause", title: playTitle, shortcut: Shortcut(.enter), destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "next", title: "Next Track", shortcut: Shortcut(.arrowRight), destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "prev", title: "Previous Track", shortcut: Shortcut(.arrowLeft), destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "toggle-lyrics", title: lyricsTitle, shortcut: Shortcut(.letter("L"), hasPrimary: true),
                destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "toggle-mute", title: "Toggle Mute", shortcut: Shortcut(.letter("M"), hasPrimary: true),
                destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "open-player", title: "Open Player App", shortcut: Shortcut(.letter("O"), hasPrimary: true),
                destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "toggle-menubar", title: barTitle, shortcut: Shortcut(.letter("B"), hasPrimary: true),
                destructive: false),
            PdfStudioSurfaceView.StudioActionSpec(
                id: "refresh", title: "Refresh Now Playing", shortcut: Shortcut(.letter("R"), hasPrimary: true),
                destructive: false),
        ]
    }

    @discardableResult
    func performMediaControllerAction(id: String) -> Bool {
        switch id {
        case "play-pause":
            guard let track = content.mediaController.selectedTrack else { return false }
            performMediaTransport(.togglePlayPause, track: track)
            return true
        case "next":
            guard let track = content.mediaController.selectedTrack else { return false }
            performMediaTransport(.next, track: track)
            return true
        case "prev":
            guard let track = content.mediaController.selectedTrack else { return false }
            performMediaTransport(.previous, track: track)
            return true
        case "toggle-lyrics":
            NowPlayingPreferences.showLyrics.toggle()
            handlePluginToast(
                PluginToastEvent(
                    plugin: "media",
                    style: .success,
                    isHud: false,
                    title: NowPlayingPreferences.showLyrics ? "Lyrics shown" : "Lyrics hidden",
                    icon: "check"
                ))
            return true
        case "toggle-mute":
            let vol = AudioVolumeController(output: CoreAudioOutput())
            _ = vol.toggleMute()
            refreshMediaAudio()
            return true
        case "open-player":
            if let track = content.mediaController.selectedTrack {
                appObjects.playerActions?.showTrackInApp(token: track.token, trackURL: track.trackURL) {
                    [weak self] outcome in
                    self?.handlePlayerActionOutcome(outcome)
                }
                return true
            }
            return false
        case "toggle-menubar":
            NowPlayingPreferences.isMenuBarEnabled.toggle()
            handlePluginToast(
                PluginToastEvent(
                    plugin: "media",
                    style: .success,
                    isHud: false,
                    title: NowPlayingPreferences.isMenuBarEnabled
                        ? "Menu Bar widget enabled" : "Menu Bar widget hidden",
                    icon: "check"
                ))
            return true
        case "refresh":
            refreshMediaAudio()
            appObjects.onNowPlayingScope?()
            return true
        default:
            return false
        }
    }

    @discardableResult
    func handleMediaControllerShortcut(_ shortcut: Shortcut) -> Bool {
        guard session.scope == .nowPlaying, content.showsMediaController, !actionsAreOpen else { return false }
        guard let spec = mediaControllerActionSpecs().first(where: { $0.shortcut == shortcut }) else { return false }
        return performMediaControllerAction(id: spec.id)
    }

    /// The player token inside a Now Playing row's item key (`now_playing:<token>`); nil for any other key.
    public static func playerToken(fromItemKey key: String) -> String? {
        let prefix = "now_playing:"
        guard key.hasPrefix(prefix) else { return nil }
        let token = String(key.dropFirst(prefix.count))
        return token.isEmpty ? nil : token
    }

    func performNowPlayingEntry(_ kind: RowActionKind, entryTitle: String) {
        guard let key = session.selectedItemKey(), let token = Self.playerToken(fromItemKey: key) else {
            closeActions()
            return
        }
        // Read kept track metadata before closeActions/playerActions: playerActions hides the panel
        // first, which triggers onLeaveNowPlayingScope and clears keptTracks.
        let kept = appObjects.keptTracks?().first { $0.token == token }
        closeActions()
        switch kind {
        case .nextTrack:
            appObjects.playerActions?.nextTrack(token: token) { [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        case .previousTrack:
            appObjects.playerActions?.previousTrack(token: token) { [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        case .favoriteTrack:
            // Set the exact value the entry title promised rather than a blind toggle.
            let shouldFavorite = entryTitle == "Favorite"
            appObjects.playerActions?.setFavorite(token: token, favorited: shouldFavorite) { [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        case .showTrackInApp:
            appObjects.playerActions?.showTrackInApp(token: token, trackURL: kept?.trackURL) { [weak self] outcome in
                self?.handlePlayerActionOutcome(outcome)
            }
        default:
            break
        }
    }

    func handlePlayerActionOutcome(_ outcome: PlayerActionOutcome) {
        switch outcome {
        case .succeeded:
            onRowActionStatus?(nil, .appObject)
        case .denied(let message, let target, let title):
            onRowActionStatus?(message, .appObject)
            appObjects.onAutomationDenied?(message, target, title)
        case .failed(let message):
            onRowActionStatus?(message, .appObject)
        }
    }

    func performAddToReadingListEntry(row: ResultRow) {
        closeActions()
        let kept = appObjects.keptFrontTab?()
        let url = kept?.url ?? row.subtitle
        let title = kept?.title ?? (row.title == url ? "" : row.title)
        let bundleID = kept?.bundleID ?? row.iconKey
        appObjects.readingListPerformer?.add(url: url, title: title, bundleID: bundleID) { [weak self] outcome in
            switch outcome {
            case .succeeded:
                self?.onRowActionStatus?("Added to Reading List", .appObject)
            case .denied(let message, let target):
                self?.onRowActionStatus?(message, .appObject)
                self?.appObjects.onAutomationDenied?(message, target, "Add to Reading List")
            case .failed(let message):
                self?.onRowActionStatus?(message, .appObject)
            }
        }
    }

    /// Builds the pre-filled quicklink `(name, link)` pair for a browser tab row.
    public func quicklinkDraftForTab(row: ResultRow) -> (name: String, link: String) {
        if session.scope == .browserTabs, let key = session.selectedItemKey() {
            let prefix = "browsertabs:"
            let stable = key.hasPrefix(prefix) ? String(key.dropFirst(prefix.count)) : key
            if let kept = appObjects.keptBrowserTabs?().first(where: { $0.stableID == stable }) {
                let rawTitle = kept.title
                if !rawTitle.isEmpty {
                    return (rawTitle, kept.url)
                }
                let host = URL(string: kept.url)?.host() ?? ""
                return (host, kept.url)
            }
        }
        let kept = appObjects.keptFrontTab?()
        let url = kept?.url ?? row.subtitle
        let rawTitle = kept?.title ?? (row.title == url ? "" : row.title)
        if !rawTitle.isEmpty {
            return (rawTitle, url)
        }
        let host = URL(string: url)?.host() ?? ""
        return (host, url)
    }

    func emptyMessageForListScope(_ scope: SessionScope) -> String {
        switch scope {
        case .projects: return "No recent projects"
        case .obsidian: return "No notes"
        case .browserHistory: return "No browser history"
        case .bookmarks: return "No bookmarks"
        case .browserTabs: return appObjects.browserTabsEmptyText
        case .webHistory: return "No web history"
        case .contacts: return personal.emptyMessage ?? PersonalAccessText.noContactsFound
        case .reminders: return personal.emptyMessage ?? PersonalAccessText.noRemindersFound
        case .reminderAdd: return personal.emptyMessage ?? PersonalAccessText.typeAReminder
        case .appNotes: return personal.emptyMessage ?? PersonalAccessText.noNotesFound
        case .appNoteCreate: return personal.emptyMessage ?? PersonalAccessText.typeANote
        default: return StatusText.noResults
        }
    }

    func performShowInfoEntry(row: ResultRow) {
        closeActions()
        if row.kind == ResultRow.fileSelectionKind {
            let paths = appObjects.keptSelectionPaths?() ?? []
            appObjects.selectionActions?.showInfoForSelection(paths: paths) { [weak self] outcome in
                self?.handleShowInfoOutcome(outcome)
            }
            return
        }
        let path: String?
        if row.kind == ResultRow.appKind {
            if let key = session.selectedItemKey(), let bundleID = Self.bundleID(fromItemKey: key) {
                path = appRevealPath?(bundleID)
            } else {
                path = nil
            }
        } else {
            path = row.iconKey
        }
        guard let targetPath = path, !targetPath.isEmpty else { return }
        appObjects.showInfoPerformer?.showInfo(paths: [targetPath], capForSummary: false) { [weak self] outcome in
            self?.handleShowInfoOutcome(outcome)
        }
    }

    func performFileSelectionSummaryEntry(_ kind: RowActionKind) {
        closeActions()
        let paths = appObjects.keptSelectionPaths?() ?? []
        switch kind {
        case .moveToTrash:
            appObjects.selectionActions?.moveToTrash(paths: paths) { [weak self] status, shouldReRead in
                if let status {
                    self?.onRowActionStatus?(status, .appObject)
                }
                if shouldReRead {
                    self?.appObjects.onFileSelectionReRead?()
                }
            }
        case .openInTerminal:
            hide(.action)
            appObjects.selectionActions?.openTerminalForSelection(paths: paths) { [weak self] status in
                if let status {
                    self?.onRowActionStatus?(status, .appObject)
                }
            }
        default:
            break
        }
    }

    private func handleShowInfoOutcome(_ outcome: ShowInfoOutcome) {
        switch outcome {
        case .succeeded(_, let capped):
            if capped {
                onRowActionStatus?(
                    "Showed info for the first \(ShowInfoPerformer.summaryItemCap) items", .appObject)
            } else {
                onRowActionStatus?(nil, .appObject)
            }
        case .denied(let message, let target):
            onRowActionStatus?(message, .appObject)
            appObjects.onAutomationDenied?(message, target, "Show Info")
        case .failed(let message):
            onRowActionStatus?(message, .appObject)
        }
    }
}
