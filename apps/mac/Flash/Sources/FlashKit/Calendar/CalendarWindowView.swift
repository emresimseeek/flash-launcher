import FlashCore
import SwiftUI

/// Notion Calendar-style day / week window: a matte sidebar under the traffic lights (mini month,
/// accounts and their calendars), an airy toolbar, single-line day headers, a hairline time grid
/// with a crisp current-time line, drag-to-create / resize cards, search, and the docked inspector.
/// Every colour comes from the active theme, so it reads on dark and light themes alike.
public struct CalendarWindowView: View {
    @Bindable var model: CalendarWindowModel
    @FocusState private var searchFieldFocused: Bool
    @State private var hoveredDayHeader: Date?
    /// The empty half-hour under the pointer: its day and starting minute.
    @State private var hoveredSlot: (day: Date, minute: Int)?

    private static let initialScrollHour = 8
    /// Scrolled to on open: a little above 08:00, so that hour's label is not cut by the top edge.
    private static let scrollAnchorID = "flash.calendar.scroll-anchor"
    private static let hoursInDay = 24

    public init(model: CalendarWindowModel) {
        self.model = model
    }

    public var body: some View {
        HStack(spacing: 0) {
            if !model.isSidebarCollapsed {
                sidebar
                    .transition(.move(edge: .leading).combined(with: .opacity))
                verticalHairline
            }
            // The toolbar spans the whole column, above the grid and the inspector: opening an event
            // never takes width from it, so its row never steps down to the compact form.
            VStack(spacing: 0) {
                CalendarToolbar(model: model, searchFieldFocused: $searchFieldFocused)
                horizontalHairline
                HStack(spacing: 0) {
                    VStack(spacing: 0) {
                        dayHeadersRow
                        horizontalHairline
                        if hasAnyAllDayEvent {
                            allDayRow
                            horizontalHairline
                        }
                        timeGrid
                    }
                    .overlay(alignment: .bottom) {
                        // Animated on its own: a status set in the same update that closes the
                        // inspector must not slide the headers and columns along with it.
                        ZStack {
                            if let status = model.statusMessage, !status.isEmpty {
                                statusToast(status)
                                    .transition(.move(edge: .bottom).combined(with: .opacity))
                            }
                        }
                        .animation(.snappy, value: model.statusMessage)
                    }
                    if let selected = model.selectedEvent {
                        verticalHairline
                        CalendarEventInspectorView(event: selected, model: model)
                    }
                }
            }
        }
        // The window's hosting controller adds no safe area (`CalendarWindowController.windowSpec`),
        // so this layout starts at the window's top edge, under the unified toolbar's traffic lights.
        // The empty unified toolbar only places the traffic lights; no glass band over the grid.
        .scrollEdgeEffectHidden()
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .flashThemed()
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

    private var horizontalHairline: some View {
        Rectangle()
            .fill(FlashStyle.calendarChromeLine)
            .frame(height: CalendarMetrics.dividerWidth)
    }

    private var verticalHairline: some View {
        Rectangle()
            .fill(FlashStyle.calendarChromeLine)
            .frame(width: CalendarMetrics.dividerWidth)
    }

    // MARK: - Left Sidebar

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.sidebarSectionGap) {
            CalendarMiniMonthView(model: model)
                .padding(.top, CalendarMetrics.trafficLightClearance)

            if model.accounts.isEmpty {
                VStack(alignment: .leading, spacing: CalendarMetrics.spaceExtraSmall) {
                    Text("No calendars connected")
                        .font(FlashTextStyle.calendarSidebarLabel)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .padding(.horizontal, CalendarMetrics.sidebarRowPadH)
                    addAccountButton(identifier: "flash.calendar.open-settings")
                }
            } else {
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: CalendarMetrics.sidebarSectionGap) {
                        ForEach(model.accounts) { account in
                            accountGroup(account)
                        }
                        addAccountButton(identifier: "flash.calendar.add-account")
                    }
                }
                .clipped()
            }

            Spacer(minLength: 0)
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                CalendarIconButton(
                    symbol: "arrow.clockwise",
                    accessibilityLabel: "Refresh",
                    accessibilityID: "flash.calendar.sidebar.refresh",
                    help: "Refresh calendars",
                    action: { model.requestRefresh() }
                )
                Spacer(minLength: 0)
                CalendarIconButton(
                    symbol: "gearshape",
                    accessibilityLabel: "Calendar Settings",
                    accessibilityID: "flash.calendar.sidebar.settings",
                    help: "Calendar settings",
                    action: { model.openCalendarSettings() }
                )
            }
            .padding(.bottom, CalendarMetrics.spaceSmall)
        }
        .padding(.horizontal, CalendarMetrics.sidebarPadH - CalendarMetrics.sidebarRowPadH)
        .frame(width: CalendarMetrics.sidebarWidth)
        .frame(maxHeight: .infinity)
        .background(FlashStyle.bgSidebar)
    }

    /// Notion's quiet `+ Add calendar account` line instead of a bordered button.
    private func addAccountButton(identifier: String) -> some View {
        Button {
            model.openCalendarSettings()
        } label: {
            HStack(spacing: CalendarMetrics.spaceSmall) {
                Image(systemName: "plus")
                    .font(FlashTextStyle.calendarSidebarLabel)
                    .frame(width: CalendarMetrics.calendarCheckSize)
                Text("Add calendar account")
                    .font(FlashTextStyle.calendarSidebarLabel)
                Spacer(minLength: 0)
            }
            .foregroundStyle(FlashStyle.textTertiary)
            .padding(.horizontal, CalendarMetrics.sidebarRowPadH)
            .frame(height: CalendarMetrics.sidebarRowHeight)
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier(identifier)
    }

    private func accountGroup(_ account: CalendarAccountRecord) -> some View {
        let sources = model.calendars.filter { $0.accountID == account.accountID && $0.isShown }
        return VStack(alignment: .leading, spacing: 0) {
            Text(account.address.isEmpty ? account.provider.displayName : account.address)
                .font(FlashTextStyle.calendarSidebarLabel)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(1)
                .truncationMode(.middle)
                .padding(.horizontal, CalendarMetrics.sidebarRowPadH)
                .padding(.bottom, CalendarMetrics.spaceExtraSmall)
            if !account.statusLine.isEmpty {
                Text(account.statusLine)
                    .font(FlashTextStyle.calendarSidebarLabel)
                    .foregroundStyle(FlashStyle.statusDanger)
                    .padding(.horizontal, CalendarMetrics.sidebarRowPadH)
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

    /// A floating pill over the bottom of the grid; it takes no room in the layout, so nothing
    /// above or below it moves when a message comes or goes.
    private func statusToast(_ message: String) -> some View {
        let shape = RoundedRectangle(cornerRadius: CalendarMetrics.statusToastRadius, style: .continuous)
        return HStack(spacing: CalendarMetrics.spaceSmall) {
            Text(message)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(1)
                .accessibilityIdentifier("flash.calendar.status")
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
        .padding(.horizontal, CalendarMetrics.statusToastPadH)
        .padding(.vertical, CalendarMetrics.statusToastPadV)
        .background(shape.fill(FlashStyle.bgElevated))
        .overlay(shape.strokeBorder(FlashStyle.calendarChromeLine, lineWidth: CalendarMetrics.dividerWidth))
        .shadow(
            color: FlashStyle.capsuleShadow,
            radius: CalendarMetrics.statusToastShadowRadius,
            y: CalendarMetrics.statusToastShadowY
        )
        .frame(maxWidth: CalendarMetrics.statusToastMaxWidth)
        .padding(.horizontal, CalendarMetrics.spaceLarge)
        .padding(.bottom, CalendarMetrics.statusToastBottomInset)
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
        .frame(height: CalendarMetrics.chromeDayHeaderHeight)
    }

    private var timeZoneGutterHeader: some View {
        HStack(spacing: 0) {
            if let secondaryCode = model.secondaryTimeZoneCode {
                timezoneMenu(label: secondaryCode)
                    .frame(width: CalendarMetrics.secondaryTimeColumnWidth, alignment: .trailing)
                Text(model.localTimeZoneCode)
                    .font(FlashTextStyle.calendarGutter)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(1)
                    .minimumScaleFactor(CalendarMetrics.gutterLabelMinScale)
                    .padding(.trailing, CalendarMetrics.hourLabelTrailing)
                    .frame(width: CalendarMetrics.timeColumnWidth, alignment: .trailing)
            } else {
                timezoneMenu(label: model.localTimeZoneCode)
                    .frame(width: CalendarMetrics.timeColumnWidth, alignment: .trailing)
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
                .font(FlashTextStyle.calendarGutter)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(1)
                .minimumScaleFactor(CalendarMetrics.gutterLabelMinScale)
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .padding(.trailing, CalendarMetrics.hourLabelTrailing)
        .accessibilityLabel("Secondary Timezone")
        .accessibilityIdentifier("flash.calendar.timezone")
    }

    /// `Mon 30`, and for today `Tue` plus Notion's rounded accent badge around the number.
    private func dayHeaderCell(_ day: Date) -> some View {
        let isToday = model.isToday(day)
        let isHovered = hoveredDayHeader.map { model.calendar.isDate($0, inSameDayAs: day) } ?? false
        let weekday = Self.weekdaySymbol(for: day, calendar: model.calendar)
        let dayNum = model.calendar.component(.day, from: day)
        return Button {
            model.selectDay(day)
        } label: {
            HStack(spacing: CalendarMetrics.dayHeaderGap) {
                Text(weekday)
                    .font(FlashTextStyle.calendarDayHeader)
                    .foregroundStyle(isToday ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                Text("\(dayNum)")
                    .font(FlashTextStyle.calendarDayNumber)
                    .monospacedDigit()
                    .foregroundStyle(isToday ? FlashStyle.accentOnFill : FlashStyle.textPrimary)
                    .padding(.horizontal, isToday ? CalendarMetrics.todayBadgePadH : 0)
                    .frame(minWidth: isToday ? CalendarMetrics.todayBadgeMinWidth : 0)
                    .frame(height: CalendarMetrics.todayBadgeHeight)
                    .background(
                        RoundedRectangle(cornerRadius: CalendarMetrics.todayBadgeRadius, style: .continuous)
                            .fill(isToday ? FlashStyle.accentFill : FlashStyle.clear)
                    )
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(isHovered ? FlashStyle.calendarControlFill : FlashStyle.clear)
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredDayHeader = inside ? day : (isHovered ? nil : hoveredDayHeader)
        }
        .accessibilityAddTraits(isToday ? .isSelected : [])
        .frame(maxWidth: .infinity)
    }

    private var allDayRow: some View {
        HStack(alignment: .top, spacing: 0) {
            Text("All day")
                .font(FlashTextStyle.calendarGutter)
                .foregroundStyle(FlashStyle.textTertiary)
                .padding(.trailing, CalendarMetrics.hourLabelTrailing)
                .frame(width: totalGutterWidth, alignment: .trailing)
            ForEach(model.visibleDays, id: \.self) { day in
                let items = model.allDayEvents(for: day)
                VStack(alignment: .leading, spacing: CalendarMetrics.miniMonthRowSpacing) {
                    ForEach(items) { ev in
                        allDayPill(ev, day: day)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, CalendarMetrics.cardInsetX)
            }
        }
        .padding(.vertical, CalendarMetrics.spaceExtraSmall)
    }

    private func allDayPill(_ event: CalendarEventRecord, day: Date) -> some View {
        let swatch = FlashStyle.swatch(hex: event.colorHex)
        let isSelected = model.selectedEventKey == event.itemKey
        let shape = RoundedRectangle(cornerRadius: CalendarMetrics.cardRadius, style: .continuous)
        return Button {
            model.selectEvent(event.itemKey, on: day)
        } label: {
            Text(event.title.isEmpty ? "(No title)" : event.title)
                .font(FlashTextStyle.calendarEventTitle)
                .foregroundStyle(FlashStyle.calendarCardInk(swatch))
                .lineLimit(1)
                .padding(.leading, CalendarMetrics.cardTextLeading)
                .padding(.trailing, CalendarMetrics.cardTextTrailing)
                .frame(maxWidth: .infinity, minHeight: CalendarMetrics.allDayChipHeight, alignment: .leading)
                .background(
                    shape.fill(FlashStyle.calendarCardFill(swatch, hovered: false, selected: isSelected))
                )
                .overlay(alignment: .leading) {
                    RoundedRectangle(cornerRadius: CalendarMetrics.cardBarWidth / 2, style: .continuous)
                        .fill(swatch)
                        .frame(width: CalendarMetrics.cardBarWidth)
                        .padding(.vertical, CalendarMetrics.cardBarInset)
                        .padding(.leading, CalendarMetrics.cardBarInset)
                }
                .overlay(
                    shape.strokeBorder(
                        FlashStyle.calendarCardBorder(swatch, selected: isSelected),
                        lineWidth: CalendarMetrics.dividerWidth)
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
            // No vertical scroller: a legacy scroller (a mouse attached) took its gutter from the
            // grid only after the first relayout, so the day columns narrowed under the fixed day
            // headers on the first click. The wheel and trackpad still scroll the hours.
            .scrollIndicators(.never, axes: .vertical)
            .onAppear {
                proxy.scrollTo(Self.scrollAnchorID, anchor: .top)
            }
        }
        // With the unified toolbar a scroll view reaches up under it; clipping keeps scrolled
        // hours below the day headers.
        .clipped()
    }

    /// Whether an hour label would sit under the current-time pill, which then names the time.
    private func hourHiddenByNow(_ hour: Int) -> Bool {
        guard let nowMins = visibleNowMinutes else { return false }
        return abs(nowMins - Double(hour) * CalendarMetrics.minutesPerHour)
            < CalendarMetrics.hourLabelNowClearanceMinutes
    }

    private func hourLabelText(_ text: String) -> some View {
        Text(text)
            .font(FlashTextStyle.calendarGutter)
            .monospacedDigit()
            .foregroundStyle(FlashStyle.textTertiary)
            .offset(y: CalendarMetrics.hourLabelOffsetY)
    }

    private var hourGutter: some View {
        let refDay = model.visibleDays.first ?? model.anchorDate
        let totalHeight = CGFloat(Self.hoursInDay) * CalendarMetrics.hourHeight
        return ZStack(alignment: .topTrailing) {
            VStack(spacing: 0) {
                FlashStyle.clear.frame(
                    height: CGFloat(Self.initialScrollHour) * CalendarMetrics.hourHeight
                        - CalendarMetrics.scrollAnchorClearance)
                FlashStyle.clear.frame(width: CalendarMetrics.dividerWidth, height: CalendarMetrics.dividerWidth)
                    .id(Self.scrollAnchorID)
            }
            HStack(spacing: 0) {
                if let secondaryTZ = model.secondaryTimeZone {
                    VStack(spacing: 0) {
                        ForEach(0..<Self.hoursInDay, id: \.self) { hour in
                            let text =
                                hour == 0 || hourHiddenByNow(hour)
                                ? ""
                                : CalendarCraftHelpers.secondaryHourLabel(
                                    hour: hour,
                                    referenceDay: refDay,
                                    localCalendar: model.calendar,
                                    secondaryTimeZone: secondaryTZ
                                )
                            hourLabelText(text)
                                .padding(.trailing, CalendarMetrics.hourLabelTrailing)
                                .frame(
                                    width: CalendarMetrics.secondaryTimeColumnWidth,
                                    height: CalendarMetrics.hourHeight,
                                    alignment: .topTrailing
                                )
                        }
                    }
                }
                VStack(spacing: 0) {
                    ForEach(0..<Self.hoursInDay, id: \.self) { hour in
                        hourLabelText(hour == 0 || hourHiddenByNow(hour) ? "" : hourLabel(hour))
                            .padding(.trailing, CalendarMetrics.hourLabelTrailing)
                            .frame(
                                width: CalendarMetrics.timeColumnWidth,
                                height: CalendarMetrics.hourHeight,
                                alignment: .topTrailing
                            )
                            .id(hour)
                    }
                }
            }

            if let nowMins = visibleNowMinutes {
                let y = CGFloat(nowMins / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
                Text(clockLabel(minuteOfDay: Int(nowMins), hourOnly: false))
                    .font(FlashTextStyle.calendarNowPill)
                    .monospacedDigit()
                    .foregroundStyle(FlashStyle.accentOnFill)
                    .padding(.horizontal, CalendarMetrics.nowPillPadH)
                    .frame(height: CalendarMetrics.nowPillHeight)
                    .background(
                        RoundedRectangle(cornerRadius: CalendarMetrics.nowPillRadius, style: .continuous)
                            .fill(FlashStyle.accentFill)
                    )
                    .padding(.trailing, CalendarMetrics.spaceExtraSmall)
                    .offset(y: y - CalendarMetrics.nowPillHalfHeight)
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
                if isToday && model.viewMode != .day {
                    Rectangle()
                        .fill(FlashStyle.calendarTodayColumn)
                        .frame(width: geo.size.width, height: totalHeight)
                } else if model.viewMode != .day && model.calendar.isDateInWeekend(day) {
                    Rectangle()
                        .fill(FlashStyle.calendarWeekendColumn)
                        .frame(width: geo.size.width, height: totalHeight)
                }

                VStack(spacing: 0) {
                    ForEach(0..<Self.hoursInDay, id: \.self) { _ in
                        VStack(spacing: 0) {
                            Rectangle()
                                .fill(FlashStyle.calendarGridLine)
                                .frame(height: CalendarMetrics.dividerWidth)
                            Spacer(minLength: 0)
                        }
                        .frame(height: CalendarMetrics.hourHeight)
                    }
                }
                .contentShape(Rectangle())
                .gesture(createSlotDragGesture(dayStart: dayStart))
                // A plain click creates the half-hour the hover slot shows; a drag still sizes it.
                .simultaneousGesture(
                    SpatialTapGesture().onEnded { value in
                        createEvent(inSlotAt: value.location.y, dayStart: dayStart)
                    }
                )
                .onContinuousHover { phase in
                    switch phase {
                    case .active(let location):
                        let start = Self.slotStartMinute(atY: location.y)
                        // Only a new slot redraws; the pointer moving inside one changes nothing.
                        if hoveredSlot?.minute != start || hoveredSlot?.day != dayStart {
                            hoveredSlot = (dayStart, start)
                        }
                    case .ended:
                        if let slot = hoveredSlot, model.calendar.isDate(slot.day, inSameDayAs: dayStart) {
                            hoveredSlot = nil
                        }
                    }
                }

                if let slot = hoveredSlot, model.dragDraft == nil,
                    model.calendar.isDate(slot.day, inSameDayAs: dayStart)
                {
                    hoverSlotView(minute: slot.minute, columnWidth: geo.size.width)
                }

                Rectangle()
                    .fill(FlashStyle.calendarGridLine)
                    .frame(width: CalendarMetrics.dividerWidth, height: totalHeight)

                let cascaded = CalendarLayoutMath.cascadedEventKeys(
                    items, minStartGapMinutes: CalendarMetrics.cascadeMinStartGapMinutes)
                // Later columns paint last, so a cascaded card always sits over the one it clashes with.
                ForEach(items.sorted { ($0.columnIndex, $0.startMinutes) < ($1.columnIndex, $1.startMinutes) }) {
                    item in
                    eventBlock(
                        item, day: dayStart, columnWidth: geo.size.width,
                        isCascade: cascaded.contains(item.event.itemKey))
                }

                if let draft = model.dragDraft, model.calendar.isDate(draft.day, inSameDayAs: dayStart) {
                    dragGhostView(draft, columnWidth: geo.size.width)
                }

                if let minutes = nowMinutes {
                    let y = CGFloat(minutes / CalendarMetrics.minutesPerHour) * CalendarMetrics.hourHeight
                    ZStack(alignment: .leading) {
                        Rectangle()
                            .fill(FlashStyle.accentFill)
                            .frame(width: geo.size.width, height: CalendarMetrics.nowLineWidth)
                        Circle()
                            .fill(FlashStyle.accentFill)
                            .frame(width: CalendarMetrics.nowDotDiameter, height: CalendarMetrics.nowDotDiameter)
                            .offset(x: -CalendarMetrics.nowDotRadius)
                    }
                    .frame(width: geo.size.width, height: CalendarMetrics.nowDotDiameter)
                    .offset(y: y - CalendarMetrics.nowDotRadius)
                    .allowsHitTesting(false)
                }
            }
        }
        .frame(maxWidth: .infinity)
        .frame(height: totalHeight)
    }

    /// The half-hour slot under `y` in a day column, as the hover slot draws it.
    private static func slotStartMinute(atY y: CGFloat) -> Int {
        let slot = CalendarMetrics.hoverSlotMinutes
        let minute = Int(y / CalendarMetrics.hourHeight * CalendarMetrics.minutesPerHour)
        return min(max(minute / slot * slot, 0), CalendarLayoutMath.minutesPerDayCount - slot)
    }

    private func createEvent(inSlotAt y: CGFloat, dayStart: Date) {
        let start = Self.slotStartMinute(atY: y)
        guard let startDate = model.calendar.date(byAdding: .minute, value: start, to: dayStart),
            let endDate = model.calendar.date(
                byAdding: .minute, value: start + CalendarMetrics.hoverSlotMinutes, to: dayStart)
        else { return }
        model.openCreateEvent(startDate: startDate, endDate: endDate)
    }

    /// Notion's click-to-create hint: a faint half-hour wash with a `+` and its start time.
    private func hoverSlotView(minute: Int, columnWidth: CGFloat) -> some View {
        let perMinute = CalendarMetrics.hourHeight / CGFloat(CalendarMetrics.minutesPerHour)
        let height = CGFloat(CalendarMetrics.hoverSlotMinutes) * perMinute
        return HStack(spacing: CalendarMetrics.spaceExtraSmall) {
            Image(systemName: "plus")
            Text(clockLabel(minuteOfDay: minute, hourOnly: false))
                .monospacedDigit()
        }
        .font(FlashTextStyle.calendarEventTime)
        .foregroundStyle(FlashStyle.textTertiary)
        .padding(.leading, CalendarMetrics.cardTextLeading)
        .frame(width: max(columnWidth - CalendarMetrics.cardInsetXBoth, 0), height: height, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.hoverSlotRadius, style: .continuous)
                .fill(FlashStyle.calendarHoverSlotFill)
        )
        .offset(x: CalendarMetrics.cardInsetX, y: CGFloat(minute) * perMinute)
        .allowsHitTesting(false)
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
                .font(FlashTextStyle.calendarEventTitle)
                .foregroundStyle(FlashStyle.calendarCardInk(accent))
                .lineLimit(1)
            Text(range)
                .font(FlashTextStyle.calendarEventTime)
                .monospacedDigit()
                .foregroundStyle(FlashStyle.calendarCardSecondaryInk(accent))
                .lineLimit(1)
        }
        .padding(.leading, CalendarMetrics.cardTextLeading)
        .padding(.trailing, CalendarMetrics.cardTextTrailing)
        .padding(.top, CalendarMetrics.cardTextTop)
        .frame(
            width: max(columnWidth - CalendarMetrics.cardInsetXBoth, CalendarMetrics.minEventHeight),
            height: h,
            alignment: .topLeading
        )
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.cardRadius, style: .continuous)
                .fill(accent.opacity(CalendarMetrics.dragGhostFillOpacity))
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.cardRadius, style: .continuous)
                .strokeBorder(
                    accent.opacity(CalendarMetrics.dragGhostStrokeOpacity),
                    lineWidth: CalendarMetrics.dividerWidth
                )
        )
        .offset(x: CalendarMetrics.cardInsetX, y: y)
        .allowsHitTesting(false)
    }

    private func eventBlock(
        _ item: CalendarPositionedEvent, day: Date, columnWidth: CGFloat, isCascade: Bool
    ) -> some View {
        let startMin = Int(item.startMinutes.rounded())
        let baseEndMin = Int((item.startMinutes + item.durationMinutes).rounded())
        return CalendarEventBlockView(
            item: item,
            day: day,
            columnWidth: columnWidth,
            calendar: model.calendar,
            isSelected: model.selectedEventKey == item.event.itemKey,
            isCascade: isCascade,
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
        return fmt.string(from: date)
    }

    /// `9 AM` where the locale uses a 12-hour clock, `09:00` where it uses a 24-hour one.
    private func hourLabel(_ hour: Int) -> String {
        clockLabel(minuteOfDay: hour * Int(CalendarMetrics.minutesPerHour), hourOnly: true)
    }

    /// `9 AM` and a `10:42` pill where the locale uses a 12-hour clock (the gutter's AM / PM names the
    /// half of the day, and the pill must fit the gutter), `09:00` / `10:42` where it uses a 24-hour one.
    private func clockLabel(minuteOfDay: Int, hourOnly: Bool) -> String {
        let perHour = Int(CalendarMetrics.minutesPerHour)
        guard
            let date = model.calendar.date(
                bySettingHour: minuteOfDay / perHour, minute: minuteOfDay % perHour, second: 0, of: model.anchorDate)
        else { return "" }
        let fmt = DateFormatter()
        fmt.calendar = model.calendar
        fmt.timeZone = model.calendar.timeZone
        fmt.locale = model.calendar.locale ?? .current
        let uses12Hour = (DateFormatter.dateFormat(fromTemplate: "j", options: 0, locale: fmt.locale) ?? "")
            .contains("a")
        fmt.dateFormat = uses12Hour ? (hourOnly ? "h a" : "h:mm") : "HH:mm"
        return fmt.string(from: date)
    }
}
