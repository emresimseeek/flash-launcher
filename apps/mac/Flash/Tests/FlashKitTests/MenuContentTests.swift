import AppKit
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

    @Test @MainActor func menuBarPopulatesLazilyAndTogglesExpandSnippets() {
        let model = AppModel()
        model.isExpandOn = true
        var toggledTo: Bool?
        let actions = MenuActions(
            open: {},
            openLogFolder: {},
            quit: {},
            setExpand: { toggledTo = $0 }
        )
        let controller = MainMenuBarController(model: model) { actions }
        let root = NSMenu()
        #expect(root.items.isEmpty)

        controller.populateRootMenu(root, actions: actions)
        let expand = root.items.first { $0.title == "Expand Snippets" }
        #expect(expand != nil)
        #expect(expand?.state == .on)
        if let expand {
            controller.invokeItem(expand)
        }
        #expect(toggledTo == false)

        let star = root.items.first { $0.title == "Star on GitHub" }
        #expect(star?.accessibilityIdentifier() == "flash.menu.github-star")

        let toolsItem = root.items.first { $0.title == "Tools" }
        #expect(toolsItem?.submenu != nil)
        #expect(toolsItem?.submenu?.items.isEmpty == true)
        if let toolsMenu = toolsItem?.submenu {
            controller.menuNeedsUpdate(toolsMenu)
            #expect(toolsMenu.items.contains { $0.title == "Display & Focus" })
            #expect(toolsMenu.items.contains { $0.title == "MCP Hub" })
        }
    }
}
