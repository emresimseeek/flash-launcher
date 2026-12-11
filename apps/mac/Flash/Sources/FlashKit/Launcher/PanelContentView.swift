import AppKit
import FlashCore

/// Single-line search field that tints its AppKit field editor caret with the Raycast coral accent.
@MainActor
private final class RaycastSearchField: NSTextField {
    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted, let editor = currentEditor() as? NSTextView {
            editor.insertionPointColor = FlashColor.accentFill
        }
        return accepted
    }
}

/// Everything inside the panel: the Liquid Glass surface, the search row, the list area (header,
/// table or one message line) and the footer bar. The action list has its own window. The glass
/// stays the system's; the tokens colour only what is drawn on it and the fill inside it.
@MainActor
public final class PanelContentView: NSView {
    public let field: NSTextField = RaycastSearchField()
    public let unlockField = NSSecureTextField()
    public let table = ResultsTableView()
    public let monitorBento = MonitorBentoView()
    public var showsMonitorBento = false {
        didSet {
            guard showsMonitorBento != oldValue else { return }
            monitorBento.isHidden = !showsMonitorBento || content != .list
            needsLayout = true
        }
    }
    public let calcHero = CalcHeroView()
    public var showsCalcHero = false {
        didSet {
            guard showsCalcHero != oldValue else { return }
            calcHero.isHidden = !showsCalcHero || content != .list
            needsLayout = true
        }
    }
    public let storeMarketplace = StoreMarketplaceHostView()
    public var showsStoreMarketplace = false {
        didSet {
            guard showsStoreMarketplace != oldValue else { return }
            storeMarketplace.isHidden = !showsStoreMarketplace || content != .list
            setMounted(
                storeMarketplace.categoryMenu, visible: showsStoreMarketplace && content == .list,
                below: body.beamView)
            scroll.isHidden = shouldHideScroll(for: content)
            needsLayout = true
        }
    }
    public let emojiGrid = EmojiGridHostView()
    public var showsEmojiGrid = false {
        didSet {
            guard showsEmojiGrid != oldValue else { return }
            emojiGrid.isHidden = !showsEmojiGrid || content != .list
            scroll.isHidden = shouldHideScroll(for: content)
            needsLayout = true
        }
    }
    public let mediaController = MediaControllerSurfaceView()
    public var showsMediaController = false {
        didSet {
            guard showsMediaController != oldValue else { return }
            mediaController.isHidden = !showsMediaController || content != .list
            scroll.isHidden = shouldHideScroll(for: content)
            needsLayout = true
        }
    }
    public var showsHostedPage = false {
        didSet {
            guard showsHostedPage != oldValue else { return }
            scroll.isHidden = shouldHideScroll(for: content)
            needsLayout = true
        }
    }
    public var showsPluginSplitDetail = false {
        didSet {
            guard showsPluginSplitDetail != oldValue else { return }
            needsLayout = true
        }
    }
    public var pluginTopInset: CGFloat = 0 {
        didSet {
            guard pluginTopInset != oldValue else { return }
            needsLayout = true
        }
    }

    private func shouldHideScroll(for content: PanelContent) -> Bool {
        content != .list || showsStoreMarketplace || showsEmojiGrid || showsMediaController || showsHostedPage
    }
    public let storeSourcePane = StoreSourcePaneView()
    public var showsStoreSource = false {
        didSet {
            guard showsStoreSource != oldValue else { return }
            storeSourcePane.isHidden = !showsStoreSource || content != .list
            needsLayout = true
        }
    }
    public let clipboardPreview = ClipboardPreviewPane()
    let clipboardDivider = NSView()
    public var showsClipboardPreview = false {
        didSet {
            guard showsClipboardPreview != oldValue else { return }
            let showSplit = showsClipboardPreview && content == .list
            clipboardPreview.isHidden = !showSplit
            clipboardDivider.isHidden = !showSplit
            needsLayout = true
        }
    }
    let webPanelContainer = WebPanelContainerView()
    let webBackBtn = NSButton()
    let webForwardBtn = NSButton()
    let webReloadBtn = NSButton()
    let webTitleLabel = NSTextField(labelWithString: "")
    let webHostPill = NSView()
    let webHostLabel = NSTextField(labelWithString: "")
    public let webAddressField = NSTextField()
    public var isEditingWebAddress = false
    public var onWebBack: (@MainActor () -> Void)?
    public var onWebForward: (@MainActor () -> Void)?
    public var onWebReload: (@MainActor () -> Void)?
    public var onWebAddressClick: (@MainActor () -> Void)?
    public var onWebAddressSubmit: (@MainActor (String) -> Void)?
    public var onWebAddressCancel: (@MainActor () -> Void)?
    public var showsWebPanel = false {
        didSet {
            guard showsWebPanel != oldValue else { return }
            needsLayout = true
        }
    }
    let scroll = NSScrollView()
    let searchMark = NSImageView()
    /// The trailing hint: the clipboard's name and its key, in the root scope only.
    let hint = FlippedView()
    let hintLabel = NSTextField(labelWithString: "Clipboard")
    let hintKey = KeycapView("⇥")
    /// The clipboard scope's kind filter pop-up, shown in the search row's trailing area.
    public let kindFilter = NSPopUpButton(frame: .zero, pullsDown: false)
    public var onKindFilterChange: (@MainActor (ClipKinds) -> Void)?
    let header = NSTextField(labelWithString: "Results")
    /// The AX identifier of every section name: the fixed label above a message and each header
    /// line of the list.
    public static let headerIdentifier = "flash.header"
    let message = NSTextField(labelWithString: "")
    let unlockError = NSTextField(labelWithString: "")
    let footer = FlippedView()
    let bottomScrim = BottomFadeScrimView()
    let actionCapsule = ActionCapsuleView()
    let footerNightlyPill = PanelFooterPillView(
        style: .nightly, title: "Nightly", identifier: "flash.footer.nightly")
    let footerCommitLabel = NSTextField(labelWithString: "")
    let footerUpdatePill = PanelFooterPillView(
        style: .updateReady, title: "Update ready", identifier: "flash.footer.update")
    public var onInstallUpdate: (@MainActor () -> Void)?
    private var isNightlyChannel = AppReleaseChannel.current.isNightly
    private var nightlyCommit: String? = AppReleaseChannel.buildCommit()
    private var hasReadyUpdate = false
    let footerLeadingSwatch = NSView()
    let footerLeadingLabel = NSTextField(labelWithString: "")
    let footerAction = NSTextField(labelWithString: "")
    let footerKey = KeycapView("↵")
    let footerAlternate = NSTextField(labelWithString: "")
    let footerActions = NSTextField(labelWithString: "Actions")
    let footerActionKeys = [KeycapView("⌘"), KeycapView("K")]
    /// The Enter action and its key, as one button.
    let enterButton = FooterButton(identifier: "flash.footer.enter", label: "")
    /// "Actions" and its keys, as one button that opens the action list.
    let actionsButton = FooterButton(identifier: "flash.footer.actions", label: "Actions, ⌘K")
    /// The action list. It sits in its own window; the panel keeps it for the controller.
    public let actionList: ActionListView
    let body = PanelClipView()
    let fieldSeparator = NSView()
    let footerSeparator = NSView()
    let footerDivider = NSView()
    public private(set) var content: PanelContent = .searchOnly
    /// The rim colour, resolved for the current appearance (layer colours do not follow it alone).
    public private(set) var resolvedRim: CGColor?

