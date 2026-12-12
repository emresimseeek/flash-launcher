import AppKit
import FlashCore
import QuartzCore

/// The title with its matched ranges in the match weight, in the same colour (the core sends UTF-16
/// ranges). A range that reaches outside the title is ignored, so a bad block never crashes the row.
/// The attributed string carries its own truncation: a text field with an attributed value ignores
/// its `lineBreakMode` (NSTextField.h), so without it a long title wraps to a hidden second line.
@MainActor
private let truncatingTailParagraph: NSParagraphStyle = {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingTail
    return style
}()

@MainActor
private let truncatingMiddleParagraph: NSParagraphStyle = {
    let style = NSMutableParagraphStyle()
    style.lineBreakMode = .byTruncatingMiddle
    return style
}()

@MainActor
private func outputLineForeground(for title: String) -> NSColor {
    let trimmed = title.trimmingCharacters(in: .whitespaces)
    if trimmed.hasPrefix("$ ") || trimmed.hasPrefix("Compiling ") || trimmed.hasPrefix("Finished ")
        || trimmed.hasPrefix("Running ")
    {
        return FlashColor.textSecondary
    }
    if title.hasPrefix(" M ") || title.hasPrefix(" A ") || trimmed.hasPrefix("test result: ok")
        || trimmed.hasSuffix("... ok")
    {
        return FlashColor.stitchTerminalGranted
    }
    if trimmed.contains("FAILED") || trimmed.hasPrefix("error:") {
        return FlashColor.statusDanger
    }
    return FlashColor.textPrimary
}

@MainActor
public func attributedTitle(
    _ title: String, matches: [Range<Int>], selected: Bool = false, cutInTheMiddle: Bool = false,
    monospaced: Bool = false, compact: Bool = false
) -> NSAttributedString {
    // A file name keeps its extension in view.
    let paragraph = cutInTheMiddle ? truncatingMiddleParagraph : truncatingTailParagraph
    let baseFont = monospaced ? FlashFont.output : (compact ? FlashFont.clipboardStackedTitle : FlashFont.title)
    let matchFont =
        monospaced ? FlashFont.output : (compact ? FlashFont.clipboardStackedTitleMatch : FlashFont.titleMatch)
    let foreground: NSColor
    if selected {
        foreground = FlashColor.textOnSelection
    } else if monospaced {
        foreground = outputLineForeground(for: title)
    } else {
        foreground = FlashColor.textPrimary
    }
    let attributes: [NSAttributedString.Key: Any] = [
        .font: baseFont,
        .foregroundColor: foreground,
        .paragraphStyle: paragraph,
    ]
    if matches.isEmpty {
        return NSAttributedString(string: title, attributes: attributes)
    }
    let text = NSMutableAttributedString(string: title, attributes: attributes)
    let length = (title as NSString).length
    for range in matches where range.lowerBound >= 0 && range.upperBound <= length && !range.isEmpty {
        text.addAttribute(
            .font, value: matchFont, range: NSRange(location: range.lowerBound, length: range.count))
    }
    return text
}

