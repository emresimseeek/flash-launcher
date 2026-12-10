import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite struct ContactsTests {
    @Test func constantsMatchHeader() {
        #expect(Core.Features.contacts.rawValue == UInt64(FLASH_CONFIG_FLAG_CONTACTS))
        #expect(Core.Features.contacts.rawValue == (UInt64(1) << 62))
        #expect(SearchScope.contacts.rawValue == FLASH_SCOPE_CONTACTS.rawValue)
        #expect(SearchScope.contacts.rawValue == 41)
        #expect(FLASH_RECORD_KIND_CONTACT.rawValue == 44)
        #expect(FLASH_PLUGIN_CONTACTS == 53)
        #expect(ContactValueKind.email.rawValue == UInt32(FLASH_CONTACT_VALUE_EMAIL))
        #expect(ContactValueKind.phone.rawValue == UInt32(FLASH_CONTACT_VALUE_PHONE))
        #expect(CoreLimits.contactMaxValues == Int(FLASH_CONTACT_MAX_VALUES))
        #expect(CoreLimits.contactMaxTextBytes == Int(FLASH_CONTACT_MAX_TEXT_BYTES))
        #expect(CoreLimits.contactMaxTokenBytes == Int(FLASH_CONTACT_MAX_TOKEN_BYTES))
        #expect(MemoryLayout<FlashContactRecord>.stride == 104)
    }

    @Test func setContactsSearchActivateAndClearRoundTrip() async throws {
        let dir = testDataDirectory("contacts-roundtrip")
        let events = EventLog()
        let core = try Core(dataDirectory: dir, features: [.contacts]) { events.record($0) }
        try core.setSetting("contacts.enabled", "true")

        try core.setContacts([
            ContactRecord(
                token: "c1.e0",
                name: "Ada Lovelace",
                organization: "Analytical",
                nickname: "Ada",
                value: "ada@example.com",
                label: "Work",
                valueKind: .email
            ),
            ContactRecord(
                token: "c1.p0",
                name: "Ada Lovelace",
                value: "+1 (555) 123-4567",
                label: "Mobile",
                valueKind: .phone
            ),
        ])
        try await events.stale()

        let queryNo = try core.search("555123", scope: .contacts)
        let block = try await events.block(queryNo)
        #expect(block.count == 1)
        let row = try block.record(at: 0)
        #expect(row.kind == UInt16(FLASH_RECORD_KIND_CONTACT.rawValue))
        #expect(row.title == "Ada Lovelace")
        #expect(row.subtitle == "+1 (555) 123-4567 \u{00B7} Mobile")
        #expect(row.iconKey == "contacts.phone")

        let copyAction = try core.activate(
            queryNo: queryNo, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(copyAction == .copyText("+1 (555) 123-4567"))
        let callAction = try core.activate(
            queryNo: queryNo, blockNo: block.blockNo, row: 0, pick: .alternate)
        #expect(callAction == .openURL("tel:+15551234567"))
        let facetimeAction = try core.activate(
            queryNo: queryNo, blockNo: block.blockNo, row: 0, pick: .action3)
        #expect(facetimeAction == .openURL("facetime:+15551234567"))

        try core.setContacts([])
        try await events.stale()
        let qEmpty = try core.search("", scope: .contacts)
        let bEmpty = try await events.block(qEmpty)
        #expect(bEmpty.count == 0)

        #expect(throws: FlashError.self) {
            try core.setContacts([
                ContactRecord(token: "BAD", name: "Ada", value: "ada@example.com", valueKind: .email)
            ])
        }
    }
}