    /// The search field's hint in the root scope.
    public static let rootPlaceholder = "Search for apps and commands\u{2026}"

    /// `appIcon` is read once, here, so no show reads the icon; it is injected so the logic tests
    /// pass a fixed image.
    public init(
        announcer: Announcer? = nil, appIcon: @MainActor () -> NSImage? = { FlashMark.image() }
    ) {
        actionList = ActionListView(announcer: announcer)
        super.init(frame: NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.searchRowHeight))
        // The window is clear; the rounded, clipped body with its glass gives it its shape and shadow.
        wantsLayer = true

        body.frame = bounds
        body.autoresizingMask = [.width, .height]
        body.wantsLayer = true
        body.layerContentsRedrawPolicy = .onSetNeedsDisplay
        addSubview(body)

        setUpSearchRow(appIcon: appIcon)
        setUpList()
        setUpFooter()
        for line in [fieldSeparator, footerSeparator, footerDivider, clipboardDivider] {
            line.wantsLayer = true
        }
        for view in [
            fieldSeparator, header, scroll, message, unlockError, bottomScrim, footer, footerSeparator,
        ] {
            body.addSubview(view)
        }
        body.keepBeamOnTop()
        footerSeparator.isHidden = true
        bottomScrim.isHidden = false
        monitorBento.isHidden = true
        calcHero.isHidden = true
        storeMarketplace.isHidden = true
        emojiGrid.isHidden = true
        mediaController.isHidden = true
        storeSourcePane.isHidden = true
        clipboardDivider.isHidden = true
        clipboardPreview.isHidden = true
        webPanelContainer.isHidden = true
        actionList.isHidden = true
        resolveColors()
        show(.searchOnly)
    }

    private func setUpSearchRow(appIcon: @MainActor () -> NSImage?) {
        // Flash's own mark as a translucent monochrome glyph on the glass, with no plate behind it.
        searchMark.image = appIcon()
        searchMark.contentTintColor = LauncherGlass.mark
        searchMark.imageScaling = .scaleProportionallyUpOrDown
        searchMark.setAccessibilityElement(true)
        searchMark.setAccessibilityRole(.image)
        searchMark.setAccessibilityIdentifier("flash.search.mark")
        searchMark.setAccessibilityLabel("Flash")
        body.addSubview(searchMark)

        field.isBordered = false
        field.isBezeled = false
        field.drawsBackground = false
        field.focusRingType = .none
        field.font = FlashFont.search
        field.textColor = FlashColor.textPrimary
        field.cell?.usesSingleLineMode = true
        field.cell?.isScrollable = true
        field.setAccessibilityIdentifier("flash.query")
        setPlaceholder(Self.rootPlaceholder)
        body.addSubview(field)

        unlockField.isBordered = false
        unlockField.isBezeled = false
        unlockField.drawsBackground = false
        unlockField.focusRingType = .none
        unlockField.font = FlashFont.search
        unlockField.textColor = FlashColor.textPrimary
        unlockField.cell?.usesSingleLineMode = true
        unlockField.cell?.isScrollable = true
        unlockField.setAccessibilityIdentifier("flash.unlock.field")
        unlockField.placeholderAttributedString = NSAttributedString(
            string: "Bitwarden master password",
            attributes: [.font: FlashFont.search, .foregroundColor: FlashColor.textTertiary])
        unlockField.setAccessibilityLabel("Bitwarden master password")
        unlockField.isHidden = true
        body.addSubview(unlockField)
        setUpWebPanelLabels()

        hintLabel.font = FlashFont.launcherHint
        hintLabel.textColor = LauncherGlass.hint
        for view in [hintLabel, hintKey] as [NSView] {
            view.setAccessibilityElement(false)
            hint.addSubview(view)
        }
        hint.setAccessibilityElement(true)
        hint.setAccessibilityRole(.staticText)
        hint.setAccessibilityIdentifier("flash.search.hint")
        hint.setAccessibilityLabel("Clipboard, ⇥")
        body.addSubview(hint)

        kindFilter.addItems(withTitles: ClipKindFilter.allCases.map(\.title))
        kindFilter.selectItem(at: 0)
        kindFilter.font = FlashFont.footer
        kindFilter.refusesFirstResponder = true
        kindFilter.target = self
        kindFilter.action = #selector(kindFilterPicked(_:))
        kindFilter.setAccessibilityIdentifier("flash.clipboard.filter")
        kindFilter.setAccessibilityLabel("Filter by type")
        kindFilter.isHidden = true
    }

    @objc private func kindFilterPicked(_ sender: NSPopUpButton) {
        let filter = ClipKindFilter(rawValue: sender.indexOfSelectedItem) ?? .all
        onKindFilterChange?(filter.clipKinds)
    }

    private func setUpList() {
        header.font = FlashFont.sectionHeader
        header.textColor = LauncherGlass.muted
        header.setAccessibilityIdentifier(Self.headerIdentifier)
        message.font = FlashFont.body
        message.textColor = FlashColor.textSecondary
        // A message wraps inside the list area and is never cut: the Full Disk Access line is two
        // sentences long.
        message.lineBreakMode = .byWordWrapping
        message.maximumNumberOfLines = Self.messageLines
        message.cell?.wraps = true
        message.alignment = .center
        message.setAccessibilityIdentifier("flash.message")

        unlockError.font = FlashFont.body
        unlockError.textColor = FlashColor.statusDanger
        unlockError.lineBreakMode = .byWordWrapping
        unlockError.maximumNumberOfLines = Self.messageLines
        unlockError.cell?.wraps = true
        unlockError.alignment = .center
        unlockError.setAccessibilityIdentifier("flash.unlock.error")
        unlockError.isHidden = true

        scroll.documentView = table
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        // The overlay style takes no width, so the kind column never moves when rows start to
        // scroll; AppKit resets the style when the user's preference changes, so it is set again then.
        scroll.scrollerStyle = .overlay
        NotificationCenter.default.addObserver(
            self, selector: #selector(scrollerStyleChanged),
            name: NSScroller.preferredScrollerStyleDidChangeNotification,
            object: nil)
        scroll.borderType = .noBorder
        scroll.automaticallyAdjustsContentInsets = false
        scroll.contentInsets = NSEdgeInsets(top: 0, left: 0, bottom: PanelChromeMetrics.listBottomInset, right: 0)
    }

    private func setUpFooter() {
        footerLeadingSwatch.wantsLayer = true
        footerLeadingSwatch.layer?.cornerRadius =
            SurfaceCraftMetrics.gridInspectorSwatchDot / SurfaceCraftMetrics.gridSwatchHalfRadiusDivisor
        footerLeadingSwatch.layer?.borderWidth = PanelMetrics.dividerWidth
        footerLeadingSwatch.isHidden = true
        footerLeadingLabel.font = FlashFont.footer
        footerLeadingLabel.textColor = FlashColor.textSecondary
        footerLeadingLabel.alignment = .left
        footerLeadingLabel.lineBreakMode = .byTruncatingTail
        footerLeadingLabel.isHidden = true
        footerLeadingLabel.setAccessibilityIdentifier("flash.footer.leading")
        footerNightlyPill.isHidden = !isNightlyChannel
        footerCommitLabel.font = FlashFont.footer
        footerCommitLabel.textColor = FlashColor.textTertiary
        footerCommitLabel.alignment = .left
        footerCommitLabel.lineBreakMode = .byTruncatingTail
        footerCommitLabel.stringValue = nightlyCommit ?? ""
        footerCommitLabel.isHidden = !isNightlyChannel || (nightlyCommit ?? "").isEmpty
        footerCommitLabel.setAccessibilityIdentifier("flash.footer.commit")
        footerUpdatePill.isHidden = true
        footerUpdatePill.onPress = { [weak self] in self?.onInstallUpdate?() }
        footerAction.font = FlashFont.launcherAction
        footerAction.textColor = FlashColor.textPrimary
        footerAction.alignment = .right
        footerAction.lineBreakMode = .byTruncatingTail
        footerAction.setAccessibilityIdentifier("flash.footer.action")
        for label in [footerAlternate, footerActions] {
            label.font = FlashFont.launcherHint
            label.textColor = FlashColor.textSecondary
            label.alignment = .right
        }
        footerAlternate.setAccessibilityIdentifier("flash.footer.alternate")
        footer.wantsLayer = true
        for view in [footerAction, footerKey] as [NSView] {
            enterButton.addSubview(view)
        }
        for view in [footerActions] + footerActionKeys as [NSView] {
            actionsButton.addSubview(view)
        }
        enterButton.onHighlight = { [weak self] on in
            self?.footerAction.textColor = on ? FlashColor.textOnSelection : FlashColor.textPrimary
        }
        actionsButton.onHighlight = { [weak self] on in
            self?.footerActions.textColor = on ? FlashColor.textOnSelectionSecondary : FlashColor.textSecondary
        }
        for view in [
            footerNightlyPill, footerCommitLabel, footerUpdatePill, footerLeadingSwatch,
            footerLeadingLabel, actionCapsule, enterButton, footerAlternate, footerDivider, actionsButton,
        ] as [NSView] {
            footer.addSubview(view)
        }
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    @objc private func scrollerStyleChanged() {
        scroll.scrollerStyle = .overlay
    }

    /// Lines a message may wrap to before it would be cut; at the fixed height four lines fit.
    static let messageLines = 4

    /// Attaches an optional surface to `body` only while visible so hidden scopes pay zero
    /// `layoutSubtreeIfNeeded` cost (including AppKit's SwiftUI-backed controls) on panel show.
    func setMounted(_ view: NSView, visible: Bool, below anchor: NSView) {
        view.isHidden = !visible
        if visible {
            if view.superview !== body {
                body.addSubview(view, positioned: .below, relativeTo: anchor)
            }
        } else if view.superview === body {
            view.removeFromSuperview()
        }
    }

    /// Switches what is under the search row; the window frame is set by the controller and does not
    /// follow the content. The divider and the footer show whenever the panel is taller than the
    /// search row, so the empty list area at full height still ends in the footer with its mark.
    public func show(_ content: PanelContent) {
        let hideHeader = !(content == .message && headerAboveMessage)
        let hideScroll = shouldHideScroll(for: content)
        let hideMonitor = !(content == .list && showsMonitorBento)
        let hideCalc = !(content == .list && showsCalcHero)
        let hideStore = !(content == .list && showsStoreMarketplace)
        let hideEmoji = !(content == .list && showsEmojiGrid)
        let hideMedia = !(content == .list && showsMediaController)
        let hideSource = !(content == .list && showsStoreSource)
        let hideClip = !(content == .list && showsClipboardPreview)
        let hideMessage = content != .message
        let changed =
            self.content != content || header.isHidden != hideHeader || scroll.isHidden != hideScroll
            || monitorBento.isHidden != hideMonitor || calcHero.isHidden != hideCalc
            || storeMarketplace.isHidden != hideStore || emojiGrid.isHidden != hideEmoji
            || mediaController.isHidden != hideMedia
            || storeSourcePane.isHidden != hideSource || clipboardDivider.isHidden != hideClip
            || clipboardPreview.isHidden != hideClip
            || message.isHidden != hideMessage || !unlockError.isHidden
        self.content = content
        header.isHidden = hideHeader
        scroll.isHidden = hideScroll
        setMounted(monitorBento, visible: !hideMonitor, below: bottomScrim)
        setMounted(calcHero, visible: !hideCalc, below: bottomScrim)
        setMounted(storeMarketplace, visible: !hideStore, below: bottomScrim)
        setMounted(storeMarketplace.categoryMenu, visible: !hideStore, below: body.beamView)
        setMounted(emojiGrid, visible: !hideEmoji, below: bottomScrim)
        setMounted(mediaController, visible: !hideMedia, below: bottomScrim)
        setMounted(storeSourcePane, visible: !hideSource, below: bottomScrim)
        setMounted(clipboardDivider, visible: !hideClip, below: bottomScrim)
        setMounted(clipboardPreview, visible: !hideClip, below: bottomScrim)
        message.isHidden = hideMessage
        unlockError.isHidden = true
        if changed {
            needsLayout = true
        }
    }

    /// Switches the search row and list area between normal search and Bitwarden master-password unlock.
    public func setUnlockMode(_ active: Bool, message text: String? = nil, isError: Bool = false, enabled: Bool = true)
    {
        field.isHidden = active
        unlockField.isHidden = !active
        unlockField.isEnabled = enabled
        if active {
            showsClipboardHint = false
            showsKindFilter = false
            headerAboveMessage = true
            setHeader("Bitwarden")
            header.isHidden = false
            scroll.isHidden = true
            setMounted(clipboardDivider, visible: false, below: bottomScrim)
            setMounted(clipboardPreview, visible: false, below: bottomScrim)
            setMounted(calcHero, visible: false, below: bottomScrim)
            if isError {
                message.isHidden = true
                unlockError.stringValue = text ?? ""
                unlockError.isHidden = false
            } else {
                unlockError.isHidden = true
                unlockError.stringValue = ""
                message.stringValue = text ?? "Enter your Bitwarden master password to unlock the vault."
                message.isHidden = false
            }
        } else {
            unlockError.isHidden = true
            unlockError.stringValue = ""
            unlockField.isEnabled = true
            unlockField.stringValue = ""
        }
        needsLayout = true
    }

    /// Footer during Bitwarden unlock: Enter shows "Unlock" while idle, no Actions button.
    public func showUnlockFooter(unlocking: Bool) {
        hasAppliedEnterAction = false
        cachedFooterActionWidth = nil
        cachedFooterAlternateWidth = nil
        let name: String? = unlocking ? nil : "Unlock"
        footerAction.stringValue = name ?? ""
        enterButton.isHidden = name == nil
        enterButton.setAccessibilityLabel(name.map { "\($0), ↵" } ?? "")
        footerAlternate.stringValue = ""
        footerAlternate.isHidden = true
        actionsButton.isHidden = true
        footerDivider.isHidden = true
        needsLayout = true
    }

    var hasAppliedEnterAction = false
    private var currentEnterAction: String?
    private var currentEnterAlternate: String?
    private var currentPlaceholder = ""
    private var cachedFooterActionsWidth: CGFloat?
    var cachedFooterActionWidth: CGFloat?
    var cachedFooterAlternateWidth: CGFloat?

    /// The footer's right side: the Enter action of the selected row, its ⌘Enter action where
    /// that differs, and the action list's key; nothing without a selected row.
    public func showEnterAction(_ name: String?, alternate: String? = nil, keepActions: Bool = false) {
        let hideActions = name == nil && !keepActions
        guard
            !hasAppliedEnterAction || name != currentEnterAction || alternate != currentEnterAlternate
                || actionsButton.isHidden != hideActions
        else { return }
        hasAppliedEnterAction = true
        if name != currentEnterAction { cachedFooterActionWidth = nil }
        if alternate != currentEnterAlternate { cachedFooterAlternateWidth = nil }
        currentEnterAction = name
        currentEnterAlternate = alternate
        footerAction.stringValue = name ?? ""
        enterButton.isHidden = name == nil
        enterButton.setAccessibilityLabel(name.map { "\($0), ↵" } ?? "")
        footerAlternate.stringValue = alternate ?? ""
        footerAlternate.isHidden = alternate == nil || (name == nil && !keepActions)
        actionsButton.isHidden = hideActions
        // Raycast v2's capsule reads `Open ↵  Actions ⌘K` with no rule; one appears only to set
        // the ⌘↵ alternate apart.
        footerDivider.isHidden = hideActions || alternate == nil
        needsLayout = true
    }

    /// The trailing "Clipboard ⇥" hint; the clipboard is one Tab away only from the root scope.
    public var showsClipboardHint = true {
        didSet {
            guard showsClipboardHint != oldValue else { return }
            hint.isHidden = !showsClipboardHint
            needsLayout = true
        }
    }

    /// The trailing kind filter pop-up; shown in the clipboard scope only.
    public var showsKindFilter = false {
        didSet {
            guard showsKindFilter != oldValue else { return }
            setMounted(kindFilter, visible: showsKindFilter, below: body.beamView)
            needsLayout = true
        }
    }

    public var selectedClipKinds: ClipKinds {
        get { (ClipKindFilter(rawValue: kindFilter.indexOfSelectedItem) ?? .all).clipKinds }
        set {
            let match = ClipKindFilter.allCases.first { $0.clipKinds == newValue } ?? .all
            kindFilter.selectItem(at: match.rawValue)
        }
    }

    public func openKindFilterMenu() {
        kindFilter.performClick(nil)
    }

    public func resetKindFilter() {
        kindFilter.selectItem(at: 0)
    }

    /// Steps the Clipboard kind filter popup by `delta` (`+1` for Tab, `-1` for Shift+Tab).
    @discardableResult
    public func cycleKindFilter(delta: Int) -> Bool {
        let count = ClipKindFilter.allCases.count
        guard !kindFilter.isHidden, count > 1 else { return false }
        let current = max(0, kindFilter.indexOfSelectedItem)
        let next = (current + delta + count) % count
        kindFilter.selectItem(at: next)
        let selected = ClipKindFilter(rawValue: next) ?? .all
        onKindFilterChange?(selected.clipKinds)
        return true
    }

    /// The search field's hint text, in the placeholder colour and the field's font.
    public func setPlaceholder(_ text: String) {
        guard text != currentPlaceholder else { return }
        currentPlaceholder = text
        field.placeholderAttributedString = NSAttributedString(
            string: text, attributes: [.font: FlashFont.search, .foregroundColor: LauncherGlass.placeholder])
        field.setAccessibilityLabel(text)
    }

    /// A scope names itself above its message too ("Clipboard History" over "No clipboard
    /// history yet"), so the line is not read as the answer to a search.
    public var headerAboveMessage = false

    /// The text of the list header for a typed query ("Results", "Clipboard History").
    public func setHeader(_ text: String) {
        header.stringValue = text
    }

    public override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        resolveColors()
        // The mark's translucent tint resolves against the appearance it is drawn in.
        searchMark.needsDisplay = true
    }

    /// The conic border beam stays parked whether or not the panel is on screen: the Liquid Glass
    /// draws its own specular edge, and a spinning glint over it only distracts.
    public func setPanelVisible(_ visible: Bool) {
        body.beamView.setAnimating(false)
    }

    /// Updates the optional left-hand metadata text and color dot inside the unified footer bar.
    public func setFooterLeading(_ text: String?, swatchHex: String? = nil) {
        let trimmed = text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        footerLeadingLabel.stringValue = trimmed
        footerLeadingLabel.isHidden = trimmed.isEmpty
        updateFooterChannelPillsVisibility()
        if let hex = swatchHex, let color = DashboardMetrics.color(fromHex: hex), !trimmed.isEmpty {
            footerLeadingSwatch.layer?.backgroundColor = color.cgColor
            footerLeadingSwatch.layer?.borderColor = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
            footerLeadingSwatch.isHidden = false
        } else {
            footerLeadingSwatch.isHidden = true
        }
        needsLayout = true
    }

    /// Configures Nightly channel visuals (Option A) for live builds and unit tests.
    public func setReleaseChannel(_ channel: AppReleaseChannel, commit: String? = nil) {
        isNightlyChannel = channel.isNightly
        nightlyCommit = commit
        body.isNightly = channel.isNightly
        footerCommitLabel.stringValue = commit ?? ""
        updateFooterChannelPillsVisibility()
        needsLayout = true
    }

    /// Shows or hides the quiet bottom-left "Update ready" pill when a verified update is staged.
    public func setUpdateReady(_ update: ReadyUpdate?) {
        hasReadyUpdate = update != nil
        if let update {
            footerUpdatePill.setTitle(update.channel == .stable ? "Update v\(update.version)" : "Update ready")
        }
        updateFooterChannelPillsVisibility()
        needsLayout = true
    }

    private func updateFooterChannelPillsVisibility() {
        let showLeading = !footerLeadingLabel.isHidden
        footerNightlyPill.isHidden = showLeading || !isNightlyChannel
        footerCommitLabel.isHidden = showLeading || !isNightlyChannel || (nightlyCommit ?? "").isEmpty
        footerUpdatePill.isHidden = showLeading || !hasReadyUpdate
    }

    /// Highlights the Actions pill inside the floating capsule while the ⌘K popover is open.
    public func setActionsOpen(_ open: Bool) {
        actionsButton.isActive = open
    }

    func resolveColors() {
        resolvedRim = FlashColor.panelRim(for: self)
        let divider = FlashColor.cgColor(FlashColor.strokeDivider, for: self)
        for line in [fieldSeparator, footerSeparator, footerDivider, clipboardDivider] {
            line.layer?.backgroundColor = divider
        }
        fieldSeparator.layer?.opacity = PanelChromeMetrics.searchDividerOpacity
        footer.layer?.backgroundColor = FlashColor.raycastFooterBackground(for: self)
        clipboardPreview.resolveColors()
        footerNightlyPill.applyColors()
        footerUpdatePill.applyColors()
        body.glassView.applyColors()
        actionCapsule.backdrop.applyColors()
        actionCapsule.needsDisplay = true
        body.sheenView.needsDisplay = true
        body.beamView.needsDisplay = true
        body.needsDisplay = true
    }

    public override func layout() {
        super.layout()
        let width = bounds.width
        let height = bounds.height
        let inset = CGFloat(FlashTokens.Launcher.contentInset)
        let titleInset = CGFloat(FlashTokens.Launcher.titleInset)
        let markSize = CGFloat(FlashTokens.Launcher.searchIconSize)
        let row = PanelMetrics.searchRowHeight
        searchMark.frame = NSRect(x: inset, y: RowLayout.centred(markSize, in: row), width: markSize, height: markSize)
        if !hint.isHidden {
            let hintGap = CGFloat(FlashTokens.Space.xs)
            let keyWidth = hintKey.fittingWidth
            let keyHeight = CGFloat(FlashTokens.Launcher.keycapHeight)
            let hintLine = FlashFont.lineHeight(FlashFont.launcherHint)
            let labelWidth = RowLayout.textWidth(hintLabel)
            let hintWidth = labelWidth + hintGap + keyWidth
            hint.frame = NSRect(
                x: width - inset - hintWidth, y: RowLayout.centred(keyHeight, in: row), width: hintWidth,
                height: keyHeight)
            hintLabel.frame = NSRect(
                x: 0, y: RowLayout.centred(hintLine, in: keyHeight), width: labelWidth, height: hintLine)
            hintKey.frame = NSRect(x: labelWidth + hintGap, y: 0, width: keyWidth, height: keyHeight)
        }
        if !kindFilter.isHidden {
            let filterSize = kindFilter.fittingSize
            kindFilter.frame = NSRect(
                x: width - inset - filterSize.width, y: RowLayout.centred(filterSize.height, in: row),
                width: filterSize.width, height: filterSize.height)
        }
        let categoryMenu = storeMarketplace.categoryMenu
        let showsCategoryMenu = !categoryMenu.isHidden && categoryMenu.superview != nil
        if showsCategoryMenu {
            let menuSize = categoryMenu.fittingSize
            categoryMenu.frame = NSRect(
                x: width - inset - menuSize.width, y: RowLayout.centred(menuSize.height, in: row),
                width: menuSize.width, height: menuSize.height)
        }
        // The field ends a medium gap before whichever trailing control is visible, or at the inset.
        let trailingMinX: CGFloat? =
            if !hint.isHidden { hint.frame.minX } else if !kindFilter.isHidden {
                kindFilter.frame.minX
            } else if showsCategoryMenu { categoryMenu.frame.minX } else { nil }
        let fieldEnd = trailingMinX.map { $0 - CGFloat(FlashTokens.Space.m) } ?? (width - inset)
        let fieldLine = FlashFont.lineHeight(FlashFont.search)
        field.frame = NSRect(
            x: titleInset, y: RowLayout.centred(fieldLine, in: row), width: max(fieldEnd - titleInset, 0),
            height: fieldLine)
        if !unlockField.isHidden {
            unlockField.frame = NSRect(
                x: titleInset, y: RowLayout.centred(fieldLine, in: row), width: max(width - inset - titleInset, 0),
                height: fieldLine)
        }
        if showsWebPanel {
            layoutWebPanelSearchRow(width: width, inset: inset, titleInset: titleInset, row: row, fieldLine: fieldLine)
        }
        fieldSeparator.frame = NSRect(x: 0, y: row, width: width, height: PanelMetrics.dividerWidth)
        // Compact mode's search row alone has no list area under it.
        let full = height > row + PanelMetrics.dividerWidth
        // Rows run under the floating capsule and its soft fade, like Raycast v2; surfaces that
        // draw their own bottom edge (web, hosted pages, media) keep a hairline instead.
        let suppressScrim = showsWebPanel || showsHostedPage || showsMediaController
        // The search row flows straight into the list, as in the reference; only those surfaces
        // with their own edges keep the hairline under the field.
        fieldSeparator.isHidden = !full || !suppressScrim
        footer.isHidden = !full
        bottomScrim.isHidden = !full || suppressScrim
        footerSeparator.isHidden = !full || !suppressScrim
        let listTop = PanelMetrics.listTop
        if !header.isHidden {
            let headerLine = FlashFont.lineHeight(FlashFont.sectionHeader)
            header.frame = NSRect(
                x: inset, y: listTop + RowLayout.centred(headerLine, in: PanelMetrics.headerHeight),
                width: max(width - 2 * inset, 0), height: headerLine)
        }
        // Every list draws its headers as table rows, so the table starts right under the divider
        // and runs beneath the soft bottom fade scrim (pb-14 clearance in scroll.contentInsets).
        let tableTop = listTop
        let footerTop = height - PanelMetrics.footerHeight
        let side = PanelMetrics.listSidePadding
        layoutListArea(width: width, height: height, tableTop: tableTop, footerTop: footerTop, side: side)
        if !webPanelContainer.isHidden {
            webPanelContainer.frame = NSRect(
                x: 0, y: tableTop, width: width,
                height: max(footerTop - tableTop, 0))
        }
        table.tableColumns.first?.width = scroll.contentSize.width
        // Centred in the list area between the divider (or the scope's header) and the footer.
        if !message.isHidden || !unlockError.isHidden {
            let messageTop = header.isHidden ? listTop : listTop + PanelMetrics.headerHeight
            let messageArea = max(footerTop - PanelMetrics.listBottomPadding - messageTop, 0)
            let messageWidth = max(width - 2 * inset, 0)
            if !message.isHidden {
                let wrapped =
                    message.cell?.cellSize(
                        forBounds: NSRect(x: 0, y: 0, width: messageWidth, height: messageArea)
                    ).height ?? 0
                let messageHeight = min(wrapped.rounded(.up), messageArea)
                message.frame = NSRect(
                    x: inset, y: messageTop + RowLayout.centred(messageHeight, in: messageArea), width: messageWidth,
                    height: messageHeight)
            }
            if !unlockError.isHidden {
                let errorWrapped =
                    unlockError.cell?.cellSize(
                        forBounds: NSRect(x: 0, y: 0, width: messageWidth, height: messageArea)
                    ).height ?? 0
                let errorHeight = min(errorWrapped.rounded(.up), messageArea)
                unlockError.frame = NSRect(
                    x: inset, y: messageTop + RowLayout.centred(errorHeight, in: messageArea), width: messageWidth,
                    height: errorHeight)
            }
        }
        let scrimH = PanelChromeMetrics.bottomScrimHeight
        bottomScrim.frame = NSRect(x: 0, y: max(height - scrimH, 0), width: width, height: scrimH)
        footer.frame = NSRect(
            x: 0, y: height - PanelChromeMetrics.floatingFooterHeight, width: width,
            height: PanelChromeMetrics.floatingFooterHeight)
        footerSeparator.frame = NSRect(x: 0, y: footerTop, width: width, height: PanelMetrics.dividerWidth)
        layoutFooter(width: width, inset: inset)
        applyBottomFades(panelHeight: height, enabled: full && !suppressScrim)
    }

    /// Left: only status chrome (the Nightly pill, its commit, the update pill) or a scope's own
    /// leading label; the Flash mark already sits in the search row, so the corner stays empty
    /// otherwise. Right, from the capsule's edge inwards: the
    /// Actions button (its label and keys), the ⌘Enter words, then the Enter button (its name and
    /// keycap), all on Raycast v2's floating capsule over the scrolling rows.
    private func layoutFooter(width: CGFloat, inset: CGFloat) {
        let box = PanelChromeMetrics.floatingFooterHeight
        let small = CGFloat(FlashTokens.Space.xs)
        let gap = CGFloat(FlashTokens.Space.s)
        let wide = CGFloat(FlashTokens.Space.m)
        let pad = CGFloat(FlashTokens.Space.s)
        let buttonHeight = PanelMetrics.footerButtonHeight
        let buttonY = RowLayout.centred(buttonHeight, in: box)
        let line = FlashFont.lineHeight(FlashFont.launcherAction)
        let labelY = RowLayout.centred(line, in: buttonHeight)
        let keyHeight = CGFloat(FlashTokens.Launcher.keycapHeight)
        let keyY = RowLayout.centred(keyHeight, in: buttonHeight)
        let pillHeight = PanelChromeMetrics.nightlyPillHeight
        let pillY = RowLayout.centred(pillHeight, in: box)
        var leftCursor = inset
        if !footerNightlyPill.isHidden {
            let pillWidth = footerNightlyPill.fittingWidth
            footerNightlyPill.frame = NSRect(x: leftCursor, y: pillY, width: pillWidth, height: pillHeight)
            leftCursor = footerNightlyPill.frame.maxX + small
        }
        if !footerCommitLabel.isHidden {
            let commitWidth = RowLayout.textWidth(footerCommitLabel)
            footerCommitLabel.frame = NSRect(
                x: leftCursor, y: RowLayout.centred(line, in: box), width: commitWidth, height: line)
            leftCursor = footerCommitLabel.frame.maxX + gap
        }
        if !footerUpdatePill.isHidden {
            let pillWidth = footerUpdatePill.fittingWidth
            footerUpdatePill.frame = NSRect(x: leftCursor, y: pillY, width: pillWidth, height: pillHeight)
        }

        // Inside the Actions button, from its right edge: the keys, then the label.
        var inner = pad
        var keyFrames: [NSRect] = []
        for key in footerActionKeys.reversed() {
            let keyWidth = key.fittingWidth
            keyFrames.append(NSRect(x: inner, y: keyY, width: keyWidth, height: keyHeight))
            inner += keyWidth + small
        }
        let actionsWidth = cachedFooterActionsWidth ?? RowLayout.textWidth(footerActions)
        cachedFooterActionsWidth = actionsWidth
        inner += gap - small
        let capsulePadH = PanelChromeMetrics.capsulePadH
        let capsuleRight = width - PanelChromeMetrics.capsuleInsetRight
        let actionsButtonWidth = inner + actionsWidth + pad
        actionsButton.frame = NSRect(
            x: capsuleRight - capsulePadH - actionsButtonWidth, y: buttonY, width: actionsButtonWidth,
            height: buttonHeight)
        for (key, right) in zip(footerActionKeys.reversed(), keyFrames) {
            key.frame = NSRect(
                x: actionsButtonWidth - right.minX - right.width, y: right.minY, width: right.width,
                height: right.height)
        }
        footerActions.frame = NSRect(x: pad, y: labelY, width: actionsWidth, height: line)

        var right =
            actionsButton.isHidden ? capsuleRight - capsulePadH : actionsButton.frame.minX + pad - wide
        let dividerHeight = CGFloat(FlashTokens.Space.l)
        footerDivider.frame = NSRect(
            x: right - PanelMetrics.dividerWidth, y: RowLayout.centred(dividerHeight, in: box),
            width: PanelMetrics.dividerWidth, height: dividerHeight)
        if !footerDivider.isHidden {
            right = footerDivider.frame.minX - wide
        }
        if !footerAlternate.isHidden {
            let alternateWidth = cachedFooterAlternateWidth ?? RowLayout.textWidth(footerAlternate)
            cachedFooterAlternateWidth = alternateWidth
            footerAlternate.frame = NSRect(
                x: right - alternateWidth, y: RowLayout.centred(line, in: box), width: alternateWidth, height: line)
            right = footerAlternate.frame.minX - wide
        }
        let enterKeyWidth = footerKey.fittingWidth
        let measuredAction = cachedFooterActionWidth ?? RowLayout.textWidth(footerAction)
        cachedFooterActionWidth = measuredAction
        let actionWidth = min(measuredAction, width / CGFloat(PanelMetrics.footerActionShareDivisor))
        let enterWidth = pad + actionWidth + gap + enterKeyWidth + pad
        enterButton.frame = NSRect(x: right + pad - enterWidth, y: buttonY, width: enterWidth, height: buttonHeight)
        footerAction.frame = NSRect(x: pad, y: labelY, width: actionWidth, height: line)
        footerKey.frame = NSRect(
            x: enterWidth - pad - enterKeyWidth, y: keyY, width: enterKeyWidth, height: keyHeight)

        if enterButton.isHidden, actionsButton.isHidden {
            if !actionCapsule.isHidden {
                actionCapsule.isHidden = true
                actionCapsule.frame = .zero
            }
        } else {
            let leftEdge: CGFloat =
                if !enterButton.isHidden {
                    enterButton.frame.minX
                } else if !footerAlternate.isHidden {
                    footerAlternate.frame.minX
                } else {
                    actionsButton.frame.minX
                }
            let rightEdge = actionsButton.isHidden ? enterButton.frame.maxX : actionsButton.frame.maxX
            let capsuleHeight = PanelChromeMetrics.capsuleHeight
            let newFrame = NSRect(
                x: leftEdge - capsulePadH, y: RowLayout.centred(capsuleHeight, in: box),
                width: max(rightEdge - leftEdge + 2 * capsulePadH, 0), height: capsuleHeight)
            let changed = actionCapsule.isHidden || actionCapsule.frame != newFrame
            actionCapsule.isHidden = false
            if changed {
                actionCapsule.frame = newFrame
                actionCapsule.needsDisplay = true
            }
        }

        if !footerLeadingLabel.isHidden {
            var leadingX = inset
            if !footerLeadingSwatch.isHidden {
                let dot = SurfaceCraftMetrics.gridInspectorSwatchDot
                footerLeadingSwatch.frame = NSRect(
                    x: leadingX, y: RowLayout.centred(dot, in: box), width: dot, height: dot)
                leadingX += dot + gap
            }
            let maxRight = actionCapsule.isHidden ? (width - inset) : (actionCapsule.frame.minX - wide)
            let labelWidth = max(maxRight - leadingX, 0)
            footerLeadingLabel.frame = NSRect(
                x: leadingX, y: RowLayout.centred(line, in: box), width: labelWidth, height: line)
        }
    }
}
