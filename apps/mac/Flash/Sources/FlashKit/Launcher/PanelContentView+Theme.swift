import AppKit
import FlashCore

/// Options in the clipboard scope's kind filter pop-up.
public enum ClipKindFilter: Int, CaseIterable, Sendable {
    case all = 0
    case text = 1
    case image = 2
    case files = 3

    public var title: String {
        switch self {
        case .all: return "All Types"
        case .text: return "Text"
        case .image: return "Images"
        case .files: return "Files"
        }
    }

    public var clipKinds: ClipKinds {
        switch self {
        case .all: return []
        case .text: return .text
        case .image: return .image
        case .files: return .files
        }
    }
}

extension PanelContentView {
    /// Refreshes all AppKit-owned dynamic theme and accent colors across the panel without
    /// waiting for an OS light/dark appearance toggle.
    public func refreshThemeColors() {
        resolveColors()
        searchMark.needsDisplay = true
        setPlaceholder(field.placeholderAttributedString?.string ?? Self.rootPlaceholder)
        field.textColor = FlashColor.textPrimary
        if let editor = window?.fieldEditor(false, for: field) as? NSTextView {
            editor.insertionPointColor = FlashColor.textPrimary
            editor.needsDisplay = true
        }
        Self.propagateAppearance(in: body)
    }

    private static func propagateAppearance(in view: NSView) {
        view.viewDidChangeEffectiveAppearance()
        view.needsDisplay = true
        for subview in view.subviews {
            propagateAppearance(in: subview)
        }
    }
}

extension PanelContentView {
    /// Fades every scrolling surface out over the bottom band of the panel, so rows dissolve into
    /// the glass under the floating capsule. Surfaces that draw their own bottom edge (web, hosted
    /// pages, media) keep their hairline and get no fade.
    func applyBottomFades(panelHeight: CGFloat, enabled: Bool) {
        let bandTop = panelHeight - PanelChromeMetrics.bottomScrimHeight
        for view in [scroll, storeMarketplace, emojiGrid, storeSourcePane, clipboardPreview] as [NSView] {
            let visible = enabled && !view.isHidden && view.superview != nil && view.frame.height > 0
            BottomFadeMask.apply(
                to: view, fadeTop: bandTop - view.frame.minY, fadeBottom: panelHeight - view.frame.minY,
                enabled: visible)
        }
    }
}
