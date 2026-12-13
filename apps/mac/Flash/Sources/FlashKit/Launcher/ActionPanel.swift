import AppKit
import FlashCore

/// One entry of the ⌘K list: the core's action with the name and shortcut the list shows.
public struct PanelActionItem: Equatable, Sendable {
    public let action: RowAction
    /// The core's title, with the front app's name put into the core's template where it has one.
    /// The name is shown, never logged, and never sent to the core.
    public let name: String
    public let shortcut: String

    public init(_ action: RowAction, frontApp: String? = nil) {
        self.action = action
        self.name = action.title(frontApp: frontApp)
        if action.shortcut != nil {
            self.shortcut = ShortcutText.render(action.shortcut)
        } else if action.isTertiary {
            self.shortcut = ShortcutText.tertiary
        } else {
            self.shortcut = ""
        }
    }

    /// The accessible label spoken for this action: its name, followed by its shortcut when present.
    public var spokenName: String {
        shortcut.isEmpty ? name : "\(name), \(shortcut)"
    }
}

/// The actions whose name holds `query`, ignoring case and accents. The list is at most a dozen
/// items, so a scan per key costs nothing.
public func filterActions(_ items: [PanelActionItem], query: String) -> [PanelActionItem] {
    let wanted = query.trimmingCharacters(in: .whitespaces)
    guard !wanted.isEmpty else { return items }
    return items.filter {
        $0.name.range(of: wanted, options: [.caseInsensitive, .diacriticInsensitive]) != nil
    }
}

/// The ⌘K list's own window: a child of the launcher, so it may reach past the launcher's top
/// edge, and key while open, since its filter field cannot be the launcher's first responder.
@MainActor
public final class ActionsWindow: FloatingPanel {
    /// A shortcut typed while the list holds the key; the launcher's own commands run as if typed
    /// there. Returns whether the key was taken.
    public var onCommand: (@MainActor (PanelCommand) -> Bool)?

    public init(list: ActionListView) {
        // Made with the launcher, so opening the list builds no window object; its window-server
        // side is deferred to the first ⌘K, which keeps it out of the launcher's first show.
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: ActionListView.width, height: ActionListView.fieldHeight),
            defer: true, accessibilityIdentifier: "flash.actions.window")
        contentView = list
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard
            let command = PanelCommand.forKey(
                characters: event.charactersIgnoringModifiers, modifiers: event.modifierFlags, keyCode: event.keyCode)
        else { return super.performKeyEquivalent(with: event) }
        // ⌘digit and launcher jump/nav keys act on the launcher list, which the actions window
        // covers: drop them while the actions window is open.
        switch command {
        case .openRow, .openWidget, .sectionUp, .sectionDown, .selectNext, .selectPrevious:
            return true
        default:
            break
        }
        // The edit keys act on this window's own filter field; the rest are the launcher's.
        if let selector = command.selector {
            return firstResponder?.tryToPerform(selector, with: self) ?? false
        }
        return onCommand?(command) ?? false
    }

    /// The list's frame for `listHeight` on screen: `ActionListView.offset` in from the launcher's
    /// right edge, its bottom that far above the footer, growing upward to at most
    /// `actions.maxVisibleItems` items and never higher than that offset below the search row's
    /// divider, so it stays inside the launcher; a short screen keeps at least one item. The list
    /// scrolls past that.
    public static func frame(listHeight: CGFloat, launcher: NSRect, visible: NSRect) -> NSRect {
        let offset = ActionListView.offset
        let bottom = launcher.minY + PanelMetrics.footerHeight + offset
        let top = launcher.maxY - PanelMetrics.searchRowHeight - PanelMetrics.dividerWidth - offset
        let room = max(min(top, visible.maxY) - bottom, 0)
        let item = ActionListView.rowHeight
        let chrome = ActionListView.chromeHeight
        let fitting = max(((room - chrome) / item).rounded(.down), 1)
        let items = min(CGFloat(ActionListView.maxVisibleItems), fitting)
        let height = min(listHeight, chrome + items * item)
        return NSRect(
            x: launcher.maxX - offset - ActionListView.width, y: bottom, width: ActionListView.width, height: height)
    }
}

