import AppKit
import Carbon.HIToolbox
import Darwin
import FlashCore
import FlashTestSupport
import Foundation
import Testing

@testable import FlashKit

@Suite("Pin Image Overlay")
@MainActor
struct PinOverlayTests {
    private static let testScreen = NSRect(x: 0, y: 0, width: 1440, height: 900)

    private func makeImage(width: CGFloat = 400, height: CGFloat = 300) -> NSImage {
        NSImage(size: NSSize(width: width, height: height))
    }

    private func makePNG() throws -> Data {
        let rep = try #require(
            NSBitmapImageRep(
                bitmapDataPlanes: nil, pixelsWide: 4, pixelsHigh: 4, bitsPerSample: 8, samplesPerPixel: 4,
                hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0))
        return try #require(rep.representation(using: .png, properties: [:]))
    }

    private func makeController(load: @escaping @Sendable (URL) -> PinImageLoad) -> PinOverlayController {
        PinOverlayController(
            presentPanel: { _ in },
            dismissPanel: { _ in },
            copyImageHandler: { _ in true },
            loadImageHandler: load,
            visibleFrameProvider: { Self.testScreen }
        )
    }

    /// An app delegate whose system tools only record, so a pin made through it never reaches the screen.
    private func recordingHarness(_ scratch: Scratch) -> DelegateHarness {
        let harness = DelegateHarness(scratch: scratch)
        harness.services.arguments = [
            "Flash",
            "--data-dir", scratch.sub("data"),
            "--cache-dir", scratch.sub("cache"),
            "--timing-file", scratch.url.appending(path: "timing.log").path(percentEncoded: false),
            "--system-runner", "record",
            "--settings-store", "memory",
            "--secret-store", "memory",
            "--no-login-item",
            "--watchers", "off",
        ]
        return harness
    }

    private func makeKeyEvent(keyCode: Int, modifiers: NSEvent.ModifierFlags, characters: String = "") -> NSEvent {
        NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: modifiers,
            timestamp: 1,
            windowNumber: 0,
            context: nil,
            characters: characters,
            charactersIgnoringModifiers: characters,
            isARepeat: false,
            keyCode: UInt16(keyCode)
        )!
    }

    @Test func scaleAndOpacityBoundsAreClamped() {
        #expect(PinOverlayItem.clampScale(0.05) == PinOverlayMetrics.minScale)
        #expect(PinOverlayItem.clampScale(10.0) == PinOverlayMetrics.maxScale)
        #expect(PinOverlayItem.clampScale(.nan) == PinOverlayMetrics.defaultScale)
        #expect(PinOverlayItem.clampScale(.infinity) == PinOverlayMetrics.defaultScale)

        #expect(PinOverlayItem.clampOpacity(0.05) == PinOverlayMetrics.minOpacity)
        #expect(PinOverlayItem.clampOpacity(1.8) == PinOverlayMetrics.maxOpacity)
        #expect(PinOverlayItem.clampOpacity(.nan) == PinOverlayMetrics.defaultOpacity)

        var item = PinOverlayItem(baseSize: NSSize(width: 400, height: 200))
        #expect(item.scaleText == "100%")
        #expect(item.hudBadgeText == "100%")

        item.zoom(by: 0.5)
        #expect(item.scale == 1.5)
        #expect(item.scaledSize == NSSize(width: 600, height: 300))

        item.setScale(0.25)
        #expect(item.scaledSize.width == PinOverlayMetrics.minEdge)
        #expect(item.scaledSize.height == PinOverlayMetrics.minEdge)

        item.resetScale()
        #expect(item.scale == PinOverlayMetrics.defaultScale)

        item.adjustOpacity(by: -0.25)
        #expect(abs(item.opacity - 0.75) < 0.001)
        #expect(item.hudBadgeText == "100% \u{00B7} 75%")

        item.resetOpacity()
        #expect(item.opacity == PinOverlayMetrics.defaultOpacity)
        #expect(item.hudBadgeText == "100%")
    }

    @Test func initialContentSizePreservesAspectRatioAndClampsEdges() {
        let large = PinOverlayItem.initialContentSize(for: NSSize(width: 1920, height: 1080))
        #expect(large.width == PinOverlayMetrics.defaultMaxEdge)
        #expect(large.height == 360)

        let tiny = PinOverlayItem.initialContentSize(for: NSSize(width: 40, height: 40))
        #expect(tiny.width == PinOverlayMetrics.minEdge)
        #expect(tiny.height == PinOverlayMetrics.minEdge)

        let invalid = PinOverlayItem.initialContentSize(for: .zero)
        #expect(invalid == NSSize(width: PinOverlayMetrics.fallbackWidth, height: PinOverlayMetrics.fallbackHeight))
    }

    @Test func multiPinEnforcesMaxCountAndEvictsOldestCleanly() {
        var presentedCount = 0
        var dismissedCount = 0
        let controller = PinOverlayController(
            maxCount: PinOverlayMetrics.maxCount,
            presentPanel: { _ in presentedCount += 1 },
            dismissPanel: { _ in dismissedCount += 1 },
            copyImageHandler: { _ in true },
            visibleFrameProvider: { Self.testScreen }
        )

        var ids: [UUID] = []
        for _ in 0..<PinOverlayMetrics.maxCount {
            ids.append(controller.pin(image: makeImage()))
        }
        #expect(controller.count == PinOverlayMetrics.maxCount)
        #expect(presentedCount == PinOverlayMetrics.maxCount)
        #expect(dismissedCount == 0)

        let oldestPanel = controller.panel(for: ids[0])
        #expect(oldestPanel?.overlayView.currentImage != nil)

        let ninth = controller.pin(image: makeImage(width: 500, height: 250))
        #expect(controller.count == PinOverlayMetrics.maxCount)
        #expect(controller.panel(for: ids[0]) == nil)
        #expect(controller.panel(for: ninth) != nil)
        #expect(dismissedCount == 1)
        #expect(oldestPanel?.overlayView.currentImage == nil)
    }

    @Test func panelPropertiesShortcutsAndCloseMemoryCleanup() throws {
        var dismissedCount = 0
        var copiedCount = 0
        let controller = PinOverlayController(
            presentPanel: { _ in },
            dismissPanel: { _ in dismissedCount += 1 },
            copyImageHandler: { _ in
                copiedCount += 1
                return true
            },
            visibleFrameProvider: { Self.testScreen }
        )

        let id = controller.pin(image: makeImage(width: 400, height: 300))
        let panel = try #require(controller.panel(for: id))

        #expect(panel.isFloatingPanel)
        #expect(panel.level == .floating)
        #expect(panel.styleMask.contains(.borderless))
        #expect(panel.styleMask.contains(.nonactivatingPanel))
        #expect(panel.collectionBehavior.contains(.canJoinAllSpaces))
        #expect(panel.collectionBehavior.contains(.fullScreenAuxiliary))
        #expect(panel.isMovableByWindowBackground)
        #expect(panel.canBecomeKey)
        #expect(!panel.canBecomeMain)
        #expect(!panel.overlayView.isHudVisible)

        panel.overlayView.setHudHovered(true)
        #expect(panel.overlayView.isHudVisible)

        // Cmd+C copies image.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_C, modifiers: [.command], characters: "c")))
        #expect(copiedCount == 1)

        // Option+Down decreases opacity, Option+Up increases opacity.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_DownArrow, modifiers: [.option])))
        #expect(abs(panel.alphaValue - 0.90) < 0.001)
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_UpArrow, modifiers: [.option])))
        #expect(abs(panel.alphaValue - 1.0) < 0.001)

        // Cmd+ zooms in, Cmd+0 resets to 1.0x.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_Equal, modifiers: [.command], characters: "=")))
        #expect(abs((controller.model.item(id: id)?.scale ?? 0) - 1.15) < 0.001)
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_0, modifiers: [.command], characters: "0")))
        #expect(controller.model.item(id: id)?.scale == 1.0)

        // Esc closes and frees backing image.
        #expect(panel.handleShortcut(makeKeyEvent(keyCode: kVK_Escape, modifiers: [])))
        #expect(controller.isEmpty)
        #expect(dismissedCount == 1)
        #expect(panel.overlayView.currentImage == nil)
    }

    @Test func cmdWAndCloseAllReleaseAllPanels() throws {
        var dismissedCount = 0
        let controller = PinOverlayController(
            presentPanel: { _ in },
            dismissPanel: { _ in dismissedCount += 1 },
            copyImageHandler: { _ in true },
            visibleFrameProvider: { Self.testScreen }
        )

        let first = controller.pin(image: makeImage())
        let second = controller.pin(image: makeImage())
        let third = controller.pin(image: makeImage())

        let firstPanel = try #require(controller.panel(for: first))
        #expect(firstPanel.handleShortcut(makeKeyEvent(keyCode: kVK_ANSI_W, modifiers: [.command], characters: "w")))
        #expect(controller.count == 2)
        #expect(firstPanel.overlayView.currentImage == nil)

        let secondPanel = try #require(controller.panel(for: second))
        let thirdPanel = try #require(controller.panel(for: third))
        controller.closeAll()
        #expect(controller.isEmpty)
        #expect(dismissedCount == 3)
        #expect(secondPanel.overlayView.currentImage == nil)
        #expect(thirdPanel.overlayView.currentImage == nil)
    }

    @Test func aCloudOnlyFileIsRefusedWithoutReadingIt() {
        let path = "/tmp/pin/cloud.png"
        let stat = FakeDiskStat([path: DiskEntry(isDataless: true)])
        let reads = FileReadLog()
        let reader = PinImageFileReader(
            diskStat: stat,
            readData: { _ in
                reads.record()
                return Data()
            })

        #expect(reader.load(URL(filePath: path)) == .notDownloaded)
        #expect(reads.all.isEmpty)
    }

    @Test func theImageIsReadWithMaterializationOff() {
        let path = "/tmp/pin/shot.png"
        let bytes = Data([1, 2, 3])
        let reads = FileReadLog()
        let reader = PinImageFileReader(
            diskStat: FakeDiskStat([path: DiskEntry()]),
            readData: { _ in
                reads.record()
                return bytes
            })

        #expect(reader.load(URL(filePath: path)) == .loaded(bytes))
        #expect(reads.all.map(\.policy) == [IOPOL_MATERIALIZE_DATALESS_FILES_OFF])
    }

    @Test func pinningAFileLoadsItOffTheMainThread() async throws {
        let png = try makePNG()
        let reads = FileReadLog()
        let controller = makeController { _ in
            reads.record()
            return .loaded(png)
        }
        let id = UUID()

        controller.pin(fileURL: URL(filePath: "/tmp/pin/shot.png"), id: id)

        #expect(await eventually { controller.panel(for: id) != nil })
        #expect(reads.all.map(\.isMainThread) == [false])
    }

    @Test func aCloudOnlyPinShowsWhyNothingAppeared() async {
        let controller = makeController { _ in .notDownloaded }
        var statuses: [String] = []
        controller.onStatus = { statuses.append($0) }

        controller.pin(fileURL: URL(filePath: "/tmp/pin/cloud.png"))

        #expect(await eventually { !statuses.isEmpty })
        #expect(statuses == [FileActionText.notDownloaded])
        #expect(controller.isEmpty)
    }

    /// The launcher hides before a pin is asked for, so the refusal has to show it again with the line.
    @Test func theAppShowsTheLauncherWithACloudOnlyPinRefusal() async throws {
        let harness = recordingHarness(Scratch("pin-overlay-refusal"))
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)
        let overlay = try #require(delegate.pinOverlay)
        overlay.loadImageHandler = { _ in .notDownloaded }
        #expect(!controller.isShown)

        overlay.pin(fileURL: URL(filePath: "/tmp/pin/cloud.png"))

        #expect(await eventually { delegate.model.actionError == FileActionText.notDownloaded })
        #expect(controller.isShown)
        #expect(overlay.isEmpty)
    }

    /// A copy from a pin happens while the launcher is hidden; its line would only wait there for the
    /// next unrelated open, so it is not sent to the launcher.
    @Test func aCopyFromAPinLeavesNoLineForTheLauncher() throws {
        let harness = recordingHarness(Scratch("pin-overlay-copy"))
        let delegate = harness.start()
        defer { delegate.shutdown() }
        let controller = try #require(delegate.controller)
        let overlay = try #require(delegate.pinOverlay)
        overlay.copyImageHandler = { _ in true }
        overlay.visibleFrameProvider = { Self.testScreen }
        let id = overlay.pin(image: makeImage())

        #expect(overlay.copyImage(for: id))

        #expect(delegate.model.actionError == nil)
        #expect(!controller.isShown)
        controller.show()
        #expect(controller.transientMessage == nil)
    }

    @Test func aLoadStillRunningAtCloseAllIsDropped() async throws {
        let png = try makePNG()
        let gate = DispatchSemaphore(value: 0)
        defer { gate.signal() }
        let controller = makeController { url in
            if url.lastPathComponent == "slow.png" {
                _ = gate.wait(timeout: .now() + .seconds(5))
            }
            return .loaded(png)
        }
        let slow = UUID()
        let marker = UUID()

        controller.pin(fileURL: URL(filePath: "/tmp/pin/slow.png"), id: slow)
        controller.closeAll()
        gate.signal()
        controller.pin(fileURL: URL(filePath: "/tmp/pin/marker.png"), id: marker)

        #expect(await eventually { controller.panel(for: marker) != nil })
        #expect(controller.panel(for: slow) == nil)
        #expect(controller.items.map(\.id) == [marker])
    }

    @Test func clipboardPreviewPinButtonVisibilityAndTrigger() {
        let pane = ClipboardPreviewPane(frame: NSRect(x: 0, y: 0, width: 320, height: 320))
        var pinnedImages: [NSImage] = []
        pane.onPinImage = { pinnedImages.append($0) }

        pane.show(
            ClipboardPreviewContent.make(
                payload: ClipPayload(kind: .text, text: "plain text", sourceApp: "Notes"),
                sourceName: "Notes"
            )
        )
        #expect(pane.pinButton.isHidden)

        let img = makeImage(width: 240, height: 180)
        pane.show(
            ClipboardPreviewContent.make(
                payload: ClipPayload(kind: .image, text: "", sourceApp: "Preview"),
                sourceName: "Preview",
                image: img
            )
        )
        pane.layoutSubtreeIfNeeded()
        #expect(!pane.pinButton.isHidden)
        #expect(pane.pinButton.accessibilityPerformPress())
        #expect(pinnedImages.count == 1)
        #expect(pinnedImages.first === img)
    }

    @Test func screenshotsAndClipboardActionsWirePinToScreen() {
        let fixture = ControllerFixture()
        var pinnedURLs: [URL] = []
        var pinnedImages: [NSImage] = []
        fixture.controller.onPinFileToScreen = { pinnedURLs.append($0) }
        fixture.controller.onPinImageToScreen = { pinnedImages.append($0) }

        // 1. Screenshots scope appends "Pin to Screen" in Cmd+K and runs onPinFileToScreen.
        let shotPath = "/tmp/flash-test-shot.png"
        let shotRow = ResultRow(
            title: "Screenshot.png", subtitle: "Just now", iconKey: shotPath, kind: ResultRow.fileKind)
        fixture.core.state.withLock { state in
            state.itemKeys = ["screenshots:0"]
            state.rowActions["screenshots:0"] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Paste", footer: "Paste")
            ]
        }
        fixture.controller.show()
        fixture.controller.enter(.screenshots)
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 1, rows: [shotRow]))

        #expect(fixture.controller.canPinSelectedRowToScreen)
        fixture.controller.openActions()
        #expect(fixture.controller.content.actionList.shown.contains { $0.name == PinOverlayAction.title })

        fixture.controller.runAction(PinOverlayAction.rowAction)
        #expect(pinnedURLs == [URL(filePath: shotPath)])
        #expect(!fixture.controller.isShown)

        // 2. Clipboard scope: text clip does NOT get "Pin to Screen", image clip DOES.
        let clipKey = "clipboard:" + String(repeating: "a", count: 64)
        let clipRow = ResultRow(title: "Image Clip", subtitle: "Preview", kind: ResultRow.clipKind)
        fixture.core.state.withLock { state in
            state.itemKeys = [clipKey]
            state.rowActions[clipKey] = [
                RowAction(kind: .activate, pick: .primary, shortcut: Shortcut(.enter), title: "Paste", footer: "Paste")
            ]
        }
        fixture.controller.show()
        fixture.controller.enter(.clipboard)
        fixture.session.deliver(FakeBlock(queryNo: fixture.session.latestQueryNo, blockNo: 2, rows: [clipRow]))

        // Text preview -> not pinnable.
        fixture.controller.content.clipboardPreview.show(
            ClipboardPreviewContent(body: .text("hello"), sourceLabel: "Notes", metaLabel: "5 chars")
        )
        #expect(!fixture.controller.canPinSelectedRowToScreen)
        fixture.controller.openActions()
        #expect(!fixture.controller.content.actionList.shown.contains { $0.name == PinOverlayAction.title })
        fixture.controller.closeActions()

        // Image preview -> pinnable via Cmd+K action and Option+Cmd+P shortcut.
        let clipImage = makeImage(width: 300, height: 200)
        fixture.controller.content.clipboardPreview.show(
            ClipboardPreviewContent(body: .image(clipImage), sourceLabel: "Preview", metaLabel: "300 x 200")
        )
        #expect(fixture.controller.canPinSelectedRowToScreen)
        fixture.controller.openActions()
        #expect(fixture.controller.content.actionList.shown.contains { $0.name == PinOverlayAction.title })
        fixture.controller.runAction(PinOverlayAction.rowAction)
        #expect(pinnedImages.count == 1)
        #expect(pinnedImages.first === clipImage)
    }
}
