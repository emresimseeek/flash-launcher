import AppKit
import FlashCore
import Testing

@testable import FlashKit

/// The launcher's macOS 26 chrome: Liquid Glass surfaces, the bottom fade, the ⌘ digit column, the
/// release-notes badge, command symbols and the GitHub links.
@MainActor
@Suite struct LiquidGlassChromeTests {
    private func listPanel() -> PanelContentView {
        let content = PanelContentView(appIcon: { nil })
        content.frame = NSRect(x: 0, y: 0, width: PanelMetrics.width, height: PanelMetrics.height)
        content.show(.list)
        content.showEnterAction("Open Command")
        content.layoutSubtreeIfNeeded()
        return content
    }

    @Test func thePanelSurfaceIsSmokedRegularGlassBehindEverything() throws {
        FlashThemeStore.shared.apply(theme: "default", accent: "default")
        let content = listPanel()
        let body = content.body
        #expect(body.subviews.first === body.glassView, "the glass sits behind every row and control")
        // Dark themes: regular glass darkened by a black fill; a tint would lift it to milky grey.
        #expect(body.glassView.glass.style == .regular)
        #expect(body.glassView.glass.tintColor == nil)
        #expect(body.glassView.glass.cornerRadius == PanelMetrics.cornerRadius)
        #expect(PanelMetrics.cornerRadius == 26)
        #expect(body.glassView.frame == body.bounds)
        #expect(body.glassView.glass.contentView === body.glassView.fill)
        #expect(body.glassView.hitTest(NSPoint(x: 10, y: 10)) == nil, "the glass never takes a click")
        body.updateLayer()
        #expect(body.layer?.backgroundColor == FlashColor.clearCGColor, "no opaque slab over the glass")
        let fill = try #require(body.glassView.resolvedFill)
        let black = try #require(NSColor(cgColor: fill)?.usingColorSpace(.sRGB))
        #expect(black.redComponent == 0 && black.greenComponent == 0 && black.blueComponent == 0, "pure #000000")
        #expect(fill.alpha == LauncherGlass.darkFillTopAlpha)
        let bottom = try #require(body.glassView.resolvedBottomFill, "the fill deepens toward the rows")
        #expect(bottom.alpha == LauncherGlass.darkFillBottomAlpha && bottom.alpha > fill.alpha)
        let lift = try #require(body.glassView.resolvedLift, "a faint veil keeps black glass reading as glass")
        #expect(lift.alpha == LauncherGlass.darkLiftAlpha)
    }

    @Test func flashLightKeepsItsWindowColourGlass() throws {
        let store = FlashThemeStore.shared
        store.apply(theme: "light", accent: "default")
        defer { store.apply(theme: "default", accent: "default") }
        let content = listPanel()
        content.appearance = store.preferredNSAppearance
        content.refreshThemeColors()
        let glass = content.body.glassView
        #expect(glass.glass.style == .regular)
        #expect(glass.glass.tintColor != nil)
        #expect(glass.resolvedLift == nil, "no white veil over light glass")
        let fill = try #require(glass.resolvedFill)
        let bottom = try #require(glass.resolvedBottomFill)
        #expect(fill.alpha == CGFloat(FlashTokens.Launcher.tintOpacity))
        #expect(bottom.alpha == FlashColor.glassBaseAlpha)
        let actions = ActionListView(announcer: nil)
        actions.appearance = store.preferredNSAppearance
        actions.backdrop.applyColors()
        #expect(actions.backdrop.resolvedFill?.alpha == FlashColor.glassBaseAlpha)
        #expect(actions.backdrop.resolvedLift == nil)
    }

    @Test func theBorderBeamStaysParkedOnScreen() {
        let content = listPanel()
        content.setPanelVisible(true)
        #expect(content.body.beamView.isHidden)
        #expect(!content.body.beamView.isAnimating)
        #expect(content.body.subviews.last === content.body.beamView)
    }