/// The ⌘K list: the selected row's title, rows of actions above its own filter field, on the
/// elevated surface. It lives in its own window above the launcher's footer.
@MainActor
public final class ActionListView: NSView {
    public static let width = PanelChromeMetrics.actionsWidth
    /// From the launcher's right edge and from the top of its footer.
    public static let offset = CGFloat(FlashTokens.Actions.offset)
    public static let fieldHeight = CGFloat(FlashTokens.Actions.filterHeight)
    public static let rowHeight = CGFloat(FlashTokens.Actions.itemHeight)
    /// Above the first row and below the last, like the launcher's row inset.
    static let padding = CGFloat(FlashTokens.Launcher.rowInset)

    public let field = NSTextField()
    /// The selected row's title, drawn left in the header bar.
    public let header = NSTextField(labelWithString: "")
    /// The selected row's kind badge, drawn right in the header bar.
    public let kindBadge = NSTextField(labelWithString: "")
    public let table = NSTableView()
    private let scroll = NSScrollView()
    let headerDivider = NSView()
    let divider = NSView()
    private let filterStrip = NSView()
    /// The list's Liquid Glass, matching the launcher's, with the elevated surface as its fill.
    let backdrop = GlassBackdropView(
        cornerRadius: CGFloat(FlashTokens.Radius.popover), fill: { LauncherGlass.actionsFill(for: $0) },
        tint: { LauncherGlass.actionsTint(for: $0) }, lift: { LauncherGlass.lift(for: $0) })
    private let filterIcon = NSImageView()
    private var all: [PanelActionItem] = []
    public private(set) var shown: [PanelActionItem] = []
    private var savedTitle = ""
    private var savedKind = ""
    private var allApps: [OpenWithApp] = []
    public private(set) var shownApps: [OpenWithApp] = []
    public private(set) var isShowingOpenWith = false
    public private(set) var selection = 0
    /// Enter on an action.
    public var onRun: (@MainActor (RowAction) -> Void)?
    /// Enter on an app in the Open With sub-list.
    public var onPickOpenWith: (@MainActor (OpenWithApp) -> Void)?
    /// Esc: only the list closes.
    public var onClose: (@MainActor () -> Void)?
    /// The shown items changed, so the list's height did.
    public var onHeightChange: (@MainActor () -> Void)?
    /// Resolves an app icon for an Open With entry.
    public var appIcon: (@MainActor (URL) -> NSImage?)?
    private let announcer: Announcer?

