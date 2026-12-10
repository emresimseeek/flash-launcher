import AppKit
import Darwin
import FlashCore
import Foundation
import Synchronization

/// Serializes off-main scope snapshot reads against scope leave/clear calls using a dedicated
/// serial queue and a monotonic generation counter so a stale in-flight snapshot is discarded and
/// can never repopulate core memory after the scope closes.
public final class ScopeFeedGate<Snapshot: Sendable>: Sendable {
    private let queue: DispatchQueue
    private let generation = Mutex<UInt64>(0)

    public init(label: String) {
        self.queue = DispatchQueue(label: label, qos: .utility)
    }

    public func refresh(
        read: @escaping @Sendable () -> Snapshot,
        deliver: @escaping @Sendable (Snapshot) -> Void,
        afterDeliver: (@Sendable (Snapshot, UInt64) -> Void)? = nil
    ) {
        let gen = generation.withLock { g -> UInt64 in
            g &+= 1
            return g
        }
        let started = DispatchTime.now().uptimeNanoseconds
        queue.async { [self] in
            guard self.generation.withLock({ $0 == gen }) else { return }
            let snapshot = read()
            let elapsedMs = (DispatchTime.now().uptimeNanoseconds - started) / 1_000_000
            guard self.generation.withLock({ $0 == gen }) else { return }
            deliver(snapshot)
            afterDeliver?(snapshot, elapsedMs)
        }
    }

    public func clear(_ clearBody: @escaping @Sendable () -> Void) {
        generation.withLock { $0 &+= 1 }
        queue.async {
            clearBody()
        }
    }
}

extension AppDelegate {
    /// Wires processes, audio devices, timers, pomodoro, keep awake and the status item host.
    func wireSystemTools(
        core: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        runningApps: RunningApps,
        appActions: AppActionPerformer,
        paths: DataPaths
    ) {
        let log = services.log
        let probe = self.probe
        let record = paths.switches.recordsSystemCommands
        let processTable = LibprocProcessTable()
        let processEnder: ProcessEnding =
            record
            ? RecordingProcessEnder(runningApps: runningApps, probe: probe)
            : ProcessEnder(
                signals: SystemProcessSignals(),
                runningApps: runningApps,
                appActions: appActions,
                scheduler: services.scheduler,
                log: log
            )
        let audioDevices: AudioDeviceController =
            record
            ? RecordingAudioDevices(probe: probe)
            : AudioDevices(log: log)
        let notifier: Notifier =
            record
            ? RecordingNotifier(probe: probe)
            : SystemNotifier(log: log)
        self.notifier = notifier
        let keepAwake: KeepAwakeController =
            record
            ? RecordingKeepAwake(probe: probe)
            : IOKitKeepAwake(log: log)
        let statusHost = StatusItemHost(probe: probe)
        self.statusItemHost = statusHost
        let openTimersLabel =
            (try? core.commandList().first(where: { $0.iconKey == "timers.show" })?.title) ?? "Timers"
        let reconciler = TimerReconciler(
            core: core,
            notifier: notifier,
            keepAwake: keepAwake,
            statusHost: statusHost,
            scheduler: services.scheduler,
            probe: probe,
            openTimersLabel: openTimersLabel
        )
        reconciler.onStatus = { [weak self] message in
            guard let self else { return }
            self.model.actionFinished(message, kind: .timers)
            self.refreshStatus()
            self.controller?.showMessage()
        }
        reconciler.onOpenTimers = { [weak controller] in
            controller?.enterTimersScope()
        }
        reconciler.onTimerSnapshot = { [weak self] snapshot in
            self?.model.activeTimer = snapshot
        }

        self.processTable = processTable
        self.processEnder = processEnder
        self.audioDevices = audioDevices
        self.timerReconciler = reconciler
        let menuBarController = PluginMenuBarController(
            core: core, statusHost: statusHost, probe: probe)
        menuBarController.onAction = { [weak self] action in
            self?.executor?.perform(action, row: nil, origin: .hotkey)
        }
        self.pluginMenuBar = menuBarController
        menuBarController.reconcileAll()
        wireCalendar(core: core, controller: controller, executor: executor, statusHost: statusHost)
        wireNotes(core: core, executor: executor)
        wirePinOverlay(controller: controller)
        wireFileShelf(controller: controller)
        wireScreenRuler(controller: controller)
        wireFocusDim()
        wireMenuBarMonitor(controller: controller, statusHost: statusHost)
        wireSnapZones(controller: controller)
        wireMicMute(controller: controller)
        wireReadAloud(controller: controller)
        wireNightDim(controller: controller)
        wireCursorSpotlight(controller: controller)
        wireFloatingTimer(controller: controller)
        wireColorLoupe(controller: controller)
        wireDisplayInspector(controller: controller)
        wireKeyVisualizer(controller: controller)
        wireBreakCurtain(controller: controller)
        wireTeleprompter(controller: controller)
        wireScreenDraw(controller: controller)
        wireAmbientNoise(controller: controller)
        wireWorldClock(controller: controller)
        wireQuickChecklist(controller: controller)
        wireAutoTheme(controller: controller)
        wireBluetoothHud(controller: controller)
        wireVideoTools(controller: controller)
        wireBatteryHealth(controller: controller)
        wireCameraMirror(controller: controller)
        wireVisualSwitcher(controller: controller)
        wireFileLocksmith(controller: controller)
        wireAudioMixer(controller: controller)
        wireMonitorBrightness(controller: controller)
        wireMenuBarOrganizer(controller: controller)
        wireScrollStitcher(controller: controller)
        wireScreenRecorder(controller: controller)
        wireVoiceNote(controller: controller)

        let processesGate = ScopeFeedGate<ProcessSnapshot>(label: "com.flash.scope.processes")
        let audioGate = ScopeFeedGate<[AudioDeviceRecord]>(label: "com.flash.scope.audio")

        let refreshProcesses: @MainActor () -> Void = { [weak self, weak core] in
            guard let self, let core else { return }
            let table = processTable
            let log = services.log
            processesGate.refresh(
                read: { table.snapshot() },
                deliver: { snap in
                    do {
                        try core.setProcesses(snap.records)
                    } catch {
                        log.write(.warn, "setProcesses failed: \(error)")
                    }
                },
                afterDeliver: { [weak self] snap, elapsedMs in
                    Task { @MainActor [weak self] in
                        self?.services.log.write(
                            .info,
                            "processes fed=\(snap.records.count) listeners=\(snap.listenerCount) ports_dropped=\(snap.portsDropped) read_ms=\(elapsedMs)"
                        )
                        self?.probe.write("scope_entry processes read_ms=\(elapsedMs) count=\(snap.records.count)")
                    }
                }
            )
        }

        controller.onProcessesScope = refreshProcesses
        controller.onLeaveProcessesScope = { [weak core] in
            guard let core else { return }
            processesGate.clear {
                _ = try? core.setProcesses([])
            }
        }

        controller.onAudioScope = { [weak self, weak core] isOutput in
            guard let self, let core else { return }
            let devices = audioDevices
            let dirWord = isOutput ? "output" : "input"
            audioGate.refresh(
                read: { devices.listDevices() },
                deliver: { list in _ = try? core.setAudioDevices(list) },
                afterDeliver: { [weak self] list, elapsedMs in
                    Task { @MainActor [weak self] in
                        self?.services.log.write(.info, "audio devices fed=\(list.count)")
                        self?.probe.write(
                            "scope_entry audio direction=\(dirWord) read_ms=\(elapsedMs) count=\(list.count)"
                        )
                    }
                }
            )
        }
        controller.onLeaveAudioScope = { [weak core] in
            guard let core else { return }
            audioGate.clear {
                _ = try? core.setAudioDevices([])
            }
        }

        executor.onEndProcess = { [weak self] identity, name, force, origin in
            guard let self else { return }
            processEnder.end(identity: identity, name: name, force: force) { [weak self] statusText, shouldReload in
                guard let self else { return }
                self.model.actionFinished(statusText, kind: .process)
                self.refreshStatus()
                if statusText != nil, origin == .panel {
                    self.controller?.showMessage()
                }
                if shouldReload {
                    refreshProcesses()
                }
            }
        }

        executor.onSetAudioDevice = { [weak self] direction, uid, name, origin in
            let devices = audioDevices
            DispatchQueue.global(qos: .utility).async { [weak self] in
                let failure = devices.setDefault(direction: direction, uid: uid, name: name)
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    self.model.actionFinished(failure, kind: .audio)
                    self.refreshStatus()
                    if failure != nil, origin == .panel {
                        self.controller?.showMessage()
                    }
                }
            }
        }

