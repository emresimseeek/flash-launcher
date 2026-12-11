import FlashCore
import SwiftUI

/// One event on the time grid, cut like Notion Calendar's cards: a tight rounded wash of the
/// calendar's colour, an inset saturated bar, a hue-tinted title that gets the width it needs,
/// then the time. The video glyph rides on the time row only when there is room for it, so it
/// never squeezes the title. Editable cards grow a bottom resize grip on hover.
struct CalendarEventBlockView: View {
    let item: CalendarPositionedEvent
    let day: Date
    let columnWidth: CGFloat
    let calendar: Calendar
    let isSelected: Bool
    /// Drawn as Notion's cascade rather than side by side (see `cascadedEventKeys`).
    var isCascade = false
    let onSelect: () -> Void
    let onResizeChanged: (CGFloat) -> Void
    let onResizeEnded: (CGFloat) -> Void

    @State private var isHovered = false

    var body: some View {
        // Notion's cascade: in a clash far enough apart, the later card starts further right and
        // runs to the column's edge, over the earlier one; a tight clash splits the column evenly.
        let count = CGFloat(max(item.columnCount, 1))
        let slot = columnWidth / count
        let cascadeStep = min(columnWidth * CalendarMetrics.cardCascadeShare, slot)
        let x =
            CGFloat(item.columnIndex) * (isCascade ? cascadeStep : slot) + CalendarMetrics.cardInsetX
        let colW = max(
            (isCascade ? columnWidth - x + CalendarMetrics.cardInsetX : slot) - CalendarMetrics.cardInsetXBoth,
            CalendarMetrics.minEventHeight)
        let isCascaded = isCascade && item.columnIndex > 0
        let y = CGFloat(item.startMinutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
        let h = max(
            CGFloat(item.durationMinutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight,
            CalendarMetrics.minEventHeight
        )
        let swatch = FlashStyle.swatch(hex: item.event.colorHex)
        let shape = RoundedRectangle(cornerRadius: CalendarMetrics.cardRadius, style: .continuous)

        ZStack(alignment: .bottom) {
            Button(action: onSelect) {
                ZStack(alignment: .topLeading) {
                    RoundedRectangle(cornerRadius: CalendarMetrics.cardBarWidth / 2, style: .continuous)
                        .fill(swatch)
                        .frame(width: CalendarMetrics.cardBarWidth)
                        .padding(.vertical, CalendarMetrics.cardBarInset)
                        .padding(.leading, CalendarMetrics.cardBarInset)
                        .frame(maxHeight: .infinity, alignment: .leading)
                    cardText(swatch: swatch, height: h, width: colW)
                        .padding(.leading, CalendarMetrics.cardTextLeading)
                        .padding(.trailing, CalendarMetrics.cardTextTrailing)
                        .padding(.top, CalendarMetrics.cardTextTop)
                }
                .frame(width: colW, height: h, alignment: .topLeading)
                .background(
                    shape.fill(FlashStyle.calendarCardFill(swatch, hovered: isHovered, selected: isSelected))
                )
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.calendarCardBorder(swatch, selected: isSelected),
                        lineWidth: CalendarMetrics.dividerWidth)
                )
                .background(
                    shape.fill(isCascaded ? FlashStyle.bgWindow : FlashStyle.clear)
                )
                .clipShape(shape)
                .overlay(
                    shape.stroke(
                        isCascaded ? FlashStyle.bgWindow : FlashStyle.clear,
                        lineWidth: CalendarMetrics.cardCascadeRimWidth)
                )
                .shadow(
                    color: isSelected ? FlashStyle.calendarCardGlow(swatch) : FlashStyle.clear,
                    radius: CalendarMetrics.cardSelectedGlowRadius
                )
                .contentShape(shape)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityLabel(accessibilityText)

            if item.event.canEdit {
                ZStack {
                    FlashStyle.clear
                    if isHovered || isSelected {
                        Capsule()
                            .fill(swatch.opacity(CalendarMetrics.resizeGripOpacity))
                            .frame(
                                width: CalendarMetrics.resizeGripWidth,
                                height: CalendarMetrics.resizeGripHeight
                            )
                    }
                }
                .frame(width: colW, height: CalendarMetrics.dragHandleHeight)
                .contentShape(Rectangle())
                .gesture(
                    DragGesture(minimumDistance: CalendarMetrics.resizeDragMinDistance)
                        .onChanged { value in onResizeChanged(value.translation.height) }
                        .onEnded { value in onResizeEnded(value.translation.height) }
                )
            }
        }
        .frame(width: colW, height: h)
        .onHover { isHovered = $0 }
        .offset(x: x, y: y)
    }

    private var title: String {
        item.event.title.isEmpty ? "(No title)" : item.event.title
    }

    private var accessibilityText: String {
        "\(title), \(Self.timeRangeLabel(item.event, calendar: calendar))"
    }

    @ViewBuilder
    private func cardText(swatch: Color, height: CGFloat, width: CGFloat) -> some View {
        let ink = FlashStyle.calendarCardInk(swatch)
        let secondary = FlashStyle.calendarCardSecondaryInk(swatch)
        if height < CalendarMetrics.cardSingleLineMaxHeight {
            // Notion's short card: `Daily Standup 9:00`, dropping the time before the title is cut;
            // a title that still does not fit wraps onto a second line when the card is tall enough.
            ViewThatFits(in: .horizontal) {
                HStack(alignment: .firstTextBaseline, spacing: CalendarMetrics.cardInlineGap) {
                    titleText(ink: ink, lines: 1).fixedSize()
                    timeText(Self.shortStartLabel(item.event, calendar: calendar), ink: secondary).fixedSize()
                }
                titleText(ink: ink, lines: 1).fixedSize()
                titleText(
                    ink: ink,
                    lines: height >= CalendarMetrics.cardShortTwoLineMinHeight
                        && width >= CalendarMetrics.cardWrapMinWidth ? 2 : 1)
            }
        } else {
            VStack(alignment: .leading, spacing: CalendarMetrics.cardLineGap) {
                // A narrow card truncates its title on one line rather than breaking a word in two.
                titleText(
                    ink: ink,
                    lines: height >= CalendarMetrics.cardTwoLineTitleMinHeight
                        && width >= CalendarMetrics.cardWrapMinWidth
                        ? 2 : 1)
                ViewThatFits(in: .horizontal) {
                    timeRow(Self.timeRangeLabel(item.event, calendar: calendar), ink: secondary, withGlyph: true)
                    timeRow(Self.timeRangeLabel(item.event, calendar: calendar), ink: secondary, withGlyph: false)
                    timeRow(Self.shortStartLabel(item.event, calendar: calendar), ink: secondary, withGlyph: false)
                }
                if height >= CalendarMetrics.cardLocationMinHeight, !item.event.location.isEmpty {
                    Text(item.event.location)
                        .font(FlashTextStyle.calendarEventTime)
                        .foregroundStyle(secondary)
                        .lineLimit(1)
                }
            }
        }
    }

    private func titleText(ink: Color, lines: Int) -> some View {
        Text(title)
            .font(FlashTextStyle.calendarEventTitle)
            .foregroundStyle(ink)
            .lineLimit(lines)
            .truncationMode(.tail)
            .multilineTextAlignment(.leading)
    }

    private func timeText(_ text: String, ink: Color) -> some View {
        Text(text)
            .font(FlashTextStyle.calendarEventTime)
            .monospacedDigit()
            .foregroundStyle(ink)
            .lineLimit(1)
    }

    @ViewBuilder
    private func timeRow(_ text: String, ink: Color, withGlyph: Bool) -> some View {
        HStack(spacing: CalendarMetrics.cardInlineGap) {
            timeText(text, ink: ink).fixedSize()
            if withGlyph, item.event.hasJoinURL {
                Image(systemName: "video.fill")
                    .font(FlashTextStyle.calendarEventGlyph)
                    .foregroundStyle(ink)
                    .accessibilityHidden(true)
            }
        }
    }

    private static func shortStartLabel(_ ev: CalendarEventRecord, calendar: Calendar) -> String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.dateStyle = .none
        fmt.timeStyle = .short
        return fmt.string(from: Date(timeIntervalSince1970: TimeInterval(ev.startSeconds)))
    }

