import AppKit
import FlashCore
import Foundation

/// Owns app discovery (catalog, Spotlight pass, FSEvents app-folder watcher, wake rescan),
/// start-up settlement and the known-hotkey-holder note.
@MainActor
public final class AppDiscovery {
    /// Delay before the timing-mode rescan runs after start-up icons finish.
    private static let timingRescanDelay: Duration = .seconds(2)

    public private(set) var catalog: AppCatalog?
    public private(set) var spotlight: SpotlightApps?
    public private(set) var watcher: FolderWatcher?
    public private(set) var wake: WakeRescan?
    /// Invoked beside app rescan after wake or session activation.
    public var onWake: (@MainActor () -> Void)?
    /// Invoked whenever the catalog finishes a scan or delta so callers can refresh hotkey notes
    /// and integration presence.
    private var onAppsUpdated: (@MainActor () -> Void)?
    public private(set) var areAppFolderWatchersOn = false
    private var tasks: [Task<Void, Never>] = []
    private var unmountObserver: NSObjectProtocol?
    private var settleState = (spotlight: false, icons: false, rescan: false, written: false)
    /// The installed apps (stable id, name), as the catalog last saw them, for the known-apps note.
    private(set) var installedApps: [(id: String, name: String)] = []
    /// The note waiting for the next show, with the key that records it as shown.
    private(set) var pendingNoteKey: String?

    public init() {}

    func start(
        core: CoreClient, icons: IconCache, services: AppServices, probe: TimingProbe,
        extraAppRoot: URL? = nil,
        onReady: @escaping @MainActor () -> Void,
        onSettled: @escaping @MainActor () -> Void,
        onKnownHoldersUpdated: @escaping @MainActor () -> Void
    ) {
        var roots = services.roots
        if let extraAppRoot {
            roots.paths.append(normalizedPath(extraAppRoot.path(percentEncoded: false)))
        }
        let catalog = AppCatalog(
            roots: roots, fileSystem: services.fileSystem, core: core, log: services.log,
            onChosen: { [weak icons] all, changed in
                Task { @MainActor in await icons?.update(all: all, changed: changed) }
            })
        self.catalog = catalog
        self.onAppsUpdated = onKnownHoldersUpdated
        // Start-up discovery is utility work; the actor runs it at the priority of its caller.
        tasks.append(
            Task(priority: .utility) { @MainActor [weak self] in
                await catalog.fullScan()
                guard let self, !Task.isCancelled else { return }
                await self.refreshKnownHolders(catalog, onUpdated: onKnownHoldersUpdated)
                onReady()
                self.startSpotlight(
                    catalog, services: services, probe: probe, onSettled: onSettled,
                    onKnownHoldersUpdated: onKnownHoldersUpdated)
                self.startAppFolderWatch(catalog, services: services)
                await icons.update(all: await catalog.iconEntries, changed: await catalog.iconEntries)
                self.settle(\.icons, probe: probe, onSettled: onSettled)
                if probe.isEnabled {
                    // The timing-mode rescan the real-app tests gate.
                    services.scheduler.schedule(after: Self.timingRescanDelay) { [weak self] in
                        self?.timingRescan(catalog, probe: probe, onSettled: onSettled)
                    }
                } else {
                    self.settle(\.rescan, probe: probe, onSettled: onSettled)
                }
            })
    }

    private func startSpotlight(
        _ catalog: AppCatalog, services: AppServices, probe: TimingProbe,
        onSettled: @escaping @MainActor () -> Void,
        onKnownHoldersUpdated: @escaping @MainActor () -> Void
    ) {
        let spotlight = SpotlightApps(
            query: services.applicationQuery(), scheduler: services.scheduler, log: services.log)
        self.spotlight = spotlight
        spotlight.run { [weak self] paths in
            guard let self else { return }
            guard let paths else {
                self.settle(\.spotlight, probe: probe, onSettled: onSettled)
                return
            }
            self.tasks.append(
                Task { @MainActor [weak self] in
                    await catalog.applySpotlight(paths)
                    await self?.refreshKnownHolders(catalog, onUpdated: onKnownHoldersUpdated)
                    self?.settle(\.spotlight, probe: probe, onSettled: onSettled)
                })
        }
    }

    private func startAppFolderWatch(_ catalog: AppCatalog, services: AppServices) {
        let existing = services.roots.paths.filter { services.fileSystem.isDirectory($0) }
        let watcher = services.makeWatcher(existing) { [weak self] events in
            Task(priority: .utility) { @MainActor [weak self] in
                await catalog.apply(events)
                await self?.refreshInstalledApps(catalog)
            }
        }
        self.watcher = watcher
        areAppFolderWatchersOn = watcher.start()
        if !areAppFolderWatchersOn {
            services.log.write(.error, "apps: FSEvents did not start; the wake rescan covers app changes")
        }
        wake = WakeRescan(scheduler: services.scheduler, notificationCenter: services.workspaceCenter) {
            [weak self] in
            // Background QoS is for "indexing, synchronizing" (Energy Efficiency Guide), as this rescan is.
            Task(priority: .background) { @MainActor [weak self] in
                _ = await catalog.rescan()
                await self?.refreshInstalledApps(catalog)
            }
            self?.onWake?()
        }
        unmountObserver = services.workspaceCenter.addObserver(
            forName: NSWorkspace.didUnmountNotification, object: nil, queue: .main
        ) { [weak self] _ in
            Task(priority: .utility) { @MainActor [weak self] in
                await catalog.volumeUnmounted()
                await self?.refreshInstalledApps(catalog)
            }
        }
    }

