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

    @Test @MainActor func databaseTooNewShowsRecoveryMenuItemOnStableOnly() {
        let model = AppModel()
        model.releaseChannel = .stable
        model.startErrorKind = .databaseTooNew
        var recovered = false
        var actions = MenuActions(open: {}, openLogFolder: {}, quit: {})
        actions.switchToNightlyRecovery = { recovered = true }
        let controller = MainMenuBarController(model: model) { actions }
        let root = NSMenu()
        controller.populateRootMenu(root, actions: actions)
        let recovery = root.items.first { $0.title == "Switch to Nightly to Recover\u{2026}" }
        #expect(recovery != nil)
        if let recovery {
            controller.invokeItem(recovery)
        }
        #expect(recovered)

        // Not shown when already on Nightly or when start error is not databaseTooNew.
        let nightly = AppModel()
        nightly.releaseChannel = .nightly
        nightly.startErrorKind = .databaseTooNew
        let nightlyMenu = NSMenu()
        MainMenuBarController(model: nightly) { actions }.populateRootMenu(nightlyMenu, actions: actions)
        #expect(!nightlyMenu.items.contains { $0.title == "Switch to Nightly to Recover\u{2026}" })

        let ioErr = AppModel()
        ioErr.releaseChannel = .stable
        ioErr.startErrorKind = .io
        let ioMenu = NSMenu()
        MainMenuBarController(model: ioErr) { actions }.populateRootMenu(ioMenu, actions: actions)
        #expect(!ioMenu.items.contains { $0.title == "Switch to Nightly to Recover\u{2026}" })
    }
}