/// The kind label on the right of a row.
public func kindLabel(for kind: UInt16) -> String {
    switch kind {
    case ResultRow.appKind: return "Application"
    case ResultRow.fileKind: return "File"
    case ResultRow.commandKind: return "Command"
    case ResultRow.clipKind: return "Clipboard"
    case ResultRow.snippetKind: return "Snippet"
    case ResultRow.calcKind: return "Calculator"
    case ResultRow.quicklinkKind: return "Quicklink"
    case ResultRow.dirKind: return "Folder"
    case ResultRow.pluginKind: return "Plugin"
    case ResultRow.pluginItemKind: return ""
    case ResultRow.scriptKind: return "Script Command"
    case ResultRow.settingsPaneKind: return "Settings"
    case ResultRow.appleShortcutKind: return "Shortcut"
    case ResultRow.processKind: return "Process"
    case ResultRow.audioDeviceKind: return "Audio Device"
    case ResultRow.timerKind: return "Timer"
    case ResultRow.textActionKind: return "Text"
    case ResultRow.colorKind: return "Color"
    case ResultRow.generatorKind: return "Generator"
    case ResultRow.windowKind: return "Window"
    case ResultRow.menuItemKind: return "Menu Item"
    case ResultRow.lookupKind: return ""
    case ResultRow.projectKind: return "Project"
    case ResultRow.noteKind: return "Note"
    case ResultRow.outputLineKind: return ""
    case ResultRow.packageKind: return "Package"
    case ResultRow.passwordItemKind: return "Password"
    case ResultRow.systemStatKind: return "System"
    case ResultRow.ipAddressKind: return "Network"
    case ResultRow.speedResultKind: return "Speed Test"
    case ResultRow.bluetoothDeviceKind: return "Bluetooth"
    case ResultRow.wifiNetworkKind: return "Wi-Fi"
    case ResultRow.fileSelectionKind: return "Selection"
    case ResultRow.tabKind: return "Tab"
    case ResultRow.trackKind: return "Track"
    case ResultRow.webPageKind: return "Web Page"
    case ResultRow.bookmarkKind: return "Bookmark"
    case ResultRow.screenshotKind: return "Screenshot"
    case ResultRow.calendarEventKind: return "Event"
    case ResultRow.contactKind: return "Contact"
    case ResultRow.reminderKind: return "Reminder"
    case ResultRow.appNoteKind: return "Note"
    case ResultRow.emojiKind: return "Emoji"
    case ResultRow.bangKind: return "Shortcut"
    case ResultRow.flashNoteKind: return "Note"
    case ResultRow.flashTaskKind: return "Task"
    case ResultRow.gitRepoKind: return "Git Repository"
    case ResultRow.sshHostKind: return "SSH Host"
    case ResultRow.devTesterKind: return "Dev Tester"
    default: return ""
    }
}

/// Where a row's parts sit inside it. A row spans the panel minus its inset on each side, so a
/// position the tokens give from the window edge is that position minus the inset.
enum RowLayout {
    static let inset = CGFloat(FlashTokens.Launcher.rowInset)
    static let leading = CGFloat(FlashTokens.Launcher.contentInset) - inset
    static let iconTileSize = PanelChromeMetrics.rowIconTileSize
    static let textStart = leading + iconTileSize + PanelChromeMetrics.rowTextGap
    static let trailing = CGFloat(FlashTokens.Launcher.contentInset) - inset
    static let subtitleGap = PanelChromeMetrics.rowSubtitleGap
    static let labelGap = CGFloat(FlashTokens.Space.m)
    /// From the kind label to the number column.
    static let numberGap = CGFloat(FlashTokens.Space.s)
    /// Inside the accent badge, on each side of its words.
    static let badgePadding = CGFloat(FlashTokens.Space.s)
    static let keycapWidth = CGFloat(FlashTokens.Launcher.rowKeycapWidth)
    static let keycapHeight = CGFloat(FlashTokens.Launcher.keycapHeight)
    /// The share of the text width a title may take on a row that also shows a subtitle.
    static let titleShare = CGFloat(FlashTokens.Launcher.titleMaxFraction)
    static let radius = CGFloat(FlashTokens.Radius.row)

    /// The width a label needs to draw its whole text: the cell's size, which adds the text
    /// padding that the intrinsic size of a truncating label leaves out.
    @MainActor
    static func textWidth(_ label: NSTextField) -> CGFloat {
        (label.cell?.cellSize.width ?? label.intrinsicContentSize.width).rounded(.up)
    }

    /// `height` tall, centred in a box `box` tall.
    static func centred(_ height: CGFloat, in box: CGFloat) -> CGFloat {
        ((box - height) / 2).rounded()
    }

    /// Where the ⌘ digit keycap starts in a row `height` tall: centred, from the row's top.
    static func keycapY(in height: CGFloat) -> CGFloat {
        centred(keycapHeight, in: height)
    }
}

