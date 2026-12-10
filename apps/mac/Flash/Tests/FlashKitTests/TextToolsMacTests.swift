import AppKit
import CoreImage
import FlashCore
import Foundation
import Testing

@testable import FlashKit

@Suite struct TextToolsMacTests {
    /// Generates a QR PNG using CoreImage `CIQRCodeGenerator` as an independent reference fixture.
    private func coreImageQRPNG(for text: String) -> Data? {
        guard let filter = CIFilter(name: "CIQRCodeGenerator") else { return nil }
        filter.setValue(Data(text.utf8), forKey: "inputMessage")
        filter.setValue("M", forKey: "inputCorrectionLevel")
        guard let output = filter.outputImage else { return nil }
        let scaled = output.transformed(by: CGAffineTransform(scaleX: 8, y: 8))
        let context = CIContext()
        guard let cg = context.createCGImage(scaled, from: scaled.extent) else { return nil }
        let rep = NSBitmapImageRep(cgImage: cg)
        return rep.representation(using: .png, properties: [:])
    }

    @Test func generatedCodesReadBackWithVision() async throws {
        // Test across all 40 QR versions (versions 1..=40, 3 payloads each = 120 codes) with Vision.
        // Byte-mode Level M capacities for versions 1..=40.
        let capacities = [
            14, 26, 42, 62, 84, 106, 122, 152, 180, 213,
            251, 287, 331, 362, 412, 450, 504, 560, 624, 666,
            711, 779, 857, 911, 997, 1059, 1125, 1190, 1264, 1370,
            1452, 1538, 1628, 1722, 1809, 1911, 1989, 2099, 2213, 2331,
        ]
        var seenVersions: Set<Int> = []
        var totalDecoded = 0
        for (idx, cap) in capacities.enumerated() {
            let prev = idx == 0 ? 0 : capacities[idx - 1]
            let lengths = [prev + 1, (prev + 1 + cap) / 2, cap]
            for (k, len) in lengths.enumerated() {
                let prefix = "v\(idx + 1)-\(k)-"
                let fillCount = max(0, len - prefix.utf8.count)
                let payload = prefix + String(repeating: "a", count: fillCount)
                let qr = try QRCode.encode(payload)
                seenVersions.insert(qr.version)
                let modulePx = qr.version == 40 ? 8 : 4
                let rendered = try #require(QRRenderer.render(qr, modulePixels: modulePx))
                let decoded = await QRDecoder.decode(imageData: rendered.png)
                #expect(decoded == [payload], "v\(qr.version) len=\(len)")
                totalDecoded += 1
            }
        }
        #expect(seenVersions.count == 40)
        #expect(totalDecoded == 120)
    }

    @Test func qrTextJoinsEveryPayload() async throws {
        let png = try #require(coreImageQRPNG(for: "https://flash.example/qr-fixture"))
        let decoded = await QRDecoder.decode(imageData: png)
        #expect(decoded == ["https://flash.example/qr-fixture"])
    }

    @MainActor
    @Test func theStripIsBuiltOnFirstUse() {
        let strip = ArgumentStripView(frame: .zero)
        #expect(!strip.hasBuiltControls)
        strip.configure(arguments: [])
        #expect(!strip.hasBuiltControls)

        strip.configure(arguments: [
            ArgumentSpec(name: "Repo", defaultValue: "flash", options: [], isRequired: true),
            ArgumentSpec(name: "Branch", defaultValue: "main", options: ["main", "dev"], isRequired: false),
        ])
        #expect(strip.hasBuiltControls)
        #expect(!strip.isHidden)
        #expect(strip.values() == ["flash", "main"])
        #expect(strip.isValid)
    }

    @MainActor
    @Test func editorAndQrViewAreBuiltOnFirstUse() {
        let editor = ClipEditorView(frame: .zero)
        #expect(!editor.hasBuiltEditor)
        editor.open(text: "draft clip", in: nil)
        #expect(editor.hasBuiltEditor)
        #expect(editor.editedText == "draft clip")

        let qrView = QRCodeView(frame: .zero)
        #expect(!qrView.hasBuiltView)
        #expect(qrView.show(text: "https://example.com"))
        #expect(qrView.hasBuiltView)
        #expect(qrView.currentPNG != nil)
    }

