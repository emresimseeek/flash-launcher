import SwiftUI

/// Sizes of the Notion Calendar-style window chrome: the airy toolbar, the single-line day
/// headers, the hairline grid and the event cards.
extension CalendarMetrics {
    /// The smallest the window resizes to; it opens at the token size (1280 x 780). At 1160 pt the
    /// toolbar, which spans the whole column right of the sidebar, keeps its full row, and the
    /// grid still fits beside the inspector.
    public static let windowMinWidth: CGFloat = 1160
    public static let windowMinHeight: CGFloat = 640
    /// Room above the mini month for the window's traffic lights, which macOS centres 26 pt down
    /// in a window with a unified toolbar.
    public static let trafficLightClearance: CGFloat = 50
    /// With the sidebar hidden the toolbar starts right of the traffic lights.
    public static let collapsedToolbarLeading: CGFloat = 84
    public static let sidebarPadH: CGFloat = 14
    public static let sidebarSectionGap: CGFloat = 18
    public static let sidebarRowHeight: CGFloat = 26
    public static let sidebarRowRadius: CGFloat = 6
    public static let sidebarRowPadH: CGFloat = 6
    public static let calendarCheckSize: CGFloat = 14
    public static let calendarCheckRadius: CGFloat = 4
    public static let calendarCheckStroke: CGFloat = 1.5
    /// The toolbar: one airy row level with the traffic lights.
    public static let chromeToolbarHeight: CGFloat = 52
    public static let chromeToolbarPadH: CGFloat = 20
    public static let chromeControlHeight: CGFloat = 26
    public static let chromeControlRadius: CGFloat = 6
    public static let chromeControlPadH: CGFloat = 9
    public static let chromeIconButton: CGFloat = 26
    public static let chromeGroupGap: CGFloat = 6
    public static let chromeSearchWidth: CGFloat = 168
    /// The search field once the toolbar runs short of room.
    public static let chromeSearchCompactWidth: CGFloat = 116
    public static let chromeTitleGap: CGFloat = 8
    public static let chromeYearGap: CGFloat = 5
    /// Single-line `Mon 15` day headers with Notion's rounded today badge.
    public static let chromeDayHeaderHeight: CGFloat = 36
    public static let todayBadgeHeight: CGFloat = 20
    public static let todayBadgeMinWidth: CGFloat = 22
    public static let todayBadgePadH: CGFloat = 5
    public static let todayBadgeRadius: CGFloat = 5
    public static let dayHeaderGap: CGFloat = 5
    /// Mini month: Notion's rounded square day cells and the grey band behind the shown week.
    public static let miniCellSize: CGFloat = 24
    public static let miniCellRadius: CGFloat = 6
    public static let miniRowGap: CGFloat = 1
    public static let miniBandRadius: CGFloat = 7
    /// The hour gutter label sits this far left of the grid.
    public static let hourLabelTrailing: CGFloat = 8
    /// A long zone name (`GMT+5:30`) shrinks to fit the 50 pt gutter instead of wrapping.
    public static let gutterLabelMinScale: CGFloat = 0.7
    /// The grid opens scrolled this far above 08:00, so that label clears the top edge.
    public static let scrollAnchorClearance: CGFloat = 12
    /// An hour label closer than this to the current-time pill is hidden under it.
    public static let hourLabelNowClearanceMinutes: Double = 14
    public static let nowLineWidth: CGFloat = 1.5
    public static let nowDotDiameter: CGFloat = 8
    public static let nowDotRadius = nowDotDiameter / 2
    public static let nowPillHeight: CGFloat = 17
    public static let nowPillHalfHeight = nowPillHeight / 2
    public static let nowPillRadius: CGFloat = 5
    public static let nowPillPadH: CGFloat = 5
    /// Event cards: Notion's tight radius, an inset saturated bar and room for the title.
    public static let cardRadius: CGFloat = 5
    public static let cardInsetX: CGFloat = 2
    /// The card inset on both sides of a column.
    public static let cardInsetXBoth = cardInsetX * 2
    /// An overlapping card starts this share of the column further right and runs to its edge,
    /// over the earlier card, as Notion Calendar cascades a clash.
    public static let cardCascadeShare: CGFloat = 0.24
    public static let cardCascadeRimWidth: CGFloat = 1.5
    /// Clashing cards cascade only when they start at least this far apart; closer, they split.
    /// At the 60 pt hour, 30 minutes leave the earlier card's title and time rows (30 pt) clear.
    public static let cascadeMinStartGapMinutes: Double = 30
    public static let cardBarWidth: CGFloat = 3
    public static let cardBarInset: CGFloat = 2
    public static let cardTextLeading: CGFloat = 9
    public static let cardTextTrailing: CGFloat = 4
    public static let cardTextTop: CGFloat = 2
    public static let cardLineGap: CGFloat = 1
    public static let cardInlineGap: CGFloat = 4
    /// Below this height a card shows one line: the title, then its start time when it fits.
    public static let cardSingleLineMaxHeight: CGFloat = 32
    /// A short card at least this tall wraps a title that does not fit onto a second line
    /// instead of cutting it (a 30-minute card beside another).
    public static let cardShortTwoLineMinHeight: CGFloat = 29
    /// From this height the title may take two lines above the time.
    public static let cardTwoLineTitleMinHeight: CGFloat = 44
    /// Below this card width a title stays on one line, so a long word is never split in two.
    public static let cardWrapMinWidth: CGFloat = 56
    /// From this height the location joins the title and time.
    public static let cardLocationMinHeight: CGFloat = 76
    public static let allDayChipHeight: CGFloat = 22
    /// The selected card's soft glow in its own colour.
    public static let cardSelectedGlowRadius: CGFloat = 6
    /// The empty-grid hover slot: half an hour, inset like a card.
    public static let hoverSlotMinutes = 30
    public static let hoverSlotRadius: CGFloat = 5
    /// The status toast floating over the bottom of the grid, so a message never moves the toolbar,
    /// the day headers or the grid.
    public static let statusToastBottomInset: CGFloat = 16
    public static let statusToastPadH: CGFloat = 14
    public static let statusToastPadV: CGFloat = 8
    public static let statusToastRadius: CGFloat = 10
    public static let statusToastMaxWidth: CGFloat = 520
    public static let statusToastShadowRadius: CGFloat = 12
    public static let statusToastShadowY: CGFloat = 4
}

