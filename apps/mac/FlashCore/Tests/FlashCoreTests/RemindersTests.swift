import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct RemindersTests {
    @Test func constantsAndLayoutMatchHeader() {
        #expect(Core.Features.reminders.rawValue == 0)
        #expect(Core.Features.reminders.flags2 == UInt64(FLASH_CONFIG_FLAG2_REMINDERS))
        #expect(Core.Features.reminders.flags2 == 1)
        #expect(SearchScope.reminders.rawValue == FLASH_SCOPE_REMINDERS.rawValue)
        #expect(SearchScope.reminders.rawValue == 42)
        #expect(SearchScope.reminderAdd.rawValue == FLASH_SCOPE_REMINDER_ADD.rawValue)
        #expect(SearchScope.reminderAdd.rawValue == 43)
        #expect(FLASH_RECORD_KIND_REMINDER.rawValue == 45)
        #expect(FLASH_PLUGIN_REMINDERS == 54)
        #expect(FLASH_PLUGIN_REMINDERS_TAIL == 55)
        #expect(CoreLimits.reminderMaxCount == Int(FLASH_REMINDER_MAX_COUNT))
        #expect(CoreLimits.reminderMaxTitleBytes == Int(FLASH_REMINDER_MAX_TITLE_BYTES))
        #expect(CoreLimits.reminderMaxListBytes == Int(FLASH_REMINDER_MAX_LIST_BYTES))
        #expect(CoreLimits.reminderMaxTokenBytes == Int(FLASH_REMINDER_MAX_TOKEN_BYTES))
        #expect(CoreLimits.reminderMaxDayDistance == Int(FLASH_REMINDER_MAX_DAY_DISTANCE))
        #expect(CoreLimits.noLocalDay == Int32.min)
        #expect(CoreLimits.noLocalMinute == UInt16(FLASH_NO_LOCAL_MINUTE))
        #expect(MemoryLayout<FlashConfig>.size == 120)
        #expect(MemoryLayout<FlashConfig>.offset(of: \.flags2) == 112)
        #expect(MemoryLayout<FlashReminderRecord>.stride == 56)
        #expect(MemoryLayout<FlashReminderFeed>.stride == 56)
    }

    @Test func featuresAlgebraIncludesFlags2() {
        var combined: Core.Features = [.contacts, .reminders]
        #expect(!combined.isEmpty)
        #expect(combined.contains(.contacts))
        #expect(combined.contains(.reminders))
        #expect(combined != Core.Features.contacts)
        #expect(combined != Core.Features.reminders)

        let justReminders = combined.intersection(.reminders)
        #expect(justReminders == .reminders)
        #expect(!justReminders.isEmpty)

        let removed = combined.remove(.reminders)
        #expect(removed == .reminders)
        #expect(!combined.contains(.reminders))
        #expect(combined.contains(.contacts))
        #expect(combined.remove(.reminders) == nil)
    }

    @Test func legacyConfigSizesSucceedAndUnknownFlags2Refused() {
        for (size, flags2, wantStatus) in [
            (UInt32(56), UInt64(1) << 63, FLASH_STATUS_OK.rawValue),
            (UInt32(112), UInt64(1) << 63, FLASH_STATUS_OK.rawValue),
            (UInt32(120), UInt64(1) << 63, FLASH_STATUS_INVALID_ARGUMENT.rawValue),
        ] {
            let dir = testDataDirectory("reminders-cfg-\(size)-\(flags2 != 0 ? 1 : 0)")
            var path = dir.path(percentEncoded: false)
            var created: OpaquePointer?
            var err: UnsafeMutablePointer<CFlash.FlashError>?
            let st = path.withUTF8 { dirBytes in
                var cfg = FlashConfig()
                cfg.struct_size = size
                cfg.data_dir = FlashStr(ptr: dirBytes.baseAddress, len: dirBytes.count)
                cfg.decimal_separator = UInt32(UInt8(ascii: "."))
                cfg.flags2 = flags2
                return flash_core_new(&cfg, &created, &err)
            }
            #expect(st == wantStatus)
            if let err { flash_error_free(err) }
            if let created { flash_core_free(created) }
        }
    }

    @Test func setRemindersSearchActivateAndClearRoundTrip() async throws {
        let dir = testDataDirectory("reminders-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.reminders]) { events.record($0) }
        try core.setSetting("reminders.enabled", "true")

        try core.setReminders(
            ReminderFeed(
                todayLocalDay: 20_500,
                nowLocalMinute: 720,
                defaultList: "Inbox",
                records: [
                    ReminderRecord(
                        token: "r.2",
                        title: "Done milk",
                        listName: "Home",
                        dueLocalDay: 20_501,
                        dueLocalMinute: nil,
                        isCompleted: true
                    ),
                    ReminderRecord(
                        token: "r.1",
                        title: "Buy fresh milk",
                        listName: "Groceries",
                        dueLocalDay: 20_500,
                        dueLocalMinute: 900,
                        isCompleted: false
                    ),
                ]
            ))
        try await events.stale()

        let qBrowse = try core.search("", scope: .reminders)
        let bBrowse = try await events.block(qBrowse)
        #expect(bBrowse.count == 2)
        #expect(try bBrowse.record(at: 0).title == "Buy fresh milk")
        #expect(try bBrowse.record(at: 0).subtitle == "Groceries \u{00B7} Today 15:00")
        #expect(try bBrowse.record(at: 1).title == "Done milk")
        #expect(try bBrowse.record(at: 1).subtitle == "Home \u{00B7} Completed")

        let qMilk = try core.search("milk", scope: .reminders)
        let bMilk = try await events.block(qMilk)
        #expect(bMilk.count == 3)
        #expect(
            try core.activate(queryNo: qMilk, blockNo: bMilk.blockNo, row: 0, pick: .primary)
                == .reopenReminder(token: "r.2"))
        #expect(
            try core.activate(queryNo: qMilk, blockNo: bMilk.blockNo, row: 1, pick: .primary)
                == .completeReminder(token: "r.1"))
        #expect(
            try core.activate(queryNo: qMilk, blockNo: bMilk.blockNo, row: 2, pick: .primary)
                == .addReminder(title: "milk"))

        try core.setReminders(.empty)
        try await events.stale()
        let qEmpty = try core.search("", scope: .reminders)
        let bEmpty = try await events.block(qEmpty)
        #expect(bEmpty.count == 0)

        #expect(throws: FlashError.self) {
            try core.setReminders(
                ReminderFeed(
                    todayLocalDay: 20_500,
                    nowLocalMinute: 720,
                    defaultList: "Inbox",
                    records: [ReminderRecord(token: "BAD", title: "x", listName: "Inbox")]
                ))
        }
    }
}
