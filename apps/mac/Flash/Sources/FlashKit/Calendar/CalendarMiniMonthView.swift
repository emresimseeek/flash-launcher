import SwiftUI

/// Notion Calendar's mini month at the top of the sidebar: month and year with up / down steppers,
/// two-letter weekdays, rounded-square days, today in the accent and a grey band behind the shown
/// week. Clicking a day jumps the grid to it.
struct CalendarMiniMonthView: View {
    @Bindable var model: CalendarWindowModel
    @State private var hoveredDate: Date?
    @State private var hoveredChevron: Int?

    private static let daysPerWeek = 7

    var body: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
            HStack(spacing: 0) {
                Text(model.miniMonthTitle)
                    .font(FlashTextStyle.calendarMiniTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                    .padding(.leading, CalendarMetrics.sidebarRowPadH)
                    .accessibilityIdentifier("flash.calendar.minimonth.title")
                Spacer(minLength: 0)
                monthStepButton(
                    delta: -1, symbol: "chevron.up", label: "Previous Month", id: "flash.calendar.minimonth.prev")
                monthStepButton(
                    delta: 1, symbol: "chevron.down", label: "Next Month", id: "flash.calendar.minimonth.next")
            }

            VStack(spacing: CalendarMetrics.miniRowGap) {
                HStack(spacing: 0) {
                    ForEach(Array(model.miniMonthWeekdaySymbols.enumerated()), id: \.offset) { _, symbol in
                        Text(symbol)
                            .font(FlashTextStyle.calendarMiniWeekday)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .frame(maxWidth: .infinity)
                    }
                }
                .frame(height: CalendarMetrics.miniCellSize)

                ForEach(Array(weekRows.enumerated()), id: \.offset) { _, row in
                    let isShownWeek =
                        model.viewMode != .day
                        && row.contains { model.calendar.isDate($0.date, inSameDayAs: model.anchorDate) }
                    HStack(spacing: 0) {
                        ForEach(row, id: \.date) { cell in
                            dayCell(cell)
                                .frame(maxWidth: .infinity)
                        }
                    }
                    .background(
                        RoundedRectangle(cornerRadius: CalendarMetrics.miniBandRadius, style: .continuous)
                            .fill(isShownWeek ? FlashStyle.calendarWeekBand : FlashStyle.clear)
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
                .font(FlashTextStyle.calendarMiniWeekday)
                .foregroundStyle(hovered ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                .frame(width: CalendarMetrics.miniCellSize, height: CalendarMetrics.miniCellSize)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.miniCellRadius, style: .continuous)
                        .fill(hovered ? FlashStyle.calendarControlFill : FlashStyle.clear)
                )
                .contentShape(Rectangle())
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
        let isAnchor = model.calendar.isDate(cell.date, inSameDayAs: model.anchorDate)
        let isHovered = hoveredDate.map { model.calendar.isDate($0, inSameDayAs: cell.date) } ?? false
        let ink: Color =
            isToday
            ? FlashStyle.accentOnFill
            : (cell.isInDisplayedMonth ? FlashStyle.textPrimary : FlashStyle.textTertiary)
        let fill: Color =
            isToday
            ? FlashStyle.accentFill
            : ((isAnchor && model.viewMode == .day) || isHovered ? FlashStyle.calendarControlHover : FlashStyle.clear)
        return Button {
            model.selectDay(cell.date)
        } label: {
            Text("\(cell.dayNumber)")
                .font(isToday ? FlashTextStyle.calendarMiniToday : FlashTextStyle.calendarMiniDay)
                .monospacedDigit()
                .foregroundStyle(ink)
                .frame(width: CalendarMetrics.miniCellSize, height: CalendarMetrics.miniCellSize)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.miniCellRadius, style: .continuous)
                        .fill(fill)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredDate = inside ? cell.date : (isHovered ? nil : hoveredDate)
        }
    }
}
