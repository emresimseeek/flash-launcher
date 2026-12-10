import SwiftUI

/// Compact Notion Calendar-style mini-month grid placed at the top of the left sidebar.
/// Highlights the active week row in Week mode, shows event dots, and jumps directly to any clicked day.
struct CalendarMiniMonthView: View {
    @Bindable var model: CalendarWindowModel
    @State private var hoveredDate: Date?
    @State private var hoveredChevron: Int?

    private static let daysPerWeek = 7

    var body: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Text(model.miniMonthTitle)
                    .font(FlashTextStyle.subheading)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                    .accessibilityIdentifier("flash.calendar.minimonth.title")
                Spacer(minLength: 0)
                monthStepButton(
                    delta: -1,
                    symbol: "chevron.left",
                    label: "Previous Month",
                    id: "flash.calendar.minimonth.prev"
                )
                monthStepButton(
                    delta: 1,
                    symbol: "chevron.right",
                    label: "Next Month",
                    id: "flash.calendar.minimonth.next"
                )
            }

            HStack(spacing: 0) {
                ForEach(Array(model.miniMonthWeekdaySymbols.enumerated()), id: \.offset) { _, symbol in
                    Text(symbol)
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .frame(maxWidth: .infinity)
                }
            }

            VStack(spacing: CalendarMetrics.miniMonthRowSpacing) {
                ForEach(Array(weekRows.enumerated()), id: \.offset) { _, row in
                    let isActiveWeek =
                        model.viewMode == .week
                        && row.contains { model.calendar.isDate($0.date, inSameDayAs: model.anchorDate) }
                    HStack(spacing: 0) {
                        ForEach(row, id: \.date) { cell in
                            dayCell(cell)
                                .frame(maxWidth: .infinity)
                        }
                    }
                    .padding(.vertical, CalendarMetrics.miniMonthRowSpacing)
                    .background(
                        RoundedRectangle(cornerRadius: CalendarMetrics.miniMonthBandRadius, style: .continuous)
                            .fill(
                                isActiveWeek
                                    ? FlashStyle.textPrimary.opacity(CalendarMetrics.activeWeekBandOpacity)
                                    : FlashStyle.clear
                            )
                    )
                }
            }
        }
        .accessibilityIdentifier("flash.calendar.minimonth")
    }

    private var weekRows: [[CalendarMiniMonthCell]] {
        let all = model.miniMonthDays
        var rows: [[CalendarMiniMonthCell]] = []
        var idx = 0
        while idx < all.count {
            let end = min(idx + Self.daysPerWeek, all.count)
            rows.append(Array(all[idx..<end]))
            idx = end
        }
        return rows
    }

    private func monthStepButton(delta: Int, symbol: String, label: String, id: String) -> some View {
        let hovered = hoveredChevron == delta
        return Button {
            model.shiftMiniMonth(by: delta)
        } label: {
            Image(systemName: symbol)
                .font(FlashTextStyle.note)
                .foregroundStyle(hovered ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                .frame(width: CalendarMetrics.miniMonthCellSize, height: CalendarMetrics.miniMonthCellSize)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.miniMonthBandRadius, style: .continuous)
                        .fill(
                            hovered
                                ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                                : FlashStyle.clear
                        )
                )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isInside in
            hoveredChevron = isInside ? delta : (hoveredChevron == delta ? nil : hoveredChevron)
        }
        .accessibilityLabel(label)
        .accessibilityIdentifier(id)
    }

    private func dayCell(_ cell: CalendarMiniMonthCell) -> some View {
        let isToday = model.isToday(cell.date)
        let isSelected = model.calendar.isDate(cell.date, inSameDayAs: model.anchorDate)
        let isHovered = hoveredDate.map { model.calendar.isDate($0, inSameDayAs: cell.date) } ?? false
        let hasEvents = model.hasEvents(on: cell.date)
        return Button {
            model.selectDay(cell.date)
        } label: {
            VStack(spacing: CalendarMetrics.miniMonthRowSpacing) {
                Text("\(cell.dayNumber)")
                    .font(FlashTextStyle.note)
                    .monospacedDigit()
                    .foregroundStyle(
                        isToday
                            ? FlashStyle.textOnSelection
                            : (cell.isInDisplayedMonth ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                    )
                    .frame(width: CalendarMetrics.miniMonthCellSize, height: CalendarMetrics.miniMonthCellSize)
                    .background(
                        Circle()
                            .fill(
                                isToday
                                    ? FlashStyle.accentFill
                                    : (isHovered
                                        ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                                        : FlashStyle.clear)
                            )
                    )
                    .overlay(
                        Circle()
                            .strokeBorder(
                                isSelected && !isToday ? FlashStyle.accentText : FlashStyle.clear,
                                lineWidth: CalendarMetrics.dividerWidth
                            )
                    )
                Circle()
                    .fill(
                        hasEvents
                            ? (isToday ? FlashStyle.accentText : FlashStyle.textSecondary)
                            : FlashStyle.clear
                    )
                    .frame(width: CalendarMetrics.miniMonthDotSize, height: CalendarMetrics.miniMonthDotSize)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredDate = inside ? cell.date : (isHovered ? nil : hoveredDate)
        }
    }
}