/// A cell whose colours follow its row's state: a selected or hovered row uses the onSelection
/// text roles, which Windows high contrast inverts with the row; any other row keeps the plain
/// roles.
@MainActor
protocol RowStateCell: AnyObject {
    func applyRowState(selected: Bool)
}

/// The result list. It never takes focus: keys stay in the search field.
@MainActor
public final class ResultsTableView: NSTableView {
    public static let column = NSUserInterfaceItemIdentifier("flash.results.column")

    public init() {
        super.init(frame: .zero)
        let column = NSTableColumn(identifier: Self.column)
        addTableColumn(column)
        headerView = nil
        style = .plain
        rowHeight = PanelMetrics.rowHeight
        // Rows touch: the selection fill's own corners separate them.
        intercellSpacing = .zero
        usesAutomaticRowHeights = false
        refusesFirstResponder = true
        allowsEmptySelection = true
        allowsMultipleSelection = false
        selectionHighlightStyle = .none
        backgroundColor = .clear
        gridStyleMask = []
        columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        setAccessibilityIdentifier("flash.results")
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }
}

/// A row with the whisper selection pill (never the accent, never a boxed border), and
/// the hover whisper while the pointer is over it. The fills resolve for the row's appearance;
/// `resolvedFill` is the selection fill for the current appearance. Hovering never moves the
/// keyboard's selection.
@MainActor
public final class ResultRowView: NSTableRowView {
    /// The launcher's row views go through the table's reuse queue under this identifier.
    public static let identifier = NSUserInterfaceItemIdentifier("flash.result.row")
    public private(set) var resolvedFill: CGColor?
    private let isElevated: Bool
    private let pillLayer = CALayer()
    /// The pointer is over the row.
    public private(set) var isHovered = false

    public override var wantsUpdateLayer: Bool { true }

    /// `elevated` for the action list, whose surface is the elevated background.
    public init(elevated: Bool = false) {
        isElevated = elevated
        super.init(frame: .zero)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        selectionHighlightStyle = .none
        pillLayer.isHidden = true
        resolveColors()
        // Flash is never the active app, so only `.activeAlways` delivers the pointer's moves;
        // `.inVisibleRect` keeps the area on the row's visible part as the list scrolls.
        addTrackingArea(
            NSTrackingArea(
                rect: .zero, options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect], owner: self,
                userInfo: nil))
    }

    /// A reused row starts unhovered: the pointer it had belongs to the row it showed before.
    public override func prepareForReuse() {
        super.prepareForReuse()
        setHovered(false)
    }

    public override func mouseEntered(with event: NSEvent) {
        setHovered(true)
    }

    public override func mouseExited(with event: NSEvent) {
        setHovered(false)
    }

    /// Clears the hover of every row view `table` keeps: a hidden window gets no exit event, and
    /// its row views outlive the hide.
    static func clearHover(in table: NSTableView) {
        table.enumerateAvailableRowViews { row, _ in (row as? ResultRowView)?.setHovered(false) }
    }

    /// The pointer state; the tests set it the way the tracking area does.
    func setHovered(_ hovered: Bool) {
        guard hovered != isHovered else { return }
        isHovered = hovered
        applyState()
        needsDisplay = true
    }

    private var pillRadius: CGFloat {
        isElevated ? PanelChromeMetrics.actionsRowRadius : RowLayout.radius
    }

    private var pillRect: NSRect {
        bounds.insetBy(dx: 0, dy: PanelChromeMetrics.rowVerticalInset)
    }

    public override func layout() {
        super.layout()
        updatePillLayer()
    }

    public override func updateLayer() {
        updatePillLayer()
    }

    private func updatePillLayer() {
        guard let layer else { return }
        if pillLayer.superlayer !== layer {
            layer.insertSublayer(pillLayer, at: 0)
        } else if layer.sublayers?.first !== pillLayer {
            pillLayer.removeFromSuperlayer()
            layer.insertSublayer(pillLayer, at: 0)
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        if isSelected {
            pillLayer.isHidden = false
            pillLayer.frame = pillRect
            pillLayer.cornerRadius = pillRadius
            pillLayer.cornerCurve = .continuous
            pillLayer.backgroundColor = resolvedFill ?? FlashColor.rowSelectionFill(elevated: isElevated, for: self)
            let border = FlashColor.cgColor(FlashColor.rowSelectionBorder(for: self), for: self)
            pillLayer.borderWidth = border.alpha > 0 ? PanelChromeMetrics.dividerWidth : 0
            pillLayer.borderColor = border
        } else if isHovered {
            pillLayer.isHidden = false
            pillLayer.frame = pillRect
            pillLayer.cornerRadius = pillRadius
            pillLayer.cornerCurve = .continuous
            pillLayer.backgroundColor = FlashColor.rowHoverFill(for: self)
            pillLayer.borderWidth = 0
            pillLayer.borderColor = nil
        } else {
            pillLayer.isHidden = true
        }
        CATransaction.commit()
    }

    public override func drawBackground(in dirtyRect: NSRect) {}

    public override convenience init(frame frameRect: NSRect) {
        self.init(elevated: false)
        frame = frameRect
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
        needsDisplay = true
    }

    private func resolveColors() {
        resolvedFill = FlashColor.rowSelectionFill(elevated: isElevated, for: self)
    }

    public override var isSelected: Bool {
        didSet {
            applyState()
            needsDisplay = true
        }
    }

    public override func didAddSubview(_ subview: NSView) {
        super.didAddSubview(subview)
        (subview as? RowStateCell)?.applyRowState(selected: isSelected || isHovered)
    }

    private func applyState() {
        for case let cell as RowStateCell in subviews {
            cell.applyRowState(selected: isSelected || isHovered)
        }
    }

    public override func drawSelection(in dirtyRect: NSRect) {}

    // The fill is neutral, so the text keeps its token colours on a selected row.
    public override var interiorBackgroundStyle: NSView.BackgroundStyle { .normal }
}

