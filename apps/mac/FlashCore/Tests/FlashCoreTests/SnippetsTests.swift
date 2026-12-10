import CFlash
import Foundation
import Testing

@testable import FlashCore

private let mail = "someone@example.com"

/// A core with the six apps synced and the mail snippet added.
private func snippetsCore(_ name: String) throws -> (Core, EventLog) {
    let (core, log, _) = try commandsCore(name)
    try core.addSnippet(name: "Mail address", keyword: "@@mail", text: mail)
    return (core, log)
}

/// Every decision while typing `text`, one character at a time.
private func type(_ core: Core, _ text: String) throws -> [KeyDecision] {
    try text.unicodeScalars.map { try core.keyTyped(.character($0)) }
}

/// The expansions among the decisions of `text`.
private func expansions(_ core: Core, _ text: String) throws -> [KeyDecision] {
    try type(core, text).filter { $0 != .none }
}

private func rawKey(_ core: Core, _ kind: UInt32, _ ch: UInt32, _ decision: UnsafeMutablePointer<FlashKeyDecision>?)
    -> UInt32
{
    var error: UnsafeMutablePointer<CFlash.FlashError>?
    let status = UInt32(flash_key_typed(core.handle, kind, ch, decision, &error))
    flash_error_free(error)
    return status
}

private let invalidArgument = FlashErrorKind.invalidArgument.rawValue

