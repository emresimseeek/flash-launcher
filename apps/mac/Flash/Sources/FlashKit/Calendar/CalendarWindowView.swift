import FlashCore
import SwiftUI

/// Notion Calendar-style native macOS 3-column day/week window with mini-month navigator,
/// multi-timezone gutter, live current-time pill, half-hour guides, drag-to-create/extend blocks,
/// search, and docked right dark-glass inspector.
public struct CalendarWindowView: View {
    @Bindable var model: CalendarWindowModel
    @FocusState private var searchFieldFocused: Bool
    @State private var hoveredToolbarItem: String?
    @State private var hoveredDayHeader: Date?

    private static let initialScrollHour = 8
    private static let hoursInDay = 24

    public init(model: CalendarWindowModel) {
        self.model = model
    }

    public var body: some View {
        HStack(spacing: 0) {
            sidebar
            verticalHairline
            VStack(spacing: 0) {
                toolbar
                horizontalHairline
                if let status = model.statusMessage, !status.isEmpty {
                    statusBanner(status)
                    horizontalHairline
                }
                dayHeadersRow
                horizontalHairline
                if hasAnyAllDayEvent {
                    allDayRow
                    horizontalHairline
                }
                timeGrid
            }
            if let selected = model.selectedEvent {
                verticalHairline
                CalendarEventInspectorView(event: selected, model: model)
            }
        }
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .preferredColorScheme(.dark)
        .focusable()
        .focusEffectDisabled()
        .onKeyPress { press in
            model.handleKeyPress(press.key, modifiers: press.modifiers) ? .handled : .ignored
        }
        .onChange(of: model.isSearchFocused) { _, wantFocus in
            if searchFieldFocused != wantFocus {
                searchFieldFocused = wantFocus
            }
        }
        .onChange(of: searchFieldFocused) { _, isFocused in
            if model.isSearchFocused != isFocused {
                model.isSearchFocused = isFocused
            }
        }
        .sheet(
            isPresented: Binding(
                get: { model.activeFormModel != nil },
                set: { shown in if !shown { model.dismissActiveForm() } }
            )
        ) {
            if let formModel = model.activeFormModel {
                CalendarFormSheet(
                    formModel: formModel,
                    onSubmit: { model.submitActiveForm() },
                    onSuggest: { fieldNo, text in model.requestFormSuggest(fieldNo: fieldNo, text: text) },
                    onCancel: { model.dismissActiveForm() }
                )
            }
        }
    }

    private var hasAnyAllDayEvent: Bool {
        model.visibleDays.contains { !model.allDayEvents(for: $0).isEmpty }
    }

    private var totalGutterWidth: CGFloat {
        model.secondaryTimeZone != nil
            ? CalendarMetrics.timeColumnWidth + CalendarMetrics.secondaryTimeColumnWidth
            : CalendarMetrics.timeColumnWidth
    }

    private var visibleNowMinutes: Double? {
        for day in model.visibleDays {
            if let mins = model.currentTimeMinutes(for: day) {
                return mins
            }
        }
        return nil
    }

    private var weekOfYearBadge: String? {
        guard model.viewMode == .week else { return nil }
        let week = model.calendar.component(.weekOfYear, from: model.anchorDate)
        return "W\(week)"
    }

    private var horizontalHairline: some View {
        Rectangle()
            .fill(FlashStyle.stitchHairline(dark: true))
            .frame(height: CalendarMetrics.dividerWidth)
    }

    private var verticalHairline: some View {
        Rectangle()
            .fill(FlashStyle.stitchHairline(dark: true))
            .frame(width: CalendarMetrics.dividerWidth)
    }

