import AppKit
import FlashCore
import Testing

@testable import FlashKit

/// The launcher against its design page: the search row, Tab, the ⌘K window and header, the
/// danger colour, the footer and the pointer states. No window is ordered on screen.
@MainActor
@Suite struct LauncherAlignmentTests {
    private func appFixture(rows: [ResultRow]) -> ControllerFixture {
        let f = ControllerFixture()
        f.core.state.withLock {
            $0.itemKeys = rows.map { "apps:\($0.iconKey)" }
            $0.rowActions = Dictionary(uniqueKeysWithValues: rows.map { ("apps:\($0.iconKey)", Scripted.appSearch) })
        }
        f.controller.core = f.core
        f.controller.show()
        f.controller.content.field.stringValue = "saf"
        f.textChanged()
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: rows))
        return f
    }

    private let safari = ResultRow(title: "Safari", iconKey: "com.apple.Safari", kind: ResultRow.appKind)

    @Test func placeholderAndHintMatchThePage() {
        let icon = NSImage(size: NSSize(width: 4, height: 4))
        let content = PanelContentView(appIcon: { icon })
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.show(.list)
        content.layoutSubtreeIfNeeded()
        #expect(content.field.placeholderAttributedString?.string == "Search for apps and commands\u{2026}")
        #expect(content.searchMark.image === icon && content.searchMark.contentTintColor == LauncherGlass.mark)
        #expect(content.searchMark.frame.minX == CGFloat(FlashTokens.Launcher.contentInset))
        #expect(content.searchMark.frame.width == CGFloat(FlashTokens.Launcher.searchIconSize))
        #expect(content.hint.accessibilityLabel() == "Clipboard, ⇥")
        #expect(content.hint.frame.maxX == PanelMetrics.width - CGFloat(FlashTokens.Launcher.contentInset))
        #expect(content.hintLabel.textColor == LauncherGlass.hint)
        // One line tall and centred: a 32-point field types at its top (see the layout).
        #expect(content.field.frame.height == FlashFont.lineHeight(FlashFont.search))
        #expect(content.field.frame.maxX == content.hint.frame.minX - CGFloat(FlashTokens.Space.m))
        #expect(abs(content.field.frame.midY - PanelMetrics.searchRowHeight / 2) <= 0.5)
    }

    @Test func hintShowsOnlyInTheRootScope() {
        let f = ControllerFixture()
        f.controller.show()
        #expect(!f.controller.content.hint.isHidden)
        f.controller.enterClipboardScope()
        #expect(f.controller.content.hint.isHidden)
        _ = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(f.session.scope == .root)
        #expect(!f.controller.content.hint.isHidden)
        f.controller.enterFilesScope()
        #expect(f.controller.content.hint.isHidden)
    }

    @Test func tabEntersClipboardWithTheTypedText() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.content.field.stringValue = "invoice"
        f.textChanged()
        let handled = f.controller.control(
            f.controller.content.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.insertTab(_:)))
        #expect(handled)
        #expect(f.session.scope == .clipboard)
        #expect(f.controller.content.field.stringValue == "invoice")
        #expect(f.core.searches.last == "invoice", "the carried text is the clipboard query")
    }

    @Test func tabIsConsumedOutsideRoot() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.enterClipboardScope()
        for command in [#selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:))] {
            #expect(f.controller.control(f.controller.content.field, textView: NSTextView(), doCommandBy: command))
            #expect(f.session.scope == .clipboard)
        }
        // With the action list open, Tab changes nothing either.
        let g = appFixture(rows: [safari])
        g.controller.panel.perform(.actions)
        let tab = #selector(NSResponder.insertTab(_:))
        #expect(g.controller.control(g.controller.content.field, textView: NSTextView(), doCommandBy: tab))
        #expect(g.session.scope == .root && g.controller.actionsAreOpen)
    }

    @Test func tabIsConsumedInTheActionList() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        let list = f.controller.content.actionList
        for command in [#selector(NSResponder.insertTab(_:)), #selector(NSResponder.insertBacktab(_:))] {
            #expect(list.control(list.field, textView: NSTextView(), doCommandBy: command))
        }
        #expect(f.controller.actionsAreOpen && f.session.scope == .root)
    }

    @Test func hidingWithTheListOpenGivesTheLauncherNoKey() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        // A click in another app hides both: the launcher must not take the key on its way out.
        f.controller.hide(.resignKey)
        #expect(f.presenter.childRefocus == [false])
        // Esc in the list while shown gives the key back.
        let g = appFixture(rows: [safari])
        g.controller.panel.perform(.actions)
        g.controller.closeActions()
        #expect(g.presenter.childRefocus == [true])
    }

    @Test func aClipboardQueryWithoutAMatchSaysSoUnderItsHeader() {
        let f = ControllerFixture()
        f.controller.show()
        f.controller.enterClipboardScope(carrying: "zzz")
        f.session.deliver(FakeBlock(queryNo: f.session.latestQueryNo, rows: []))
        #expect(f.controller.content.content == .message)
        #expect(f.controller.content.message.stringValue == "No results")
        #expect(!f.controller.content.header.isHidden && f.controller.content.header.stringValue == "Clipboard History")
    }

    @Test func actionsHeaderIsTheSelectedTitle() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        #expect(f.controller.content.actionList.header.stringValue == "Safari")
        #expect(f.controller.content.actionList.header.accessibilityIdentifier() == "flash.actions.header")
        let filter = f.controller.content.actionList.field.placeholderAttributedString?.string
        #expect(filter == "Search for actions\u{2026}")
        #expect(f.presenter.childShows == 1, "the list's own window is attached")
    }

    @Test func actionsChildTakingKeyKeepsTheLauncher() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        // The list's window takes the key: the launcher's resign is expected.
        f.controller.windowDidResignKey(
            Notification(name: NSWindow.didResignKeyNotification, object: f.controller.panel))
        #expect(f.controller.isShown && f.controller.actionsAreOpen)
        // Esc in the list closes it and gives the key back, the launcher stays.
        let list = f.controller.content.actionList
        _ = list.control(list.field, textView: NSTextView(), doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(!f.controller.actionsAreOpen && f.controller.isShown)
        #expect(f.presenter.childHides == 1)
        // Without the list, a resign hides the launcher as before.
        f.controller.windowDidResignKey(
            Notification(name: NSWindow.didResignKeyNotification, object: f.controller.panel))
        #expect(!f.controller.isShown)
    }

    @Test func theListLosingTheKeyElsewhereHidesTheLauncher() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        f.controller.windowDidResignKey(
            Notification(name: NSWindow.didResignKeyNotification, object: f.controller.actionsWindow))
        #expect(f.controller.isShown, "decided a turn later, when the new key window is known")
        f.scheduler.advance(by: .zero)
        #expect(!f.controller.isShown && !f.controller.actionsAreOpen)
    }

    @Test func listKeysReachTheLauncher() {
        let f = appFixture(rows: [safari])
        f.controller.panel.perform(.actions)
        // ⌘K typed in the list's window closes the list through the launcher's own command.
        #expect(f.controller.actionsWindow.onCommand?(.actions) == true)
        #expect(!f.controller.actionsAreOpen)
    }

    @Test func destructiveItemDrawsDanger() {
        let cell = ActionCellView(frame: .zero)
        cell.show(PanelActionItem(Scripted.clip[2]))
        #expect(cell.name.textColor == FlashColor.statusDanger)
        cell.applyRowState(selected: true)
        #expect(cell.name.textColor == FlashColor.textOnSelection)
        cell.applyRowState(selected: false)
        #expect(cell.name.textColor == FlashColor.statusDanger)
        let plain = ActionCellView(frame: .zero)
        plain.show(PanelActionItem(Scripted.clip[1]))
        #expect(plain.name.textColor == FlashColor.textPrimary)
    }

    @Test func footerHasNoNameLabel() throws {
        let content = PanelContentView(appIcon: { nil })
        content.setReleaseChannel(.stable, commit: nil)
        let labels = content.footer.subviews.compactMap { $0 as? NSTextField }.map(\.stringValue)
        #expect(!labels.contains("Flash"), "\(labels)")
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.show(.list)
        content.showEnterAction("Open Application", alternate: "Show in Finder ⌘↵")
        content.layoutSubtreeIfNeeded()
        let buttonHeight = CGFloat(FlashTokens.Launcher.footerButtonHeight)
        #expect(content.enterButton.frame.height == buttonHeight && content.actionsButton.frame.height == buttonHeight)
        #expect(content.enterButton.layer?.cornerRadius == buttonHeight / 2)
        // The Flash mark sits only in the search row: at rest nothing is drawn left of the capsule,
        // and rows fade under the floating capsule instead of stopping at a hairline.
        #expect(!content.footer.subviews.contains { $0 is NSImageView })
        let leftOfCapsule = content.footer.subviews.filter {
            !$0.isHidden && $0 !== content.actionCapsule && $0.frame.maxX <= content.actionCapsule.frame.minX
        }
        #expect(leftOfCapsule.isEmpty, "\(leftOfCapsule)")
        #expect(content.footerSeparator.isHidden)
        #expect(!content.bottomScrim.isHidden)
        // Rows fade into the glass through an alpha mask on the list itself, never a dark band.
        let fade = try #require(content.scroll.layer?.mask as? CAGradientLayer, "the list has a fade mask")
        #expect(fade.colors?.count == 3)
        #expect((fade.colors as? [CGColor])?.last?.alpha == 0, "the last row reaches alpha 0")
        #expect(content.bottomScrim.layer?.backgroundColor == nil, "the anchor paints nothing")
        #expect(content.footerAlternate.frame.minX > content.enterButton.frame.maxX)
        #expect(content.footerAlternate.frame.maxX < content.footerDivider.frame.minX)
        #expect(content.footerAlternate.accessibilityIdentifier() == "flash.footer.alternate")
    }

    @Test func footerButtonsHoverPressAndRun() {
        let f = appFixture(rows: [safari])
        let actions = f.controller.content.actionsButton
        #expect(actions.layer?.backgroundColor == nil, "no fill at rest")
        actions.setState(hovered: true, pressed: false)
        #expect(actions.layer?.backgroundColor == FlashColor.cgColor(FlashColor.fillHover, for: actions))
        actions.setState(hovered: true, pressed: true)
        #expect(actions.layer?.backgroundColor == FlashColor.cgColor(FlashColor.fillSelected, for: actions))
        actions.setState(hovered: false, pressed: false)
        actions.onClick?()
        #expect(f.controller.actionsAreOpen, "a click on Actions opens the list")
        f.controller.closeActions()
        f.controller.content.enterButton.onClick?()
        #expect(f.core.state.withLock { $0.picks } == [.primary], "a click on the Enter button runs Enter")
    }

    @Test func rowHoverFillsAndNeverMovesTheSelection() {
        let row = ResultRowView()
        let cell = ActionCellView(frame: .zero)
        cell.show(PanelActionItem(Scripted.clip[2]))
        row.addSubview(cell)
        row.setHovered(true)
        #expect(row.isHovered && cell.name.textColor == FlashColor.textOnSelection)
        row.setHovered(false)
        #expect(cell.name.textColor == FlashColor.statusDanger)
        let slack = ResultRow(title: "Slack", iconKey: "com.tinyspeck.slackmacgap", kind: ResultRow.appKind)
        let f = appFixture(rows: [safari, slack])
        let before = f.session.selection
        let second = f.controller.content.table.rowView(atRow: 1, makeIfNecessary: true) as? ResultRowView
        second?.setHovered(true)
        #expect(f.session.selection == before)
        // A hide gets no exit event: the hover is cleared, so the next show starts without it.
        f.controller.hide(.escape)
        #expect(second?.isHovered == false)
    }

    @Test func iconRasterComesFromTheToken() {
        #expect(FlashTokens.Icon.rasterSize == 64 && iconFileFormat == 2, "a token change is a cache format change")
        #expect(PanelMetrics.iconRasterPixels == Int(FlashTokens.Icon.rasterSize))
        #expect(PanelMetrics.iconRasterPoints * 2 == CGFloat(FlashTokens.Icon.rasterSize))
    }

    @Test func theMarkLoadsFromTheBundleAsATemplate() throws {
        let scratch = Scratch("flash-mark")
        let resources = scratch.url.appending(path: "Mark.bundle/Contents/Resources")
        try FileManager.default.createDirectory(at: resources, withIntermediateDirectories: true)
        let glyph = URL(filePath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
            .deletingLastPathComponent().appending(path: "design/icon/svg/flash-glyph.svg")
        try FileManager.default.copyItem(at: glyph, to: resources.appending(path: "FlashMark.svg"))
        let bundle = try #require(Bundle(url: scratch.url.appending(path: "Mark.bundle")))
        let image = try #require(FlashMark.image(in: bundle))
        #expect(image.isTemplate)
        #expect(FlashMark.image(in: Bundle(for: RecordingResponder.self)) == nil)
    }

    @Test func sheenAndActionCapsuleFollowThemeAndSelection() {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let content = PanelContentView(appIcon: { nil })
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.show(.list)
        content.showEnterAction(nil)
        content.layoutSubtreeIfNeeded()
        #expect(content.actionCapsule.isHidden)
        #expect(content.body.sheenView.layer is CAGradientLayer)
        #expect(content.body.sheenView.frame.height == PanelChromeMetrics.sheenHeight)
        #expect(content.body.sheenView.hitTest(NSPoint(x: 10, y: 10)) == nil)

        content.showEnterAction("Open Application", alternate: "Show in Finder ⌘↵")
        content.layoutSubtreeIfNeeded()
        content.actionCapsule.displayIfNeeded()
        #expect(!content.actionCapsule.isHidden)
        #expect(content.actionCapsule.hitTest(content.actionCapsule.centerPoint) == nil)
        #expect(content.actionCapsule.frame.minX < content.enterButton.frame.minX)
        #expect(content.actionCapsule.frame.maxX > content.actionsButton.frame.maxX)
        #expect(content.actionCapsule.layer?.cornerRadius == PanelChromeMetrics.capsuleCornerRadius)

        content.appearance = NSAppearance(named: .darkAqua)
        content.refreshThemeColors()
        content.body.sheenView.displayIfNeeded()
        content.body.beamView.displayIfNeeded()
        content.actionCapsule.displayIfNeeded()
        #expect(
            content.actionCapsule.layer?.backgroundColor == FlashColor.capsuleBackground(for: content.actionCapsule))
        #expect(content.actionCapsule.layer?.borderColor == FlashColor.capsuleBorder(for: content.actionCapsule))
        #expect(content.body.subviews.last === content.body.beamView)

        FlashThemeStore.shared.apply(
            appearance: "light", theme: "warm_paper", accent: "default", windowSize: "default")
        let sheen = FlashColor.panelSheenColors(for: content.body.sheenView)
        #expect(sheen.contains { $0.alpha > 0 })
    }
}

extension NSView {
    fileprivate var centerPoint: NSPoint {
        NSPoint(x: bounds.midX, y: bounds.midY)
    }
}
