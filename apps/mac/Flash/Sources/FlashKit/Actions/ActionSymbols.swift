import AppKit
import FlashCore

/// Maps every `RowAction` in the ⌘K Actions popover to a crisp SF Symbol icon.
public enum ActionSymbols {
    /// Returns the SF Symbol name for `action`.
    public static func symbolName(for action: RowAction) -> String {
        switch action.kind {
        case .activate:
            let lower = action.title.lowercased()
            if lower.contains("copy") { return "doc.on.doc" }
            if lower.contains("finder") || lower.contains("reveal") { return "folder" }
            if lower.contains("paste") { return "doc.on.clipboard" }
            return action.pick == .alternate ? "arrow.up.right.square" : "return"
        case .pin, .pinClip: return "pin"
        case .unpin, .unpinClip: return "pin.slash"
        case .hideSuggestion, .disableItem: return "eye.slash"
        case .moveUp: return "arrow.up"
        case .moveDown: return "arrow.down"
        case .addAlias: return "tag"
        case .setHotkey: return "keyboard"
        case .editQuicklink, .editClip, .renameClip, .calendarEditEvent, .calendarEditAll: return "pencil"
        case .copyName, .copyPath, .copyAppPath, .copyAppId, .copyQrText, .copyUrl: return "doc.on.doc"
        case .copyLink: return "link"
        case .deleteClip, .deleteRecentClips, .deleteCalcEntry, .deleteWebPage, .moveToTrash, .uninstallApp,
            .calendarDeleteEvent, .calendarDeleteAll:
            return "trash"
        case .dismissWhatsNew, .closeWindow: return "xmark.circle"
        case .quickLook: return "eye"
        case .quitApp, .forceQuitApp, .stopProgram: return "power"
        case .hideApp: return "eye.slash"
        case .restartApp, .webReload: return "arrow.clockwise"
        case .showPackageContents: return "shippingbox"
        case .runAsAdmin: return "lock.shield"
        case .openWith: return "arrow.up.forward.app"
        case .openInTerminal: return "terminal"
        case .duplicate: return "plus.square.on.square"
        case .share: return "square.and.arrow.up"
        case .excludeFromIndex: return "minus.circle"
        case .resetRanking: return "arrow.counterclockwise"
        case .minimizeWindow: return "minus.square"
        case .fullScreenWindow, .maximizeWindow: return "arrow.up.left.and.arrow.down.right"
        case .showCalcHistory: return "clock.arrow.circlepath"
        case .saveAsQuicklink: return "link.badge.plus"
        case .saveAsSnippet: return "text.badge.plus"
        case .pasteAs: return "doc.on.clipboard"
        case .showQrCode: return "qrcode"
        case .configurePlugin: return "gearshape"
        case .showInfo: return "info.circle"
        case .toggleMenuBar: return "menubar.rectangle"
        case .addToReadingList: return "eyeglasses"
        case .nextTrack: return "forward.end"
        case .previousTrack: return "backward.end"
        case .favoriteTrack: return "heart"
        case .showTrackInApp: return "music.note"
        case .webBack: return "chevron.left"
        case .webForward: return "chevron.right"
        case .openInBrowser: return "safari"
        case .calendarRespondAccept: return "checkmark.circle"
        case .calendarRespondTentative: return "questionmark.circle"
        case .calendarRespondDecline: return "xmark.circle"
        }
    }

    /// Returns a template SF Symbol image for `action`.
    @MainActor
    public static func image(for action: RowAction) -> NSImage? {
        let name = symbolName(for: action)
        let image =
            NSImage(systemSymbolName: name, accessibilityDescription: nil)
            ?? NSImage(systemSymbolName: "sparkle", accessibilityDescription: nil)
        image?.isTemplate = true
        return image
    }
}
