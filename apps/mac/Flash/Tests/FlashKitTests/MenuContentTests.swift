import Testing

@testable import FlashKit

@Suite struct MenuContentTests {
    @Test func latestClipPreviewIsOneLine() {
        #expect(MenuContent.singleLinePreview("first\nsecond\r\nthird") == "first second third")
    }

    @Test func shortClipPreviewIsUnchanged() {
        let text = String(repeating: "a", count: MenuContent.previewMaxChars)
        #expect(MenuContent.singleLinePreview(text) == text)
    }

    @Test func longClipPreviewIsCutWithAnEllipsis() {
        let max = MenuContent.previewMaxChars
        let preview = MenuContent.singleLinePreview(String(repeating: "b", count: max + 10))
        #expect(preview == String(repeating: "b", count: max) + "\u{2026}")
    }
}