        executor.onTimersChanged = { [weak reconciler] _ in
            reconciler?.reconcile()
        }

        // Only reconcile at launch if a persisted timer or pomodoro was restored.
        if let restored = try? core.timerList(), !restored.isEmpty {
            reconciler.reconcile()
        }
    }

    /// Runs `--probe-end-process <pid>.<start_us>` through `ProcessEnder` on the caller's own child.
    func runEndProcessProbe(identity: String) {
        let signals = SystemProcessSignals()
        let runningApps = SystemRunningApps()
        let fileOperations = WorkspaceFileOperations()
        let appActions = LiveAppActions(
            runningApps: runningApps,
            performer: services.performer,
            fileOperations: fileOperations,
            scheduler: services.scheduler,
            log: services.log
        )
        let ender = ProcessEnder(
            signals: signals,
            runningApps: runningApps,
            appActions: appActions,
            scheduler: services.scheduler,
            log: services.log
        )
        // Retain on the delegate until the async exit poll finishes and terminates the probe.
        self.processEnder = ender
        let parsed = ProcessEnder.parseIdentity(identity)
        let identityMatched =
            parsed.map { signals.startTimeUs(for: $0.pid) == $0.startUs } ?? false
        let started = DispatchTime.now().uptimeNanoseconds
        ender.end(identity: identity, name: "probe", force: false) { [weak self] statusText, _ in
            guard let self else { return }
            self.processEnder = nil
            let elapsedMs = (DispatchTime.now().uptimeNanoseconds - started) / 1_000_000
            let termOK = (statusText == nil) ? 1 : 0
            let ended: Int
            if let parsed {
                ended = (signals.startTimeUs(for: parsed.pid) != parsed.startUs) ? 1 : 0
            } else {
                ended = 0
            }
            self.probe.write(
                "probe end_process identity=\(identityMatched ? 1 : 0) term=\(termOK) ended=\(ended) ended_ms=\(elapsedMs)"
            )
            self.services.terminate()
        }
    }
}
