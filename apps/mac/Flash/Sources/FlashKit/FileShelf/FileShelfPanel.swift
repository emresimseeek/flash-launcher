import AppKit
import Carbon.HIToolbox
import Foundation
import UniformTypeIdentifiers

/// Borderless, always-on-top floating File Shelf panel following the `FloatingPanel` pattern.
@MainActor
public final class FileShelfPanel: NSPanel {
    public let shelfView: FileShelfContentView

    public var onHide: (@MainActor () -> Void)?
    public var onDropURLs: (@MainActor ([URL]) -> Void)?
    public var onRemoveID: (@MainActor (UUID) -> Void)?
    public var onRemoveSelected: (@MainActor (IndexSet) -> Void)?
    public var onCopyPaths: (@MainActor (IndexSet) -> Void)?
    public var onReveal: (@MainActor (IndexSet) -> Void)?
    public var onClear: (@MainActor () -> Void)?

    public init(contentRect: NSRect) {
        self.shelfView = FileShelfContentView(frame: NSRect(origin: .zero, size: contentRect.size))
        super.init(
            contentRect: contentRect,
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: true
        )
        isFloatingPanel = true
        appearance = NSAppearance(named: .darkAqua)
        level = .floating
        hidesOnDeactivate = false
        becomesKeyOnlyIfNeeded = false
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        isReleasedWhenClosed = false
        isMovableByWindowBackground = true
        animationBehavior = .none
        setAccessibilityIdentifier("flash.fileshelf.panel")
        setAccessibilityLabel("File Shelf")
        contentView = shelfView

        shelfView.onClose = { [weak self] in self?.onHide?() }
        shelfView.onDropURLs = { [weak self] urls in self?.onDropURLs?(urls) }
        shelfView.onRemoveID = { [weak self] id in self?.onRemoveID?(id) }
        shelfView.onCopyPaths = { [weak self] in
            guard let self else { return }
            self.onCopyPaths?(self.shelfView.selectedRowIndexes)
        }
        shelfView.onReveal = { [weak self] in
            guard let self else { return }
            self.onReveal?(self.shelfView.selectedRowIndexes)
        }
        shelfView.onClear = { [weak self] in self?.onClear?() }
    }

    public override var canBecomeKey: Bool { true }
    public override var canBecomeMain: Bool { false }

    public func render(items: [FileShelfItem], summary: String) {
        shelfView.render(items: items, summary: summary)
    }

    public func releaseCallbacks() {
        onHide = nil
        onDropURLs = nil
        onRemoveID = nil
        onRemoveSelected = nil
        onCopyPaths = nil
        onReveal = nil
        onClear = nil
        shelfView.releaseCallbacks()
    }

    public override func cancelOperation(_ sender: Any?) {
        onHide?()
    }

    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if handleShortcut(event) {
            return true
        }
        return super.performKeyEquivalent(with: event)
    }

    public override func keyDown(with event: NSEvent) {
        if handleShortcut(event) {
            return
        }
        super.keyDown(with: event)
    }

    /// Handles File Shelf shortcuts (`Esc`/`⌘W` hide, `⌫` delete selected, `⌘C` copy paths,
    /// `⌘R` reveal in Finder, `⌘⇧⌫` clear shelf).
    @discardableResult
    public func handleShortcut(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection([.command, .option, .control, .shift])
        let keyCode = Int(event.keyCode)

        if keyCode == kVK_Escape && mods.isEmpty {
            onHide?()
            return true
        }
        if (keyCode == kVK_Delete || keyCode == kVK_ForwardDelete) && mods.isEmpty {
            onRemoveSelected?(shelfView.selectedRowIndexes)
            return true
        }
        if (keyCode == kVK_Delete || keyCode == kVK_ForwardDelete) && mods == [.command, .shift] {
            onClear?()
            return true
        }
        guard mods.contains(.command), !mods.contains(.control), !mods.contains(.option) else {
            return false
        }
        let chars = event.charactersIgnoringModifiers?.lowercased() ?? ""
        switch chars {
        case "w":
            onHide?()
            return true
        case "c":
            onCopyPaths?(shelfView.selectedRowIndexes)
            return true
        case "r":
            onReveal?(shelfView.selectedRowIndexes)
            return true
        default:
            return false
        }
    }
}

