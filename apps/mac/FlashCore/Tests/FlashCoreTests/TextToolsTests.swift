import Foundation
import Testing

@testable import FlashCore

@Suite struct TextToolsTests {
    private func makeFullCore(_ name: String) throws -> Core {
        try Core(
            dataDirectory: heldDirectory(name),
            features: [
                .snippetTemplates, .textRecords, .snippetExpansionModes,
                .arguments, .clipTools, .qrDecode, .qrCodes,
            ],
            randomKey: Array(repeating: 7, count: 32)
        ) { _ in }
    }

    @Test func putSnippetQuicklinkAndArgumentsRoundTrip() throws {
        let core = try makeFullCore("tt-records")
        let sid = try core.putSnippet(
            SnippetInput(
                name: "Greet", keyword: "!hi", text: "Hello {argument name=\"Who\" default=\"world\"}",
                tags: "work, greet"))
        let snippets = try core.snippets()
        #expect(snippets.contains { $0.id == sid && $0.tags == "work, greet" })

        let args = try core.itemArguments(itemKey: "snippets:\(sid)")
        #expect(args.count == 1)
        #expect(args[0].name == "Who")
        #expect(args[0].defaultValue == "world")

        let rendered = try core.renderSnippet(
            "Hello {argument name=\"Who\" default=\"world\"}",
            request: SnippetRenderRequest(argumentValues: ["Alex"]))
        #expect(rendered.text == "Hello Alex")

        try core.appsSync([
            AppRecord(
                stableID: "com.apple.Safari", name: "Safari", launch: "/Applications/Safari.app")
        ])
        let qid = try core.putQuicklink(
            QuicklinkInput(
                name: "Docs", link: "https://example.com/{argument name=\"Page\"}",
                openWith: "com.apple.Safari", tags: "dev"))
        let links = try core.quicklinks()
        #expect(links.contains { $0.id == qid && $0.tags == "dev" && $0.openWith == "com.apple.Safari" })

        let target = try core.linkTarget("https://example.com/{argument name=\"Page\"}")
        #expect(target.kind == .url)
        #expect(target.target == "https:")

        let qRendered = try core.renderQuicklink(
            id: qid, request: SnippetRenderRequest(argumentValues: ["guide"]))
        #expect(qRendered.link == "https://example.com/guide")
        #expect(qRendered.launch == "/Applications/Safari.app")
    }

    @Test func clipTitleRecentWindowsAndQrEncode() throws {
        let core = try makeFullCore("tt-clip-qr")
        try core.clipboardChanged(.text("hello world"))
        try core.flush(timeout: .seconds(5))
        let windows = try core.clipRecentWindows()
        #expect(!windows.isEmpty)
        let deleted = try core.deleteRecentClips(withinMs: windows.last!.withinMs)
        #expect(deleted == 1)

        let qr = try QRCode.encode("https://example.com")
        #expect(qr.version >= 1)
        #expect(qr.size == qr.version * 4 + 17)
        #expect(qr.modules.count == qr.size * qr.size)
    }

    @Test func importExportAndRestoreBackup() throws {
        let core = try makeFullCore("tt-import-export")
        let json = Data(
            #"[{"name":"Thanks","keyword":"!thx","text":"Thank you!"}]"#.utf8)
        let preview = try core.previewImport(
            source: .file, files: [ImportFile(name: "raycast.json", bytes: json)])
        #expect(preview.counts.added == 1)
        #expect(preview.items.count == 1)

        let applied = try core.applyImport(
            source: .file, files: [ImportFile(name: "raycast.json", bytes: json)])
        #expect(applied.counts.added == 1)

        let exported = try core.export(.backup)
        #expect(exported.fileName.hasSuffix(".json"))
        #expect(exported.bytes.contains("Thank you!"))

        let restored = try core.restoreBackup(Data(exported.bytes.utf8))
        #expect(restored.added >= 1)
    }
}
