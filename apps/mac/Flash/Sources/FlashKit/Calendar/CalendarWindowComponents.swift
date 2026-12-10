import FlashCore
import SwiftUI

/// Interactive event card rendered on the Calendar time grid with smart compact/tall density,
/// inset accent capsule, hover elevation, and hover-revealed bottom drag-to-resize grip.
struct CalendarEventBlockView: View {
    let item: CalendarPositionedEvent
    let day: Date
    let columnWidth: CGFloat
    let calendar: Calendar
    let isSelected: Bool
    let onSelect: () -> Void
    let onResizeChanged: (CGFloat) -> Void
    let onResizeEnded: (CGFloat) -> Void

    @State private var isHovered = false

    var body: some View {
        let count = CGFloat(max(item.columnCount, 1))
        let colW = max(columnWidth / count - CalendarMetrics.spaceExtraSmall, CalendarMetrics.minEventHeight)
        let x = CGFloat(item.columnIndex) * (columnWidth / count) + CalendarMetrics.spaceExtraSmall
        let y = CGFloat(item.startMinutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
        let h = max(
            CGFloat(item.durationMinutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight,
            CalendarMetrics.minEventHeight
        )
        let swatch = FlashStyle.swatch(hex: item.event.colorHex)
        let isCompact = item.durationMinutes <= CalendarMetrics.compactEventMaxMinutes
        let isTall = item.durationMinutes >= CalendarMetrics.tallEventMinMinutes
        let fillOpacity: Double =
            isSelected
            ? CalendarMetrics.eventSelectedFillOpacity
            : (isHovered ? CalendarMetrics.eventHoverFillOpacity : CalendarMetrics.eventFillOpacity)
        let strokeOpacity: Double =
            isSelected
            ? CalendarMetrics.eventSelectedStrokeOpacity
            : CalendarMetrics.eventStrokeOpacity

        ZStack(alignment: .bottom) {
            Button(action: onSelect) {
                HStack(alignment: .top, spacing: 0) {
                    RoundedRectangle(cornerRadius: CalendarMetrics.accentBarWidth, style: .continuous)
                        .fill(swatch)
                        .frame(width: CalendarMetrics.accentBarWidth)
                        .padding(.vertical, CalendarMetrics.accentBarInset)
                        .padding(.leading, CalendarMetrics.accentBarInset)

                    if isCompact {
                        compactContent(swatch: swatch)
                    } else {
                        standardContent(swatch: swatch, showLocation: isTall)
                    }

                    Spacer(minLength: 0)
                }
                .frame(width: colW, height: h, alignment: .topLeading)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                        .fill(swatch.opacity(fillOpacity))
                )
                .overlay(
                    RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                        .strokeBorder(swatch.opacity(strokeOpacity), lineWidth: CalendarMetrics.dividerWidth)
                )
                .clipShape(RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous))
            }
            .buttonStyle(StitchPlainButtonStyle())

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
        .onHover { isHovered = $0 }
        .offset(x: x, y: y)
    }

    private func compactContent(swatch: Color) -> some View {
        HStack(spacing: CalendarMetrics.spaceExtraSmall) {
            Text(item.event.title.isEmpty ? "(No title)" : item.event.title)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(1)
            if item.event.hasJoinURL {
                Image(systemName: "video.fill")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(swatch)
            }
            Spacer(minLength: 0)
            Text(Self.shortStartLabel(item.event, calendar: calendar))
                .font(FlashTextStyle.badge)
                .monospacedDigit()
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
        }
        .padding(.horizontal, CalendarMetrics.spaceSmall)
        .padding(.vertical, CalendarMetrics.spaceExtraSmall)
    }

    private func standardContent(swatch: Color, showLocation: Bool) -> some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.miniMonthRowSpacing) {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Text(item.event.title.isEmpty ? "(No title)" : item.event.title)
                    .font(FlashTextStyle.subheading)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                if item.event.hasJoinURL {
                    Image(systemName: "video.fill")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(swatch)
                }
            }
            Text(Self.timeRangeLabel(item.event, calendar: calendar))
                .font(FlashTextStyle.note)
                .monospacedDigit()
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
            if showLocation, !item.event.location.isEmpty {
                Text(item.event.location)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(1)
            }
        }
        .padding(.horizontal, CalendarMetrics.spaceSmall)
        .padding(.vertical, CalendarMetrics.spaceExtraSmall)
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

/// Sleek hover-aware icon button used across the Calendar toolbar and sidebar footer.
struct CalendarIconButton: View {
    let symbol: String
    let accessibilityLabel: String
    let accessibilityID: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.note)
                .foregroundStyle(isHovered ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                .frame(width: CalendarMetrics.toolbarIconSize, height: CalendarMetrics.toolbarIconSize)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                        .fill(
                            isHovered
                                ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                                : FlashStyle.clear
                        )
                )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
        .accessibilityLabel(accessibilityLabel)
        .accessibilityIdentifier(accessibilityID)
    }
}

/// Hoverable calendar visibility row in the left sidebar with a Notion-style tinted square checkbox.
struct CalendarSidebarRow: View {
    let calendarRecord: CalendarRecord
    let isVisible: Bool
    let onToggle: () -> Void

    @State private var isHovered = false

    var body: some View {
        let swatch = FlashStyle.swatch(hex: calendarRecord.colorHex)
        Button(action: onToggle) {
            HStack(spacing: CalendarMetrics.spaceSmall) {
                ZStack {
                    RoundedRectangle(cornerRadius: CalendarMetrics.checkboxRadius, style: .continuous)
                        .fill(isVisible ? swatch : FlashStyle.clear)
                    RoundedRectangle(cornerRadius: CalendarMetrics.checkboxRadius, style: .continuous)
                        .strokeBorder(swatch, lineWidth: CalendarMetrics.dividerWidth)
                    if isVisible {
                        Image(systemName: "checkmark")
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(FlashStyle.textOnSelection)
                    }
                }
                .frame(width: CalendarMetrics.checkboxSize, height: CalendarMetrics.checkboxSize)

                Text(calendarRecord.name)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(isVisible ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, CalendarMetrics.spaceSmall)
            .padding(.vertical, CalendarMetrics.spaceExtraSmall)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.miniMonthBandRadius, style: .continuous)
                    .fill(
                        isHovered
                            ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                            : FlashStyle.clear
                    )
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { isHovered = $0 }
    }
}
