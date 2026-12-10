import AppKit
import FlashCore
import Foundation
import Testing

@testable import FlashKit

private final class SequenceSystemSampler: SystemSampler, @unchecked Sendable {
    private var samples: [MonitorSample]
    private var index = 0

    init(_ samples: [MonitorSample]) {
        self.samples = samples
    }

    func sample(includeSlow: Bool) -> MonitorSample {
        let current = samples[min(index, max(0, samples.count - 1))]
        index += 1
        return current
    }
}

private func makeMonitorSample(
    takenAtNs: UInt64,
    cpuBusyTicks: UInt64,
    cpuTotalTicks: UInt64,
    memoryUsedBytes: UInt64,
    memoryTotalBytes: UInt64,
    netReceivedBytes: UInt64,
    netSentBytes: UInt64
) -> MonitorSample {
    MonitorSample(
        flags: [],
        takenAtNs: takenAtNs,
        cpuBusyTicks: cpuBusyTicks,
        cpuTotalTicks: cpuTotalTicks,
        memoryTotalBytes: memoryTotalBytes,
        memoryUsedBytes: memoryUsedBytes,
        diskTotalBytes: 0,
        diskAvailableBytes: 0,
        netReceivedBytes: netReceivedBytes,
        netSentBytes: netSentBytes,
        cpuCount: 8,
        batteryPercent: 0,
        batteryMinutes: -1,
        diskName: ""
    )
}

@Suite("Menu Bar System Monitor")
@MainActor
struct MenuBarMonitorTests {
    @Test func formattingCoversAllModesRatesAndPlaceholders() {
        let giB: UInt64 = 1_073_741_824
        let snapshot = MenuBarMonitorSnapshot(
            cpuPercent: 14.2,
            memoryPercent: 62.0,
            memoryUsedBytes: UInt64(9.9 * Double(giB)),
            memoryTotalBytes: 16 * giB,
            netDownBytesPerSec: 1.2 * 1_048_576.0,
            netUpBytesPerSec: 240.0 * 1_024.0
        )

        var model = MenuBarMonitorModel(isEnabled: true, mode: .compact, latestSnapshot: snapshot)
        #expect(model.barTitle == "CPU 14% \u{00B7} RAM 62%")
        #expect(model.statusSummary == "Compact")

        model.setMode(.cpuOnly)
        #expect(model.barTitle == "CPU 14%")

        model.setMode(.memoryOnly)
        #expect(model.barTitle == "RAM 62%")

        model.setMode(.full)
        #expect(model.barTitle == "CPU 14% \u{00B7} RAM 62% \u{00B7} \u{2193}1.2M")

        #expect(model.cpuMenuLine == "CPU: 14%")
        #expect(model.memoryMenuLine == "Memory: 62% (9.9 GB / 16.0 GB)")
        #expect(model.networkMenuLine == "Network: \u{2193} 1.2M/s \u{00B7} \u{2191} 240K/s")

        // Compact rate boundaries: 0K, K, M, G, and non-finite inputs.
        #expect(MenuBarMonitorModel.formatCompactRate(nil) == "0K")
        #expect(MenuBarMonitorModel.formatCompactRate(0) == "0K")
        #expect(MenuBarMonitorModel.formatCompactRate(.nan) == "0K")
        #expect(MenuBarMonitorModel.formatCompactRate(512 * 1_024) == "512K")
        #expect(MenuBarMonitorModel.formatCompactRate(2.5 * 1_048_576) == "2.5M")
        #expect(MenuBarMonitorModel.formatCompactRate(1.5 * 1_073_741_824) == "1.5G")

        // Placeholder before first CPU delta arrives.
        let initial = MenuBarMonitorModel(isEnabled: false)
        #expect(initial.statusSummary == "Off")
        #expect(initial.barTitle == "CPU -- \u{00B7} RAM --")
        #expect(MenuBarMonitorModel.formatPercent(nil) == "--")
        #expect(MenuBarMonitorModel.formatPercent(.infinity) == "--")
    }

