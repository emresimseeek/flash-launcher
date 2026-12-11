import FlashCore
import SwiftUI

/// The Calendar window's toolbar, level with the traffic lights: the sidebar toggle, the month
/// title, search, `Day  5 Days  Week`, `Today`, the arrows and the accent `+ New`. Every control
/// names its shortcut in a tooltip. It spans the column above the grid and the inspector, so
/// opening an event never narrows it; only a window made narrower than its row steps it down
/// instead of cutting words: a shorter search field, then the modes as a menu and no week number.
struct CalendarToolbar: View {
    @Bindable var model: CalendarWindowModel
    var searchFieldFocused: FocusState<Bool>.Binding
    @State private var hoveredItem: String?

    var body: some View {
        HStack(spacing: CalendarMetrics.chromeGroupGap) {
            CalendarIconButton(
                symbol: "sidebar.left",
                accessibilityLabel: model.isSidebarCollapsed ? "Show Sidebar" : "Hide Sidebar",
                accessibilityID: "flash.calendar.sidebar-toggle",
                help: model.isSidebarCollapsed ? "Show sidebar  [" : "Hide sidebar  [",
                action: { withAnimation(.snappy) { model.toggleSidebar() } }
            )
            ViewThatFits(in: .horizontal) {
                row(searchWidth: CalendarMetrics.chromeSearchWidth, compact: false)
                row(searchWidth: CalendarMetrics.chromeSearchCompactWidth, compact: false)
                row(searchWidth: CalendarMetrics.chromeSearchCompactWidth, compact: true)
            }
        }
        .padding(
            .leading,
            model.isSidebarCollapsed ? CalendarMetrics.collapsedToolbarLeading : CalendarMetrics.chromeToolbarPadH
        )
        .padding(.trailing, CalendarMetrics.chromeToolbarPadH)
        .frame(height: CalendarMetrics.chromeToolbarHeight)
    }

    private func row(searchWidth: CGFloat, compact: Bool) -> some View {
        HStack(spacing: CalendarMetrics.chromeGroupGap) {
            titleGroup(showsWeek: !compact)
                .padding(.leading, CalendarMetrics.spaceExtraSmall)
            Spacer(minLength: CalendarMetrics.spaceLarge)
            searchField(width: searchWidth)
            if compact {
                modeMenu
            } else {
                modeSwitcher
            }
            todayButton
            CalendarIconButton(
                symbol: "chevron.left",
                accessibilityLabel: "Previous",
                accessibilityID: "flash.calendar.prev",
                help: model.viewMode == .day ? "Previous day  ←" : "Previous week  ←",
                action: { model.navigatePrevious() }
            )
            CalendarIconButton(
                symbol: "chevron.right",
                accessibilityLabel: "Next",
                accessibilityID: "flash.calendar.next",
                help: model.viewMode == .day ? "Next day  →" : "Next week  →",
                action: { model.navigateNext() }
            )
            newEventButton
        }
    }

    private var weekOfYearBadge: String? {
        guard model.viewMode != .day else { return nil }
        let week = model.calendar.component(.weekOfYear, from: model.anchorDate)
        return "W\(week)"
    }

    private func hover(_ id: String, _ inside: Bool) {
        if inside {
            hoveredItem = id
        } else if hoveredItem == id {
            hoveredItem = nil
        }
    }

    /// `December 2026  W50`: the month strong, the year lighter, the week number quiet.
    private func titleGroup(showsWeek: Bool) -> some View {
        let parts = model.headerMonthYear
        let weekBadge = showsWeek ? weekOfYearBadge : nil
        return HStack(alignment: .firstTextBaseline, spacing: CalendarMetrics.chromeYearGap) {
            Text(parts.month)
                .font(FlashTextStyle.calendarMonth)
                .foregroundStyle(FlashStyle.textPrimary)
            Text(parts.year)
                .font(FlashTextStyle.calendarYear)
                .foregroundStyle(FlashStyle.textSecondary)
            if let weekBadge {
                Text(weekBadge)
                    .font(FlashTextStyle.calendarToolbarMuted)
                    .monospacedDigit()
                    .foregroundStyle(FlashStyle.textTertiary)
                    .padding(.leading, CalendarMetrics.chromeTitleGap - CalendarMetrics.chromeYearGap)
            }
        }
        .lineLimit(1)
        .fixedSize()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel([model.headerTitle, weekBadge].compactMap { $0 }.joined(separator: ", "))
        .accessibilityIdentifier("flash.calendar.title")
    }

