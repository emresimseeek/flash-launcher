import AppKit
import FlashCore
import PDFKit

extension PdfStudioSurfaceView {
    // MARK: Keyboard-First Routing & ⌘K Actions

    public func handleEnterKey(hasQuery: Bool) -> Bool {
        if document == nil {
            return openSelectedRecent()
        }
        if hasQuery, !searchMatches.isEmpty {
            return stepSearchMatch(delta: 1)
        }
        return false
    }

    public func handleEscapeKey(hasQuery: Bool) -> Bool {
        if activeDrawer != .none {
            activeDrawer = .none
            updateDrawerUI()
            onRequestFocusSearchField?()
            return true
        }
        if document != nil, !hasQuery {
            closeDocument()
            return true
        }
        return false
    }

    public func studioActions() -> [StudioActionSpec] {
        guard document != nil else {
            var actions: [StudioActionSpec] = []
            if filteredRecents.indices.contains(selectedRecentIndex) {
                actions.append(
                    StudioActionSpec(
                        id: "open-selected",
                        title: "Open \(filteredRecents[selectedRecentIndex].name)",
                        shortcut: Shortcut(.enter),
                        destructive: false))
            }
            actions.append(contentsOf: [
                StudioActionSpec(
                    id: "open", title: "Browse PDF…", shortcut: Shortcut(.letter("O"), hasPrimary: true),
                    destructive: false),
                StudioActionSpec(
                    id: "merge", title: "Merge Multiple PDFs…", shortcut: Shortcut(.letter("M"), hasPrimary: true),
                    destructive: false),
                StudioActionSpec(
                    id: "refresh-recents", title: "Refresh Recent PDFs",
                    shortcut: Shortcut(.letter("R"), hasPrimary: true), destructive: false),
            ])
            return actions
        }
        return [
            StudioActionSpec(
                id: "save", title: "Save As…", shortcut: Shortcut(.letter("S"), hasPrimary: true), destructive: false),
            StudioActionSpec(
                id: "rotate-cw", title: "Rotate Page +90°", shortcut: Shortcut(.letter("R"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "rotate-ccw", title: "Rotate Page -90°",
                shortcut: Shortcut(.letter("R"), hasPrimary: true, hasShift: true), destructive: false),
            StudioActionSpec(
                id: "split-range", title: "Split / Extract Page Range…",
                shortcut: Shortcut(.letter("E"), hasPrimary: true), destructive: false),
            StudioActionSpec(
                id: "stamp", title: "Add Watermark / Stamp…", shortcut: Shortcut(.letter("T"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "metadata", title: "Edit PDF Metadata…", shortcut: Shortcut(.letter("I"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "merge", title: "Append / Merge PDF…", shortcut: Shortcut(.letter("M"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "duplicate", title: "Duplicate Current Page", shortcut: Shortcut(.letter("D"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "move-up", title: "Move Page Up",
                shortcut: Shortcut(.arrowUp, hasPrimary: true, hasShift: true), destructive: false),
            StudioActionSpec(
                id: "move-down", title: "Move Page Down",
                shortcut: Shortcut(.arrowDown, hasPrimary: true, hasShift: true), destructive: false),
            StudioActionSpec(
                id: "toggle-sidebar",
                title: isThumbnailRailVisible ? "Hide Thumbnail Sidebar" : "Show Thumbnail Sidebar",
                shortcut: Shortcut(.letter("B"), hasPrimary: true), destructive: false),
            StudioActionSpec(
                id: "goto", title: "Go to Page…", shortcut: Shortcut(.letter("G"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "view-mode", title: "Cycle View Mode (Continuous / Single / Two-Up)",
                shortcut: Shortcut(.digit(1), hasPrimary: true), destructive: false),
            StudioActionSpec(
                id: "copy-page-text", title: "Copy Current Page Text",
                shortcut: Shortcut(.letter("C"), hasPrimary: true, hasShift: true), destructive: false),
            StudioActionSpec(id: "copy-all-text", title: "Copy All Document Text", shortcut: nil, destructive: false),
            StudioActionSpec(
                id: "export-png", title: "Export Current Page as PNG…",
                shortcut: Shortcut(.letter("E"), hasPrimary: true, hasShift: true), destructive: false),
            StudioActionSpec(id: "reveal", title: "Reveal Original in Finder", shortcut: nil, destructive: false),
            StudioActionSpec(id: "preview", title: "Open in macOS Preview", shortcut: nil, destructive: false),
            StudioActionSpec(
                id: "print", title: "Print PDF…", shortcut: Shortcut(.letter("P"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "open", title: "Open Another PDF…", shortcut: Shortcut(.letter("O"), hasPrimary: true),
                destructive: false),
            StudioActionSpec(
                id: "close-doc", title: "Close PDF (Back to Recents)", shortcut: nil, destructive: false),
            StudioActionSpec(
                id: "delete-page", title: "Delete Current Page",
                shortcut: Shortcut(.backspace, hasPrimary: true), destructive: true),
        ]
    }

    @discardableResult
    public func performStudioAction(id: String) -> Bool {
        switch id {
        case "open-selected": return openSelectedRecent()
        case "open":
            openClicked()
            return true
        case "merge":
            if document != nil { mergeMoreClicked() } else { mergeInitialClicked() }
            return true
        case "refresh-recents":
            loadRecentPdfs()
            onToast?("Refreshed recent PDFs")
            return true
        case "save":
            saveAsClicked()
            return true
        case "rotate-cw":
            rotateClicked()
            return true
        case "rotate-ccw":
            rotateCounterClockwise()
            return true
        case "split-range":
            toggleSplitDrawer()
            return true
        case "stamp":
            toggleStampDrawer()
            return true
        case "metadata":
            toggleMetaDrawer()
            return true
        case "duplicate":
            duplicatePageClicked()
            return true
        case "move-up":
            movePageUpClicked()
            return true
        case "move-down":
            movePageDownClicked()
            return true
        case "toggle-sidebar":
            toggleSidebarClicked()
            return true
        case "goto":
            toggleGoToDrawer()
            return true
        case "view-mode":
            cycleViewModeClicked()
            return true
        case "copy-page-text":
            copyTextClicked()
            return true
        case "copy-all-text":
            copyAllDocumentText()
            return true
        case "export-png":
            exportCurrentPageAsPNG()
            return true
        case "reveal":
            if let url = sourceURL { NSWorkspace.shared.activateFileViewerSelecting([url]) }
            return true
        case "preview":
            if let url = sourceURL { NSWorkspace.shared.open(url) }
            return true
        case "print":
            pdfView.print(with: .shared, autoRotate: true)
            return true
        case "close-doc":
            closeDocument()
            return true
        case "delete-page":
            deletePageClicked()
            return true
        default: return false
        }
    }

    @discardableResult
    public func handleShortcut(_ shortcut: Shortcut) -> Bool {
        if let match = studioActions().first(where: { $0.shortcut == shortcut }) {
            return performStudioAction(id: match.id)
        }
        guard document != nil else { return false }
        if shortcut == Shortcut(.digit(0), hasPrimary: true) {
            zoomFitClicked()
            return true
        }
        return false
    }

    public func handleZoomKey(characters: String?) -> Bool {
        guard document != nil, let ch = characters else { return false }
        switch ch {
        case "+", "=":
            zoomInClicked()
            return true
        case "-":
            zoomOutClicked()
            return true
        case "0":
            zoomFitClicked()
            return true
        case "1":
            cycleViewModeClicked()
            return true
        default:
            return false
        }
    }
}
