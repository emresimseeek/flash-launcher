import FlashCore
import FlashKit
import Foundation
import Testing

@Suite("LocaleFeed")
@MainActor
struct LocaleFeedTests {
    @Test func localeIsSentAtStart() {
        let core = FakeCore()
        let center = NotificationCenter()
        let feed = LocaleFeed(
            core: core,
            notificationCenter: center,
            source: { LocaleSnapshot(timeZoneIdentifier: "Europe/Istanbul", hourCycle: .zeroToTwentyThree) }
        )
        feed.start()
        defer { feed.stop() }
        #expect(core.localeCalls.count == 1)
        #expect(core.localeCalls[0].timeZone == "Europe/Istanbul")
        #expect(core.localeCalls[0].hourCycle == .twentyFour)
    }

    @Test func aZoneChangeSendsTheNewZone() {
        let core = FakeCore()
        let center = NotificationCenter()
        var current = LocaleSnapshot(timeZoneIdentifier: "Europe/Istanbul", hourCycle: .zeroToTwentyThree)
        let feed = LocaleFeed(core: core, notificationCenter: center, source: { current })
        feed.start()
        defer { feed.stop() }

        current = LocaleSnapshot(timeZoneIdentifier: "Asia/Tokyo", hourCycle: .oneToTwelve)
        center.post(name: .NSSystemTimeZoneDidChange, object: nil)

        #expect(core.localeCalls.count == 2)
        #expect(core.localeCalls[1].timeZone == "Asia/Tokyo")
        #expect(core.localeCalls[1].hourCycle == .twelve)
    }

    @Test func hourCycleMapsAllFourCycles() {
        #expect(LocaleFeed.mapHourCycle(.oneToTwelve) == .twelve)
        #expect(LocaleFeed.mapHourCycle(.zeroToEleven) == .twelve)
        #expect(LocaleFeed.mapHourCycle(.oneToTwentyFour) == .twentyFour)
        #expect(LocaleFeed.mapHourCycle(.zeroToTwentyThree) == .twentyFour)
    }

    @Test func noLocaleLineNamesTheZone() {
        let core = FakeCore()
        let center = NotificationCenter()
        let log = RecordingLogSink()
        let feed = LocaleFeed(
            core: core,
            notificationCenter: center,
            log: log,
            source: { LocaleSnapshot(timeZoneIdentifier: "America/Los_Angeles", hourCycle: .oneToTwelve) }
        )
        feed.start()
        defer { feed.stop() }
        #expect(log.lines.count == 1)
        for line in log.lines {
            #expect(!line.contains("America"))
            #expect(!line.contains("Los_Angeles"))
        }
    }
}