    private var todayButton: some View {
        let hovered = hoveredItem == "today"
        return Button {
            model.goToToday()
        } label: {
            Text("Today")
                .font(FlashTextStyle.calendarToolbar)
                .fixedSize()
                .foregroundStyle(FlashStyle.textPrimary)
                .padding(.horizontal, CalendarMetrics.chromeControlPadH)
                .frame(height: CalendarMetrics.chromeControlHeight)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                        .fill(hovered ? FlashStyle.calendarControlHover : FlashStyle.calendarControlFill)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { hover("today", $0) }
        .help("Go to today  T")
        .accessibilityIdentifier("flash.calendar.today")
    }

    /// The accent `+ New` action: tinted text, a soft accent wash only under the pointer.
    private var newEventButton: some View {
        let hovered = hoveredItem == "new"
        return Button {
            model.openCreateEvent()
        } label: {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Image(systemName: "plus")
                Text("New")
            }
            .fixedSize()
            .font(FlashTextStyle.calendarToolbar)
            .foregroundStyle(FlashStyle.accentText)
            .padding(.horizontal, CalendarMetrics.chromeControlPadH)
            .frame(height: CalendarMetrics.chromeControlHeight)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                    .fill(FlashStyle.calendarNewFill(hovered: hovered))
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { hover("new", $0) }
        .keyboardShortcut("n", modifiers: .command)
        .help("New event  N")
        .accessibilityLabel("Create Event")
        .accessibilityIdentifier("flash.calendar.create")
    }

    /// `Day  5 Days  Week` as quiet words; only the active one sits on a soft pill.
    private var modeSwitcher: some View {
        HStack(spacing: 0) {
            ForEach(CalendarViewMode.allCases) { mode in
                let active = model.viewMode == mode
                Button {
                    model.viewMode = mode
                } label: {
                    Text(mode.rawValue)
                        .font(active ? FlashTextStyle.calendarToolbar : FlashTextStyle.calendarToolbarMuted)
                        .fixedSize()
                        .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .padding(.horizontal, CalendarMetrics.chromeControlPadH)
                        .frame(height: CalendarMetrics.chromeControlHeight)
                        .background(
                            RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                                .fill(
                                    active
                                        ? FlashStyle.calendarControlFill
                                        : (hoveredItem == mode.id ? FlashStyle.calendarControlFill : FlashStyle.clear))
                        )
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .onHover { hover(mode.id, $0) }
                .help(Self.modeHelp(mode))
                .accessibilityAddTraits(active ? .isSelected : [])
            }
        }
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("flash.calendar.mode")
    }

    /// The narrow form of the switcher: the current mode as a menu.
    private var modeMenu: some View {
        Menu {
            ForEach(CalendarViewMode.allCases) { mode in
                Button(mode.rawValue) { model.viewMode = mode }
            }
        } label: {
            Text(model.viewMode.rawValue)
                .font(FlashTextStyle.calendarToolbar)
                .foregroundStyle(FlashStyle.textPrimary)
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .padding(.horizontal, CalendarMetrics.chromeControlPadH)
        .frame(height: CalendarMetrics.chromeControlHeight)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                .fill(FlashStyle.calendarControlFill)
        )
        .help("View: day, working days or week")
        .accessibilityIdentifier("flash.calendar.mode")
    }

    private static func modeHelp(_ mode: CalendarViewMode) -> String {
        switch mode {
        case .day: "Day  D"
        case .workWeek: "Working days"
        case .week: "Week  W"
        }
    }

    /// A borderless search line: a magnifier and words, with a soft fill only while it is in use.
    private func searchField(width: CGFloat) -> some View {
        let focused = searchFieldFocused.wrappedValue
        let inUse = focused || !model.searchText.isEmpty
        return HStack(spacing: CalendarMetrics.spaceExtraSmall) {
            Image(systemName: "magnifyingglass")
                .font(FlashTextStyle.calendarToolbarMuted)
                .foregroundStyle(focused ? FlashStyle.accentText : FlashStyle.textTertiary)
            TextField("Search", text: $model.searchText)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.calendarToolbarMuted)
                .focused(searchFieldFocused)
                .accessibilityIdentifier("flash.calendar.search")
            if !model.searchText.isEmpty {
                Button {
                    model.searchText = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(FlashTextStyle.calendarToolbarMuted)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Clear Search")
            } else if !focused {
                Text("\u{2318}K")
                    .font(FlashTextStyle.calendarGutter)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
        }
        .padding(.horizontal, CalendarMetrics.chromeControlPadH)
        .frame(width: width, height: CalendarMetrics.chromeControlHeight)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.chromeControlRadius, style: .continuous)
                .fill(inUse ? FlashStyle.calendarControlHover : FlashStyle.calendarControlFill)
        )
        .help("Search events  ⌘K")
    }
}
