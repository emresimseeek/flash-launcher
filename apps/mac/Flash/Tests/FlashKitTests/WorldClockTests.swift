import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Floating World Clock & Team Timezone Scrubber HUD")
@MainActor
struct WorldClockTests {
    private static func utcDate(year: Int, month: Int, day: Int, hour: Int, minute: Int) -> Date {
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = .gmt
        return cal.date(from: DateComponents(year: year, month: month, day: day, hour: hour, minute: minute))!
    }

    @Test func realIanaTimeZoneDstOffsetsAndDayBoundaryBadges() throws {
        // Winter (2026-01-15 15:00 UTC): IST=18:00 UTC+3, LON=15:00 UTC+0, NYC=10:00 UTC-5.
        let winter = Self.utcDate(year: 2026, month: 1, day: 15, hour: 15, minute: 0)
        let utc = TimeZone.gmt
        let istWinter = WorldClockModel.evaluateCity(.istanbul, at: winter, referenceTimeZone: utc, is24Hour: true)
        let lonWinter = WorldClockModel.evaluateCity(.london, at: winter, referenceTimeZone: utc, is24Hour: true)
        let nycWinter = WorldClockModel.evaluateCity(.newYork, at: winter, referenceTimeZone: utc, is24Hour: true)
        #expect(istWinter.formattedTime == "18:00")
        #expect(istWinter.utcOffsetLabel == "UTC+3")
        #expect(lonWinter.formattedTime == "15:00")
        #expect(lonWinter.utcOffsetLabel == "UTC+0")
        #expect(nycWinter.formattedTime == "10:00")
        #expect(nycWinter.utcOffsetLabel == "UTC-5")

        // Summer (2026-07-15 15:00 UTC): IST stays UTC+3, LON shifts to BST UTC+1, NYC shifts to EDT UTC-4.
        let summer = Self.utcDate(year: 2026, month: 7, day: 15, hour: 15, minute: 0)
        let istSummer = WorldClockModel.evaluateCity(.istanbul, at: summer, referenceTimeZone: utc, is24Hour: true)
        let lonSummer = WorldClockModel.evaluateCity(.london, at: summer, referenceTimeZone: utc, is24Hour: true)
        let nycSummer = WorldClockModel.evaluateCity(.newYork, at: summer, referenceTimeZone: utc, is24Hour: true)
        #expect(istSummer.utcOffsetLabel == "UTC+3")
        #expect(lonSummer.utcOffsetLabel == "UTC+1")
        #expect(lonSummer.formattedTime == "16:00")
        #expect(nycSummer.utcOffsetLabel == "UTC-4")
        #expect(nycSummer.formattedTime == "11:00")

        // Half-hour UTC offset formatting (e.g. India UTC+5:30).
        #expect(WorldClockModel.formatUtcOffset(seconds: 19_800) == "UTC+5:30")
        #expect(WorldClockModel.formatUtcOffset(seconds: -12_600) == "UTC-3:30")

        // Day boundary crossing: 2026-01-15 22:00 UTC is Jan 15 14:00 in SFO, Jan 16 01:00 in IST, Jan 16 07:00 in TYO.
        let crossDay = Self.utcDate(year: 2026, month: 1, day: 15, hour: 22, minute: 0)
        let sfoTZ = try #require(TimeZone(identifier: "America/Los_Angeles"))
        let istTZ = try #require(TimeZone(identifier: "Europe/Istanbul"))
        let tyoFromSfo = WorldClockModel.evaluateCity(.tokyo, at: crossDay, referenceTimeZone: sfoTZ, is24Hour: true)
        let sfoFromIst = WorldClockModel.evaluateCity(
            .sanFrancisco,
            at: crossDay,
            referenceTimeZone: istTZ,
            is24Hour: true
        )
        let sfoFromSfo = WorldClockModel.evaluateCity(
            .sanFrancisco,
            at: crossDay,
            referenceTimeZone: sfoTZ,
            is24Hour: true
        )
        #expect(tyoFromSfo.dayDeltaBadge == "+1d")
        #expect(sfoFromIst.dayDeltaBadge == "-1d")
        #expect(sfoFromSfo.dayDeltaBadge.isEmpty)
    }

