import AppKit
import FlashCore

extension LauncherController {
    func clearScreenshotsScope() {
        screenshotsMessage = nil
        (decorations as? IconCache)?.thumbnails?.setScreenshotFeed(allowedPaths: [])
        onLeaveScreenshotsScope?()
    }

    func onPanelHideForCapture() {
        if session.scope == .screenshots {
            clearScreenshotsScope()
        }
    }

    func refreshScreenshotsContent() -> PanelContent {
        content.setHeader(listHeader)
        if session.rowCount > 0 {
            return .list
        }
        if let msg = screenshotsMessage, !msg.isEmpty,
            msg == ScreenshotReader.blockedMessage || session.queryIsEmpty
        {
            content.message.stringValue = msg
            return .message
        }
        if session.showsNoResults {
            content.message.stringValue = StatusText.noResults
            return .message
        }
        return content.content
    }

    func refreshLegacyScopeContent() -> PanelContent? {
        if session.scope == .fileSelection || session.scope == .frontTab || session.scope == .nowPlaying {
            content.setHeader(listHeader)
            if session.rowCount > 0 {
                return .list
            }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            switch session.scope {
            case .frontTab:
                content.message.stringValue = appObjects.frontTabEmptyText
            case .nowPlaying:
                content.message.stringValue = appObjects.nowPlayingEmptyText
            default:
                content.message.stringValue = appObjects.fileSelectionEmptyText
            }
            return .message
        }
        if session.scope == .projects || session.scope == .obsidian
            || session.scope == .browserHistory || session.scope == .bookmarks
            || session.scope == .browserTabs || session.scope == .webHistory
        {
            content.setHeader(listHeader)
            if session.rowCount > 0 {
                return .list
            }
            if session.showsNoResults {
                content.message.stringValue = StatusText.noResults
                return .message
            }
            if session.queryIsEmpty, let block = session.block,
                block.queryNo == session.latestQueryNo, block.count == 0
            {
                content.message.stringValue = emptyMessageForListScope(session.scope)
                return .message
            }
            return content.content
        }
        if session.scope == .processes || session.scope == .audioOutput || session.scope == .audioInput
            || session.scope == .timers || session.scope.isOutput || session.scope == .packages
            || session.scope == .monitor || session.scope == .ipAddresses
            || session.scope == .bluetooth || session.scope == .wifi
        {
            content.setHeader(listHeader)
            if session.rowCount > 0 {
                return .list
            }
            if session.showsNoResults {
                let trimmed = session.text.trimmingCharacters(in: .whitespaces)
                if session.scope == .processes, let port = UInt16(trimmed), port > 0 {
                    content.message.stringValue = "No process of yours listens on \(port)"
                } else {
                    content.message.stringValue = StatusText.noResults
                }
                return .message
            }
            if session.scope == .timers, session.queryIsEmpty, let block = session.block,
                block.queryNo == session.latestQueryNo, block.count == 0
            {
                content.message.stringValue = "No active timers"
                return .message
            }
            return content.content
        }
        return nil
    }
}