/// Space Black Matte File Shelf surface supporting `NSDraggingDestination` (drop files in) and
/// `NSDraggingSource` (drag single or multiple files out to any app).
@MainActor
public final class FileShelfContentView: NSView {
    private let card = NSView()
    private let headerDivider = NSView()
    private let footerDivider = NSView()
    private let titleLabel = NSTextField(labelWithString: "File Shelf")
    public let summaryLabel = NSTextField(labelWithString: "Empty")
    public let closeButton = PinOverlayIconButton(
        symbol: "xmark", label: "Hide File Shelf", id: "flash.fileshelf.close")
    public let table = NSTableView()
    private let scroll = NSScrollView()
    public let emptyHint = NSTextField(wrappingLabelWithString: "Drop files here or use Add to File Shelf")
    public let copyPathsButton = FileShelfPillButton(
        title: "Copy Paths", symbol: "doc.on.doc", id: "flash.fileshelf.copyPaths")
    public let revealButton = FileShelfPillButton(
        title: "Reveal", symbol: "folder", id: "flash.fileshelf.reveal")
    public let clearButton = FileShelfPillButton(
        title: "Clear", symbol: "trash", id: "flash.fileshelf.clear")

    public private(set) var items: [FileShelfItem] = []
    public private(set) var isDropTargeted = false

    public var onClose: (@MainActor () -> Void)?
    public var onDropURLs: (@MainActor ([URL]) -> Void)?
    public var onRemoveID: (@MainActor (UUID) -> Void)?
    public var onCopyPaths: (@MainActor () -> Void)?
    public var onReveal: (@MainActor () -> Void)?
    public var onClear: (@MainActor () -> Void)?
    /// Row and drag icons by type, never by file: asking a staged file for its own icon on the main
    /// thread could download a cloud-only file or stall on a server that no longer answers.
    public var fileIcons = FileIcons()

    public var selectedRowIndexes: IndexSet { table.selectedRowIndexes }
    public override var isFlipped: Bool { true }

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("flash.fileshelf.content")

        registerForDraggedTypes([.fileURL])

        card.wantsLayer = true
        card.layer?.cornerRadius = FileShelfMetrics.cornerRadius
        card.layer?.borderWidth = FileShelfMetrics.borderWidth
        card.layer?.masksToBounds = true
        addSubview(card)

        titleLabel.font = FlashFont.actionHeader
        titleLabel.textColor = FlashColor.textPrimary
        titleLabel.lineBreakMode = .byTruncatingTail
        titleLabel.setAccessibilityIdentifier("flash.fileshelf.title")
        card.addSubview(titleLabel)

        summaryLabel.font = FlashFont.badge
        summaryLabel.textColor = FlashColor.textSecondary
        summaryLabel.alignment = .right
        summaryLabel.lineBreakMode = .byTruncatingHead
        summaryLabel.setAccessibilityIdentifier("flash.fileshelf.summary")
        card.addSubview(summaryLabel)

        closeButton.onClick = { [weak self] in self?.onClose?() }
        card.addSubview(closeButton)

        headerDivider.wantsLayer = true
        card.addSubview(headerDivider)

