import FlashCore
import Testing

@Suite("TextInput")
struct TextInputTests {
    @Test func setClearAndSearchTextScope() async throws {
        let dir = testDataDirectory("text-wrapper-basic")
        let log = EventLog()
        let core = try Core(dataDirectory: dir, features: .selectedText) { event in
            log.record(event)
        }
        try core.setTextInput("hello world", source: .selection)
        let q = try core.search("snake", scope: .text)
        let block = try #require(
            try await log.next { event -> ResultBlock? in
                guard case .results(let b) = event, b.queryNo == q else { return nil }
                return b
            }
        )
        #expect(block.count >= 1)
        let row = try block.record(at: 0)
        #expect(row.title == "snake_case")
        #expect(row.subtitle == "hello_world")
        let action = try core.activate(queryNo: block.queryNo, blockNo: block.blockNo, row: 0, pick: .primary)
        #expect(action == .pasteText("hello_world"))

        try core.clearTextInput()
        let q2 = try core.search("", scope: .text)
        let empty = try #require(
            try await log.next { event -> ResultBlock? in
                guard case .results(let b) = event, b.queryNo == q2 else { return nil }
                return b
            }
        )
        #expect(empty.count == 0)
    }
}