    private func timingRescan(
        _ catalog: AppCatalog, probe: TimingProbe, onSettled: @escaping @MainActor () -> Void
    ) {
        tasks.append(
            Task(priority: .background) { @MainActor [weak self] in
                let stats = await catalog.rescan()
                guard let self else { return }
                await self.refreshInstalledApps(catalog)
                probe.write(
                    "rescan cpu_ns=\(stats.cpuNanoseconds) wall_ns=\(stats.wallNanoseconds) bundles=\(stats.bundles)")
                self.settle(\.rescan, probe: probe, onSettled: onSettled)
            })
    }

    private func settle(
        _ part: WritableKeyPath<(spotlight: Bool, icons: Bool, rescan: Bool, written: Bool), Bool>,
        probe: TimingProbe, onSettled: @MainActor () -> Void
    ) {
        settleState[keyPath: part] = true
        guard settleState.spotlight, settleState.icons, settleState.rescan, !settleState.written else { return }
        settleState.written = true
        probe.write("settled")
        onSettled()
    }

    /// Re-reads the installed apps from the catalog and notifies observers.
    private func refreshInstalledApps(_ catalog: AppCatalog) async {
        installedApps = await catalog.chosenRecords.map { ($0.stableID, $0.name) }
        onAppsUpdated?()
    }

    /// Re-reads the installed apps for the known-apps note; only the start-up scan and Spotlight's
    /// pass call it, so the check reads what the catalog already holds and costs no disk access.
    private func refreshKnownHolders(_ catalog: AppCatalog, onUpdated: @MainActor () -> Void) async {
        installedApps = await catalog.chosenRecords.map { ($0.stableID, $0.name) }
        onUpdated()
    }

    /// Only a combo Flash registered cleanly gets the note: a taken or failed one has its own
    /// message. A note is shown once per app and combo, then never again.
    func updateHotkeyNote(
        hotkeys: HotKeyCenter?, store: KeyValueStore, model: AppModel, log: LogSink,
        onStatusChanged: @MainActor () -> Void
    ) {
        var note: KnownHolderNote?
        if let hotkeys, case .registered(let combo) = hotkeys.state {
            note = KnownHotkeyHolders.note(for: combo, installed: installedApps)
        }
        if let found = note, store.string(forKey: found.storeKey) != nil {
            note = nil
        }
        guard note?.text != model.hotkeyNote else { return }
        if note != nil {
            // The entry's id only: never the app's name or the combo.
            log.write(.info, "launcher hotkey: an installed app uses the same combo by default")
        }
        model.hotkeyNote = note?.text
        pendingNoteKey = note?.storeKey
        onStatusChanged()
    }

    /// The known-apps note goes to the panel once. It counts as seen only when the panel really
    /// showed it: a more serious line or the clipboard list can cover it, and it then waits for a
    /// later show. It stays on screen for the rest of this show and leaves at the hide.
    func panelShown(controller: LauncherController?, store: KeyValueStore, model: AppModel) {
        guard let key = pendingNoteKey, let note = model.hotkeyNote, let controller,
            controller.content.content == .message, controller.content.message.stringValue == note
        else { return }
        store.set("shown", forKey: key)
        pendingNoteKey = nil
        model.hotkeyNote = nil
    }

    func openFinished(
        path: String, error: (any Error)?, model: AppModel, onStatusChanged: @escaping @MainActor () -> Void
    ) {
        guard error != nil else {
            model.openError = nil
            onStatusChanged()
            return
        }
        model.openError = StatusText.appCouldNotOpen
        onStatusChanged()
        guard let catalog else { return }
        tasks.append(
            Task { @MainActor [weak self] in
                if await catalog.openFailed(at: path) {
                    model.openError = StatusText.appGone
                    await self?.refreshInstalledApps(catalog)
                    onStatusChanged()
                }
            })
    }

    func reloadApps(model: AppModel, log: LogSink, onStatusChanged: @escaping @MainActor () -> Void) {
        guard let catalog else { return }
        tasks.append(
            Task { @MainActor [weak self] in
                let stats = await catalog.rescan()
                let count = await catalog.chosenRecords.count
                await self?.refreshInstalledApps(catalog)
                model.actionFinished(count == 1 ? "Found 1 app" : "Found \(count) apps", kind: .reload)
                onStatusChanged()
                log.write(.info, "apps reloaded: \(stats.bundles) bundles")
            })
    }

    func stop(workspaceCenter: NotificationCenter) {
        watcher?.stop()
        spotlight?.stop()
        wake?.stop()
        if let unmountObserver {
            workspaceCenter.removeObserver(unmountObserver)
            self.unmountObserver = nil
        }
        for task in tasks {
            task.cancel()
        }
        tasks.removeAll()
        // Scans, FSEvents batches and the Spotlight closures may still hold the catalog; closing it
        // makes them let go of the core now, not after this returns and the app exits.
        catalog?.close()
        watcher = nil
        wake = nil
        spotlight = nil
        catalog = nil
    }
}
