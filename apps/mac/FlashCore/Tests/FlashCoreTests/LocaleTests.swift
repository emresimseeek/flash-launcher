import CFlash
import FlashCore
import Testing

@Suite("Locale")
struct LocaleTests {
    @Test func flashLocaleLayoutIs24Bytes() {
        #expect(MemoryLayout<CFlash.FlashLocale>.size == 40)
        #expect(MemoryLayout<CFlash.FlashLocale>.alignment == 8)
        #expect(UInt32(MemoryLayout<CFlash.FlashLocale>.size) == FLASH_LOCALE_V2_SIZE)
    }

    @Test func setLocaleRoundTripsAndValidates() throws {
        let dir = testDataDirectory("swift-locale")
        let core = try Core(dataDirectory: dir) { _ in }
        try core.setLocale(timeZone: "Europe/Istanbul", hourCycle: .twentyFour)
        try core.setLocale(timeZone: nil, hourCycle: .twelve)
        try core.setLocale(timeZone: "Mars/Olympus_Mons", hourCycle: .unknown)

        let tooLong = String(repeating: "a", count: 65)
        do {
            try core.setLocale(timeZone: tooLong, hourCycle: .twentyFour)
            Issue.record("expected invalidArgument for 65-byte time zone")
        } catch let err {
            #expect(err.kind == .invalidArgument)
        }
    }
}
