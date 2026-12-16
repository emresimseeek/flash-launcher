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
    @Test func flashDarkTokensAreSpaceBlackMatteWithChampagneAccents() {
        #expect(FlashThemeMode.default.displayName == "Flash Dark")
        #expect(FlashTokens.Color.Bg.window.dark == 0x0B0B0B)
        #expect(FlashTokens.Color.Bg.sidebar.dark == 0x0A0A0A)
        #expect(FlashTokens.Color.Bg.card.dark == 0x161616)
        #expect(FlashTokens.Color.Bg.elevated.dark == 0x1B1B1B)
        #expect(FlashTokens.Color.Fill.hover.dark == 0x1E1E1E)
        #expect(FlashTokens.Color.Fill.selected.dark == 0x252525)
        #expect(FlashTokens.Color.Fill.control.dark == 0x202020)
        #expect(FlashTokens.Color.Fill.keycap.dark == 0x353535)
        #expect(FlashTokens.Color.Accent.fill.dark == 0xD6CFC2)
        #expect(FlashTokens.Color.Accent.onFill.dark == 0x060606)
        #expect(FlashTokens.Color.Accent.text.dark == 0xE5DEC9)
        #expect(FlashTokens.Color.Chrome.sheen.dark == 0xEBE1CD)
        #expect(FlashTokens.Color.Chrome.beamAccent.dark == 0xD6CFC2)
        #expect(FlashTokens.Color.Chrome.beamGlint.dark == 0xF5EFE4)
        #expect(FlashTokens.Launcher.tintOpacity == 0.42)

        // Flash Dark surfaces are strictly neutral: no warm or cool cast.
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

    /// The brief's anchors for each curated theme, read from `color.themePalette.*`.
    @Test func curatedThemePalettesKeepTheirAnchors() {
        typealias P = FlashTokens.Color.ThemePalette
        #expect(P.FlashClassic.bgWindow.dark == 0x0F0F12)
        #expect(P.FlashClassic.bgCard.dark == 0x16161B)
        #expect(P.FlashClassic.accentFill.dark == 0xE8D5B5)
        #expect(P.FlashClassic.accentText.dark == 0x6E9EFF)
        #expect(P.Midnight.bgWindow.dark == 0x0B0F1A)
        #expect(P.Midnight.bgCard.dark == 0x12192B)
        #expect(P.Sunset.bgWindow.dark == 0x181210)
        #expect(P.Sunset.bgCard.dark == 0x241B17)
        #expect(P.FlashLight.bgWindow.light == 0xF5F5F7)
        #expect(P.FlashLight.bgCard.light == 0xFFFFFF)
        // A curated theme has one polarity, so both halves of every token agree.
        for mode in FlashThemeMode.allCases {
            for role in FlashColorRole.allCases {
                guard let token = mode.palette?.token(for: role) else { continue }
                #expect(token.light == token.dark)
            }
        }
        #expect(FlashThemeMode.default.palette == nil)
        #expect(FlashThemeMode.darkThemes + FlashThemeMode.lightThemes == FlashThemeMode.allCases)
    }

    /// A theme recolours base role tokens through their light/dark pair; this pins which other
    /// tokens share a pair today (accent glows follow the accent) and that the rest stay put, so a
    /// token edit cannot silently theme something unrelated.
    @Test func themeRemapTouchesOnlyRolesAndTheirIntendedAliases() throws {
        defer { FlashThemeStore.shared.resetToDefaults() }
        let rolePairs = Set(FlashColorRole.allCases.map { FlashThemeStore.defaultSurfaceToken(for: $0).pairKey })
        let followers: [FlashThemedColor] = [
            FlashTokens.Color.Chrome.beamAccent, FlashTokens.Color.Chrome.cardGlow,
            FlashTokens.Color.Chrome.heroGlow, FlashTokens.Color.Calendar.miniMonthAnchorRing,
        ]
        for token in followers { #expect(rolePairs.contains(token.pairKey)) }
        let independent: [FlashThemedColor] = [
            FlashTokens.Color.AccentPalette.Ember.fill, FlashTokens.Color.AccentPalette.Ember.text,
            FlashTokens.Color.OnboardingAura.step1Primary, FlashTokens.Color.Chrome.beamGlint,
            FlashTokens.Color.Chrome.highlight, FlashTokens.Color.Chrome.shadow, FlashTokens.Color.Chrome.sheen,
            FlashTokens.Color.Qr.module, FlashTokens.Color.Qr.background, FlashTokens.Color.Hud.bg,
            FlashTokens.Color.Toast.bg, FlashTokens.Color.Badge.neutralBg,
        ]
        for token in independent {
            #expect(!rolePairs.contains(token.pairKey))
        }
        FlashThemeStore.shared.apply(theme: "flash_classic")
        for token in independent {
            #expect(try rgb(token.nsColor, .darkAqua) == token.dark)
        }
        for token in [
            FlashTokens.Color.Chrome.beamAccent, FlashTokens.Color.Chrome.cardGlow,
            FlashTokens.Color.Chrome.heroGlow,
        ] {
            #expect(
                try rgb(token.nsColor, .darkAqua)
                    == FlashTokens.Color.ThemePalette.FlashClassic.accentFill.dark)
        }
        #expect(
            try rgb(FlashTokens.Color.Calendar.miniMonthAnchorRing.nsColor, .darkAqua)
                == FlashTokens.Color.ThemePalette.FlashClassic.accentText.dark)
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
        #expect(FlashFont.title.pointSize == CGFloat(FlashTypeScale.rowSize))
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
        #expect(cell.kind.textColor === LauncherGlass.muted)
        #expect(cell.folder.textColor === LauncherGlass.subtitle)
        row.isSelected = true
        #expect(cell.kind.textColor === LauncherGlass.mutedSelected)
        #expect(cell.folder.textColor === LauncherGlass.mutedSelected)
        let title = cell.title.attributedStringValue.attribute(.foregroundColor, at: 0, effectiveRange: nil)
        #expect((title as? NSColor) === FlashColor.textOnSelection)
        row.isSelected = false
        #expect(cell.kind.textColor === LauncherGlass.muted)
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
