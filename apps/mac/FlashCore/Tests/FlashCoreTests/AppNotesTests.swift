import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct AppNotesTests {
    @Test func constantsAndLayoutMatchHeader() {
        #expect(Core.Features.appNotes.rawValue == 0)
        #expect(Core.Features.appNotes.flags2 == UInt64(FLASH_CONFIG_FLAG2_APP_NOTES))
        #expect(Core.Features.appNotes.flags2 == 2)
        #expect(Core.Features.appNoteCreate.rawValue == 0)
        #expect(Core.Features.appNoteCreate.flags2 == UInt64(FLASH_CONFIG_FLAG2_APP_NOTE_CREATE))
        #expect(Core.Features.appNoteCreate.flags2 == 4)
        #expect(SearchScope.appNotes.rawValue == FLASH_SCOPE_APP_NOTES.rawValue)
        #expect(SearchScope.appNotes.rawValue == 44)
        #expect(SearchScope.appNoteCreate.rawValue == FLASH_SCOPE_APP_NOTE_CREATE.rawValue)
        #expect(SearchScope.appNoteCreate.rawValue == 45)
        #expect(FLASH_RECORD_KIND_APP_NOTE.rawValue == 46)
        #expect(FLASH_PLUGIN_APP_NOTES == 56)
        #expect(FLASH_PLUGIN_APP_NOTES_TAIL == 57)
        #expect(CoreLimits.appNoteMaxCount == Int(FLASH_APP_NOTE_MAX_COUNT))
        #expect(CoreLimits.appNoteMaxTextBytes == Int(FLASH_APP_NOTE_MAX_TEXT_BYTES))
        #expect(CoreLimits.appNoteMaxListBytes == Int(FLASH_APP_NOTE_MAX_LIST_BYTES))
        #expect(CoreLimits.appNoteMaxTokenBytes == Int(FLASH_APP_NOTE_MAX_TOKEN_BYTES))
        #expect(CoreLimits.appNoteMaxDayDistance == Int(FLASH_APP_NOTE_MAX_DAY_DISTANCE))
        #expect(MemoryLayout<FlashAppNoteRecord>.stride == 56)
        #expect(MemoryLayout<FlashAppNoteFeed>.stride == 56)
    }

    @Test func createBitWithoutNotesBitFailsInit() throws {
        let dir = testDataDirectory("app-notes-invalid-bits")
        do {
            _ = try Core(dataDirectory: dir, features: [.appNoteCreate]) { _ in }
            Issue.record("expected invalidArgument when appNoteCreate is set without appNotes")
        } catch {
            #expect(error.kind == .invalidArgument)
        }
    }

    @Test func setAppNotesSearchActivateAndClearRoundTrip() async throws {
        let dir = testDataDirectory("app-notes-roundtrip")
        let events = EventLog()
        let core = try Core(
            dataDirectory: dir,
            features: [.appNotes, .appNoteCreate]
        ) { events.record($0) }
        try core.setSetting("app_notes.enabled", "true")

        try core.setAppNotes(.empty)
        try core.setAppNotes(
            AppNoteFeed(
                todayLocalDay: 20_500,
                nowLocalMinute: 720,
                defaultFolder: "Inbox",
                records: [
                    AppNoteRecord(
                        token: "n.2",
                        title: "Yesterday draft",
                        folder: "Archive",
                        modifiedLocalDay: 20_499,
                        modifiedLocalMinute: 600,
                        isLocked: false
                    ),
                    AppNoteRecord(
                        token: "n.1",
                        title: "Locked idea",
                        folder: "Vault",
                        modifiedLocalDay: 20_500,
                        modifiedLocalMinute: 900,
                        isLocked: true
                    ),
                ]
            ))
        try await events.stale()

        let qBrowse = try core.search("", scope: .appNotes)
        let bBrowse = try await events.block(qBrowse)
        try #require(bBrowse.count == 2)
        let r0 = try bBrowse.record(at: 0)
        #expect(r0.title == "Locked idea")
        #expect(r0.subtitle == "Vault \u{00B7} Today 15:00 \u{00B7} Locked")
        #expect(r0.iconKey == "app_notes.locked")

        let qTyped = try core.search("idea", scope: .appNotes)
        let bTyped = try await events.block(qTyped)
        try #require(bTyped.count == 2)
        #expect(
            try core.activate(queryNo: qTyped, blockNo: bTyped.blockNo, row: 0, pick: .primary)
                == .showAppNote(token: "n.1"))
        #expect(
            try core.activate(queryNo: qTyped, blockNo: bTyped.blockNo, row: 0, pick: .alternate)
                == .copyText("Locked idea"))
        #expect(
            try core.activate(queryNo: qTyped, blockNo: bTyped.blockNo, row: 1, pick: .primary)
                == .createAppNote(text: "idea"))

        try core.setAppNotes(.empty)
        try await events.stale()
        let qAfter = try core.search("", scope: .appNotes)
        let bAfter = try await events.block(qAfter)
        #expect(bAfter.count == 0)

        do {
            try core.setAppNotes(
                AppNoteFeed(
                    todayLocalDay: 20_500,
                    nowLocalMinute: 720,
                    defaultFolder: "Notes",
                    records: [AppNoteRecord(token: "BAD", title: "x")]
                ))
            Issue.record("expected invalidArgument for uppercase token")
        } catch {
            #expect(error.kind == .invalidArgument)
        }
    }
}
