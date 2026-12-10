import AppKit
import FlashCore
import Testing

@testable import FlashKit

/// The sRGB components of `color` drawn under `name`, as 0xRRGGBB.
@MainActor
private func rgb(_ color: NSColor, _ name: NSAppearance.Name) throws -> UInt32 {
    let appearance = try #require(NSAppearance(named: name))
    var out: NSColor?
    appearance.performAsCurrentDrawingAppearance { out = color.usingColorSpace(.sRGB) }
    let resolved = try #require(out)
    let channel = { (value: CGFloat) in UInt32((value * 255).rounded()) }
    return channel(resolved.redComponent) << 16 | channel(resolved.greenComponent) << 8
        | channel(resolved.blueComponent)
}

@MainActor
@Suite struct DesignTokenTests {
    @Test func spaceBlackMatteTokensAreNeutralDarkWithChampagneAccents() {
        #expect(FlashThemeMode.default.displayName == "Space Black")
        #expect(FlashTokens.Color.Bg.window.dark == 0x0B0B0B)
        #expect(FlashTokens.Color.Bg.sidebar.dark == 0x0A0A0A)
        #expect(FlashTokens.Color.Bg.card.dark == 0x0F0F0F)
        #expect(FlashTokens.Color.Bg.elevated.dark == 0x0C0C0C)
        #expect(FlashTokens.Color.Fill.hover.dark == 0x121212)
        #expect(FlashTokens.Color.Fill.selected.dark == 0x1D1D1D)
        #expect(FlashTokens.Color.Fill.control.dark == 0x171717)
        #expect(FlashTokens.Color.Fill.keycap.dark == 0x2D2D2D)
        #expect(FlashTokens.Color.Accent.fill.dark == 0xD6CFC2)
        #expect(FlashTokens.Color.Accent.onFill.dark == 0x060606)
        #expect(FlashTokens.Color.Accent.text.dark == 0xE5DEC9)
        #expect(FlashTokens.Color.Chrome.sheen.dark == 0xEBE1CD)
        #expect(FlashTokens.Color.Chrome.beamAccent.dark == 0xE2D9C8)
        #expect(FlashTokens.Color.Chrome.beamGlint.dark == 0xF5EFE4)
        #expect(FlashTokens.Launcher.tintOpacity == 0.94)

        // Core matte surfaces must stay strictly neutral (R == G == B) with zero blue cast.
        let neutralSurfaces: [UInt32] = [
            FlashTokens.Color.Bg.window.dark,
            FlashTokens.Color.Bg.sidebar.dark,
            FlashTokens.Color.Bg.card.dark,
            FlashTokens.Color.Bg.elevated.dark,
            FlashTokens.Color.Fill.hover.dark,
            FlashTokens.Color.Fill.selected.dark,
            FlashTokens.Color.Fill.control.dark,
            FlashTokens.Color.Fill.keycap.dark,
            FlashTokens.Color.Stroke.divider.dark,
            FlashTokens.Color.Stroke.control.dark,
            FlashTokens.Color.Stroke.overlay.dark,
        ]
        for rgb in neutralSurfaces {
            let r = (rgb >> 16) & 0xFF
            let g = (rgb >> 8) & 0xFF
            let b = rgb & 0xFF
            #expect(r == g && g == b)
        }
    }

    @Test func themedColoursResolvePerAppearanceAndIncreaseContrastKeepsItsBase() throws {
        let primary = FlashTokens.Color.Text.primary
        #expect(try rgb(FlashColor.textPrimary, .aqua) == primary.dark)
        #expect(try rgb(FlashColor.textPrimary, .darkAqua) == primary.dark)
        #expect(try rgb(FlashColor.textPrimary, .accessibilityHighContrastAqua) == primary.dark)
        #expect(try rgb(FlashColor.textPrimary, .accessibilityHighContrastDarkAqua) == primary.dark)
        let selected = FlashTokens.Color.Fill.selected
        #expect(try rgb(FlashColor.fillSelected, .aqua) == selected.dark)
        #expect(try rgb(FlashColor.fillSelected, .darkAqua) == selected.dark)
    }

    @Test func weightsMapTheTokenScaleOnTheSystemWeights() {
        #expect(FlashFont.nsWeight(FlashTokens.Font.Weight.regular) == .regular)
        #expect(FlashFont.nsWeight(FlashTokens.Font.Weight.medium) == .medium)
        #expect(FlashFont.nsWeight(FlashTokens.Font.Weight.match) == .semibold)
        #expect(FlashFont.nsWeight(700) == .bold)
        #expect(FlashFont.nsWeight(100) == .ultraLight)
        #expect(FlashFont.nsWeight(900) == .black)
    }