    @Test func theCapsuleAndTheActionListAreGlassToo() {
        let content = listPanel()
        let capsule = content.actionCapsule
        #expect(!capsule.isHidden)
        #expect(capsule.backdrop.superview === capsule)
        #expect(capsule.backdrop.frame == capsule.bounds)
        #expect(
            capsule.backdrop.glass.cornerRadius
                == min(PanelChromeMetrics.capsuleCornerRadius, capsule.bounds.height / 2))
        let actions = ActionListView(announcer: nil)
        actions.frame = NSRect(x: 0, y: 0, width: ActionListView.width, height: 300)
        actions.layoutSubtreeIfNeeded()
        #expect(actions.subviews.first === actions.backdrop)
        #expect(actions.backdrop.glass.style == .regular && actions.backdrop.glass.tintColor == nil)
        #expect(capsule.backdrop.glass.style == .regular && capsule.backdrop.glass.tintColor == nil)
        #expect(PanelChromeMetrics.capsuleHeight == 36 && PanelChromeMetrics.capsuleCornerRadius == 18)
        #expect(actions.backdrop.glass.cornerRadius == CGFloat(FlashTokens.Radius.popover))
        #expect(actions.backdrop.frame == actions.bounds)
    }

    @Test func rowsFadeOnlyOverTheBottomBand() throws {
        let content = listPanel()
        let mask = try #require(content.scroll.layer?.mask as? CAGradientLayer)
        let locations = try #require(mask.locations).map(\.doubleValue)
        #expect(locations.count == 3 && locations[0] == 0)
        let height = content.scroll.frame.height
        let bandTop = content.bounds.height - PanelChromeMetrics.bottomScrimHeight - content.scroll.frame.minY
        #expect(abs(locations[1] - Double(bandTop / height)) < 0.001, "opaque down to the band")
        // Surfaces that draw their own bottom edge get no fade.
        content.showsHostedPage = true
        content.layoutSubtreeIfNeeded()
        #expect(content.scroll.layer?.mask == nil)
    }

    @Test func theDigitColumnIsKeptSoNothingMovesOnSelection() {
        let width: CGFloat = 700
        let make = { (digit: Int?) -> ResultCellView in
            let cell = ResultCellView(frame: NSRect(x: 0, y: 0, width: width, height: PanelMetrics.rowHeight))
            cell.show(ResultRow(title: "Safari", kind: ResultRow.appKind), image: nil, folderText: "", digit: digit)
            return cell
        }
        let resting = make(1)
        resting.layoutSubtreeIfNeeded()
        let selected = make(1)
        selected.applyRowState(selected: true)
        selected.layoutSubtreeIfNeeded()
        let tenth = make(nil)
        tenth.layoutSubtreeIfNeeded()
        #expect(resting.keycap.isHidden && !selected.keycap.isHidden && tenth.keycap.isHidden)
        #expect(selected.keycap.isElevated, "the selected row's ⌘1 is a frosted keycap")
        #expect(resting.kind.frame.maxX == selected.kind.frame.maxX)
        #expect(tenth.kind.frame.maxX == selected.kind.frame.maxX)
        #expect(selected.kind.frame.maxX < selected.keycap.frame.minX)
        #expect(selected.keycap.frame.maxX == width - RowLayout.trailing)
    }

    @Test func theReleaseNotesRowWearsAnAccentBadgeOnlyWhilePending() {
        let row = ResultRow(
            title: "What's New in Flash 0.1.2", iconKey: CommandSymbols.whatsNewIconKey, accessory: "Release notes",
            kind: ResultRow.commandKind)
        let cell = ResultCellView(frame: NSRect(x: 0, y: 0, width: 700, height: PanelMetrics.rowHeight))
        cell.show(row, image: nil, folderText: "", digit: 1, badged: true)
        cell.layoutSubtreeIfNeeded()
        #expect(cell.isBadged && !cell.badge.isHidden)
        #expect(cell.kind.stringValue == "Release notes")
        #expect(cell.kind.textColor == FlashColor.releaseBadgeText)
        #expect(cell.badge.frame.contains(NSPoint(x: cell.kind.frame.midX, y: cell.kind.frame.midY)))
        #expect(cell.badge.layer?.backgroundColor == FlashColor.releaseBadgeFill(for: cell.badge))
        cell.applyRowState(selected: true)
        #expect(cell.kind.textColor == FlashColor.releaseBadgeText, "the badge keeps its ink when selected")
        cell.show(row, image: nil, folderText: "", digit: 1, badged: false)
        cell.layoutSubtreeIfNeeded()
        #expect(!cell.isBadged && cell.badge.isHidden)
        #expect(cell.kind.textColor == LauncherGlass.mutedSelected, "no accent ink left on a reused cell")
        cell.applyRowState(selected: false)
        cell.show(ResultRow(title: "Lock Screen", kind: ResultRow.commandKind), image: nil, folderText: "", digit: 2)
        #expect(cell.kind.textColor == LauncherGlass.muted)
    }

    @Test func theTabHintIsABorderedKeycap() {
        let content = PanelContentView(appIcon: { nil })
        #expect(content.hintKey.isElevated)
        #expect(content.hintKey.glyph == "⇥")
    }

    @Test func unknownCommandKeysStillGetTheirFamilySymbol() {
        #expect(CommandSymbols.symbol(forIconKey: "window.some_future_layout") == "macwindow")
        #expect(CommandSymbols.symbol(forIconKey: "store.some_future_page") == "bag")
        #expect(CommandSymbols.symbol(forIconKey: "snippets.some_future_list") == "text.quote")
        #expect(CommandSymbols.symbol(forIconKey: "system.lock") == "lock", "an exact entry wins over the family")
        #expect(CommandSymbols.symbol(forIconKey: "nothing_like_this") == CommandSymbols.fallbackSymbol)
        for symbol in CommandSymbols.byNamespace.values {
            #expect(NSImage(systemSymbolName: symbol, accessibilityDescription: nil) != nil, "\(symbol)")
        }
    }

    @Test func theStarLinksLeadToTheRepository() {
        #expect(FlashProject.repositoryURL.absoluteString == "https://github.com/emresimseeek/flash-launcher")
        let saved = FlashProject.openRepository
        defer { FlashProject.openRepository = saved }
        var opened = 0
        FlashProject.openRepository = { opened += 1 }
        FlashProject.openRepository()
        #expect(opened == 1)
    }
}