extension ResultRow {
    /// True when this row represents a file or folder.
    public var isFileOrFolder: Bool {
        kind == Self.fileKind || kind == Self.dirKind
    }
}

/// Clean container framing a launcher row's icon: completely borderless for full-color app icons
/// and vibrant glossy gradient squircle tiles for built-in SF Symbol commands.
@MainActor
final class RowIconTileView: NSView {
    private(set) var isSelected = false
    private(set) var isFullColorIcon = false
    private(set) var tone: FlashIconTone = .indigo
    private let gradientLayer = CAGradientLayer()
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layerContentsRedrawPolicy = .onSetNeedsDisplay
        gradientLayer.startPoint = FlashIconTone.gradientStartPoint
        gradientLayer.endPoint = FlashIconTone.gradientEndPoint
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func setSelected(_ selected: Bool) {
        guard selected != isSelected else { return }
        isSelected = selected
        needsDisplay = true
    }

    func setFullColorIcon(_ fullColor: Bool) {
        guard fullColor != isFullColorIcon else { return }
        isFullColorIcon = fullColor
        needsDisplay = true
    }

    func setTone(_ newTone: FlashIconTone) {
        guard newTone != tone else { return }
        tone = newTone
        needsDisplay = true
    }

    override func layout() {
        super.layout()
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        gradientLayer.frame = bounds
        CATransaction.commit()
    }

    override func updateLayer() {
        guard let layer else { return }
        if gradientLayer.superlayer !== layer {
            layer.insertSublayer(gradientLayer, at: 0)
        }
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        layer.cornerRadius = PanelChromeMetrics.rowIconTileRadius
        layer.cornerCurve = .continuous
        if isFullColorIcon {
            gradientLayer.isHidden = true
            layer.masksToBounds = false
            layer.backgroundColor = nil
            layer.borderColor = nil
            layer.borderWidth = 0
        } else {
            gradientLayer.isHidden = false
            gradientLayer.frame = bounds
            gradientLayer.cornerRadius = PanelChromeMetrics.rowIconTileRadius
            gradientLayer.cornerCurve = .continuous
            gradientLayer.colors = tone.cgGradientColors
            layer.masksToBounds = true
            layer.backgroundColor = nil
            layer.borderColor =
                isSelected ? FlashIconTone.selectedSpecularBorderCGColor : FlashIconTone.specularBorderCGColor
            layer.borderWidth = PanelChromeMetrics.dividerWidth
        }
        CATransaction.commit()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }
}