    @Test func fontPointSizesMatchTheTokens() {
        #expect(FlashFont.title.pointSize == CGFloat(FlashTokens.Font.Size.body))
        #expect(FlashFont.search.pointSize == CGFloat(FlashTokens.Font.Size.search))
    }

    /// A text field with an attributed value ignores its own line break mode, so the title carries
    /// truncation itself; without it "Start Screen Saver" wrapped and showed "Start Screen".
    @Test func rowTitlesTruncateInsteadOfWrapping() throws {
        let text = attributedTitle("Start Screen Saver", matches: [0..<1])
        let style = try #require(text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle)
        #expect(style.lineBreakMode == .byTruncatingTail)
        let cell = ResultCellView(frame: NSRect(x: 0, y: 0, width: 600, height: PanelMetrics.rowHeight))
        cell.show(ResultRow(title: "Start Screen Saver", kind: ResultRow.commandKind), image: nil, folderText: "")
        cell.layoutSubtreeIfNeeded()
        #expect(cell.title.frame.width >= (cell.title.cell?.cellSize.width ?? .infinity).rounded(.up))
        #expect(cell.title.frame.minX == RowLayout.textStart)
    }

    @Test func aSelectedRowUsesTheOnSelectionRoles() {
        let row = ResultRowView(frame: NSRect(x: 0, y: 0, width: 600, height: PanelMetrics.rowHeight))
        let cell = ResultCellView(frame: row.bounds)
        cell.show(ResultRow(title: "Safari", kind: ResultRow.appKind), image: nil, folderText: "/Applications")
        row.addSubview(cell)
        #expect(cell.kind.textColor === FlashColor.textSecondary)
        row.isSelected = true
        #expect(cell.kind.textColor === FlashColor.textOnSelectionSecondary)
        #expect(cell.folder.textColor === FlashColor.textOnSelectionSecondary)
        let title = cell.title.attributedStringValue.attribute(.foregroundColor, at: 0, effectiveRange: nil)
        #expect((title as? NSColor) === FlashColor.textOnSelection)
        row.isSelected = false
        #expect(cell.kind.textColor === FlashColor.textSecondary)
    }

    @Test func keycapsKeepTheirMinimumWidthAndGrowWithTheGlyph() {
        let narrow = KeycapView("K")
        #expect(narrow.fittingWidth == CGFloat(FlashTokens.Launcher.keycapMinWidth))
        let wide = KeycapView("Shift")
        #expect(wide.fittingWidth > CGFloat(FlashTokens.Launcher.keycapMinWidth))
        // The row keycap's column holds the widest ⌘ digit, so no keycap outgrows it.
        let digits = (1...9).map { KeycapView(ResultCellView.digitKeycap($0)).fittingWidth }
        #expect((digits.max() ?? .infinity) <= CGFloat(FlashTokens.Launcher.rowKeycapWidth))
    }

    @Test func actionsWindowIsAChildAboveTheFooter() {
        let offset = CGFloat(FlashTokens.Actions.offset)
        let launcher = NSRect(x: 200, y: 300, width: PanelMetrics.width, height: PanelMetrics.height)
        let visible = NSRect(x: 0, y: 0, width: 1600, height: 1000)
        let list = ActionListView(announcer: nil)
        list.show([PanelActionItem(Scripted.openApp), PanelActionItem(Scripted.pin)], title: "Safari")
        let frame = ActionsWindow.frame(listHeight: list.preferredHeight, launcher: launcher, visible: visible)
        #expect(frame.width == ActionListView.width)
        #expect(frame.maxX == launcher.maxX - offset, "8 in from the launcher's right edge")
        #expect(frame.minY == launcher.minY + PanelMetrics.footerHeight + offset, "8 above the footer's top")
        #expect(frame.height == list.preferredHeight)
        #expect(
            list.preferredHeight
                == PanelMetrics.headerHeight + 2 * CGFloat(FlashTokens.Launcher.rowInset)
                + 2 * CGFloat(FlashTokens.Actions.itemHeight) + PanelMetrics.dividerWidth
                + CGFloat(FlashTokens.Actions.filterHeight))
        // A long list stays inside the launcher, never above the search row's divider.
        let tall = ActionsWindow.frame(listHeight: 900, launcher: launcher, visible: visible)
        #expect(tall.maxY <= launcher.maxY - PanelMetrics.searchRowHeight - PanelMetrics.dividerWidth - offset)
        // The list is no part of the launcher's own view tree.
        let content = PanelContentView()
        #expect(content.actionList.superview == nil)
    }
}