    private static func timeRangeLabel(_ ev: CalendarEventRecord, calendar: Calendar) -> String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.dateStyle = .none
        fmt.timeStyle = .short
        let start = Date(timeIntervalSince1970: TimeInterval(ev.startSeconds))
        let end = Date(timeIntervalSince1970: TimeInterval(ev.endSeconds))
        return "\(fmt.string(from: start)) – \(fmt.string(from: end))"
    }
}

/// A quiet square icon button for the Calendar toolbar and sidebar: no outline, a soft fill on hover.
struct CalendarIconButton: View {
    let symbol: String
    let accessibilityLabel: String
    let accessibilityID: String
    /// The tooltip, naming the shortcut where there is one; the label otherwise.
    var help: String? = nil
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.calendarToolbar)
                .foregroundStyle(isHovered ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                .frame(width: CalendarMetrics.chromeIconButton, height: CalendarMetrics.chromeIconButton)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                        .fill(isHovered ? FlashStyle.calendarControlHover : FlashStyle.clear)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
        .help(help ?? accessibilityLabel)
        .accessibilityLabel(accessibilityLabel)
        .accessibilityIdentifier(accessibilityID)
    }
}

/// A calendar in the sidebar list, as Notion Calendar draws it: a rounded square in the calendar's
/// colour (filled when shown, outlined when hidden) and its name.
struct CalendarSidebarRow: View {
    let calendarRecord: CalendarRecord
    let isVisible: Bool
    let onToggle: () -> Void

    @State private var isHovered = false

    var body: some View {
        let swatch = FlashStyle.swatch(hex: calendarRecord.colorHex)
        let check = RoundedRectangle(cornerRadius: CalendarMetrics.calendarCheckRadius, style: .continuous)
        Button(action: onToggle) {
            HStack(spacing: CalendarMetrics.spaceSmall) {
                ZStack {
                    check.fill(isVisible ? swatch : FlashStyle.clear)
                    check.strokeBorder(swatch, lineWidth: CalendarMetrics.calendarCheckStroke)
                }
                .frame(width: CalendarMetrics.calendarCheckSize, height: CalendarMetrics.calendarCheckSize)

                Text(calendarRecord.name)
                    .font(FlashTextStyle.calendarSidebarRow)
                    .foregroundStyle(isVisible ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, CalendarMetrics.sidebarRowPadH)
            .frame(height: CalendarMetrics.sidebarRowHeight)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.sidebarRowRadius, style: .continuous)
                    .fill(isHovered ? FlashStyle.calendarControlFill : FlashStyle.clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
        .accessibilityValue(isVisible ? "Shown" : "Hidden")
    }
}