        let column = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("flash.fileshelf.column"))
        table.addTableColumn(column)
        table.headerView = nil
        table.rowHeight = FileShelfMetrics.rowHeight
        table.intercellSpacing = .zero
        table.backgroundColor = .clear
        table.style = .plain
        table.allowsMultipleSelection = true
        table.setDraggingSourceOperationMask([.copy, .move, .link], forLocal: false)
        table.setDraggingSourceOperationMask([.copy, .move, .link], forLocal: true)
        table.setAccessibilityIdentifier("flash.fileshelf.table")
        table.dataSource = self
        table.delegate = self

        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.hasVerticalScroller = true
        scroll.scrollerStyle = .overlay
        card.addSubview(scroll)

        emptyHint.font = FlashFont.subtitle
        emptyHint.textColor = FlashColor.textTertiary
        emptyHint.alignment = .center
        emptyHint.setAccessibilityIdentifier("flash.fileshelf.empty")
        card.addSubview(emptyHint)

        footerDivider.wantsLayer = true
        card.addSubview(footerDivider)

        copyPathsButton.onClick = { [weak self] in self?.onCopyPaths?() }
        revealButton.onClick = { [weak self] in self?.onReveal?() }
        clearButton.onClick = { [weak self] in self?.onClear?() }
        card.addSubview(copyPathsButton)
        card.addSubview(revealButton)
        card.addSubview(clearButton)

        resolveColors()
        updateEmptyState()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func render(items: [FileShelfItem], summary: String) {
        self.items = items
        summaryLabel.stringValue = summary
        table.reloadData()
        updateEmptyState()
        needsLayout = true
    }

    public func releaseCallbacks() {
        onClose = nil
        onDropURLs = nil
        onRemoveID = nil
        onCopyPaths = nil
        onReveal = nil
        onClear = nil
    }

    /// Starts an AppKit multi-file drag session containing every item currently on the shelf.
    @discardableResult
    public func beginDraggingAll(with event: NSEvent) -> NSDraggingSession? {
        guard !items.isEmpty else { return nil }
        let draggingItems: [NSDraggingItem] = items.map { item in
            let dragItem = NSDraggingItem(pasteboardWriter: item.url as NSURL)
            let dragIcon = icon(for: item)
            let iconRect = NSRect(
                x: FileShelfMetrics.padH,
                y: FileShelfMetrics.headerHeight,
                width: FileShelfMetrics.iconSize,
                height: FileShelfMetrics.iconSize
            )
            dragItem.setDraggingFrame(iconRect, contents: dragIcon)
            return dragItem
        }
        return beginDraggingSession(with: draggingItems, event: event, source: self)
    }

    /// Extracts file URLs from an `NSPasteboard` drop payload.
    public static func fileURLs(from pasteboard: NSPasteboard) -> [URL] {
        let options: [NSPasteboard.ReadingOptionKey: Any] = [.urlReadingFileURLsOnly: true]
        guard let objects = pasteboard.readObjects(forClasses: [NSURL.self], options: options) as? [URL] else {
            return []
        }
        return objects
    }

    private func icon(for item: FileShelfItem) -> NSImage {
        fileIcons.icon(name: item.displayName, isFolder: Self.showsFolderIcon(item), appearance: effectiveAppearance)
    }

    /// A package (an app, an RTFD or a Keynote file) is a directory on disk, but it shows its type's
    /// icon as the launcher's file rows do. A plain folder keeps the folder icon, even one whose name
    /// has a dot such as `node.js` or `v1.2`: only a declared package type counts.
    static func showsFolderIcon(_ item: FileShelfItem) -> Bool {
        guard item.isDirectory else { return false }
        // Read the extension the way FileIcons.icon does, so a hidden folder such as `.bundle` stays a folder
        // here and there.
        let name = item.displayName
        guard let dot = name.lastIndex(of: "."), dot != name.startIndex else { return true }
        let ext = String(name[name.index(after: dot)...])
        return ext.isEmpty || FileIcons.packageType(forExtension: ext) == nil
    }

    private func updateEmptyState() {
        let empty = items.isEmpty
        emptyHint.isHidden = !empty
        scroll.isHidden = empty
        copyPathsButton.isEnabled = !empty
        revealButton.isEnabled = !empty
        clearButton.isEnabled = !empty
    }

    private func setDropTargeted(_ targeted: Bool) {
        guard isDropTargeted != targeted else { return }
        isDropTargeted = targeted
        card.layer?.borderWidth = targeted ? FileShelfMetrics.dropBorderWidth : FileShelfMetrics.borderWidth
        resolveColors()
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    public func resolveColors() {
        card.layer?.backgroundColor = FlashColor.cgColor(FlashColor.bgWindow, for: self)
        let stroke = isDropTargeted ? FlashColor.strokeFocus : FlashColor.strokeOverlay
        card.layer?.borderColor = FlashColor.cgColor(stroke, for: self)
        let div = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
        headerDivider.layer?.backgroundColor = div
        footerDivider.layer?.backgroundColor = div
    }

    public override func layout() {
        super.layout()
        card.frame = bounds
        let padH = FileShelfMetrics.padH
        let line = FileShelfMetrics.borderWidth
        let headerH = FileShelfMetrics.headerHeight
        let footerH = FileShelfMetrics.footerHeight

        let closeSize = FileShelfMetrics.buttonSize
        closeButton.frame = NSRect(
            x: bounds.width - padH - closeSize,
            y: RowLayout.centred(closeSize, in: headerH),
            width: closeSize,
            height: closeSize
        )
        let summaryW = summaryLabel.stringValue.isEmpty ? 0 : RowLayout.textWidth(summaryLabel)
        let summaryLine = FlashFont.lineHeight(FlashFont.badge)
        summaryLabel.frame = NSRect(
            x: closeButton.frame.minX - FileShelfMetrics.gap - summaryW,
            y: RowLayout.centred(summaryLine, in: headerH),
            width: summaryW,
            height: summaryLine
        )
        let titleLine = FlashFont.lineHeight(FlashFont.actionHeader)
        titleLabel.frame = NSRect(
            x: padH,
            y: RowLayout.centred(titleLine, in: headerH),
            width: max(summaryLabel.frame.minX - FileShelfMetrics.gap - padH, 0),
            height: titleLine
        )
        headerDivider.frame = NSRect(x: 0, y: headerH - line, width: bounds.width, height: line)

        let footerY = bounds.height - footerH
        footerDivider.frame = NSRect(x: 0, y: footerY, width: bounds.width, height: line)

        let bodyY = headerH
        let bodyH = max(footerY - bodyY, 0)
        scroll.frame = NSRect(x: 0, y: bodyY, width: bounds.width, height: bodyH)
        table.tableColumns.first?.width = scroll.contentSize.width

        let hintW = min(FileShelfMetrics.emptyHintMaxWidth, max(bounds.width - padH * FileShelfMetrics.halfDivisor, 0))
        let hintH = FileShelfMetrics.emptyHintHeight
        emptyHint.frame = NSRect(
            x: RowLayout.centred(hintW, in: bounds.width),
            y: bodyY + RowLayout.centred(hintH, in: bodyH),
            width: hintW,
            height: hintH
        )

        let pillH = FileShelfMetrics.actionPillHeight
        let pillY = footerY + RowLayout.centred(pillH, in: footerH)
        let copyW = copyPathsButton.fittingWidth
        let revealW = revealButton.fittingWidth
        let clearW = clearButton.fittingWidth

        copyPathsButton.frame = NSRect(x: padH, y: pillY, width: copyW, height: pillH)
        revealButton.frame = NSRect(
            x: copyPathsButton.frame.maxX + FileShelfMetrics.gap, y: pillY, width: revealW, height: pillH)
        clearButton.frame = NSRect(
            x: max(bounds.width - padH - clearW, revealButton.frame.maxX + FileShelfMetrics.gap),
            y: pillY,
            width: clearW,
            height: pillH
        )
    }
}