extension FlashStyle {
    private static var calendarIsDark: Bool { FlashThemeStore.shared.isDarkTheme }

    /// Whisper-thin hour lines and day dividers, drawn in the theme's own text colour so they stay
    /// faint on dark and light themes alike.
    public static var calendarGridLine: Color {
        textPrimary.opacity(calendarIsDark ? 0.075 : 0.085)
    }

    /// The window's structural hairlines (sidebar edge, under the toolbar and day headers).
    public static var calendarChromeLine: Color {
        textPrimary.opacity(calendarIsDark ? 0.09 : 0.11)
    }

    /// A soft fill for a pressed-looking toolbar control or hovered row, without an outline.
    public static var calendarControlFill: Color {
        textPrimary.opacity(calendarIsDark ? 0.07 : 0.055)
    }

    public static var calendarControlHover: Color {
        textPrimary.opacity(calendarIsDark ? 0.11 : 0.085)
    }

    /// The `+ New` action's accent wash, a little stronger under the pointer.
    public static func calendarNewFill(hovered: Bool) -> Color {
        accentFill.opacity((calendarIsDark ? 0.14 : 0.11) + (hovered ? 0.06 : 0))
    }

    /// The grey band behind the shown week in the mini month.
    public static var calendarWeekBand: Color {
        textPrimary.opacity(calendarIsDark ? 0.07 : 0.06)
    }

    /// Today's column keeps only a breath of the accent.
    public static var calendarTodayColumn: Color {
        accentFill.opacity(calendarIsDark ? 0.03 : 0.025)
    }

    /// Saturday and Sunday sit on a faintly deeper column, as in Notion Calendar.
    public static var calendarWeekendColumn: Color {
        textPrimary.opacity(calendarIsDark ? 0.018 : 0.022)
    }

    /// An event card's translucent wash of its calendar colour.
    public static func calendarCardFill(_ swatch: Color, hovered: Bool, selected: Bool) -> Color {
        let base = calendarIsDark ? 0.17 : 0.15
        let lift = selected ? 0.13 : (hovered ? 0.06 : 0)
        return swatch.opacity(base + lift)
    }

    /// The empty half-hour under the pointer: a faint wash with a `+` and its time, inviting a click.
    public static var calendarHoverSlotFill: Color {
        textPrimary.opacity(calendarIsDark ? 0.045 : 0.04)
    }

    public static func calendarCardGlow(_ swatch: Color) -> Color {
        swatch.opacity(calendarIsDark ? 0.45 : 0.3)
    }

    /// The card's whisper rim, firmer when selected.
    public static func calendarCardBorder(_ swatch: Color, selected: Bool) -> Color {
        swatch.opacity(selected ? 0.75 : (calendarIsDark ? 0.24 : 0.22))
    }

    /// Notion's card text: the calendar's hue pulled toward the theme's text colour, so titles
    /// read as tinted but never neon.
    public static func calendarCardInk(_ swatch: Color) -> Color {
        swatch.mix(with: textPrimary, by: calendarIsDark ? 0.42 : 0.38)
    }

    public static func calendarCardSecondaryInk(_ swatch: Color) -> Color {
        calendarCardInk(swatch).opacity(0.74)
    }
}
