import AppKit
import Foundation
import Testing

@testable import FlashKit

@Suite("Auto Day/Night Theme & Wallpaper Switcher HUD")
@MainActor
struct AutoThemeTests {
    private static func dateIn(
        timeZoneID: String,
        year: Int,
        month: Int,
        day: Int,
        hour: Int,
        minute: Int
    ) -> (date: Date, tz: TimeZone) {
        let tz = TimeZone(identifier: timeZoneID) ?? .gmt
        var cal = Calendar(identifier: .gregorian)
        cal.timeZone = tz
        let date = cal.date(
            from: DateComponents(year: year, month: month, day: day, hour: hour, minute: minute)
        )!
        return (date, tz)
    }

    @Test func noaaSolarCalculatorWinterAndSummerAccuracyForIstanbulLondonTokyo() {
        // Istanbul (UTC+3 year-round): summer sunrise ~05:30 / sunset ~20:38; winter sunrise ~08:25 / sunset ~17:38.
        let istSummer = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 6, day: 21, hour: 12, minute: 0)
        let istWinter = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 12, day: 21, hour: 12, minute: 0)
        let istS = SolarCalculator.solarTimes(for: istSummer.date, city: .istanbul, timeZone: istSummer.tz)
        let istW = SolarCalculator.solarTimes(for: istWinter.date, city: .istanbul, timeZone: istWinter.tz)
        #expect((310...355).contains(istS.sunriseMinute))
        #expect((1_215...1_260).contains(istS.sunsetMinute))
        #expect((485...530).contains(istW.sunriseMinute))
        #expect((1_035...1_080).contains(istW.sunsetMinute))
        #expect((istS.sunsetMinute - istS.sunriseMinute) > (istW.sunsetMinute - istW.sunriseMinute) + 240)

        // London (BST in summer, GMT in winter): summer sunrise ~04:43 / sunset ~21:21; winter ~08:04 / ~15:53.
        let lonSummer = Self.dateIn(timeZoneID: "Europe/London", year: 2026, month: 6, day: 21, hour: 12, minute: 0)
        let lonWinter = Self.dateIn(timeZoneID: "Europe/London", year: 2026, month: 12, day: 21, hour: 12, minute: 0)
        let lonS = SolarCalculator.solarTimes(for: lonSummer.date, city: .london, timeZone: lonSummer.tz)
        let lonW = SolarCalculator.solarTimes(for: lonWinter.date, city: .london, timeZone: lonWinter.tz)
        #expect((265...310).contains(lonS.sunriseMinute))
        #expect((1_260...1_305).contains(lonS.sunsetMinute))
        #expect((465...510).contains(lonW.sunriseMinute))
        #expect((935...980).contains(lonW.sunsetMinute))

        // Tokyo (UTC+9): summer sunrise ~04:25 / sunset ~19:00; winter ~06:47 / ~16:32.
        let tyoSummer = Self.dateIn(timeZoneID: "Asia/Tokyo", year: 2026, month: 6, day: 21, hour: 12, minute: 0)
        let tyoWinter = Self.dateIn(timeZoneID: "Asia/Tokyo", year: 2026, month: 12, day: 21, hour: 12, minute: 0)
        let tyoS = SolarCalculator.solarTimes(for: tyoSummer.date, city: .tokyo, timeZone: tyoSummer.tz)
        let tyoW = SolarCalculator.solarTimes(for: tyoWinter.date, city: .tokyo, timeZone: tyoWinter.tz)
        #expect((245...290).contains(tyoS.sunriseMinute))
        #expect((1_120...1_165).contains(tyoS.sunsetMinute))
        #expect((385...430).contains(tyoW.sunriseMinute))
        #expect((970...1_015).contains(tyoW.sunsetMinute))

        #expect(SolarCalculator.formatMinuteOfDay(0) == "00:00")
        #expect(SolarCalculator.formatMinuteOfDay(425) == "07:05")
        #expect(SolarCalculator.formatMinuteOfDay(1_439) == "23:59")
    }

    @Test func desiredAppearanceBoundariesMidnightRolloverAndNextTransition() {
        // Standard fixed schedule: 07:00 (420) ..< 19:00 (1140).
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 419, lightStartMinute: 420, darkStartMinute: 1_140) == .dark)
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 420, lightStartMinute: 420, darkStartMinute: 1_140) == .light
        )
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 1_139, lightStartMinute: 420, darkStartMinute: 1_140)
                == .light
        )
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 1_140, lightStartMinute: 420, darkStartMinute: 1_140) == .dark
        )

        // Midnight-wrapping schedule: 22:00 (1320) ..< 06:00 (360).
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 1_320, lightStartMinute: 1_320, darkStartMinute: 360)
                == .light
        )
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 30, lightStartMinute: 1_320, darkStartMinute: 360) == .light
        )
        #expect(
            AutoThemeModel.desiredAppearance(minuteOfDay: 360, lightStartMinute: 1_320, darkStartMinute: 360) == .dark
        )

        // Next transition rolls over midnight cleanly after 19:00 -> next day 07:00 light.
        let model = AutoThemeModel(
            config: AutoThemeConfig(isEnabled: true, mode: .fixed, lightStartMinute: 420, darkStartMinute: 1_140)
        )
        let evening = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 3, day: 10, hour: 21, minute: 30)
        #expect(model.desiredAppearance(at: evening.date, timeZone: evening.tz) == .dark)
        let next = model.nextTransition(after: evening.date, timeZone: evening.tz)
        #expect(next.targetAppearance == .light)
        // 21:30 -> 07:00 next morning is 9.5 hours (34,200 seconds).
        #expect(abs(next.secondsUntil - 34_200) < 2.0)

        let midday = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 3, day: 10, hour: 12, minute: 0)
        #expect(model.desiredAppearance(at: midday.date, timeZone: midday.tz) == .light)
        let nextDark = model.nextTransition(after: midday.date, timeZone: midday.tz)
        #expect(nextDark.targetAppearance == .dark)
        // 12:00 -> 19:00 is 7 hours (25,200 seconds).
        #expect(abs(nextDark.secondsUntil - 25_200) < 2.0)
    }

    @Test func wallpaperValidationAtomicJsonStoreAndZeroPathLogging() throws {
        let scratch = Scratch("auto-theme-store")
        let lightImg = scratch.url.appending(path: "SECRET_DAY_WALLPAPER.png")
        let darkImg = scratch.url.appending(path: "SECRET_NIGHT_WALLPAPER.heic")
        let textFile = scratch.url.appending(path: "notes.txt")
        try Data([0x89, 0x50, 0x4E, 0x47]).write(to: lightImg)
        try Data([0x00, 0x00, 0x00, 0x18]).write(to: darkImg)
        try Data("hello".utf8).write(to: textFile)

        // Path validation rejects traversal, relative paths, non-images, and missing files.
        #expect(AutoThemeModel.validateWallpaperPath("relative/wall.png") == nil)
        #expect(AutoThemeModel.validateWallpaperPath("/tmp/../etc/wall.png") == nil)
        #expect(AutoThemeModel.validateWallpaperPath(textFile.path(percentEncoded: false)) == nil)
        #expect(
            AutoThemeModel.validateWallpaperPath(scratch.url.appending(path: "missing.png").path(percentEncoded: false))
                == nil)
        #expect(AutoThemeModel.validateWallpaperPath(lightImg.path(percentEncoded: false)) != nil)
        #expect(AutoThemeModel.validateWallpaperPath(darkImg.path(percentEncoded: false)) != nil)

        // Atomic JSON store roundtrip and corrupt fallback.
        let storeURL = scratch.url.appending(path: AutoThemeMetrics.storeFileName)
        let store = FileAutoThemeStore(fileURL: storeURL)
        #expect(!store.load().isEnabled)

        let savedConfig = AutoThemeConfig(
            isEnabled: true,
            mode: .solar,
            cityPreset: .london,
            lightStartMinute: 450,
            darkStartMinute: 1_170,
            lightWallpaperPath: lightImg.path(percentEncoded: false),
            darkWallpaperPath: darkImg.path(percentEncoded: false)
        )
        store.save(savedConfig)
        #expect(store.load() == savedConfig)

        try Data("bad-json{".utf8).write(to: storeURL, options: [.atomic])
        #expect(!store.load().isEnabled)

        // Controller never logs wallpaper file paths and arms timer ONLY when enabled.
        let memStore = InMemoryAutoThemeStore()
        let driver = RecordingAutoThemeDriver()
        let log = RecordingLogSink()
        let clock = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 6, day: 21, hour: 14, minute: 0)
        let controller = AutoThemeController(
            store: memStore,
            driver: driver,
            now: { clock.date },
            timeZone: { clock.tz },
            log: log
        )

        #expect(!controller.isEnabled)
        #expect(!driver.hasScheduleTimer)

        #expect(controller.setWallpaperPath(lightImg.path(percentEncoded: false), for: .light))
        #expect(controller.setWallpaperPath(darkImg.path(percentEncoded: false), for: .dark))
        #expect(controller.toggleEnabled())
        #expect(driver.hasScheduleTimer)
        #expect(driver.appliedWallpaperCount == 1)
        #expect(driver.lastAppliedWallpaperURL?.lastPathComponent == "SECRET_DAY_WALLPAPER.png")

        #expect(controller.applyNow(.dark))
        #expect(driver.appliedWallpaperCount == 2)
        #expect(driver.lastAppliedWallpaperURL?.lastPathComponent == "SECRET_NIGHT_WALLPAPER.heic")

        // Turning scheduling off disarms the timer immediately.
        #expect(!controller.toggleEnabled())
        #expect(!driver.hasScheduleTimer)

        // Verify zero file path leakage across all log lines.
        #expect(log.lines.contains { $0.contains("auto_theme") && $0.contains("hasWallpapers=2") })
        for line in log.lines {
            #expect(!line.contains("SECRET_DAY_WALLPAPER"))
            #expect(!line.contains("SECRET_NIGHT_WALLPAPER"))
            #expect(!line.contains(scratch.url.path(percentEncoded: false)))
        }
    }

    @Test func liveDriverZeroPanelWhileHiddenZeroTimerWhileOffAndPanelProperties() throws {
        let visible = NSRect(x: 0, y: 0, width: 1440, height: 900)
        let liveDriver = LiveAutoThemeDriver(
            screenFrameProvider: { visible },
            ordersOnScreen: false,
            appliesSystemWallpaper: false,
            startsTimer: false
        )
        defer { liveDriver.tearDown() }

        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasScheduleTimer)

        let model = AutoThemeModel(config: AutoThemeConfig(isEnabled: true, mode: .solar, cityPreset: .istanbul))
        let summer = Self.dateIn(timeZoneID: "Europe/Istanbul", year: 2026, month: 6, day: 21, hour: 13, minute: 0)
        liveDriver.showOrUpdate(snapshot: model.snapshot(isShown: true, now: summer.date, timeZone: summer.tz))

        let panel = try #require(liveDriver.panel)
        #expect(liveDriver.isShown)
        #expect(panel.renderedBadgeText == "Daytime")
        #expect(panel.renderedScheduleText.contains("Sunrise"))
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

        liveDriver.hide()
        #expect(liveDriver.panel == nil)
        #expect(!liveDriver.isShown)
        #expect(!liveDriver.hasScheduleTimer)
    }

    @Test func appDelegateWiresAutoThemeCommandsMenuAndShutdownCleanup() throws {
        let scratch = Scratch("auto-theme-delegate")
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

        let switcher = try #require(delegate.autoTheme)
        #expect(!switcher.isShown)
        #expect(!switcher.isEnabled)
        #expect(!delegate.model.isAutoThemeVisible)
        #expect(!delegate.model.isAutoThemeEnabled)

        // Toggle HUD and scheduling via Flash commands.
        delegate.runFlashCommand("auto_theme")
        #expect(switcher.isShown)
        #expect(delegate.model.isAutoThemeVisible)

        delegate.runFlashCommand("auto_theme_toggle")
        #expect(switcher.isEnabled)
        #expect(delegate.model.isAutoThemeEnabled)

        delegate.runFlashCommand("auto_theme_apply_light")
        #expect(switcher.model.lastAppliedAppearance == .light)

        delegate.runFlashCommand("auto_theme_apply_dark")
        #expect(switcher.model.lastAppliedAppearance == .dark)

        // Toggle off via menu action.
        delegate.menuActions.toggleAutoThemePanel()
        #expect(!switcher.isShown)
        delegate.menuActions.toggleAutoThemeSchedule()
        #expect(!switcher.isEnabled)

        // Shutdown cleans up timers, panel, and references cleanly.
        delegate.shutdown()
        #expect(delegate.autoTheme == nil)
        #expect(!delegate.model.isAutoThemeVisible)
        #expect(!delegate.model.isAutoThemeEnabled)
    }
}