/// One result: rounded-lg icon tile, title (matched letters in the match weight), subtitle in the
/// secondary colour, and the compact kind badge + mono keycap on the right.
@MainActor
public final class ResultCellView: NSTableCellView, RowStateCell {
    public static let identifier = NSUserInterfaceItemIdentifier("flash.result.cell")
    let iconTile = RowIconTileView()
    let icon = NSImageView()
    let title = NSTextField(labelWithString: "")
    let folder = NSTextField(labelWithString: "")
    let kind = NSTextField(labelWithString: "")
    /// Rows 1-9 of a list carry their ⌘ digit; the column is reserved on every row, so the kind
    /// labels line up whether a row has a digit or not.
    let keycap = KeycapView("", elevated: false)
    /// The accent pill behind the kind label of a badged row.
    let badge = NSView()
    private var row: ResultRow?
    private var isSelected = false
    private var isOutputLine = false
    private var isTemplateIcon = false
    private var isStacked = false
    private var cachedTitleWidth: CGFloat?
    /// The measured width of this row's accessory; dropped by `show`, so live output is measured
    /// once per change instead of on every layout and never fills the shared kind cache.
    private var cachedAccessoryWidth: CGFloat?
    private static var kindWidthCache: [String: CGFloat] = [:]

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        identifier = Self.identifier
        icon.imageScaling = .scaleProportionallyUpOrDown
        title.lineBreakMode = .byTruncatingTail
        // The real-app tests read a row's name from this element, not the folder or kind text.
        title.setAccessibilityIdentifier("flash.row.title")
        // The real-app look check lines the kind labels up across rows with and without a keycap.
        kind.setAccessibilityIdentifier("flash.row.kind")
        folder.font = FlashFont.subtitle
        folder.lineBreakMode = .byTruncatingMiddle
        kind.font = FlashFont.kindLabel
        kind.alignment = .right
        kind.lineBreakMode = .byTruncatingTail
        iconTile.addSubview(icon)
        badge.wantsLayer = true
        badge.isHidden = true
        badge.setAccessibilityElement(false)
        for view in [iconTile, title, folder, badge, kind, keycap] {
            addSubview(view)
        }
        // Read as part of the row's label, not as an element of its own.
        keycap.setAccessibilityElement(false)
        imageView = icon
        textField = title
        applyRowState(selected: false)
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    /// The digit of the row's ⌘ key (1-9), nil past the ninth row.
    public private(set) var digit: Int?

    /// The row's accessory is drawn as an accent badge: the release-notes row after an update.
    public private(set) var isBadged = false

    func show(
        _ row: ResultRow, image: NSImage?, folderText: String, digit: Int? = nil, showsKind: Bool = true,
        stacked: Bool = false, badged: Bool = false
    ) {
        self.row = row
        self.digit = digit
        let badge = badged && !row.accessory.isEmpty && !stacked
        if badge != isBadged {
            isBadged = badge
            applyBadgeStyle()
        }
        let outputLine = row.kind == ResultRow.outputLineKind && row.iconKey.isEmpty
        self.isOutputLine = outputLine
        self.isTemplateIcon = image?.isTemplate == true
        self.isStacked = stacked
        title.attributedStringValue = attributedTitle(
            row.title, matches: row.matches, selected: isSelected, cutInTheMiddle: row.isFileOrFolder,
            monospaced: outputLine, compact: stacked)
        cachedTitleWidth = nil
        cachedAccessoryWidth = nil
        folder.font = stacked ? FlashFont.clipboardStackedSubtitle : FlashFont.subtitle
        folder.lineBreakMode = stacked ? .byTruncatingTail : .byTruncatingMiddle
        folder.stringValue = folderText
        kind.stringValue = row.accessory.isEmpty ? (showsKind ? kindLabel(for: row.kind) : "") : row.accessory
        icon.image = outputLine ? nil : image
        icon.contentTintColor = isTemplateIcon ? FlashIconTone.glyphNSColor : nil
        iconTile.setTone(FlashIconTone.forResultRow(row))
        iconTile.setFullColorIcon(!isTemplateIcon && image != nil)
        iconTile.isHidden = outputLine
        icon.isHidden = outputLine
        keycap.glyph = digit.map(Self.digitKeycap) ?? ""
        // Resting rows carry no keycap noise: the ⌘ digit shows on the active row only.
        keycap.isHidden = digit == nil || !isSelected
        var axLabel = digit.map { "\(row.title), Command \($0)" } ?? row.title
        if !row.accessory.isEmpty {
            axLabel += ", \(row.accessory)"
        }
        title.setAccessibilityLabel(axLabel)
        needsLayout = true
    }