    public init(announcer: Announcer?) {
        self.announcer = announcer
        super.init(frame: NSRect(x: 0, y: 0, width: Self.width, height: Self.fieldHeight))
        wantsLayer = true
        layer?.cornerRadius = CGFloat(FlashTokens.Radius.popover)
        layer?.masksToBounds = true
        layer?.borderWidth = PanelMetrics.dividerWidth
        layer?.cornerCurve = .continuous
        addSubview(backdrop)
        // As its window's content view it is an element of its own, or AX would skip to its children.
        setAccessibilityElement(true)
        setAccessibilityIdentifier("flash.actions")
        setAccessibilityLabel("Actions")
        setAccessibilityRole(.list)
        filterStrip.wantsLayer = true
        addSubview(filterStrip)
        filterIcon.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)
        filterIcon.image?.isTemplate = true
        filterIcon.contentTintColor = FlashColor.textSecondary
        filterIcon.imageScaling = .scaleProportionallyUpOrDown
        filterIcon.setAccessibilityElement(false)
        addSubview(filterIcon)
        field.isBordered = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = FlashFont.subtitle
        field.textColor = FlashColor.textPrimary
        field.placeholderAttributedString = NSAttributedString(
            string: Self.placeholder,
            attributes: [.font: FlashFont.subtitle, .foregroundColor: FlashColor.textTertiary])
        field.setAccessibilityLabel(Self.placeholder)
        field.cell?.usesSingleLineMode = true
        field.setAccessibilityIdentifier("flash.actions.query")
        field.delegate = self
        addSubview(field)
        header.font = FlashFont.sectionHeader
        header.textColor = FlashColor.textSecondary
        header.lineBreakMode = .byTruncatingTail
        header.setAccessibilityIdentifier("flash.actions.header")
        addSubview(header)
        kindBadge.font = FlashFont.sectionHeader
        kindBadge.textColor = FlashColor.textTertiary
        kindBadge.alignment = .right
        kindBadge.setAccessibilityElement(false)
        addSubview(kindBadge)
        headerDivider.wantsLayer = true
        // The action list title sits on the popover's glass with no rule under it.
        headerDivider.isHidden = true
        addSubview(headerDivider)
        divider.wantsLayer = true
        addSubview(divider)
        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("flash.actions.column"))
        table.addTableColumn(column)
        table.headerView = nil
        // The list view is a plain container to AX, so the table carries the identifier the
        // real-app tests find the open list by.
        table.setAccessibilityIdentifier("flash.actions.table")
        table.rowHeight = Self.rowHeight
        table.intercellSpacing = .zero
        table.selectionHighlightStyle = .none
        table.backgroundColor = .clear
        table.style = .plain
        table.refusesFirstResponder = true
        table.dataSource = self
        table.delegate = self
        scroll.documentView = table
        scroll.drawsBackground = false
        // The list scrolls past `maxVisibleItems`, under an overlay scroller that takes no width.
        scroll.hasVerticalScroller = true
        scroll.scrollerStyle = .overlay
        scroll.borderType = .noBorder
        addSubview(scroll)
        resolveColors()
        NotificationCenter.default.addObserver(
            self, selector: #selector(scrollerStyleChanged),
            name: NSScroller.preferredScrollerStyleDidChangeNotification,
            object: nil)
    }

    // AppKit sets every scroll view's style again when the user's preference changes.
    @objc private func scrollerStyleChanged() {
        scroll.scrollerStyle = .overlay
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    /// The filter field's hint.
    public static let placeholder = "Search for actions\u{2026}"
    /// The header line above the first item.
    static let headerHeight = PanelMetrics.headerHeight

    /// Items shown before the list scrolls.
    public static let maxVisibleItems = Int(FlashTokens.Actions.maxVisibleItems)
    /// Everything but the items: the header, the two row paddings, the divider and the filter.
    public static var chromeHeight: CGFloat {
        headerHeight + 2 * padding + PanelMetrics.dividerWidth + fieldHeight
    }

    /// The height for the shown actions: the header, the rows with their padding, the divider and
    /// the filter.
    public var preferredHeight: CGFloat {
        let count = isShowingOpenWith ? shownApps.count : shown.count
        return Self.chromeHeight + CGFloat(max(count, 1)) * Self.rowHeight
    }

    /// Shows `items` under `title` and optional right-aligned `kind` badge.
    public func show(_ items: [PanelActionItem], title: String = "", kind: String = "") {
        isShowingOpenWith = false
        allApps = []
        shownApps = []
        savedTitle = title
        savedKind = kind
        header.stringValue = title
        kindBadge.stringValue = kind
        all = items
        field.stringValue = ""
        apply(filterActions(all, query: ""))
    }

    /// Refreshes `items` and `title` while the list stays open, preserving the active filter and selection.
    public func refresh(_ items: [PanelActionItem], title: String = "", kind: String? = nil) {
        savedTitle = title
        if let kind { savedKind = kind }
        all = items
        guard !isShowingOpenWith else { return }
        header.stringValue = title
        kindBadge.stringValue = savedKind
        let previousKind = shown.indices.contains(selection) ? shown[selection].action.kind : nil
        apply(filterActions(all, query: field.stringValue))
        if let previousKind, let restored = shown.firstIndex(where: { $0.action.kind == previousKind }) {
            selection = restored
            table.selectRowIndexes(IndexSet(integer: restored), byExtendingSelection: false)
        }
    }

    /// Switches the ⌘K window to the Open With sub-list; Esc or Backspace on an empty filter
    /// returns to the row's action list.
    public func showOpenWith(_ apps: [OpenWithApp]) {
        isShowingOpenWith = true
        allApps = apps
        header.stringValue = "Open With"
        kindBadge.stringValue = ""
        field.stringValue = ""
        applyApps(filterOpenWithApps(allApps, query: ""))
    }

    /// Returns from the Open With sub-list back to the row's action list.
    public func returnToActions() {
        guard isShowingOpenWith else { return }
        isShowingOpenWith = false
        allApps = []
        shownApps = []
        header.stringValue = savedTitle
        kindBadge.stringValue = savedKind
        field.stringValue = ""
        apply(filterActions(all, query: ""))
    }

    private func apply(_ items: [PanelActionItem]) {
        shown = items
        selection = 0
        table.reloadData()
        if !shown.isEmpty {
            table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
        }
        needsLayout = true
        onHeightChange?()
    }

    private func applyApps(_ apps: [OpenWithApp]) {
        shownApps = apps
        selection = 0
        table.reloadData()
        if !shownApps.isEmpty {
            table.selectRowIndexes(IndexSet(integer: 0), byExtendingSelection: false)
        }
        needsLayout = true
        onHeightChange?()
    }

    public func moveSelection(by delta: Int) {
        let count = isShowingOpenWith ? shownApps.count : shown.count
        guard count > 0 else { return }
        let target = min(max(selection + delta, 0), count - 1)
        guard target != selection else { return }
        selection = target
        table.selectRowIndexes(IndexSet(integer: target), byExtendingSelection: false)
        table.scrollRowToVisible(target)
        let spoken = isShowingOpenWith ? shownApps[target].spokenName : shown[target].spokenName
        // The name and the shortcut are spoken; neither is logged.
        announcer?.announce(spoken)
    }

    public func runSelected() {
        if isShowingOpenWith {
            guard shownApps.indices.contains(selection) else { return }
            onPickOpenWith?(shownApps[selection])
            return
        }
        guard shown.indices.contains(selection) else { return }
        onRun?(shown[selection].action)
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    private func resolveColors() {
        // The glass and its fill are the surface; the layer only clips and draws the rim.
        layer?.backgroundColor = FlashColor.clearCGColor
        backdrop.applyColors()
        layer?.borderColor = FlashColor.cgColor(FlashColor.strokeOverlay, for: self)
        let divColor = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
        headerDivider.layer?.backgroundColor = divColor
        divider.layer?.backgroundColor = divColor
        filterStrip.layer?.backgroundColor = FlashColor.actionsFilterBackground(for: self)
    }

    public override var isFlipped: Bool { true }

    public override func layout() {
        super.layout()
        let line = PanelMetrics.dividerWidth
        backdrop.frame = bounds
        let fieldTop = bounds.height - Self.fieldHeight
        filterStrip.frame = NSRect(x: 0, y: fieldTop, width: bounds.width, height: Self.fieldHeight)
        divider.frame = NSRect(x: 0, y: fieldTop - line, width: bounds.width, height: line)
        let inset = CGFloat(FlashTokens.Space.m)
        let iconSide = PanelChromeMetrics.actionsFilterIconSize
        filterIcon.frame = NSRect(
            x: inset, y: fieldTop + RowLayout.centred(iconSide, in: Self.fieldHeight),
            width: iconSide, height: iconSide)
        let fieldX = filterIcon.frame.maxX + PanelChromeMetrics.actionsFilterIconGap
        let fieldLine = FlashFont.lineHeight(FlashFont.subtitle)
        field.frame = NSRect(
            x: fieldX, y: fieldTop + RowLayout.centred(fieldLine, in: Self.fieldHeight),
            width: max(bounds.width - inset - fieldX, 0), height: fieldLine)
        let headerBox = Self.headerHeight + Self.padding
        let badgeWidth = kindBadge.stringValue.isEmpty ? 0 : RowLayout.textWidth(kindBadge)
        let badgeLine = FlashFont.lineHeight(FlashFont.sectionHeader)
        kindBadge.frame = NSRect(
            x: bounds.width - inset - badgeWidth, y: RowLayout.centred(badgeLine, in: headerBox),
            width: badgeWidth, height: badgeLine)
        let headerLine = FlashFont.lineHeight(FlashFont.sectionHeader)
        let headerEnd = badgeWidth == 0 ? bounds.width - inset : kindBadge.frame.minX - CGFloat(FlashTokens.Space.s)
        header.frame = NSRect(
            x: inset, y: RowLayout.centred(headerLine, in: headerBox),
            width: max(headerEnd - inset, 0), height: headerLine)
        headerDivider.frame = NSRect(x: 0, y: headerBox - line, width: bounds.width, height: line)
        let listTop = headerBox + CGFloat(FlashTokens.Space.xs)
        let listBottomPad = CGFloat(FlashTokens.Space.xs)
        scroll.frame = NSRect(
            x: Self.padding, y: listTop, width: max(bounds.width - 2 * Self.padding, 0),
            height: max(fieldTop - line - listBottomPad - listTop, 0))
        table.tableColumns.first?.width = scroll.contentSize.width
    }
}

extension ActionListView: NSTextFieldDelegate {
    public func controlTextDidChange(_ notification: Notification) {
        if isShowingOpenWith {
            applyApps(filterOpenWithApps(allApps, query: field.stringValue))
        } else {
            apply(filterActions(all, query: field.stringValue))
        }
    }

    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.moveUp(_:)):
            moveSelection(by: -1)
        case #selector(NSResponder.moveDown(_:)):
            moveSelection(by: 1)
        case #selector(NSResponder.insertNewline(_:)):
            runSelected()
        case #selector(NSResponder.cancelOperation(_:)):
            if isShowingOpenWith {
                returnToActions()
            } else {
                onClose?()
            }
        case #selector(NSResponder.deleteBackward(_:)):
            guard isShowingOpenWith, field.stringValue.isEmpty else { return false }
            returnToActions()
        case #selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:)),
            #selector(NSResponder.insertNewlineIgnoringFieldEditor(_:)),
            #selector(NSResponder.insertLineBreak(_:)):
            // A field editor takes Tab as the end of editing and Option/Control-Return as a newline;
            // the filter stays single-line and keeps the keyboard.
            break
        default:
            return false
        }
        return true
    }
}