    @Test func workingHoursBoundariesAndTeamOverlapDetection() {
        // 08:59 -> false, 09:00 -> true, 17:59 -> true, 18:00 -> false in UTC/London winter.
        let before = Self.utcDate(year: 2026, month: 1, day: 15, hour: 8, minute: 59)
        let start = Self.utcDate(year: 2026, month: 1, day: 15, hour: 9, minute: 0)
        let endInside = Self.utcDate(year: 2026, month: 1, day: 15, hour: 17, minute: 59)
        let endOutside = Self.utcDate(year: 2026, month: 1, day: 15, hour: 18, minute: 0)

        #expect(
            !WorldClockModel.evaluateCity(.london, at: before, referenceTimeZone: .gmt, is24Hour: true).isWorkingHours)
        #expect(
            WorldClockModel.evaluateCity(.london, at: start, referenceTimeZone: .gmt, is24Hour: true).isWorkingHours)
        #expect(
            WorldClockModel.evaluateCity(.london, at: endInside, referenceTimeZone: .gmt, is24Hour: true).isWorkingHours
        )
        #expect(
            !WorldClockModel.evaluateCity(.london, at: endOutside, referenceTimeZone: .gmt, is24Hour: true)
                .isWorkingHours
        )

        // Europe + US preset at 2026-01-15 14:30 UTC:
        // IST=17:30 (work), BER=15:30 (work), LON=14:30 (work), NYC=09:30 (work) -> allInWorkingHours == true.
        let model = WorldClockModel()
        model.selectPreset(.europeUS)
        let overlapTime = Self.utcDate(year: 2026, month: 1, day: 15, hour: 14, minute: 30)
        let overlapSnap = model.snapshot(isShown: true, now: overlapTime, referenceTimeZone: .gmt)
        #expect(overlapSnap.allInWorkingHours)

        // Scrubbing +1h -> IST becomes 18:30 (off-hours) -> allInWorkingHours == false.
        model.setScrubOffsetMinutes(60)
        let shiftedSnap = model.snapshot(isShown: true, now: overlapTime, referenceTimeZone: .gmt)
        #expect(!shiftedSnap.allInWorkingHours)
    }

    @Test func scrubberClampingSnappingFormattingPresetsAndClipboardSummary() {
        #expect(WorldClockModel.clampScrubMinutes(-1_000) == -720)
        #expect(WorldClockModel.clampScrubMinutes(1_000) == 720)
        #expect(WorldClockModel.snapScrubMinutes(22) == 15)
        #expect(WorldClockModel.snapScrubMinutes(23) == 30)
        #expect(WorldClockModel.snapScrubMinutes(-38) == -45)

        #expect(WorldClockModel.formatScrubLabel(minutes: 0) == "Now")
        #expect(WorldClockModel.formatScrubLabel(minutes: 15) == "+15m")
        #expect(WorldClockModel.formatScrubLabel(minutes: -120) == "-2h")
        #expect(WorldClockModel.formatScrubLabel(minutes: 150) == "+2h 30m")

        #expect(WorldClockModel.formatClockTime(hour24: 0, minute: 15, is24Hour: false) == "12:15 AM")
        #expect(WorldClockModel.formatClockTime(hour24: 12, minute: 0, is24Hour: false) == "12:00 PM")
        #expect(WorldClockModel.formatClockTime(hour24: 18, minute: 30, is24Hour: false) == "6:30 PM")
        #expect(WorldClockModel.formatClockTime(hour24: 9, minute: 5, is24Hour: true) == "09:05")

        let model = WorldClockModel()
        #expect(model.preset == .globalRemote)
        #expect(model.cities.count == 4)
        #expect(model.cyclePreset() == .europeUS)
        #expect(model.cyclePreset() == .istanbulAPAC)
        #expect(model.cyclePreset() == .globalRemote)

        // Enforce 6-city cap when setting custom cities.
        model.setCities([.istanbul, .london, .berlin, .newYork, .sanFrancisco, .singapore, .tokyo, .sydney])
        #expect(model.cities.count == WorldClockMetrics.maxCities)

        model.selectPreset(.europeUS)
        _ = model.toggle24Hour()
        #expect(!model.is24Hour)
        _ = model.setScrubOffsetMinutes(90, snapToStep: true)
        #expect(model.summaryText == "World Clock \u{00B7} Europe + US \u{00B7} +1h 30m")

        let base = Self.utcDate(year: 2026, month: 1, day: 15, hour: 13, minute: 0)
        let snap = model.snapshot(isShown: true, now: base, referenceTimeZone: .gmt)
        let copied = WorldClockModel.formatClipboardSummary(snap)
        #expect(copied.contains("World Clock (Europe + US \u{00B7} +1h 30m \u{00B7} All Working)"))
        #expect(copied.contains("IST (Istanbul): 5:30 PM UTC+3 [Work]"))
        #expect(copied.contains("NYC (New York): 9:30 AM UTC-5 [Work]"))

        model.resetScrub()
        #expect(model.scrubOffsetMinutes == 0)
    }

    @Test func livePanelZeroTimerWhileHiddenDraggablePropertiesAndControllerFlow() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveWorldClockDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            startsTimer: false
        )
        defer { liveDriver.tearDown() }

        // Zero panel and zero timer while hidden.
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasRefreshTimer)

        let model = WorldClockModel()
        model.selectPreset(.europeUS)
        let overlapTime = Self.utcDate(year: 2026, month: 1, day: 15, hour: 14, minute: 30)
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true, now: overlapTime, referenceTimeZone: .gmt))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(!liveDriver.hasRefreshTimer)
        #expect(panel.renderedCityCount == 4)
        #expect(panel.isOverlapBadgeVisible)
        #expect(panel.isMovable)
        #expect(panel.isMovableByWindowBackground)
        #expect(!panel.ignoresMouseEvents)
        #expect(!panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.collectionBehavior.contains(.ignoresCycle))

        let docked = WorldClockModel.topCenterFrame(in: visible)
        #expect(docked.origin.x == ((visible.width - WorldClockMetrics.panelWidth) / 2).rounded())
        #expect(docked.origin.y == visible.maxY - WorldClockMetrics.panelHeight - WorldClockMetrics.screenMargin)

        liveDriver.hide()
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasRefreshTimer)

        liveDriver.tearDown()
        #expect(liveDriver.panel == nil)

        // Controller flow with RecordingWorldClockDriver and privacy-safe logging.
        let rec = RecordingWorldClockDriver()
        let log = RecordingLogSink()
        var copiedText = ""
        let controller = WorldClockController(
            driver: rec,
            now: { overlapTime },
            referenceTimeZone: { .gmt },
            copyText: { copiedText = $0 },
            log: log
        )

        #expect(controller.toggle())
        #expect(controller.isShown)
        #expect(rec.hasRefreshTimer)

        controller.scrub(minutes: 127, snapToStep: true)
        #expect(controller.model.scrubOffsetMinutes == 120)

        let text = controller.copyTimes()
        #expect(text == copiedText)
        #expect(text.contains("+2h"))

        #expect(!controller.toggle())
        #expect(!controller.isShown)
        #expect(!rec.hasRefreshTimer)
        #expect(
            log.lines.contains {
                $0.contains("world_clock")
                    && $0.contains("preset=global_remote")
                    && $0.contains("cityCount=4")
            }
        )
    }

    @Test func refreshAndScrubUpdatesRenderContentWithoutReorderingThePanel() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveWorldClockDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            startsTimer: false
        )
        defer { liveDriver.tearDown() }

        let model = WorldClockModel()
        model.selectPreset(.europeUS)
        let now = Self.utcDate(year: 2026, month: 1, day: 15, hour: 14, minute: 30)
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true, now: now, referenceTimeZone: .gmt))
        let panel = try #require(liveDriver.panel)
        #expect(panel.orderFrontCount == 1)

        // Scrubbing through the day and a refresh tick redraw the cards only.
        for minutes in stride(from: 30, through: 300, by: 30) {
            model.setScrubOffsetMinutes(minutes)
            liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true, now: now, referenceTimeZone: .gmt))
        }
        liveDriver.showOrUpdate(
            snapshot: model.snapshot(isShown: true, now: now.addingTimeInterval(15), referenceTimeZone: .gmt)
        )
        #expect(panel.orderFrontCount == 1)

        // Showing again after a hide orders the strip front once more.
        liveDriver.hide()
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true, now: now, referenceTimeZone: .gmt))
        #expect(panel.orderFrontCount == 2)
    }

    @Test func appDelegateWiresWorldClockCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("world-clock-delegate")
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

        let strip = try #require(delegate.worldClock)
        #expect(!strip.isShown)
        #expect(!delegate.model.isWorldClockVisible)

        // Toggle via Flash command.
        delegate.runFlashCommand("world_clock")
        #expect(strip.isShown)
        #expect(delegate.model.isWorldClockVisible)

        // Copy times via Flash command.
        delegate.runFlashCommand("world_clock_copy")

        // Switch preset via menu action.
        delegate.menuActions.selectWorldClockPreset(.istanbulAPAC)
        #expect(strip.model.preset == .istanbulAPAC)
        #expect(strip.isShown)

        // Toggle off via menu action.
        delegate.menuActions.toggleWorldClock()
        #expect(!strip.isShown)
        #expect(!delegate.model.isWorldClockVisible)

        // Shutdown cleans up references cleanly.
        delegate.shutdown()
        #expect(delegate.worldClock == nil)
        #expect(!delegate.model.isWorldClockVisible)
    }
}
