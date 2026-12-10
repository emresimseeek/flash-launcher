import CFlash
import Foundation
import Testing

@testable import FlashCore

@Suite("Web Panel Wrapper")
struct WebPanelTests {
    @Test func webCheckActionsHistoryAndQuicklinkRoundTrip() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-web-wrapper-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        #expect(MemoryLayout<FlashWebCheck>.size == 24)
        #expect(MemoryLayout<FlashWebVisit>.size == 40)
        #expect(MemoryLayout<FlashQuicklinkInput>.size == 88)

        let core = try Core(dataDirectory: dir, features: [.webPanel]) { _ in }

        let https = try core.webCheck("https://developer.mozilla.org/en-US/docs")
        #expect(https.target == .panel)
        #expect(https.flags.isEmpty)
        #expect(https.host == "developer.mozilla.org")
        #expect(https.keepMs == 120_000)

        let local = try core.webCheck("http://127.0.0.1:8080/page")
        #expect(local.target == .panel)
        #expect(local.flags.contains(.notSecure))
        #expect(local.host == "127.0.0.1")

        let mail = try core.webCheck("mailto:user@example.com")
        #expect(mail.target == .os)
        #expect(mail.keepMs == 0)

        let bad = try core.webCheck("javascript:alert(1)")
        #expect(bad.target == .refused)

        let actions = try core.webActions(state: [.canGoBack, .canGoForward])
        #expect(actions.count == 6)
        #expect(actions[0].kind == .openInBrowser)
        #expect(actions[0].footer == "Open in Browser")
        #expect(actions[1].kind == .webBack)
        #expect(actions[1].shortcut?.key == .bracketLeft)

        try core.webVisit(url: "https://example.com/a", title: "Example A")
        try core.webVisit(url: "https://example.com/a", title: "Example A2", flags: [.titleOnly])
        try core.flush(timeout: .seconds(5))

        let removed = try core.webHistoryClear()
        #expect(removed == 1)

        #expect(throws: FlashError.self) {
            try core.webHistoryDelete(id: 999)
        }

        let qlId = try core.putQuicklink(
            QuicklinkInput(
                name: "MDN",
                link: "https://developer.mozilla.org/?q={query}",
                opensInFlash: true
            )
        )
        let saved = try core.quicklinks().first { $0.id == qlId }
        #expect(saved?.opensInFlash == true)
    }
}