    private static let cachedDigitKeycaps: [String] = (1...9).map {
        ShortcutText.render(Shortcut(.letter(Character(String($0))), hasPrimary: true))
    }

    /// The row's ⌘ digit as one keycap ("⌘1"): next to the kind label "Command" a bare digit
    /// would read as part of the label.
    static func digitKeycap(_ digit: Int) -> String {
        if digit >= 1, digit <= cachedDigitKeycaps.count {
            return cachedDigitKeycaps[digit - 1]
        }
        return ShortcutText.render(Shortcut(.letter(Character(String(digit))), hasPrimary: true))
    }

    /// The accent badge (fill, rim, ink) or the plain kind label; colours are resolved per
    /// appearance because layer colours do not follow it.
    private func applyBadgeStyle() {
        badge.isHidden = !isBadged
        kind.alignment = isBadged ? .center : .right
        kind.font = isBadged ? FlashFont.footerMedium : FlashFont.kindLabel
        if isBadged {
            badge.layer?.backgroundColor = FlashColor.releaseBadgeFill(for: badge)
            badge.layer?.borderColor = FlashColor.releaseBadgeBorder(for: badge)
            badge.layer?.borderWidth = PanelMetrics.dividerWidth
            badge.layer?.cornerCurve = .continuous
            kind.textColor = FlashColor.releaseBadgeText
        } else {
            // A reused cell must not keep the accent ink on the next row's plain kind label.
            kind.textColor = isSelected ? LauncherGlass.mutedSelected : LauncherGlass.muted
        }
        needsLayout = true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        if isBadged { applyBadgeStyle() }
    }

    func applyRowState(selected: Bool) {
        let changed = selected != isSelected
        isSelected = selected
        folder.textColor = selected ? LauncherGlass.mutedSelected : LauncherGlass.subtitle
        let muted = selected ? LauncherGlass.mutedSelected : LauncherGlass.muted
        kind.textColor = isBadged ? FlashColor.releaseBadgeText : muted
        iconTile.setSelected(selected)
        keycap.isElevated = selected
        let hideKeycap = digit == nil || !selected || isStacked
        if keycap.isHidden != hideKeycap {
            keycap.isHidden = hideKeycap
            needsLayout = true
        }
        if isTemplateIcon {
            icon.contentTintColor = FlashIconTone.glyphNSColor
        }
        if changed, let row {
            title.attributedStringValue = attributedTitle(
                row.title, matches: row.matches, selected: selected, cutInTheMiddle: row.isFileOrFolder,
                monospaced: isOutputLine, compact: isStacked)
            cachedTitleWidth = nil
        }
    }

    public override var isFlipped: Bool { true }