extension FileShelfContentView {
    public override func draggingEntered(_ sender: any NSDraggingInfo) -> NSDragOperation {
        let urls = Self.fileURLs(from: sender.draggingPasteboard)
        guard !urls.isEmpty else { return [] }
        setDropTargeted(true)
        return .copy
    }

    public override func draggingUpdated(_ sender: any NSDraggingInfo) -> NSDragOperation {
        isDropTargeted ? .copy : []
    }

    public override func draggingExited(_ sender: (any NSDraggingInfo)?) {
        setDropTargeted(false)
    }

    public override func performDragOperation(_ sender: any NSDraggingInfo) -> Bool {
        setDropTargeted(false)
        let urls = Self.fileURLs(from: sender.draggingPasteboard)
        guard !urls.isEmpty else { return false }
        onDropURLs?(urls)
        return true
    }
}

extension FileShelfContentView: NSDraggingSource {
    public func draggingSession(
        _ session: NSDraggingSession,
        sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        [.copy, .move, .link]
    }
}

extension FileShelfContentView: NSTableViewDataSource, NSTableViewDelegate {
    public func numberOfRows(in tableView: NSTableView) -> Int {
        items.count
    }

    public func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> (any NSPasteboardWriting)? {
        guard items.indices.contains(row) else { return nil }
        return items[row].url as NSURL
    }