    @MainActor
    @Test func importExportModelNormalizesBinaryPlistAndRoundTrips() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-tt-mac-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(
            dataDirectory: dir,
            features: [.textRecords, .arguments, .clipTools, .qrCodes],
            randomKey: Array(repeating: 9, count: 32)
        ) { _ in }
        let model = ImportExportModel(core: core)

        // Binary plist normalization via PropertyListSerialization.
        let rawObj: [[String: String]] = [["shortcut": "omw", "phrase": "On my way!"]]
        let binary = try PropertyListSerialization.data(fromPropertyList: rawObj, format: .binary, options: 0)
        let xml = ImportExportModel.normalizePlistIfNeeded(binary, fileName: "Text Substitutions.plist")
        #expect(String(data: xml, encoding: .utf8)?.contains("On my way!") == true)

        model.previewFiles(source: .file, files: [ImportFile(name: "Text Substitutions.plist", bytes: binary)])
        #expect(model.pendingImport?.isMacTextReplacements == true)
        #expect(model.pendingImport?.preview.counts.added == 1)

        model.applyPendingImport()
        #expect(model.pendingImport == nil)
        #expect(model.errorMessage == nil)
        #expect(try core.snippetList().contains { $0.keyword == "omw" })

        let exported = try model.exportFile(.backup)
        #expect(exported.bytes.contains("On my way!"))
    }

    @Test func snippetRulesAllowEmptyKeyword() {
        #expect(SnippetRules.keywordError("") == nil)
        #expect(SnippetRules.keywordError("a") != nil)
        #expect(SnippetRules.keywordError("!hi") == nil)
    }

    @Test func tagTextRoundTripsCommaAndLineFeed() {
        #expect(TagText.toCore("work, greet , ") == "work\ngreet")
        #expect(TagText.toDisplay("work\ngreet") == "work, greet")
        #expect(TagText.toCore("") == "")
        #expect(TagText.toDisplay("") == "")
    }

    @MainActor
    @Test func pasteClipAsAndUnrecordedMarkTransientAndRestoreClipboard() throws {
        let clip = ClipPayload(kind: .text, text: "formatted", filePaths: [])
        let objs = try #require(
            clipObjectsAs(clip, format: "plain", markers: [ClipMarkers.transient, ClipMarkers.own], read: { _ in nil }))
        let item = try #require(objs.first as? NSPasteboardItem)
        let types = Set(item.types.map(\.rawValue))
        #expect(types.contains(ClipMarkers.transient))
        #expect(types.contains(ClipMarkers.own))

        let f = PasteFixture()
        f.poster.heldUntil = .zero

        #expect(f.paster.pasteClipAs(clip, format: "plain") == .started)
        #expect(f.pasteboard.restored.isEmpty)
        f.scheduler.advance(by: EventPaster.restoreDelay)
        #expect(f.pasteboard.restored.count == 1)

        #expect(f.paster.pasteClipUnrecorded(clip) == .started)
        f.scheduler.advance(by: EventPaster.restoreDelay)
        #expect(f.pasteboard.restored.count == 2)
    }

    @MainActor
    @Test func afterDelimiterKeepPasteModePostsTrailingKeySeparately() {
        final class RecordingExpansionPaster: ExpansionPasting {
            var pastedTexts: [String] = []
            func allowPost() -> Bool { true }
            func prepareTemporaryPaste() -> Bool { true }
            func paste(_ text: String, restore: Bool) -> PasteOutcome {
                pastedTexts.append(text)
                return .started
            }
            func paste(_ text: String, restore: Bool, afterPost: (@MainActor () -> Void)?) -> PasteOutcome {
                pastedTexts.append(text)
                afterPost?()
                return .started
            }
            func pasteKeyCode() -> UInt16 { 9 }
        }

        let lane = KeyLane()
        lane.canPostNow.store(true, ordering: .relaxed)
        lane.canListenNow.store(true, ordering: .relaxed)
        let poster = RecordingPoster()
        let injector = KeyInjector(poster: poster, lane: lane, sleep: { _ in })
        let paster = RecordingExpansionPaster()
        let performer = ExpansionPerformer(
            lane: lane, injector: injector,
            dispatch: ExpansionDispatch(
                enqueue: { $0() },
                renderEnqueue: { $0() },
                onMain: { work in MainActor.assumeIsolated { work() } },
                pasting: { paster },
                report: { _ in }))

        let token = lane.markPending()
        performer.submit(
            ExpansionRequest(
                erase: 4, text: "line1\nline2", mode: .paste, seenAt: 1, token: token,
                isTemplate: false, trailingKey: " "))
        #expect(paster.pastedTexts == ["line1\nline2"])
        let postedStrings = poster.posted.compactMap { event -> String? in
            guard event.down, let units = event.unicode else { return nil }
            return String(utf16CodeUnits: units, count: units.count)
        }
        #expect(postedStrings == [" "])
    }

    @MainActor
    @Test func clipRenameViewSavesAndCancelsInlineWithoutModalAlert() {
        let view = ClipRenameView(frame: .zero)
        #expect(!view.hasBuiltView)
        var saved: (String, String)?
        var cancelled = 0
        view.onSave = { id, title in saved = (id, title) }
        view.onCancel = { cancelled += 1 }

        view.open(clipID: "clip-42", currentTitle: "Old Title", in: nil)
        #expect(view.hasBuiltView)
        #expect(!view.isHidden)
        #expect(view.textField?.stringValue == "Old Title")

        view.textField?.stringValue = "New Title"
        view.commit()
        #expect(view.isHidden)
        #expect(saved?.0 == "clip-42")
        #expect(saved?.1 == "New Title")

        view.open(clipID: "clip-42", currentTitle: "New Title", in: nil)
        view.cancel()
        #expect(view.isHidden)
        #expect(cancelled == 1)
    }

    @MainActor
    @Test func argumentGatingSkipsNonArgumentCommandsAndPlainQuicklinks() {
        #expect(
            !LauncherController.rowMayHaveArguments(
                ResultRow(title: "Sleep", iconKey: "system.sleep", kind: ResultRow.commandKind)))
        #expect(
            LauncherController.rowMayHaveArguments(
                ResultRow(title: "Create QR Code", iconKey: "text.qr_code", kind: ResultRow.commandKind)))
        #expect(
            !LauncherController.rowMayHaveArguments(
                ResultRow(title: "Docs", subtitle: "https://example.com/docs", kind: ResultRow.quicklinkKind)))
        #expect(
            LauncherController.rowMayHaveArguments(
                ResultRow(
                    title: "Search", subtitle: "https://example.com/?q={argument name=\"Query\"}",
                    kind: ResultRow.quicklinkKind)))
        #expect(
            LauncherController.rowMayHaveArguments(
                ResultRow(title: "Greeting", subtitle: "Hello", kind: ResultRow.snippetKind)))
        #expect(
            LauncherController.rowMayHaveArguments(
                ResultRow(title: "Create Issue", subtitle: "GitHub", kind: ResultRow.pluginKind)))
        #expect(
            !LauncherController.rowMayHaveArguments(
                ResultRow(title: "Safari", kind: ResultRow.appKind)))
    }

    @MainActor
    @Test func applyBlockLayoutSkipsRowDecodingWhenLayoutIsAbsent() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-pagehost-lazy-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let core = try Core(dataDirectory: dir) { _ in }
        let host = PluginPageHost(core: core, readBlockLayout: { _, _ in nil })
        let content = PanelContentView()
        var decodedRows = 0
        host.applyBlockLayout(
            plugin: "com.example.list",
            queryNo: 1,
            blockNo: 1,
            rowCount: 500,
            titleAt: { idx in
                decodedRows += 1
                return "Row \(idx)"
            },
            in: content)
        #expect(decodedRows == 0)
    }

    @Test func decodeClipQROffMainReadsImageAndDecodesPayload() async throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("flash-qr-offmain-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let png = try #require(coreImageQRPNG(for: "https://flash.example/off-main"))
        let imgURL = dir.appendingPathComponent("qr.png")
        try png.write(to: imgURL)

        let fake = FakeCore()
        fake.state.withLock {
            $0.clipPayloads["clip-qr"] = ClipPayload(kind: .image, imagePath: imgURL.path)
        }

        let payloads = await LauncherController.decodeClipQR(core: fake, id: "clip-qr")
        #expect(payloads == ["https://flash.example/off-main"])
        #expect(fake.state.withLock { $0.clipPayloadOnMainThread } == false)
    }
}