extension ActionListView: NSTableViewDataSource, NSTableViewDelegate {
    public func numberOfRows(in tableView: NSTableView) -> Int {
        if isShowingOpenWith {
            return shownApps.isEmpty ? 1 : shownApps.count
        }
        return shown.count
    }

    public func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        if isShowingOpenWith {
            let cell = OpenWithCellView(frame: .zero)
            if shownApps.indices.contains(row) {
                let app = shownApps[row]
                cell.show(app, icon: appIcon?(app.url))
            } else {
                cell.showEmpty(allApps.isEmpty ? "No app opens this item" : "No matching apps")
            }
            return cell
        }
        let cell = ActionCellView(frame: .zero)
        if shown.indices.contains(row) {
            cell.show(shown[row])
        }
        return cell
    }

    public func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        ResultRowView(elevated: true)
    }

    public func tableViewSelectionDidChange(_ notification: Notification) {
        let row = table.selectedRow
        if row >= 0 { selection = row }
    }
}

/// One action: crisp SF Symbol icon, action name, and monospaced keycaps right. Destructive
/// actions draw in the danger colour until selected or hovered.
@MainActor
final class ActionCellView: NSTableCellView, RowStateCell {
    let iconView = NSImageView()
    let name = NSTextField(labelWithString: "")
    private var keys: [KeycapView] = []
    private var isDestructive = false
    private var isHighlighted = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        iconView.imageScaling = .scaleProportionallyUpOrDown
        iconView.setAccessibilityElement(false)
        addSubview(iconView)
        name.font = FlashFont.actionItem
        name.lineBreakMode = .byTruncatingTail
        addSubview(name)
        imageView = iconView
        textField = name
        applyRowState(selected: false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func show(_ item: PanelActionItem) {
        if !item.action.icon.isEmpty,
            let symbol = RichUISymbols.symbolName(for: item.action.icon),
            let img = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        {
            img.isTemplate = true
            iconView.image = img
        } else {
            iconView.image = ActionSymbols.image(for: item.action)
        }
        name.stringValue = item.action.section.isEmpty ? item.name : "\(item.action.section) \u{00B7} \(item.name)"
        isDestructive = item.action.isDestructive
        applyRowState(selected: isHighlighted)
        for key in keys {
            key.removeFromSuperview()
        }
        keys = item.shortcut.map { KeycapView(String($0)) }
        for key in keys {
            key.setAccessibilityElement(false)
            addSubview(key)
        }
        setAccessibilityLabel(item.spokenName)
        needsLayout = true
    }

    func applyRowState(selected: Bool) {
        isHighlighted = selected
        if selected {
            name.textColor = FlashColor.textOnSelection
            iconView.contentTintColor = FlashColor.textOnSelection
        } else {
            name.textColor = isDestructive ? FlashColor.statusDanger : FlashColor.textPrimary
            iconView.contentTintColor = isDestructive ? FlashColor.statusDanger : FlashColor.textSecondary
        }
    }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        let keyHeight = CGFloat(FlashTokens.Launcher.keycapHeight)
        let small = CGFloat(FlashTokens.Space.xs)
        var right = bounds.width - RowLayout.trailing
        for key in keys.reversed() {
            let width = key.fittingWidth
            key.frame = NSRect(
                x: right - width, y: RowLayout.centred(keyHeight, in: bounds.height), width: width, height: keyHeight)
            right = key.frame.minX - small
        }
        let iconSide = PanelChromeMetrics.actionsIconSize
        iconView.frame = NSRect(
            x: RowLayout.leading, y: RowLayout.centred(iconSide, in: bounds.height),
            width: iconSide, height: iconSide)
        let textX = iconView.frame.maxX + PanelChromeMetrics.actionsIconGap
        let line = FlashFont.lineHeight(FlashFont.actionItem)
        let end = keys.isEmpty ? right : right - RowLayout.labelGap
        name.frame = NSRect(
            x: textX, y: RowLayout.centred(line, in: bounds.height),
            width: max(end - textX, 0), height: line)
    }
}