@Suite struct SnippetsTests {
    @Test func aSnippetLivesItsWholeLife() throws {
        let (core, _, _) = try commandsCore("snippets-crud")
        let first = try core.addSnippet(name: "Mail address", keyword: "@@mail", text: mail)
        let second = try core.addSnippet(name: "İmza", keyword: ";imza", text: "Saygılarımla,\nAlex")
        try core.flush(timeout: .seconds(5))
        #expect(
            try core.snippets() == [
                Snippet(id: first, name: "Mail address", keyword: "@@mail", text: mail, isDisabled: false),
                Snippet(id: second, name: "İmza", keyword: ";imza", text: "Saygılarımla,\nAlex", isDisabled: false),
            ])
        try core.updateSnippet(id: first, name: "Mail", keyword: "@@mail", text: mail)
        #expect(try core.snippets().first?.name == "Mail")
        try core.removeSnippet(id: first)
        #expect(try core.snippets().map(\.id) == [second])
        let gone = #expect(throws: FlashError.self) { try core.removeSnippet(id: first) }
        #expect(gone?.kind == .notFound)
        #expect(try core.addSnippet(name: "Again", keyword: ";again", text: "x") > second)
    }

    @Test func mailExpandsOnItsSixthKey() throws {
        let (core, _) = try snippetsCore("snippets-mail")
        let decisions = try type(core, "@@mail")
        #expect(Array(decisions.prefix(5)) == Array(repeating: .none, count: 5))
        #expect(decisions[5] == .expand(erase: 6, text: mail, mode: .type))
    }

    @Test func conflictingKeywordsAreRefusedAndSuffixesAllowed() throws {
        let (core, _) = try snippetsCore("snippets-conflicts")
        for bad in ["@@m", "x@@mailx"] {
            let refused = #expect(throws: FlashError.self) {
                try core.addSnippet(name: "Bad", keyword: bad, text: "x")
            }
            #expect(refused?.kind == .invalidArgument)
        }
        try core.addSnippet(name: "Team mail", keyword: "x@@mail", text: "team@example.com")
        #expect(try expansions(core, "x@@mail") == [.expand(erase: 7, text: "team@example.com", mode: .type)])
        _ = try core.keyTyped(.other)
        #expect(try expansions(core, "y@@mail") == [.expand(erase: 6, text: mail, mode: .type)])
    }

    @Test func backspaceCorrectsATypo() throws {
        let (core, _) = try snippetsCore("snippets-corrections")
        _ = try type(core, "@@maxx")
        #expect(try core.keyTyped(.backspace) == .none)
        #expect(try core.keyTyped(.backspace) == .none)
        #expect(try expansions(core, "il").count == 1)
    }

    @Test func enterAndOtherResetTheBuffer() throws {
        let (core, _) = try snippetsCore("snippets-resets")
        for reset in [KeyEvent.other, .enter] {
            _ = try core.keyTyped(.other)
            _ = try type(core, "@@ma")
            #expect(try core.keyTyped(reset) == .none)
            #expect(try expansions(core, "il").isEmpty)
        }
    }

    @Test func theModeFollowsBreaksLengthAndTheThreshold() throws {
        let (core, _) = try snippetsCore("snippets-modes")
        try core.addSnippet(name: "Lines", keyword: ";nl", text: "a\nb")
        try core.addSnippet(name: "Short", keyword: ";s99", text: String(repeating: "x", count: 99))
        try core.addSnippet(name: "Long", keyword: ";l100", text: String(repeating: "y", count: 100))
        func mode(_ keyword: String) throws -> ExpandMode? {
            _ = try core.keyTyped(.other)
            guard case .expand(_, _, let mode) = try expansions(core, keyword).first else { return nil }
            return mode
        }
        #expect(try mode(";nl") == .paste)
        #expect(try mode(";s99") == .type)
        #expect(try mode(";l100") == .paste)
        try core.setSetting("snippets.paste_threshold", "200")
        #expect(try mode(";l100") == .type)
    }

    @Test func theCoreIgnoresItsOwnEcho() throws {
        let (core, _) = try snippetsCore("snippets-echo")
        try core.addSnippet(name: "Loop", keyword: ";loop", text: "a;loop")
        #expect(try expansions(core, ";loop") == [.expand(erase: 5, text: "a;loop", mode: .type)])
        for _ in 0..<5 {
            #expect(try core.keyTyped(.backspace) == .none)
        }
        #expect(try expansions(core, "a;loop").isEmpty)
        #expect(try expansions(core, ";loop").count == 1)
    }

    @Test func rootSearchFindsAndPastesASnippet() async throws {
        let (core, log) = try snippetsCore("snippets-root")
        let (n, found) = try await rows(core, log, "mail address")
        #expect(found.first?.kind == UInt16(FLASH_RECORD_KIND_SNIPPET.rawValue))
        #expect(found.first?.title == "Mail address")
        #expect(try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0) == .pasteText(mail))
        #expect(
            try core.activate(queryNo: n.queryNo, blockNo: n.blockNo, row: 0, pick: .alternate) == .copyText(mail))
    }

    @Test func badRawKeysAreInvalidAndResetTheDecision() throws {
        let (core, _) = try snippetsCore("snippets-raw")
        var decision = FlashKeyDecision(
            kind: 9, erase: 9, cursor_back: 9, mode: 9, text: FlashStr(ptr: nil, len: 9))
        for (kind, ch) in [
            (UInt32(0), UInt32(0)), (5, 0), (FLASH_KEY_KIND_CHAR.rawValue, 0xD800),
            (FLASH_KEY_KIND_BACKSPACE.rawValue, 65),
        ] {
            decision.kind = 9
            decision.text.len = 9
            #expect(rawKey(core, kind, ch, &decision) == invalidArgument)
            #expect(decision.kind == FLASH_DECISION_KIND_NONE.rawValue)
            #expect(decision.text.len == 0)
        }
        #expect(rawKey(core, FLASH_KEY_KIND_CHAR.rawValue, 97, nil) == invalidArgument)
    }

    @Test func theBorrowedTextOutlivesItsSnippetUntilTheNextKey() throws {
        let (core, _, _) = try commandsCore("snippets-borrow")
        // Paste mode (two lines): no echo holds the text, only the core's pin.
        let id = try core.addSnippet(name: "Two lines", keyword: ";two", text: "line one\nline two")
        var decision = FlashKeyDecision()
        for scalar in ";tw".unicodeScalars {
            #expect(rawKey(core, FLASH_KEY_KIND_CHAR.rawValue, scalar.value, &decision) == 0)
        }
        #expect(rawKey(core, FLASH_KEY_KIND_CHAR.rawValue, UInt32(("o" as Unicode.Scalar).value), &decision) == 0)
        #expect(decision.kind == FLASH_DECISION_KIND_EXPAND.rawValue)
        #expect(decision.mode == FLASH_EXPAND_MODE_PASTE.rawValue)
        try core.removeSnippet(id: id)
        try core.addSnippet(name: "Other", keyword: ";oth", text: "something else entirely")
        #expect(string(decision.text) == "line one\nline two")
        var next = FlashKeyDecision()
        #expect(rawKey(core, FLASH_KEY_KIND_BACKSPACE.rawValue, 0, &next) == 0)
        #expect(next.kind == FLASH_DECISION_KIND_NONE.rawValue)
    }

    @Test func snippetTemplatesRoundTripAndRefusals() async throws {
        let dir = Scratch("swift-snippet-templates")
        let key: [UInt8] = [
            0x10, 0x21, 0x32, 0x43, 0x54, 0x65, 0x76, 0x87, 0x98, 0xa9, 0xba, 0xcb, 0xdc, 0xed, 0xfe, 0x0f,
            0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x01,
        ]
        let core = try Core(
            dataDirectory: dir.url, features: [.snippetTemplates], randomKey: key
        ) { _ in }
        try core.testSetClock(unixMs: 4_102_444_800_000)
        try core.addSnippet(name: "Date Note", keyword: ";dt", text: "Ayşe {date}[{cursor}]")

        var decisions: [KeyDecision] = []
        for s in ";dt".unicodeScalars {
            let d = try core.keyTyped(.character(s))
            if d != .none { decisions.append(d) }
        }
        #expect(decisions == [.expandTemplate(erase: 3, template: "Ayşe {date}[{cursor}]")])

        let rendered = try core.renderSnippet("Ayşe {date}[{cursor}]")
        #expect(rendered.text == "Ayşe 1 Jan 2100[]")
        #expect(rendered.mode == ExpandMode.type)
        #expect(String(rendered.text[..<rendered.cursorAt]) == "Ayşe 1 Jan 2100[")
        #expect(String(rendered.text[rendered.cursorAt...]) == "]")

        let badReq = SnippetRenderRequest(utcOffsetSeconds: 86_400)
        #expect(throws: FlashError.self) {
            _ = try core.renderSnippet("{date}", request: badReq)
        }

        // Cursor inside an extended grapheme cluster rounds down to the cluster start rather than throwing.
        let crlf = try core.renderSnippet("a\r{cursor}\nb")
        #expect(crlf.text == "a\r\nb")
        #expect(String(crlf.text[..<crlf.cursorAt]) == "a")
        #expect(String(crlf.text[crlf.cursorAt...]) == "\r\nb")

        let combining = try core.renderSnippet("e{cursor}\u{0301}x")
        #expect(combining.text == "e\u{0301}x")
        #expect(combining.cursorAt == combining.text.startIndex)
    }
}
