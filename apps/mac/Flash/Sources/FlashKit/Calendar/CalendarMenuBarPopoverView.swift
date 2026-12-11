import FlashCore
import SwiftUI

/// Notion Calendar / Control Center-style menu bar popover showing the active/next meeting
/// hero with 1-click Join and today's full timed schedule.
struct CalendarMenuBarPopoverView: View {
    let upNext: CalendarEventRecord?
    let todayEvents: [CalendarEventRecord]
    let nowSeconds: Int64
    let calendar: Calendar
    let onJoin: (CalendarEventRecord) -> Void
    let onOpenEvent: (CalendarEventRecord) -> Void
    let onOpenCalendar: () -> Void
    let onOpenSchedule: () -> Void
    let onRefresh: () -> Void

    var body: some View {
        rootContent.flashThemed()
    }

    /// The view itself; `body` adds the active theme (`FlashThemedRoot`).
    @ViewBuilder private var rootContent: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceMedium) {
            headerRow

            if let upNext {
                upNextHeroCard(upNext)
            }

            if !remainingTodayEvents.isEmpty {
                Divider()
                Text("Later Today")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                ScrollView {
                    VStack(alignment: .leading, spacing: CalendarMetrics.spaceExtraSmall) {
                        ForEach(remainingTodayEvents) { ev in
                            scheduleRow(ev)
                        }
                    }
                }
                .frame(maxHeight: CalendarMetrics.menuBarPopoverMaxListHeight)
            } else if upNext == nil {
                Text("No more meetings today.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(.vertical, CalendarMetrics.spaceSmall)
            }

            Divider()
            footerRow
        }
        .padding(CalendarMetrics.spaceLarge)
        .frame(width: CalendarMetrics.menuBarPopoverWidth, alignment: .leading)
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
    }

    private var remainingTodayEvents: [CalendarEventRecord] {
        guard let upNext else { return todayEvents }
        return todayEvents.filter { $0.itemKey != upNext.itemKey }
    }

    private var headerRow: some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            Text(Self.todayHeader(nowSeconds: nowSeconds, calendar: calendar))
                .font(FlashTextStyle.subheading)
                .foregroundStyle(FlashStyle.textPrimary)
            Spacer(minLength: 0)
            Button {
                onRefresh()
            } label: {
                Image(systemName: "arrow.clockwise")
            }
            .buttonStyle(.borderless)
            .accessibilityLabel("Refresh Calendars")
            .accessibilityIdentifier("flash.calendar.menubar.refresh")
        }
    }

    private func upNextHeroCard(_ event: CalendarEventRecord) -> some View {
        let swatch = FlashStyle.swatch(hex: event.colorHex)
        let service = CalendarMeetingService.classify(urlString: event.joinURL)
        let isLive = event.startSeconds <= nowSeconds
        return VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
            HStack(spacing: CalendarMetrics.spaceSmall) {
                Circle()
                    .fill(isLive ? FlashStyle.statusDanger : swatch)
                    .frame(width: CalendarMetrics.dotSize, height: CalendarMetrics.dotSize)
                Text(CalendarCraftHelpers.relativeTimingBadge(for: event, nowSeconds: nowSeconds))
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(isLive ? FlashStyle.statusDanger : FlashStyle.accentText)
                Spacer(minLength: 0)
                Text(Self.shortTimeRange(for: event, calendar: calendar))
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            Button {
                onOpenEvent(event)
            } label: {
                Text(event.title.isEmpty ? "Meeting" : event.title)
                    .font(FlashTextStyle.heading)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(2)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if !event.location.isEmpty && !event.hasJoinURL {
                Label(event.location, systemImage: "mappin.and.ellipse")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }

            if event.hasJoinURL {
                Button {
                    onJoin(event)
                } label: {
                    HStack(spacing: CalendarMetrics.spaceSmall) {
                        Image(systemName: service.symbolName)
                        Text(service.joinButtonTitle)
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(StitchPrimaryButtonStyle())
                .accessibilityIdentifier("flash.calendar.menubar.join")
            }
        }
        .padding(CalendarMetrics.spaceMedium)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.menuBarHeroCornerRadius)
                .fill(FlashStyle.bgElevated)
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.menuBarHeroCornerRadius)
                .strokeBorder(
                    swatch.opacity(CalendarMetrics.eventStrokeOpacity), lineWidth: CalendarMetrics.dividerWidth)
        )
    }

    private func scheduleRow(_ event: CalendarEventRecord) -> some View {
        let swatch = FlashStyle.swatch(hex: event.colorHex)
        return HStack(spacing: CalendarMetrics.spaceSmall) {
            Button {
                onOpenEvent(event)
            } label: {
                HStack(spacing: CalendarMetrics.spaceSmall) {
                    Circle()
                        .fill(swatch)
                        .frame(width: CalendarMetrics.dotSize, height: CalendarMetrics.dotSize)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(event.title.isEmpty ? "(No title)" : event.title)
                            .font(FlashTextStyle.body)
                            .foregroundStyle(FlashStyle.textPrimary)
                            .lineLimit(1)
                        Text(Self.shortTimeRange(for: event, calendar: calendar))
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.vertical, CalendarMetrics.spaceExtraSmall)
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if event.hasJoinURL {
                Button {
                    onJoin(event)
                } label: {
                    Image(systemName: "video.fill")
                }
                .buttonStyle(.borderless)
                .accessibilityLabel("Join \(event.title)")
            }
        }
    }

    private var footerRow: some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            Button("Open Calendar") {
                onOpenCalendar()
            }
            .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
            .accessibilityIdentifier("flash.calendar.menubar.open-window")
            Spacer(minLength: 0)
            Button("My Schedule") {
                onOpenSchedule()
            }
            .buttonStyle(StitchPlainButtonStyle())
            .font(FlashTextStyle.note)
            .foregroundStyle(FlashStyle.textSecondary)
            .accessibilityIdentifier("flash.calendar.menubar.open-schedule")
        }
    }

    private static func todayHeader(nowSeconds: Int64, calendar: Calendar) -> String {
        let date = Date(timeIntervalSince1970: TimeInterval(nowSeconds))
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.setLocalizedDateFormatFromTemplate("EEEE, MMM d")
        return fmt.string(from: date)
    }

    private static func shortTimeRange(for event: CalendarEventRecord, calendar: Calendar) -> String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.dateStyle = .none
        fmt.timeStyle = .short
        let start = Date(timeIntervalSince1970: TimeInterval(event.startSeconds))
        let end = Date(timeIntervalSince1970: TimeInterval(event.endSeconds))
        return "\(fmt.string(from: start)) – \(fmt.string(from: end))"
    }
}