    public func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        guard items.indices.contains(row) else { return nil }
        let item = items[row]
        let cell = FileShelfRowView(frame: .zero)
        cell.show(item: item, icon: icon(for: item))
        cell.onRemove = { [weak self] in self?.onRemoveID?(item.id) }
        return cell
    }

    public func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
        ResultRowView(elevated: true)
    }
}

/// One row inside the File Shelf list: system icon, filename, size label, and remove button.
@MainActor
final class FileShelfRowView: NSTableCellView {
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let sizeLabel = NSTextField(labelWithString: "")
    private let removeButton = PinOverlayIconButton(
        symbol: "xmark", label: "Remove from Shelf", id: "flash.fileshelf.row.remove")
    var onRemove: (@MainActor () -> Void)?

    override var isFlipped: Bool { true }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        iconView.imageScaling = .scaleProportionallyUpOrDown
        iconView.setAccessibilityElement(false)
        addSubview(iconView)

        nameLabel.font = FlashFont.actionItem
        nameLabel.textColor = FlashColor.textPrimary
        nameLabel.lineBreakMode = .byTruncatingMiddle
        addSubview(nameLabel)

        sizeLabel.font = FlashFont.badge
        sizeLabel.textColor = FlashColor.textSecondary
        sizeLabel.alignment = .right
        sizeLabel.lineBreakMode = .byTruncatingTail
        addSubview(sizeLabel)

        removeButton.onClick = { [weak self] in self?.onRemove?() }
        addSubview(removeButton)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    func show(item: FileShelfItem, icon: NSImage) {
        iconView.image = icon
        nameLabel.stringValue = item.displayName
        sizeLabel.stringValue = item.formattedSize
        setAccessibilityLabel("\(item.displayName), \(item.formattedSize)")
        needsLayout = true
    }

    override func layout() {
        super.layout()
        let padH = FileShelfMetrics.padH
        let iconSide = FileShelfMetrics.iconSize
        iconView.frame = NSRect(
            x: padH,
            y: RowLayout.centred(iconSide, in: bounds.height),
            width: iconSide,
            height: iconSide
        )
        let rmSize = FileShelfMetrics.rowRemoveSize
        removeButton.frame = NSRect(
            x: bounds.width - padH - rmSize,
            y: RowLayout.centred(rmSize, in: bounds.height),
            width: rmSize,
            height: rmSize
        )
        let sizeLine = FlashFont.lineHeight(FlashFont.badge)
        let sizeW = FileShelfMetrics.sizeColumnWidth
        sizeLabel.frame = NSRect(
            x: removeButton.frame.minX - FileShelfMetrics.smallGap - sizeW,
            y: RowLayout.centred(sizeLine, in: bounds.height),
            width: sizeW,
            height: sizeLine
        )
        let nameX = iconView.frame.maxX + FileShelfMetrics.gap
        let nameLine = FlashFont.lineHeight(FlashFont.actionItem)
        nameLabel.frame = NSRect(
            x: nameX,
            y: RowLayout.centred(nameLine, in: bounds.height),
            width: max(sizeLabel.frame.minX - FileShelfMetrics.gap - nameX, 0),
            height: nameLine
        )
    }
}