    @Test func highLoadThresholdTriggersAt85PercentAndComputesSampleDeltas() {
        let giB: UInt64 = 1_073_741_824
        let s1 = makeMonitorSample(
            takenAtNs: 2_000_000_000,
            cpuBusyTicks: 1_000,
            cpuTotalTicks: 10_000,
            memoryUsedBytes: 8 * giB,
            memoryTotalBytes: 16 * giB,
            netReceivedBytes: 1_000_000,
            netSentBytes: 500_000
        )
        let firstSnap = MenuBarMonitorSnapshot.from(previous: nil, current: s1)
        #expect(firstSnap.cpuPercent == nil)
        #expect(firstSnap.memoryPercent == 50.0)
        #expect(firstSnap.netDownBytesPerSec == nil)
        #expect(!firstSnap.isHighLoad)

        // +2 s later: 860 busy / 1000 total ticks -> 86% CPU (high load), +2 MiB/s down, +512 KiB/s up.
        let s2 = makeMonitorSample(
            takenAtNs: 4_000_000_000,
            cpuBusyTicks: 1_860,
            cpuTotalTicks: 11_000,
            memoryUsedBytes: 10 * giB,
            memoryTotalBytes: 16 * giB,
            netReceivedBytes: 1_000_000 + 4 * 1_048_576,
            netSentBytes: 500_000 + 1_048_576
        )
        let secondSnap = MenuBarMonitorSnapshot.from(previous: s1, current: s2)
        #expect(secondSnap.cpuPercent == 86.0)
        #expect(secondSnap.memoryPercent == 62.5)
        #expect(secondSnap.netDownBytesPerSec == 2.0 * 1_048_576.0)
        #expect(secondSnap.netUpBytesPerSec == 512.0 * 1_024.0)
        #expect(secondSnap.isHighLoad)

        // Normal CPU with >= 85% memory also triggers high load.
        let memHigh = MenuBarMonitorSnapshot(
            cpuPercent: 20.0,
            memoryPercent: 85.0,
            memoryUsedBytes: 14 * giB,
            memoryTotalBytes: 16 * giB,
            netDownBytesPerSec: 0,
            netUpBytesPerSec: 0
        )
        #expect(memHigh.isHighLoad)

        let normal = MenuBarMonitorSnapshot(
            cpuPercent: 84.9,
            memoryPercent: 84.9,
            memoryUsedBytes: 13 * giB,
            memoryTotalBytes: 16 * giB,
            netDownBytesPerSec: 0,
            netUpBytesPerSec: 0
        )
        #expect(!normal.isHighLoad)
    }

    @Test func controllerLifecycleHasZeroIdleWorkUpdatesOnTicksAndCleansUpOnDisable() throws {
        let giB: UInt64 = 1_073_741_824
        let sampler = SequenceSystemSampler([
            makeMonitorSample(
                takenAtNs: 1_000_000_000,
                cpuBusyTicks: 500,
                cpuTotalTicks: 5_000,
                memoryUsedBytes: 8 * giB,
                memoryTotalBytes: 16 * giB,
                netReceivedBytes: 0,
                netSentBytes: 0
            ),
            makeMonitorSample(
                takenAtNs: 3_000_000_000,
                cpuBusyTicks: 640,
                cpuTotalTicks: 6_000,
                memoryUsedBytes: 10 * giB,
                memoryTotalBytes: 16 * giB,
                netReceivedBytes: 2_516_582,
                netSentBytes: 491_520
            ),
            makeMonitorSample(
                takenAtNs: 5_000_000_000,
                cpuBusyTicks: 1_540,
                cpuTotalTicks: 7_000,
                memoryUsedBytes: 14 * giB,
                memoryTotalBytes: 16 * giB,
                netReceivedBytes: 4_613_734,
                netSentBytes: 983_040
            ),
        ])
        let presenter = RecordingMenuBarMonitorPresenter()
        let scheduler = MenuBarMonitorTestScheduler()
        var openedMonitorCount = 0

        let controller = MenuBarMonitorController(
            sampler: sampler,
            presenter: presenter,
            scheduler: scheduler,
            sampleExecutor: { work, deliver in
                deliver(work())
            }
        )
        controller.onOpenSystemMonitor = {
            openedMonitorCount += 1
        }

        // Disabled by default: zero timers, zero status items, zero samples.
        #expect(!controller.isEnabled)
        #expect(!presenter.isVisible)
        #expect(!controller.hasScheduledTick)
        #expect(controller.sampleCount == 0)
        #expect(scheduler.pendingCount == 0)

        // Enable: first sample lands immediately, status item shown, 2 s timer armed.
        controller.enable()
        #expect(controller.isEnabled)
        #expect(presenter.isVisible)
        #expect(controller.sampleCount == 1)
        #expect(controller.hasScheduledTick)
        #expect(scheduler.pendingCount == 1)
        #expect(presenter.lastTitle == "CPU -- \u{00B7} RAM 50%")
        #expect(presenter.lastSymbolName == MenuBarMonitorMetrics.normalSymbolName)
        #expect(!presenter.lastIsHighLoad)

        // Advance 2 s: second sample computes 14% CPU, 63% RAM, ~1.2M/s down.
        scheduler.fireNext()
        #expect(controller.sampleCount == 2)
        #expect(presenter.lastTitle == "CPU 14% \u{00B7} RAM 63%")
        #expect(!presenter.lastIsHighLoad)

        // Mode switch updates presenter immediately without extra sampling.
        controller.setMode(.full)
        #expect(controller.sampleCount == 2)
        #expect(presenter.lastTitle == "CPU 14% \u{00B7} RAM 63% \u{00B7} \u{2193}1.2M")

        // Verify dropdown menu actions (Open System Monitor + Mode submenu + Hide).
        let menu = try #require(presenter.lastMenu)
        let openItem = try #require(menu.items.first { $0.title == "Open System Monitor" })
        _ = openItem.target?.perform(openItem.action, with: openItem)
        #expect(openedMonitorCount == 1)

        let modeMenu = try #require(menu.items.first { $0.title == "Mode" }?.submenu)
        let memOnlyItem = try #require(modeMenu.items.first { $0.title == "Memory Only" })
        _ = memOnlyItem.target?.perform(memOnlyItem.action, with: memOnlyItem)
        #expect(controller.mode == .memoryOnly)
        #expect(presenter.lastTitle == "RAM 63%")

        controller.setMode(.full)
        #expect(presenter.lastTitle == "CPU 14% \u{00B7} RAM 63% \u{00B7} \u{2193}1.2M")

        // Advance another 2 s: high-load sample (90% CPU, 88% RAM) switches to warning symbol.
        scheduler.fireNext()
        #expect(controller.sampleCount == 3)
        #expect(presenter.lastIsHighLoad)
        #expect(presenter.lastSymbolName == MenuBarMonitorMetrics.highLoadSymbolName)

        // Clicking "Hide Menu Bar Monitor" disables, hides presenter, and cancels scheduled timer.
        let latestMenu = try #require(presenter.lastMenu)
        let hideItem = try #require(latestMenu.items.first { $0.title == "Hide Menu Bar Monitor" })
        _ = hideItem.target?.perform(hideItem.action, with: hideItem)
        #expect(!controller.isEnabled)
        #expect(!presenter.isVisible)
        #expect(!controller.hasScheduledTick)
        #expect(presenter.hideCount == 1)
        #expect(scheduler.activePendingCount == 0)
    }