    public override func layout() {
        super.layout()
        let height = bounds.height
        let tile = RowLayout.iconTileSize
        iconTile.frame = NSRect(x: RowLayout.leading, y: RowLayout.centred(tile, in: height), width: tile, height: tile)
        let glyph = isTemplateIcon ? PanelChromeMetrics.rowTemplateGlyphSize : PanelChromeMetrics.rowAppIconSize
        icon.frame = NSRect(
            x: RowLayout.centred(glyph, in: tile), y: RowLayout.centred(glyph, in: tile), width: glyph, height: glyph)
        if isStacked {
            keycap.frame = .zero
            kind.frame = .zero
            let textStart = RowLayout.textStart
            let textWidth = max(bounds.width - RowLayout.trailing - textStart, 0)
            let titleLine = FlashFont.lineHeight(FlashFont.clipboardStackedTitleMatch)
            if folder.stringValue.isEmpty {
                title.frame = NSRect(
                    x: textStart, y: RowLayout.centred(titleLine, in: height), width: textWidth, height: titleLine)
                folder.frame = .zero
            } else {
                let subLine = FlashFont.lineHeight(FlashFont.clipboardStackedSubtitle)
                let total = titleLine + ClipboardPreviewMetrics.stackedGap + subLine
                let topY = RowLayout.centred(total, in: height)
                title.frame = NSRect(x: textStart, y: topY, width: textWidth, height: titleLine)
                folder.frame = NSRect(
                    x: textStart, y: topY + titleLine + ClipboardPreviewMetrics.stackedGap, width: textWidth,
                    height: subLine)
            }
            return
        }
        let subtitleLine = FlashFont.lineHeight(FlashFont.subtitle)
        let kindLine = FlashFont.lineHeight(FlashFont.kindLabel)
        // The ⌘ digit column is kept on every row and only the selected row fills it, so the kind
        // labels line up and nothing on a row moves when the selection reaches it.
        let keycapWidth = max(RowLayout.keycapWidth, keycap.fittingWidth)
        let columnEnd = bounds.width - RowLayout.trailing
        keycap.frame = NSRect(
            x: columnEnd - keycapWidth, y: RowLayout.keycapY(in: height), width: keycapWidth,
            height: RowLayout.keycapHeight)
        let reservesColumn = !isOutputLine
        let kindText = kind.stringValue
        let kindEnd = reservesColumn ? keycap.frame.minX - RowLayout.numberGap : columnEnd
        // An accessory is row data (a keyword, an inline script's live output line): it may be
        // long and changes over time, so it stays out of the shared cache and never takes more than
        // what the title share leaves.
        let isAccessory = !(row?.accessory.isEmpty ?? true)
        let kindWidth: CGFloat
        if kindText.isEmpty {
            kindWidth = 0
        } else if isBadged {
            kindWidth = RowLayout.textWidth(kind) + 2 * RowLayout.badgePadding
        } else if isAccessory {
            let textStart = isOutputLine ? RowLayout.leading : RowLayout.textStart
            let maxWidth = (max(kindEnd - textStart, 0) * (1 - RowLayout.titleShare)).rounded(.down)
            let measured = cachedAccessoryWidth ?? RowLayout.textWidth(kind)
            cachedAccessoryWidth = measured
            kindWidth = min(measured, maxWidth)
        } else if let cached = Self.kindWidthCache[kindText] {
            kindWidth = cached
        } else {
            let measured = RowLayout.textWidth(kind)
            Self.kindWidthCache[kindText] = measured
            kindWidth = measured
        }
        if isBadged {
            let badgeHeight = RowLayout.keycapHeight
            badge.frame = NSRect(
                x: kindEnd - kindWidth, y: RowLayout.centred(badgeHeight, in: height), width: kindWidth,
                height: badgeHeight)
            badge.layer?.cornerRadius = badgeHeight / 2
            let badgeLine = FlashFont.lineHeight(FlashFont.footerMedium)
            kind.frame = NSRect(
                x: badge.frame.minX, y: RowLayout.centred(badgeLine, in: height), width: kindWidth,
                height: badgeLine)
        } else {
            kind.frame = NSRect(
                x: kindEnd - kindWidth, y: RowLayout.centred(kindLine, in: height), width: kindWidth,
                height: kindLine)
        }
        let textStart = isOutputLine ? RowLayout.leading : RowLayout.textStart
        let textEnd =
            isOutputLine && kindWidth == 0 && keycap.isHidden
            ? bounds.width - RowLayout.trailing
            : kind.frame.minX - RowLayout.labelGap
        let room = max(textEnd - textStart, 0)
        // With a subtitle the title leaves room for it; alone it may use the whole width.
        let hasFolder = !folder.stringValue.isEmpty
        let titleWidth: CGFloat
        if hasFolder {
            let measured = cachedTitleWidth ?? RowLayout.textWidth(title)
            cachedTitleWidth = measured
            titleWidth = min(measured, (room * RowLayout.titleShare).rounded(.down))
        } else {
            titleWidth = room
        }
        let titleLine = FlashFont.lineHeight(isOutputLine ? FlashFont.output : FlashFont.titleMatch)
        title.frame = NSRect(
            x: textStart, y: RowLayout.centred(titleLine, in: height), width: titleWidth, height: titleLine)
        if hasFolder {
            let folderStart = title.frame.maxX + RowLayout.subtitleGap
            folder.frame = NSRect(
                x: folderStart, y: RowLayout.centred(subtitleLine, in: height), width: max(textEnd - folderStart, 0),
                height: subtitleLine)
        } else if folder.frame != .zero {
            folder.frame = .zero
        }
    }
}