/// Compact Space Black Matte footer action pill button for Copy Paths, Reveal, and Clear.
@MainActor
public final class FileShelfPillButton: NSView {
    private let iconView = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private var isHovered = false
    public var isEnabled = true {
        didSet { resolveColors() }
    }
    public var onClick: (@MainActor () -> Void)?

    public override var isFlipped: Bool { true }

    public init(title: String, symbol: String, id: String) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = FileShelfMetrics.actionPillRadius
        layer?.borderWidth = FileShelfMetrics.borderWidth
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityIdentifier(id)
        setAccessibilityLabel(title)

        let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)
        image?.isTemplate = true
        iconView.image = image
        iconView.imageScaling = .scaleProportionallyDown
        iconView.setAccessibilityElement(false)
        addSubview(iconView)

        label.font = FlashFont.badge
        label.stringValue = title
        label.setAccessibilityElement(false)
        addSubview(label)

        addTrackingArea(
            NSTrackingArea(
                rect: .zero,
                options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
                owner: self,
                userInfo: nil
            )
        )
        resolveColors()
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public var fittingWidth: CGFloat {
        FileShelfMetrics.actionPillPadH * FileShelfMetrics.halfDivisor
            + FileShelfMetrics.buttonIconSize
            + FileShelfMetrics.smallGap
            + RowLayout.textWidth(label)
    }

    public override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isHidden, isEnabled, frame.contains(point) else { return nil }
        return self
    }

    public override func mouseEntered(with event: NSEvent) {
        isHovered = true
        resolveColors()
    }

    public override func mouseExited(with event: NSEvent) {
        isHovered = false
        resolveColors()
    }

    public override func mouseDown(with event: NSEvent) {
        guard isEnabled else { return }
        layer?.backgroundColor = FlashColor.cgColor(FlashColor.fillSelected, for: self)
    }

    public override func mouseUp(with event: NSEvent) {
        guard isEnabled else { return }
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        resolveColors()
        if inside {
            onClick?()
        }
    }

    public override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        onClick?()
        return true
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
    }

    private func resolveColors() {
        if !isEnabled {
            label.textColor = FlashColor.textTertiary
            iconView.contentTintColor = FlashColor.textTertiary
            layer?.backgroundColor = nil
            layer?.borderColor = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
            return
        }
        label.textColor = isHovered ? FlashColor.textPrimary : FlashColor.textSecondary
        iconView.contentTintColor = isHovered ? FlashColor.textPrimary : FlashColor.textSecondary
        layer?.backgroundColor = FlashColor.cgColor(
            isHovered ? FlashColor.fillHover : FlashColor.fillControl, for: self)
        layer?.borderColor = FlashColor.cgColor(FlashColor.strokeControl, for: self)
    }

    public override func layout() {
        super.layout()
        let iconSide = FileShelfMetrics.buttonIconSize
        iconView.frame = NSRect(
            x: FileShelfMetrics.actionPillPadH,
            y: RowLayout.centred(iconSide, in: bounds.height),
            width: iconSide,
            height: iconSide
        )
        let lineH = FlashFont.lineHeight(FlashFont.badge)
        let textX = iconView.frame.maxX + FileShelfMetrics.smallGap
        label.frame = NSRect(
            x: textX,
            y: RowLayout.centred(lineH, in: bounds.height),
            width: max(bounds.width - FileShelfMetrics.actionPillPadH - textX, 0),
            height: lineH
        )
    }
}
