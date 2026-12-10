import AppKit
import FlashCore
import Foundation

extension AppDelegate {
    /// Wires System Monitor, IP Address, Bluetooth Devices, and Wi-Fi scopes.
    func wireMonitorAndNetwork(
        core: CoreClient,
        controller: LauncherController,
        executor: ActionExecutor,
        paths: DataPaths
    ) {
        let log = services.log
        let probe = self.probe
        let record = paths.switches.recordsSystemCommands

        // System Monitor
        let sampler = MacSystemSampler()
        let ticker = MonitorTicker(sampler: sampler, core: core, scheduler: services.scheduler, log: log)
        ticker.onSnapshot = { [weak controller] snapshot in
            controller?.content.monitorBento.update(snapshot)
        }
        ticker.onTimingLine = { [weak probe] line in
            probe?.write(line)
        }
        self.monitorTicker = ticker
        controller.onMonitorScope = { [weak ticker] in
            ticker?.start()
        }
        controller.onLeaveMonitorScope = { [weak ticker] in
            ticker?.stop()
        }

        // IP Address
        let addressReader = MacAddressReader()
        let ipGate = ScopeFeedGate<AddressReadResult>(label: "com.flash.scope.ip")
        controller.onIpAddressesScope = { [weak self, weak core] in
            guard let self, let core else { return }
            ipGate.refresh(
                read: { addressReader.read() },
                deliver: { res in _ = try? core.setIpAddresses(res.records) },
                afterDeliver: { [weak self] res, elapsedMs in
                    Task { @MainActor [weak self] in
                        self?.services.log.write(
                            .info,
                            "ip fed=\(res.records.count) dropped=\(res.dropped) primary=\(res.hasPrimary ? 1 : 0) read_ms=\(elapsedMs)"
                        )
                        self?.probe.write("scope_entry ip read_ms=\(elapsedMs) count=\(res.records.count)")
                    }
                }
            )
        }
        controller.onLeaveIpAddressesScope = {
            ipGate.clear {}
        }

        // Bluetooth Devices
        let btClient: BluetoothDevices =
            paths.switches.bluetoothFixture
            ? FixtureBluetoothDevices { [weak probe] line in
                Task { @MainActor in probe?.write(line) }
            }
            : MacBluetoothDevices()
        let btGate = ScopeFeedGate<BluetoothReadResult>(label: "com.flash.scope.bluetooth")
        let btOpQueue = DispatchQueue(label: "com.flash.bluetooth.op", qos: .utility)
        let btVisit = RadioVisitToken()
        let btSnapshot = RadioSnapshotBox<BluetoothReadResult>()

        let refreshBluetooth: @MainActor () -> Void = { [weak self, weak core] in
            guard let self, let core else { return }
            btGate.refresh(
                read: { btClient.readDevices() },
                deliver: { res in _ = try? core.setBluetoothDevices(res.status, res.records) },
                afterDeliver: { [weak self] res, elapsedMs in
                    Task { @MainActor [weak self] in
                        btSnapshot.latest = res
                        let conn = res.records.filter { $0.flags.contains(.connected) }.count
                        self?.services.log.write(
                            .info,
                            "bluetooth fed=\(res.records.count) dropped=\(res.dropped) connected=\(conn) read_ms=\(elapsedMs)"
                        )
                        self?.probe.write(
                            "scope_entry bluetooth read_ms=\(elapsedMs) count=\(res.records.count)"
                        )
                    }
                }
            )
        }
        controller.onBluetoothScope = {
            btVisit.beginVisit()
            refreshBluetooth()
        }
        controller.onLeaveBluetoothScope = { [weak core] in
            btVisit.endVisit()
            btSnapshot.latest = nil
            guard let core else { return }
            btGate.clear {
                _ = try? core.setBluetoothDevices(RadioStatus(power: .unknown, access: .unknown), [])
            }
        }
        executor.onSetBluetoothConnection = { [weak self, weak core, weak controller] connect, address, name, origin in
            let visit = btVisit.current
            if let snap = btSnapshot.latest, let core {
                let pending = snap.markingPending(address: address, connect: connect)
                btSnapshot.latest = BluetoothReadResult(status: snap.status, records: pending, dropped: snap.dropped)
                _ = try? core.setBluetoothDevices(snap.status, pending)
            }
            btOpQueue.async { [weak self, weak controller] in
                let status = btClient.setConnection(connect: connect, address: address)
                Task { @MainActor [weak self, weak controller] in
                    let inVisit = btVisit.isCurrent(visit) && controller?.session.scope == .bluetooth
                    self?.services.log.write(
                        .info,
                        "bluetooth set op=\(connect ? "connect" : "disconnect") status=\(status) late=\(inVisit ? 0 : 1)"
                    )
                    guard inVisit else { return }
                    if status != 0 {
                        let msg = connect ? "Could not connect \(name)" : "Could not disconnect \(name)"
                        self?.model.actionFinished(msg, kind: .bluetooth)
                        self?.refreshStatus()
                        if origin == .panel { controller?.showMessage() }
                    }
                    refreshBluetooth()
                }
            }
        }

        // Wi-Fi
        let wifiClient: WifiNetworks =
            paths.switches.wifiFixture
            ? FixtureWifiNetworks { [weak probe] line in
                Task { @MainActor in probe?.write(line) }
            }
            : MacWifiNetworks()
        let wifiLocation = WifiLocationAccess()
        self.wifiLocation = wifiLocation
        let wifiGate = ScopeFeedGate<WifiReadResult>(label: "com.flash.scope.wifi")
        let wifiOpQueue = DispatchQueue(label: "com.flash.wifi.op", qos: .utility)
        let wifiVisit = RadioVisitToken()
        let wifiSnapshot = RadioSnapshotBox<WifiReadResult>()

        let refreshWifi: @MainActor (RadioAccess, Bool) -> Void = { [weak self, weak core] access, runScan in
            guard let self, let core else { return }
            wifiGate.refresh(
                read: { wifiClient.readCached(access: access) },
                deliver: { res in _ = try? core.setWifiNetworks(res.status, res.records) },
                afterDeliver: { [weak self] res, elapsedMs in
                    Task { @MainActor [weak self] in
                        wifiSnapshot.latest = res
                        self?.services.log.write(
                            .info,
                            "wifi fed=\(res.records.count) dropped=\(res.dropped) unnamed=\(res.unnamed) overlong=\(res.overlong) read_ms=\(elapsedMs)"
                        )
                        self?.probe.write("scope_entry wifi read_ms=\(elapsedMs) count=\(res.records.count)")
                        if runScan, access == .allowed, res.status.power == .on {
                            wifiGate.refresh(
                                read: { wifiClient.scan(access: access) },
                                deliver: { scanned in _ = try? core.setWifiNetworks(scanned.status, scanned.records) },
                                afterDeliver: { scanned, _ in
                                    Task { @MainActor in
                                        wifiSnapshot.latest = scanned
                                    }
                                }
                            )
                        }
                    }
                }
            )
        }
        controller.onWifiScope = { [weak wifiLocation] in
            wifiVisit.beginVisit()
            if paths.switches.wifiFixture {
                refreshWifi(.allowed, false)
            } else {
                wifiLocation?.beginObserving { access in
                    refreshWifi(access, true)
                }
            }
        }
        controller.onLeaveWifiScope = { [weak core, weak wifiLocation] in
            wifiVisit.endVisit()
            wifiSnapshot.latest = nil
            wifiLocation?.endObserving()
            guard let core else { return }
            wifiGate.clear {
                _ = try? core.setWifiNetworks(RadioStatus(power: .unknown, access: .unknown), [])
            }
        }
        executor.onJoinWifiNetwork = { [weak self, weak core, weak controller, weak wifiLocation] ssid, origin in
            let visit = wifiVisit.current
            if let snap = wifiSnapshot.latest, let core {
                let pending = snap.markingJoining(ssid: ssid)
                wifiSnapshot.latest = WifiReadResult(
                    status: snap.status,
                    records: pending,
                    dropped: snap.dropped,
                    unnamed: snap.unnamed,
                    overlong: snap.overlong
                )
                _ = try? core.setWifiNetworks(snap.status, pending)
            }
            wifiOpQueue.async { [weak self, weak controller, weak wifiLocation] in
                let res = wifiClient.join(ssid: ssid)
                Task { @MainActor [weak self, weak controller, weak wifiLocation] in
                    let inVisit = wifiVisit.isCurrent(visit) && controller?.session.scope == .wifi
                    self?.services.log.write(
                        .info,
                        "wifi join known=\(res.known ? 1 : 0) secured=\(res.secured ? 1 : 0) ok=\(res.ok ? 1 : 0) code=\(res.code) late=\(inVisit ? 0 : 1)"
                    )
                    guard inVisit else { return }
                    if !res.ok {
                        self?.model.actionFinished("Could not join \(ssid)", kind: .wifi)
                        self?.refreshStatus()
                        if origin == .panel { controller?.showMessage() }
                    }
                    let access: RadioAccess =
                        paths.switches.wifiFixture ? .allowed : (wifiLocation?.currentAccess ?? .allowed)
                    refreshWifi(access, false)
                }
            }
        }
        executor.onSystemCommandCompleted = { [weak controller, weak wifiLocation] name, _ in
            guard name == "wifi_on" || name == "wifi_off", controller?.session.scope == .wifi else { return }
            let access: RadioAccess = paths.switches.wifiFixture ? .allowed : (wifiLocation?.currentAccess ?? .unknown)
            refreshWifi(access, name == "wifi_on" && !paths.switches.wifiFixture)
        }
        executor.onAllowWifiNames = { [weak probe, weak wifiLocation] _ in
            if record {
                probe?.write("wifi_allow_names")
                return
            }
            // Activate before requesting Location access so macOS presents the prompt over the panel.
            NSApp.activate(ignoringOtherApps: true)
            let asked = wifiLocation?.requestAccessIfNotDetermined() ?? false
            log.write(.info, "wifi names asked=\(asked ? 1 : 0)")
        }
    }

    func teardownMonitor() {
        monitorTicker?.stop()
        monitorTicker = nil
        wifiLocation?.endObserving()
        wifiLocation = nil
        controller?.onMonitorScope = nil
        controller?.onLeaveMonitorScope = nil
        controller?.onIpAddressesScope = nil
        controller?.onLeaveIpAddressesScope = nil
        controller?.onBluetoothScope = nil
        controller?.onLeaveBluetoothScope = nil
        controller?.onWifiScope = nil
        controller?.onLeaveWifiScope = nil
        executor?.onSetBluetoothConnection = nil
        executor?.onJoinWifiNetwork = nil
        executor?.onAllowWifiNames = nil
        executor?.onSystemCommandCompleted = nil
    }
}

@MainActor
private final class RadioSnapshotBox<T> {
    var latest: T?
}
