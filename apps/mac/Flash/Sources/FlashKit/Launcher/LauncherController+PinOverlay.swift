import AppKit
import FlashCore
import Foundation

extension LauncherController {
    /// Connects the Clipboard image preview pane's Pin button to the launcher pin hook.
    func wirePinOverlayPreview() {
        content.clipboardPreview.onPinImage = { [weak self] image in
            guard let self else { return }
            self.closeActions()
            self.hide(.action)
            self.onPinImageToScreen?(image)
        }
    }

    /// True when the currently selected row represents a pinnable screenshot or clipboard image.
    public var canPinSelectedRowToScreen: Bool {
        guard let row = session.selectedRow else { return false }
        if session.scope == .screenshots {
            return !row.iconKey.isEmpty
        }
        if session.scope == .clipboard, row.kind == ResultRow.clipKind {
            if case .image = content.clipboardPreview.currentPreview.body {
                return true
            }
            if let key = session.selectedItemKey(),
                let clipID = Self.clipID(fromItemKey: key),
                let payload = try? core?.clipPayload(id: clipID),
                payload.kind == .image,
                let imagePath = payload.imagePath,
                !imagePath.isEmpty
            {
                return true
            }
        }
        return false
    }

    /// Appends the Swift-only "Pin to Screen" action to the ⌘K action list for eligible image rows.
    func appendPinOverlayAction(to actions: [RowAction]) -> [RowAction] {
        guard canPinSelectedRowToScreen, !actions.contains(where: PinOverlayAction.isMatch) else {
            return actions
        }
        return actions + [PinOverlayAction.rowAction]
    }

    /// Intercepts and runs the Swift-only "Pin to Screen" action before core dispatch.
    func runPinOverlayActionIfMatched(_ action: RowAction) -> Bool {
        guard PinOverlayAction.isMatch(action) else { return false }
        _ = pinSelectedRowToScreen()
        return true
    }

    /// Handles the `⌥⌘P` shortcut directly when an eligible screenshot or clipboard image is selected.
    func runPinOverlayShortcutIfMatched(_ shortcut: Shortcut) -> Bool {
        guard shortcut == PinOverlayAction.shortcut, canPinSelectedRowToScreen else {
            return false
        }
        return pinSelectedRowToScreen()
    }

    /// Pins the currently selected screenshot or clipboard image to a floating borderless overlay.
    @discardableResult
    public func pinSelectedRowToScreen() -> Bool {
        guard let row = session.selectedRow else { return false }
        if session.scope == .screenshots, !row.iconKey.isEmpty {
            closeActions()
            hide(.action)
            onPinFileToScreen?(URL(filePath: row.iconKey))
            return true
        }
        if session.scope == .clipboard, row.kind == ResultRow.clipKind {
            if case .image(let image) = content.clipboardPreview.currentPreview.body {
                closeActions()
                hide(.action)
                onPinImageToScreen?(image)
                return true
            }
            if let key = session.selectedItemKey(),
                let clipID = Self.clipID(fromItemKey: key),
                let payload = try? core?.clipPayload(id: clipID),
                payload.kind == .image,
                let imagePath = payload.imagePath,
                !imagePath.isEmpty
            {
                closeActions()
                hide(.action)
                onPinFileToScreen?(URL(filePath: imagePath))
                return true
            }
        }
        return false
    }
}
