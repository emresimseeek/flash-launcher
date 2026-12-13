import CoreGraphics
import Foundation

/// Sizes of the Quick AI and AI Chat windows, from the tokens and the Notes window they match.
public enum AiMetrics {
    public static let quickWidth: CGFloat = 680
    public static let quickHeight: CGFloat = 520
    public static let quickMinWidth: CGFloat = 520
    public static let quickMinHeight: CGFloat = 360
    public static let chatWidth = NotesMetrics.windowWidth
    public static let chatHeight: CGFloat = 640
    public static let chatMinWidth: CGFloat = 640
    public static let chatMinHeight: CGFloat = 420
    public static let sidebarWidth = NotesMetrics.sidebarWidth
    public static let toolbarHeight = NotesMetrics.toolbarHeight
    public static let footerHeight = NotesMetrics.footerHeight
    public static let spaceExtraSmall = NotesMetrics.spaceExtraSmall
    public static let spaceSmall = NotesMetrics.spaceSmall
    public static let spaceMedium = NotesMetrics.spaceMedium
    public static let spaceLarge = NotesMetrics.spaceLarge
    public static let controlRadius = NotesMetrics.controlRadius
    public static let pillRadius = NotesMetrics.pillRadius
    public static let pillHeight = NotesMetrics.pillHeight
    public static let pillPadH = NotesMetrics.pillPadH
    public static let dividerWidth = NotesMetrics.dividerWidth
    public static let statusDotSize = NotesMetrics.statusDotSize
    public static let contentMaxWidth = NotesMetrics.editorMaxWidth
    public static let quoteBarWidth = PageMetrics.quoteBarWidth
    public static let searchFieldHeight = NotesMetrics.searchFieldHeight
    /// The prompt grows with its text up to this many lines, then scrolls.
    public static let promptMinLines = 1
    public static let promptMaxLines = 6
    public static let composerMaxLines = 8
    public static let singleLine = 1
    public static let rowTitleLines = 1
    /// Bubbles leave this much of the row empty on the other side, as chat apps do.
    public static let bubbleInset: CGFloat = 64
    public static let historyMaxHeight: CGFloat = 180
    public static let commandsMaxHeight: CGFloat = 260
    public static let settingsEditorHeight: CGFloat = 88
    public static let settingsPromptHeight: CGFloat = 72
    public static let hidden: Double = 0

    /// A captured screen is scaled to fit this many pixels on its long side before it is encoded,
    /// which keeps the JSON payload small while the text on screen stays legible to vision models.
    public static let screenMaxPixels = 1600
    /// Quick Fix waits this long for the app to take focus back before it pastes.
    public static let pasteDelay: Duration = .milliseconds(120)
}
