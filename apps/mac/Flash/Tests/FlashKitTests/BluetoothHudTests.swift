import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Bluetooth Audio Quick-Connect & Battery HUD")
@MainActor
struct BluetoothHudTests {
    @Test func deviceClassificationSortingBatteryClampingAndFiltering() {
        // Name + CoD classification parity.
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x04, classMinor: 0x06, name: "AirPods Pro") == .earbuds)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x04, classMinor: 0x06, name: "AirPods Max") == .headphones)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x04, classMinor: 0x06, name: "WH-1000XM5") == .headphones)
        #expect(
            BluetoothHudModel.classifyKind(classMajor: 0x04, classMinor: 0x05, name: "Studio Monitor") == .headphones)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x04, classMinor: 0x05, name: "Desk Box") == .speaker)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x05, classMinor: 0x10, name: "HID Device") == .keyboard)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x05, classMinor: 0x20, name: "MX Master 3S") == .mouse)
        #expect(BluetoothHudModel.classifyKind(classMajor: 0x01, classMinor: 0x00, name: "Unknown") == .other)

        // Battery clamping and <= 20% low-battery threshold.
        #expect(BluetoothHudModel.clampBattery(-10) == 0)
        #expect(BluetoothHudModel.clampBattery(150) == 100)
        #expect(BluetoothHudModel.clampBattery(nil) == nil)
        #expect(BluetoothHudModel.normalizeAddress("aa-bb:cc-dd:ee-ff") == "AABBCCDDEEFF")

        let low = BluetoothDeviceInfo(
            id: "11:22:33:44:55:66",
            displayName: "AirPods Pro",
            kind: .earbuds,
            isConnected: true,
            batteryPercent: 20
        )
        let ok = BluetoothDeviceInfo(
            id: "22:33:44:55:66:77",
            displayName: "WH-1000XM5",
            kind: .headphones,
            isConnected: false,
            batteryPercent: 21
        )
        let kbd = BluetoothDeviceInfo(
            id: "33:44:55:66:77:88",
            displayName: "Magic Keyboard",
            kind: .keyboard,
            isConnected: true,
            batteryPercent: 88
        )
        let mouse = BluetoothDeviceInfo(
            id: "44:55:66:77:88:99",
            displayName: "MX Master",
            kind: .mouse,
            isConnected: false,
            batteryPercent: nil
        )
        #expect(low.isLowBattery)
        #expect(low.batteryLabel == "Low 20%")
        #expect(!ok.isLowBattery)
        #expect(ok.batteryLabel == "21%")
        #expect(mouse.batteryLabel == nil)

        // Deterministic sort: connected audio -> connected non-audio -> paired audio -> paired non-audio.
        let model = BluetoothHudModel()
        model.update(radioState: .ready, devices: [mouse, ok, kbd, low])
        #expect(model.allDevices.map(\.id) == [low.id, kbd.id, ok.id, mouse.id])
        #expect(model.totalCount == 4)
        #expect(model.connectedCount == 2)
        #expect(model.lowBatteryCount == 1)

        // Filter tabs: All / Audio / Connected.
        model.setFilter(.audio)
        #expect(model.snapshot(isShown: true).visibleDevices.map(\.id) == [low.id, ok.id])
        model.setFilter(.connected)
        #expect(model.snapshot(isShown: true).visibleDevices.map(\.id) == [low.id, kbd.id])
        model.setFilter(.all)
        #expect(model.snapshot(isShown: true).visibleDevices.count == 4)

        // Powered-off radio produces clean message.
        model.update(radioState: .poweredOff, devices: [])
        #expect(model.snapshot(isShown: true).emptyMessage == "Bluetooth is turned off")
        #expect(model.summaryText == "Bluetooth \u{00B7} Off")
    }

    @Test func controllerOnDemandRefreshConnectDisconnectAndZeroPrivateLogging() {
        let secretName = "PRIVATE_AIRPODS_PRO_99"
        let secretMac = "AA:BB:CC:DD:EE:FF"
        let rec = RecordingBluetoothHudDriver(
            seededDevices: [
                BluetoothDeviceInfo(
                    id: secretMac,
                    displayName: secretName,
                    kind: .earbuds,
                    isConnected: false,
                    batteryPercent: 15
                )
            ]
        )
        let log = RecordingLogSink()
        let controller = BluetoothHudController(driver: rec, log: log)

        // Zero scan and zero panel while hidden.
        #expect(!controller.isShown)
        #expect(rec.refreshCount == 0)

        // Opening HUD performs one on-demand refresh.
        #expect(controller.toggle())
        #expect(controller.isShown)
        #expect(rec.refreshCount == 1)
        #expect(controller.model.totalCount == 1)
        #expect(controller.model.connectedCount == 0)
        #expect(controller.model.lowBatteryCount == 1)

        // 1-click connect and disconnect roundtrip.
        #expect(controller.toggleConnection(deviceID: secretMac, connect: true))
        #expect(rec.connectCalls == [secretMac])
        #expect(controller.model.connectedCount == 1)

        #expect(controller.toggleConnection(deviceID: secretMac, connect: false))
        #expect(rec.disconnectCalls == [secretMac])
        #expect(controller.model.connectedCount == 0)

        // Negative privacy verification: ZERO device names or MAC addresses in logs.
        #expect(
            log.lines.contains {
                $0.contains("bt_hud")
                    && $0.contains("total=1")
                    && $0.contains("connected=1")
                    && $0.contains("lowBattery=1")
            }
        )
        for line in log.lines {
            #expect(!line.contains(secretName))
            #expect(!line.contains(secretMac))
        }
    }

    @Test func livePanelZeroWindowWhileHiddenAndDraggableFloatingProperties() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveBluetoothHudDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            usesSystemBluetooth: false
        )
        defer { liveDriver.tearDown() }

        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)

        let model = BluetoothHudModel()
        model.update(
            radioState: .ready,
            devices: [
                BluetoothDeviceInfo(
                    id: "11:22:33:44:55:66",
                    displayName: "AirPods Pro",
                    kind: .earbuds,
                    isConnected: true,
                    batteryPercent: 85
                ),
                BluetoothDeviceInfo(
                    id: "22:33:44:55:66:77",
                    displayName: "JBL Flip",
                    kind: .speaker,
                    isConnected: false,
                    batteryPercent: 18
                ),
            ]
        )
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedDeviceCount == 2)
        #expect(panel.renderedHeaderTitle == "Bluetooth \u{00B7} 1/2")
        #expect(panel.isFloatingPanel)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        // Hiding releases the panel completely.
        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
    }

    @Test func appDelegateWiresBluetoothHudCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("bluetooth-hud-delegate")
        let timingURL = scratch.url.appending(path: "timing.log")
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", timingURL.path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        let delegate = harness.start()
        defer { delegate.shutdown() }

        let hud = try #require(delegate.bluetoothHud)
        #expect(!hud.isShown)
        #expect(!delegate.model.isBluetoothHudVisible)

        // Open and refresh through Flash commands.
        delegate.runFlashCommand("bluetooth_hud")
        #expect(hud.isShown)
        #expect(delegate.model.isBluetoothHudVisible)

        delegate.runFlashCommand("bluetooth_hud_refresh")
        #expect(hud.isShown)

        // Toggle off via menu action.
        delegate.menuActions.toggleBluetoothHud()
        #expect(!hud.isShown)
        #expect(!delegate.model.isBluetoothHudVisible)

        // Shutdown cleans up references cleanly.
        delegate.shutdown()
        #expect(delegate.bluetoothHud == nil)
        #expect(!delegate.model.isBluetoothHudVisible)
    }
}