    @Test func appDelegateWiresMenuBarMonitorToggleModeAndShutdownCleanup() throws {
        let scratch = Scratch("menubar-monitor-delegate")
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

        let monitor = try #require(delegate.menuBarMonitor)
        #expect(!monitor.isEnabled)
        #expect(!monitor.hasScheduledTick)
        #expect(!delegate.model.isMenuBarMonitorEnabled)
        #expect(delegate.model.menuBarMonitorMode == .compact)

        // Toggle via flash command "menubar_monitor".
        delegate.runFlashCommand("menubar_monitor")
        #expect(monitor.isEnabled)
        #expect(delegate.model.isMenuBarMonitorEnabled)

        // Switch display mode via menuActions.
        delegate.menuActions.setMenuBarMonitorMode(.full)
        #expect(monitor.mode == .full)
        #expect(delegate.model.menuBarMonitorMode == .full)

        // Toggle off via menuActions.
        delegate.menuActions.toggleMenuBarMonitor()
        #expect(!monitor.isEnabled)
        #expect(!monitor.hasScheduledTick)
        #expect(!delegate.model.isMenuBarMonitorEnabled)

        // Enable via mode action, then verify shutdown disables and cleans up completely.
        delegate.menuActions.setMenuBarMonitorMode(.cpuOnly)
        #expect(monitor.isEnabled)
        #expect(delegate.model.isMenuBarMonitorEnabled)

        delegate.shutdown()
        #expect(delegate.menuBarMonitor == nil)
        #expect(!monitor.isEnabled)
        #expect(!monitor.hasScheduledTick)
        #expect(!delegate.model.isMenuBarMonitorEnabled)
        #expect(delegate.model.menuBarMonitorMode == .compact)
    }
}

@MainActor
private final class MenuBarMonitorTestScheduler: Scheduler {
    private final class WorkItem: ScheduledWork {
        var isCancelled = false
        let action: @MainActor () -> Void

        init(_ action: @escaping @MainActor () -> Void) {
            self.action = action
        }

        func cancel() {
            isCancelled = true
        }
    }

    private var queue: [WorkItem] = []

    var pendingCount: Int { queue.count }
    var activePendingCount: Int { queue.filter { !$0.isCancelled }.count }

    @discardableResult
    func schedule(after delay: Duration, _ work: @escaping @MainActor () -> Void) -> any ScheduledWork {
        let item = WorkItem(work)
        queue.append(item)
        return item
    }

    func fireNext() {
        while !queue.isEmpty {
            let item = queue.removeFirst()
            if !item.isCancelled {
                item.action()
                return
            }
        }
    }
}