/// Label that renders Title Case section headers (`Suggestions`, `Commands`) while
/// keeping the raw title for VoiceOver and AX queries.
@MainActor
final class SectionHeaderTextField: NSTextField {
    var rawTitle = ""

    func showHeader(_ title: String) {
        rawTitle = title
        attributedStringValue = NSAttributedString(
            string: title,
            attributes: [
                .font: FlashFont.sectionHeader,
                .foregroundColor: LauncherGlass.muted,
                .kern: FlashFont.sectionHeaderKerning,
            ])
        setAccessibilityLabel("\(title), section")
    }

    override func accessibilityValue() -> String? {
        rawTitle
    }
}

/// A section header line of the empty window ("Pinned", "Suggestions"): a quiet Title Case label,
/// never selected, announced as a section. A header below rows is taller by the section gap, so its
/// text sits at the bottom, on the header's own height.
@MainActor
public final class SectionHeaderCellView: NSTableCellView {
    public static let identifier = NSUserInterfaceItemIdentifier("flash.section.header")
    let label = SectionHeaderTextField(labelWithString: "")

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        identifier = Self.identifier
        label.font = FlashFont.sectionHeader
        label.textColor = LauncherGlass.muted
        // The real-app steps tell a section's name from a row title by this identifier.
        label.setAccessibilityIdentifier(PanelContentView.headerIdentifier)
        addSubview(label)
        textField = label
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    func show(_ title: String) {
        label.showHeader(title)
        setAccessibilityLabel("\(title), section")
    }

    public override var isFlipped: Bool { true }

    public override func layout() {
        super.layout()
        let line = FlashFont.lineHeight(FlashFont.sectionHeader)
        let top = bounds.height - PanelMetrics.headerHeight
        label.frame = NSRect(
            x: RowLayout.leading, y: top + RowLayout.centred(line, in: PanelMetrics.headerHeight),
            width: max(bounds.width - RowLayout.leading - RowLayout.trailing, 0), height: line)
    }
}

/// The cold-start hint under the settings row; never selected.
@MainActor
public final class HintCellView: NSTableCellView {
    public static let identifier = NSUserInterfaceItemIdentifier("flash.hint")
    let label = NSTextField(labelWithString: "")

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        identifier = Self.identifier
        label.font = FlashFont.body
        label.textColor = FlashColor.textTertiary
        label.setAccessibilityIdentifier("flash.hint")
        addSubview(label)
        textField = label
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    func show(_ text: String) {
        label.stringValue = text
        label.setAccessibilityLabel(text)
    }

    public override var isFlipped: Bool { true }

    public override func layout() {
        super.layout()
        let line = FlashFont.lineHeight(FlashFont.body)
        label.frame = NSRect(
            x: RowLayout.textStart, y: RowLayout.centred(line, in: bounds.height),
            width: max(bounds.width - RowLayout.textStart - RowLayout.trailing, 0), height: line)
    }
}