/// One app row in the Open With sub-list: app icon, display name, and optional "Default" tag.
@MainActor
final class OpenWithCellView: NSTableCellView, RowStateCell {
    private let iconView = NSImageView()
    private let name = NSTextField(labelWithString: "")
    private let accessory = NSTextField(labelWithString: "")
    private var isEmptyRow = false

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        iconView.imageScaling = .scaleProportionallyUpOrDown
        addSubview(iconView)
        name.font = FlashFont.body
        name.lineBreakMode = .byTruncatingTail
        addSubview(name)
        accessory.font = FlashFont.footer
        accessory.alignment = .right
        addSubview(accessory)
        textField = name
        applyRowState(selected: false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func show(_ app: OpenWithApp, icon: NSImage?) {
        isEmptyRow = false
        iconView.image = icon
        iconView.isHidden = icon == nil
        name.stringValue = app.name
        accessory.stringValue = app.isDefault ? "Default" : ""
        accessory.isHidden = !app.isDefault
        applyRowState(selected: false)
        setAccessibilityLabel(app.spokenName)
        needsLayout = true
    }

    func showEmpty(_ text: String) {
        isEmptyRow = true
        iconView.isHidden = true
        name.stringValue = text
        accessory.isHidden = true
        applyRowState(selected: false)
        setAccessibilityLabel(text)
        needsLayout = true
    }

    func applyRowState(selected: Bool) {
        if isEmptyRow {
            name.textColor = FlashColor.textSecondary
            return
        }
        name.textColor = selected ? FlashColor.textOnSelection : FlashColor.textPrimary
        accessory.textColor = selected ? FlashColor.textOnSelectionSecondary : FlashColor.textSecondary
    }

    override var isFlipped: Bool { true }

    override func layout() {
        super.layout()
        let iconSide = CGFloat(FlashTokens.Launcher.footerMarkSize)
        var left = RowLayout.leading
        if !iconView.isHidden {
            iconView.frame = NSRect(
                x: left, y: RowLayout.centred(iconSide, in: bounds.height), width: iconSide, height: iconSide)
            left = iconView.frame.maxX + CGFloat(FlashTokens.Space.s)
        }
        var right = bounds.width - RowLayout.trailing
        if !accessory.isHidden {
            let accWidth = RowLayout.textWidth(accessory)
            let accLine = FlashFont.lineHeight(FlashFont.footer)
            accessory.frame = NSRect(
                x: right - accWidth, y: RowLayout.centred(accLine, in: bounds.height),
                width: accWidth, height: accLine)
            right = accessory.frame.minX - RowLayout.labelGap
        }
        let line = FlashFont.lineHeight(FlashFont.body)
        name.frame = NSRect(
            x: left, y: RowLayout.centred(line, in: bounds.height),
            width: max(right - left, 0), height: line)
    }
}