    // MARK: - Left Sidebar

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceMedium) {
            CalendarMiniMonthView(model: model)
                .padding(.top, CalendarMetrics.toolbarHeight)

            horizontalHairline

            Text("CALENDARS")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)

            if model.accounts.isEmpty {
                VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
                    Text("No accounts connected.")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                    Button("Calendar Settings\u{2026}") {
                        model.openCalendarSettings()
                    }
                    .buttonStyle(StitchSecondaryButtonStyle(isDark: true))
                    .accessibilityIdentifier("flash.calendar.open-settings")
                }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: CalendarMetrics.spaceMedium) {
                        ForEach(model.accounts) { account in
                            accountGroup(account)
                        }
                    }
                }
            }

            Spacer(minLength: 0)
            horizontalHairline
            HStack(spacing: CalendarMetrics.spaceSmall) {
                CalendarIconButton(
                    symbol: "arrow.clockwise",
                    accessibilityLabel: "Refresh",
                    accessibilityID: "flash.calendar.sidebar.refresh",
                    action: { model.requestRefresh() }
                )
                Spacer(minLength: 0)
                CalendarIconButton(
                    symbol: "gearshape",
                    accessibilityLabel: "Calendar Settings",
                    accessibilityID: "flash.calendar.sidebar.settings",
                    action: { model.openCalendarSettings() }
                )
            }
            .padding(.bottom, CalendarMetrics.spaceSmall)
        }
        .padding(.horizontal, CalendarMetrics.spaceMedium)
        .frame(width: CalendarMetrics.sidebarWidth)
        .background(FlashStyle.bgSidebar)
    }

    private func accountGroup(_ account: CalendarAccountRecord) -> some View {
        let sources = model.calendars.filter { $0.accountID == account.accountID && $0.isShown }
        return VStack(alignment: .leading, spacing: CalendarMetrics.miniMonthRowSpacing) {
            Text(account.address.isEmpty ? account.provider.displayName : account.address)
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(1)
                .padding(.horizontal, CalendarMetrics.spaceSmall)
                .padding(.bottom, CalendarMetrics.miniMonthRowSpacing)
            if !account.statusLine.isEmpty {
                Text(account.statusLine)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .padding(.horizontal, CalendarMetrics.spaceSmall)
            }
            ForEach(sources) { cal in
                CalendarSidebarRow(
                    calendarRecord: cal,
                    isVisible: !model.hiddenCalendarIDs.contains(cal.calendarID),
                    onToggle: { model.toggleCalendarFilter(cal.calendarID) }
                )
            }
        }
    }

    // MARK: - Unified Space Black Toolbar

    private var toolbar: some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            HStack(spacing: CalendarMetrics.spaceSmall) {
                Text(model.headerTitle)
                    .font(FlashTextStyle.pageTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                    .accessibilityIdentifier("flash.calendar.title")

                if let weekBadge = weekOfYearBadge {
                    Text(weekBadge)
                        .font(FlashTextStyle.badge)
                        .monospacedDigit()
                        .foregroundStyle(FlashStyle.textSecondary)
                        .padding(.horizontal, CalendarMetrics.inspectorBadgePadH)
                        .padding(.vertical, CalendarMetrics.inspectorBadgePadV)
                        .background(
                            Capsule()
                                .fill(FlashStyle.textPrimary.opacity(CalendarMetrics.activeWeekBandOpacity))
                        )
                }
            }

            Spacer(minLength: 0)

            searchField
            navigationCapsule
            modeToggleCapsule

            Button {
                model.openCreateEvent()
            } label: {
                HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                    Image(systemName: "plus")
                    Text("New")
                }
            }
            .buttonStyle(StitchPrimaryButtonStyle())
            .keyboardShortcut("n", modifiers: .command)
            .accessibilityLabel("Create Event")
            .accessibilityIdentifier("flash.calendar.create")

            CalendarIconButton(
                symbol: "arrow.clockwise",
                accessibilityLabel: "Refresh Calendars",
                accessibilityID: "flash.calendar.refresh",
                action: { model.requestRefresh() }
            )
        }
        .padding(.horizontal, CalendarMetrics.spaceLarge)
        .frame(height: CalendarMetrics.toolbarHeight)
    }

    private var navigationCapsule: some View {
        HStack(spacing: 0) {
            Button {
                model.goToToday()
            } label: {
                Text("Today")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .padding(.horizontal, CalendarMetrics.segmentedItemPadH)
                    .frame(height: CalendarMetrics.toolbarControlHeight)
                    .background(
                        hoveredToolbarItem == "today"
                            ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                            : FlashStyle.clear
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .onHover { hoveredToolbarItem = $0 ? "today" : (hoveredToolbarItem == "today" ? nil : hoveredToolbarItem) }
            .accessibilityIdentifier("flash.calendar.today")

            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(width: CalendarMetrics.dividerWidth, height: CalendarMetrics.toolbarDividerHeight)

            Button {
                model.navigatePrevious()
            } label: {
                Image(systemName: "chevron.left")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(width: CalendarMetrics.toolbarControlHeight, height: CalendarMetrics.toolbarControlHeight)
                    .background(
                        hoveredToolbarItem == "prev"
                            ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                            : FlashStyle.clear
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .onHover { hoveredToolbarItem = $0 ? "prev" : (hoveredToolbarItem == "prev" ? nil : hoveredToolbarItem) }
            .accessibilityLabel("Previous")
            .accessibilityIdentifier("flash.calendar.prev")

            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(width: CalendarMetrics.dividerWidth, height: CalendarMetrics.toolbarDividerHeight)

            Button {
                model.navigateNext()
            } label: {
                Image(systemName: "chevron.right")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(width: CalendarMetrics.toolbarControlHeight, height: CalendarMetrics.toolbarControlHeight)
                    .background(
                        hoveredToolbarItem == "next"
                            ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                            : FlashStyle.clear
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .onHover { hoveredToolbarItem = $0 ? "next" : (hoveredToolbarItem == "next" ? nil : hoveredToolbarItem) }
            .accessibilityLabel("Next")
            .accessibilityIdentifier("flash.calendar.next")
        }
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .fill(FlashStyle.stitchPillFill(dark: true))
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .strokeBorder(FlashStyle.stitchHairline(dark: true), lineWidth: CalendarMetrics.dividerWidth)
        )
        .clipShape(RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous))
    }

    private var modeToggleCapsule: some View {
        HStack(spacing: CalendarMetrics.segmentedPad) {
            ForEach(CalendarViewMode.allCases) { mode in
                let active = model.viewMode == mode
                Button {
                    model.viewMode = mode
                } label: {
                    Text(mode.rawValue)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                        .padding(.horizontal, CalendarMetrics.segmentedItemPadH)
                        .padding(.vertical, CalendarMetrics.segmentedItemPadV)
                        .background(
                            RoundedRectangle(cornerRadius: CalendarMetrics.segmentedItemRadius, style: .continuous)
                                .fill(
                                    active
                                        ? FlashStyle.textPrimary.opacity(CalendarMetrics.badgeFillOpacity)
                                        : FlashStyle.clear
                                )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
            }
        }
        .padding(CalendarMetrics.segmentedPad)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .fill(FlashStyle.stitchPillFill(dark: true))
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .strokeBorder(FlashStyle.stitchHairline(dark: true), lineWidth: CalendarMetrics.dividerWidth)
        )
        .accessibilityIdentifier("flash.calendar.mode")
    }

    private var searchField: some View {
        HStack(spacing: CalendarMetrics.spaceExtraSmall) {
            Image(systemName: "magnifyingglass")
                .font(FlashTextStyle.note)
                .foregroundStyle(searchFieldFocused ? FlashStyle.accentText : FlashStyle.textTertiary)
            TextField("Search events", text: $model.searchText)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.note)
                .focused($searchFieldFocused)
                .accessibilityIdentifier("flash.calendar.search")
            if !model.searchText.isEmpty {
                Button {
                    model.searchText = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Clear Search")
            } else if !searchFieldFocused {
                StitchKeycapBadge(text: "⌘K", isDark: true)
            }
        }
        .padding(.horizontal, CalendarMetrics.spaceSmall)
        .frame(width: CalendarMetrics.searchFieldWidth, height: CalendarMetrics.toolbarControlHeight)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .fill(FlashStyle.stitchPillFill(dark: true))
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                .strokeBorder(
                    searchFieldFocused
                        ? FlashStyle.stitchSelectedBorder(dark: true) : FlashStyle.stitchHairline(dark: true),
                    lineWidth: CalendarMetrics.dividerWidth
                )
        )
    }

    private func statusBanner(_ message: String) -> some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            Text(message)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
                .accessibilityIdentifier("flash.calendar.status")
            Spacer(minLength: 0)
            Button {
                model.clearStatusMessage()
            } label: {
                Image(systemName: "xmark")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            .buttonStyle(StitchPlainButtonStyle())
            .accessibilityLabel("Dismiss Status")
            .accessibilityIdentifier("flash.calendar.status.dismiss")
        }
        .padding(.horizontal, CalendarMetrics.spaceLarge)
        .padding(.vertical, CalendarMetrics.spaceSmall)
        .background(FlashStyle.bgElevated)
    }

    // MARK: - Day Headers & All-Day Strip

    private var dayHeadersRow: some View {
        HStack(spacing: 0) {
            timeZoneGutterHeader
                .frame(width: totalGutterWidth)
            ForEach(model.visibleDays, id: \.self) { day in
                dayHeaderCell(day)
            }
        }
        .frame(height: CalendarMetrics.dayHeaderHeight)
        .background(FlashStyle.bgWindow)
    }

    private var timeZoneGutterHeader: some View {
        HStack(spacing: 0) {
            if let secondaryCode = model.secondaryTimeZoneCode {
                timezoneMenu(label: secondaryCode)
                    .frame(width: CalendarMetrics.secondaryTimeColumnWidth)
                Text(model.localTimeZoneCode)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .frame(width: CalendarMetrics.timeColumnWidth)
            } else {
                timezoneMenu(label: model.localTimeZoneCode)
                    .frame(width: CalendarMetrics.timeColumnWidth)
            }
        }
    }

    private func timezoneMenu(label: String) -> some View {
        Menu {
            Button {
                model.secondaryTimeZoneID = ""
            } label: {
                Text(model.secondaryTimeZoneID.isEmpty ? "✓ Single Timezone" : "Single Timezone")
            }
            Divider()
            ForEach(CalendarTimeZonePreset.all) { preset in
                Button {
                    model.secondaryTimeZoneID = preset.id
                } label: {
                    let prefix = model.secondaryTimeZoneID == preset.id ? "✓ " : ""
                    Text("\(prefix)\(preset.shortCode) · \(preset.label)")
                }
            }
        } label: {
            Text(label)
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(.horizontal, CalendarMetrics.nowBadgePadH)
                .padding(.vertical, CalendarMetrics.miniMonthRowSpacing)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.nowBadgeRadius, style: .continuous)
                        .fill(FlashStyle.textPrimary.opacity(CalendarMetrics.activeWeekBandOpacity))
                )
        }
        .menuStyle(.borderlessButton)
        .accessibilityLabel("Secondary Timezone")
        .accessibilityIdentifier("flash.calendar.timezone")
    }

    private func dayHeaderCell(_ day: Date) -> some View {
        let isToday = model.isToday(day)
        let isHovered = hoveredDayHeader.map { model.calendar.isDate($0, inSameDayAs: day) } ?? false
        let weekday = Self.weekdaySymbol(for: day, calendar: model.calendar)
        let dayNum = model.calendar.component(.day, from: day)
        return Button {
            model.selectDay(day)
        } label: {
            ZStack(alignment: .bottom) {
                HStack(spacing: 0) {
                    Rectangle()
                        .fill(FlashStyle.strokeDivider)
                        .frame(width: CalendarMetrics.dividerWidth)
                    VStack(spacing: CalendarMetrics.miniMonthRowSpacing) {
                        Text(weekday)
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(isToday ? FlashStyle.accentText : FlashStyle.textTertiary)
                        Text("\(dayNum)")
                            .font(FlashTextStyle.subheading)
                            .monospacedDigit()
                            .foregroundStyle(isToday ? FlashStyle.textOnSelection : FlashStyle.textPrimary)
                            .frame(
                                width: CalendarMetrics.dayNumberPillSize,
                                height: CalendarMetrics.dayNumberPillSize
                            )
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
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                if isToday {
                    Rectangle()
                        .fill(FlashStyle.accentFill)
                        .frame(height: CalendarMetrics.todayIndicatorHeight)
                }
            }
            .background(
                isToday && model.viewMode == .week
                    ? FlashStyle.accentFill.opacity(CalendarMetrics.todayColumnTintOpacity)
                    : FlashStyle.clear
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredDayHeader = inside ? day : (isHovered ? nil : hoveredDayHeader)
        }
        .frame(maxWidth: .infinity)
    }

    private var allDayRow: some View {
        HStack(alignment: .top, spacing: 0) {
            Text("All day")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
                .frame(width: totalGutterWidth, alignment: .trailing)
                .padding(.trailing, CalendarMetrics.spaceSmall)
            ForEach(model.visibleDays, id: \.self) { day in
                let items = model.allDayEvents(for: day)
                VStack(alignment: .leading, spacing: CalendarMetrics.miniMonthRowSpacing) {
                    ForEach(items) { ev in
                        allDayPill(ev, day: day)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, CalendarMetrics.spaceExtraSmall)
            }
        }
        .padding(.vertical, CalendarMetrics.spaceExtraSmall)
    }

    private func allDayPill(_ event: CalendarEventRecord, day: Date) -> some View {
        let swatch = FlashStyle.swatch(hex: event.colorHex)
        let isSelected = model.selectedEventKey == event.itemKey
        return Button {
            model.selectEvent(event.itemKey, on: day)
        } label: {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Circle()
                    .fill(swatch)
                    .frame(width: CalendarMetrics.miniMonthDotSize, height: CalendarMetrics.miniMonthDotSize)
                Text(event.title.isEmpty ? "(No title)" : event.title)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
            }
            .padding(.horizontal, CalendarMetrics.spaceSmall)
            .frame(maxWidth: .infinity, minHeight: CalendarMetrics.allDayHeight, alignment: .leading)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                    .fill(
                        swatch.opacity(
                            isSelected ? CalendarMetrics.eventSelectedFillOpacity : CalendarMetrics.eventFillOpacity
                        ))
            )
            .overlay(
                RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                    .strokeBorder(
                        swatch.opacity(
                            isSelected
                                ? CalendarMetrics.eventSelectedStrokeOpacity : CalendarMetrics.eventStrokeOpacity
                        ),
                        lineWidth: CalendarMetrics.dividerWidth
                    )
            )
        }
        .buttonStyle(StitchPlainButtonStyle())
    }

    // MARK: - Time Grid & Gutter

    private var timeGrid: some View {
        ScrollViewReader { proxy in
            ScrollView {
                HStack(alignment: .top, spacing: 0) {
                    hourGutter
                    ForEach(model.visibleDays, id: \.self) { day in
                        dayColumn(day)
                    }
                }
            }
            .onAppear {
                proxy.scrollTo(Self.initialScrollHour, anchor: .top)
            }
        }
    }

    private var hourGutter: some View {
        let refDay = model.visibleDays.first ?? model.anchorDate
        let totalHeight = CGFloat(Self.hoursInDay) * CalendarMetrics.hourHeight
        return ZStack(alignment: .topTrailing) {
            HStack(spacing: 0) {
                if let secondaryTZ = model.secondaryTimeZone {
                    VStack(spacing: 0) {
                        ForEach(0..<Self.hoursInDay, id: \.self) { hour in
                            let text =
                                hour == 0
                                ? ""
                                : CalendarCraftHelpers.secondaryHourLabel(
                                    hour: hour,
                                    referenceDay: refDay,
                                    localCalendar: model.calendar,
                                    secondaryTimeZone: secondaryTZ
                                )
                            Text(text)
                                .font(FlashTextStyle.badge)
                                .monospacedDigit()
                                .foregroundStyle(FlashStyle.textTertiary)
                                .offset(y: CalendarMetrics.hourLabelOffsetY)
                                .frame(
                                    width: CalendarMetrics.secondaryTimeColumnWidth,
                                    height: CalendarMetrics.hourHeight,
                                    alignment: .topTrailing
                                )
                                .padding(.trailing, CalendarMetrics.spaceSmall)
                        }
                    }
                }
                VStack(spacing: 0) {
                    ForEach(0..<Self.hoursInDay, id: \.self) { hour in
                        Text(hour == 0 ? "" : Self.hourLabel(hour))
                            .font(FlashTextStyle.badge)
                            .monospacedDigit()
                            .foregroundStyle(FlashStyle.textTertiary)
                            .offset(y: CalendarMetrics.hourLabelOffsetY)
                            .frame(
                                width: CalendarMetrics.timeColumnWidth,
                                height: CalendarMetrics.hourHeight,
                                alignment: .topTrailing
                            )
                            .padding(.trailing, CalendarMetrics.spaceSmall)
                            .id(hour)
                    }
                }
            }

            if let nowMins = visibleNowMinutes {
                let y = CGFloat(nowMins / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
                Text(CalendarCraftHelpers.formatMinuteOfDay(Int(nowMins)))
                    .font(FlashTextStyle.badge)
                    .monospacedDigit()
                    .foregroundStyle(FlashStyle.textPrimary)
                    .padding(.horizontal, CalendarMetrics.nowBadgePadH)
                    .frame(height: CalendarMetrics.nowBadgeHeight)
                    .background(
                        RoundedRectangle(cornerRadius: CalendarMetrics.nowBadgeRadius, style: .continuous)
                            .fill(FlashStyle.statusDanger)
                    )
                    .padding(.trailing, CalendarMetrics.spaceExtraSmall)
                    .offset(y: y - CalendarMetrics.nowBadgeHeight / CalendarMetrics.todayIndicatorHeight)
                    .allowsHitTesting(false)
            }
        }
        .frame(width: totalGutterWidth, height: totalHeight, alignment: .top)
    }

    private func dayColumn(_ day: Date) -> some View {
        let items = model.positionedEvents(for: day)
        let nowMinutes = model.currentTimeMinutes(for: day)
        let isToday = model.isToday(day)
        let totalHeight = CGFloat(Self.hoursInDay) * CalendarMetrics.hourHeight
        let dayStart = model.calendar.startOfDay(for: day)

        return GeometryReader { geo in
            ZStack(alignment: .topLeading) {
                if isToday && model.viewMode == .week {
                    Rectangle()
                        .fill(FlashStyle.accentFill.opacity(CalendarMetrics.todayColumnTintOpacity))
                        .frame(width: geo.size.width, height: totalHeight)
                }

                VStack(spacing: 0) {
                    ForEach(0..<Self.hoursInDay, id: \.self) { _ in
                        VStack(spacing: 0) {
                            Rectangle()
                                .fill(FlashStyle.strokeDivider)
                                .frame(height: CalendarMetrics.dividerWidth)
                            Spacer(minLength: 0)
                            Rectangle()
                                .fill(FlashStyle.strokeDivider.opacity(CalendarMetrics.halfHourDividerOpacity))
                                .frame(height: CalendarMetrics.dividerWidth)
                            Spacer(minLength: 0)
                        }
                        .frame(height: CalendarMetrics.hourHeight)
                    }
                }
                .contentShape(Rectangle())
                .gesture(createSlotDragGesture(dayStart: dayStart))

                Rectangle()
                    .fill(FlashStyle.strokeDivider)
                    .frame(width: CalendarMetrics.dividerWidth, height: totalHeight)

                ForEach(items) { item in
                    eventBlock(item, day: dayStart, columnWidth: geo.size.width)
                }

                if let draft = model.dragDraft, model.calendar.isDate(draft.day, inSameDayAs: dayStart) {
                    dragGhostView(draft, columnWidth: geo.size.width)
                }

                if let minutes = nowMinutes {
                    let y = CGFloat(minutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
                    HStack(spacing: 0) {
                        Circle()
                            .fill(FlashStyle.statusDanger)
                            .frame(width: CalendarMetrics.nowDotSize, height: CalendarMetrics.nowDotSize)
                        Rectangle()
                            .fill(FlashStyle.statusDanger)
                            .frame(maxWidth: .infinity, maxHeight: CalendarMetrics.nowLineHeight)
                    }
                    .frame(width: geo.size.width)
                    .offset(y: y - CalendarMetrics.nowDotHalfSize)
                    .allowsHitTesting(false)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: totalHeight)
    }

    private func createSlotDragGesture(dayStart: Date) -> some Gesture {
        DragGesture(minimumDistance: CalendarMetrics.createDragMinDistance)
            .onChanged { value in
                let startMin = CalendarCraftHelpers.snappedMinutes(
                    forY: value.startLocation.y,
                    hourHeight: CalendarMetrics.hourHeight
                )
                let curMin = CalendarCraftHelpers.snappedMinutes(
                    forY: value.location.y,
                    hourHeight: CalendarMetrics.hourHeight
                )
                let interval = CalendarCraftHelpers.normalizedDragInterval(anchorMin: startMin, currentMin: curMin)
                model.dragDraft = CalendarDragDraft(
                    kind: .create,
                    day: dayStart,
                    startMinutes: interval.startMin,
                    endMinutes: interval.endMin
                )
            }
            .onEnded { value in
                let startMin = CalendarCraftHelpers.snappedMinutes(
                    forY: value.startLocation.y,
                    hourHeight: CalendarMetrics.hourHeight
                )
                let curMin = CalendarCraftHelpers.snappedMinutes(
                    forY: value.location.y,
                    hourHeight: CalendarMetrics.hourHeight
                )
                let interval = CalendarCraftHelpers.normalizedDragInterval(anchorMin: startMin, currentMin: curMin)
                model.dragDraft = nil
                if let startDate = model.calendar.date(byAdding: .minute, value: interval.startMin, to: dayStart),
                    let endDate = model.calendar.date(byAdding: .minute, value: interval.endMin, to: dayStart)
                {
                    model.openCreateEvent(startDate: startDate, endDate: endDate)
                }
            }
    }

    private func dragGhostView(_ draft: CalendarDragDraft, columnWidth: CGFloat) -> some View {
        let y = CGFloat(Double(draft.startMinutes) / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
        let durMin = max(Double(draft.endMinutes - draft.startMinutes), CalendarMetrics.minDisplayDurationMinutes)
        let h = max(
            CGFloat(durMin / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight,
            CalendarMetrics.minEventHeight
        )
        let label: String
        let accent: Color
        switch draft.kind {
        case .create:
            label = "New Event"
            accent = FlashStyle.accentFill
        case .resize(_, let title, let colorHex):
            label = title.isEmpty ? "Event" : title
            accent = FlashStyle.swatch(hex: colorHex)
        }
        let range =
            "\(CalendarCraftHelpers.formatMinuteOfDay(draft.startMinutes)) – \(CalendarCraftHelpers.formatMinuteOfDay(draft.endMinutes))"
        return VStack(alignment: .leading, spacing: 0) {
            Text(label)
                .font(FlashTextStyle.subheading)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(1)
            Text(range)
                .font(FlashTextStyle.note)
                .monospacedDigit()
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
        }
        .padding(.horizontal, CalendarMetrics.spaceSmall)
        .padding(.vertical, CalendarMetrics.spaceExtraSmall)
        .frame(
            width: max(columnWidth - CalendarMetrics.spaceSmall, CalendarMetrics.minEventHeight),
            height: h,
            alignment: .topLeading
        )
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                .fill(accent.opacity(CalendarMetrics.dragGhostFillOpacity))
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.eventRadius, style: .continuous)
                .strokeBorder(
                    accent.opacity(CalendarMetrics.dragGhostStrokeOpacity),
                    lineWidth: CalendarMetrics.dividerWidth
                )
        )
        .offset(x: CalendarMetrics.spaceExtraSmall, y: y)
        .allowsHitTesting(false)
    }

    private func eventBlock(_ item: CalendarPositionedEvent, day: Date, columnWidth: CGFloat) -> some View {
        let startMin = Int(item.startMinutes.rounded())
        let baseEndMin = Int((item.startMinutes + item.durationMinutes).rounded())
        return CalendarEventBlockView(
            item: item,
            day: day,
            columnWidth: columnWidth,
            calendar: model.calendar,
            isSelected: model.selectedEventKey == item.event.itemKey,
            onSelect: { model.selectEvent(item.event.itemKey, on: day) },
            onResizeChanged: { translationHeight in
                let newEnd = CalendarCraftHelpers.snappedResizeEndMinutes(
                    translationHeight: translationHeight,
                    hourHeight: CalendarMetrics.hourHeight,
                    startMin: startMin,
                    baseEndMin: baseEndMin
                )
                model.dragDraft = CalendarDragDraft(
                    kind: .resize(
                        eventKey: item.event.itemKey,
                        title: item.event.title,
                        colorHex: item.event.colorHex
                    ),
                    day: day,
                    startMinutes: startMin,
                    endMinutes: newEnd
                )
            },
            onResizeEnded: { translationHeight in
                let newEnd = CalendarCraftHelpers.snappedResizeEndMinutes(
                    translationHeight: translationHeight,
                    hourHeight: CalendarMetrics.hourHeight,
                    startMin: startMin,
                    baseEndMin: baseEndMin
                )
                model.dragDraft = nil
                guard newEnd != baseEndMin,
                    let newEndDate = model.calendar.date(byAdding: .minute, value: newEnd, to: day)
                else { return }
                model.resizeEvent(item.event, newEndDate: newEndDate)
            }
        )
    }

    private static func weekdaySymbol(for date: Date, calendar: Calendar) -> String {
        let fmt = DateFormatter()
        fmt.calendar = calendar
        fmt.timeZone = calendar.timeZone
        fmt.setLocalizedDateFormatFromTemplate("EEE")
        return fmt.string(from: date).uppercased()
    }

    private static func hourLabel(_ hour: Int) -> String {
        String(format: "%02d:00", hour)
    }
}
