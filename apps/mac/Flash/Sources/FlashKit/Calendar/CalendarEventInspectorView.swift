import FlashCore
import SwiftUI

/// Docked Notion Calendar-style dark glass right inspector pane showing event schedule card,
/// secondary timezone, service-aware 1-click Join, Meeting Note creation, unified RSVP pill bar,
/// and styled Edit/Cancel/Delete actions with zero default grey AppKit bezels.
struct CalendarEventInspectorView: View {
    let event: CalendarEventRecord
    let model: CalendarWindowModel

    @State private var confirmCancelScope: CancelScope?
    @State private var closeHovered = false

    private enum CancelScope: Equatable {
        case singleOrThis
        case allEvents
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: CalendarMetrics.spaceMedium) {
                headerRow

                Text(event.title.isEmpty ? "(No title)" : event.title)
                    .font(FlashTextStyle.pageTitle)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .fixedSize(horizontal: false, vertical: true)

                scheduleCard

                primaryActionStack

                if event.canRespond {
                    rsvpSection
                }

                if !event.notes.isEmpty {
                    notesCard
                }

                Divider()
                secondaryActionsRow

                if event.canEdit || event.canDelete {
                    Divider()
                    writeActionsRow
                }
            }
            .padding(CalendarMetrics.spaceLarge)
        }
        .frame(width: CalendarMetrics.popoverWidth, alignment: .leading)
        .background(FlashStyle.bgElevated)
        .accessibilityIdentifier("flash.calendar.inspector")
        .confirmationDialog(
            cancelDialogTitle,
            isPresented: Binding(
                get: { confirmCancelScope != nil },
                set: { shown in if !shown { confirmCancelScope = nil } }
            ),
            titleVisibility: .visible
        ) {
            Button(cancelButtonTitle, role: .destructive) {
                if let scope = confirmCancelScope {
                    model.deleteEvent(event, allEvents: scope == .allEvents, confirmed: true)
                    confirmCancelScope = nil
                }
            }
            Button("Keep Meeting", role: .cancel) {
                confirmCancelScope = nil
            }
        } message: {
            Text("Cancel \u{201C}\(event.title)\u{201D}? Each attendee will receive a cancellation email.")
        }
    }

    private var headerRow: some View {
        let swatch = FlashStyle.swatch(hex: event.colorHex)
        return HStack(spacing: CalendarMetrics.spaceSmall) {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Circle()
                    .fill(swatch)
                    .frame(width: CalendarMetrics.dotSize, height: CalendarMetrics.dotSize)
                Text(event.calendarName.isEmpty ? "Calendar" : event.calendarName)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
            }
            .padding(.horizontal, CalendarMetrics.inspectorBadgePadH)
            .padding(.vertical, CalendarMetrics.inspectorBadgePadV)
            .background(
                Capsule()
                    .fill(swatch.opacity(CalendarMetrics.badgeFillOpacity))
            )
            .overlay(
                Capsule()
                    .strokeBorder(
                        swatch.opacity(CalendarMetrics.eventStrokeOpacity), lineWidth: CalendarMetrics.dividerWidth)
            )

            Spacer(minLength: 0)

            Button {
                model.clearSelection()
            } label: {
                Image(systemName: "xmark")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(closeHovered ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                    .frame(width: CalendarMetrics.closeButtonSize, height: CalendarMetrics.closeButtonSize)
                    .background(
                        Circle()
                            .fill(
                                closeHovered
                                    ? FlashStyle.textPrimary.opacity(CalendarMetrics.hoverFillOpacity)
                                    : FlashStyle.clear
                            )
                    )
            }
            .buttonStyle(StitchPlainButtonStyle())
            .onHover { closeHovered = $0 }
            .accessibilityLabel("Close Inspector")
            .accessibilityIdentifier("flash.calendar.inspector.close")
        }
    }

    private var scheduleCard: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
            HStack(alignment: .top, spacing: CalendarMetrics.spaceSmall) {
                Image(systemName: "clock")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
                Text(CalendarCraftHelpers.inspectorScheduleLine(for: event, calendar: model.calendar))
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .fixedSize(horizontal: false, vertical: true)
                    .accessibilityIdentifier("flash.calendar.inspector.schedule")
            }

            if !event.isAllDay, let secondaryTZ = model.secondaryTimeZone {
                HStack(alignment: .top, spacing: CalendarMetrics.spaceSmall) {
                    Image(systemName: "globe")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                    Text(
                        CalendarCraftHelpers.inspectorScheduleLine(
                            for: event,
                            calendar: model.calendar,
                            timeZoneOverride: secondaryTZ
                        )
                    )
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .fixedSize(horizontal: false, vertical: true)
                }
            }

            if !event.location.isEmpty {
                HStack(alignment: .top, spacing: CalendarMetrics.spaceSmall) {
                    Image(systemName: "mappin.and.ellipse")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                    Text(event.location)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(CalendarMetrics.inspectorCardPad)
        .background(
            RoundedRectangle(cornerRadius: CalendarMetrics.inspectorCardRadius, style: .continuous)
                .fill(FlashStyle.bgWindow)
        )
        .overlay(
            RoundedRectangle(cornerRadius: CalendarMetrics.inspectorCardRadius, style: .continuous)
                .strokeBorder(FlashStyle.strokeDivider, lineWidth: CalendarMetrics.dividerWidth)
        )
    }

    private var primaryActionStack: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceSmall) {
            if event.hasJoinURL {
                let service = CalendarMeetingService.classify(urlString: event.joinURL)
                Button {
                    model.joinMeeting(event)
                } label: {
                    HStack(spacing: CalendarMetrics.spaceSmall) {
                        Image(systemName: service.symbolName)
                        Text(service.joinButtonTitle)
                    }
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(StitchPrimaryButtonStyle())
                .accessibilityIdentifier("flash.calendar.inspector.join")
            }

            Button {
                model.openMeetingNote(for: event)
            } label: {
                HStack(spacing: CalendarMetrics.spaceSmall) {
                    Image(systemName: "note.text.badge.plus")
                    Text("Open Meeting Note")
                }
                .frame(maxWidth: .infinity)
            }
            .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
            .accessibilityIdentifier("flash.calendar.inspector.meeting-note")
        }
    }

    private var rsvpSection: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceExtraSmall) {
            Text("GOING?")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
            HStack(spacing: CalendarMetrics.segmentedPad) {
                rsvpSegment(
                    "Accept", symbol: "checkmark", response: .accepted, tint: FlashStyle.accentFill,
                    id: "flash.calendar.inspector.accept")
                rsvpSegment(
                    "Maybe", symbol: "questionmark", response: .tentative, tint: FlashStyle.textSecondary,
                    id: "flash.calendar.inspector.maybe")
                rsvpSegment(
                    "Decline", symbol: "xmark", response: .declined, tint: FlashStyle.statusDanger,
                    id: "flash.calendar.inspector.decline")
            }
            .padding(CalendarMetrics.segmentedPad)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                    .fill(FlashStyle.bgWindow)
            )
            .overlay(
                RoundedRectangle(cornerRadius: CalendarMetrics.controlRadius, style: .continuous)
                    .strokeBorder(FlashStyle.strokeDivider, lineWidth: CalendarMetrics.dividerWidth)
            )
        }
    }

    private func rsvpSegment(
        _ label: String,
        symbol: String,
        response: CalendarAttendeeResponse,
        tint: Color,
        id: String
    ) -> some View {
        let isSelected = event.response == response
        return Button {
            model.respondToEvent(event, response: response)
        } label: {
            HStack(spacing: CalendarMetrics.spaceExtraSmall) {
                Image(systemName: symbol)
                    .font(FlashTextStyle.badge)
                Text(label)
                    .font(FlashTextStyle.note)
            }
            .foregroundStyle(isSelected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
            .frame(maxWidth: .infinity)
            .padding(.vertical, CalendarMetrics.segmentedItemPadV)
            .background(
                RoundedRectangle(cornerRadius: CalendarMetrics.segmentedItemRadius, style: .continuous)
                    .fill(isSelected ? tint.opacity(CalendarMetrics.rsvpSelectedFillOpacity) : FlashStyle.clear)
            )
            .overlay(
                RoundedRectangle(cornerRadius: CalendarMetrics.segmentedItemRadius, style: .continuous)
                    .strokeBorder(
                        isSelected ? tint.opacity(CalendarMetrics.eventStrokeOpacity) : FlashStyle.clear,
                        lineWidth: CalendarMetrics.dividerWidth
                    )
            )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier(id)
    }

    private var notesCard: some View {
        VStack(alignment: .leading, spacing: CalendarMetrics.spaceExtraSmall) {
            Text("Notes")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
            Text(event.notes)
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textSecondary)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(CalendarMetrics.inspectorCardPad)
                .background(
                    RoundedRectangle(cornerRadius: CalendarMetrics.inspectorCardRadius, style: .continuous)
                        .fill(FlashStyle.bgWindow)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: CalendarMetrics.inspectorCardRadius, style: .continuous)
                        .strokeBorder(FlashStyle.strokeDivider, lineWidth: CalendarMetrics.dividerWidth)
                )
        }
    }

    private var cancelDialogTitle: String {
        switch confirmCancelScope {
        case .allEvents: return "Cancel All Meetings?"
        case .singleOrThis where event.isRecurring: return "Cancel This Meeting?"
        default: return "Cancel Meeting?"
        }
    }

    private var cancelButtonTitle: String {
        switch confirmCancelScope {
        case .allEvents: return "Cancel All Meetings"
        case .singleOrThis where event.isRecurring: return "Cancel This Meeting"
        default: return "Cancel Meeting"
        }
    }

    private var secondaryActionsRow: some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            Button {
                model.copyDetails(event)
            } label: {
                Label("Copy", systemImage: "doc.on.doc")
            }
            .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
            .accessibilityLabel("Copy Details")
            .accessibilityIdentifier("flash.calendar.inspector.copy-details")

            if event.hasJoinURL {
                Button {
                    model.copyMeetingLink(event)
                } label: {
                    Label("Link", systemImage: "link")
                }
                .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                .accessibilityLabel("Copy Link")
                .accessibilityIdentifier("flash.calendar.inspector.copy-link")
            }

            if !event.webURL.isEmpty {
                Button {
                    model.openInBrowser(event)
                } label: {
                    Label("Web", systemImage: "arrow.up.right.square")
                }
                .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                .accessibilityLabel("Browser")
                .accessibilityIdentifier("flash.calendar.inspector.browser")
            }
        }
    }

    private var writeActionsRow: some View {
        HStack(spacing: CalendarMetrics.spaceSmall) {
            if event.canEdit {
                if event.isRecurring {
                    Menu {
                        Button("Edit This Event\u{2026}") {
                            model.openEditEvent(event, allEvents: false)
                        }
                        Button("Edit All Events\u{2026}") {
                            model.openEditEvent(event, allEvents: true)
                        }
                    } label: {
                        StitchMenuPillLabel(title: "Edit\u{2026}", isDark: FlashThemeStore.shared.isDarkTheme)
                    }
                    .menuStyle(.borderlessButton)
                    .accessibilityIdentifier("flash.calendar.inspector.edit")
                } else {
                    Button("Edit\u{2026}") {
                        model.openEditEvent(event, allEvents: false)
                    }
                    .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                    .accessibilityIdentifier("flash.calendar.inspector.edit")
                }
            }

            Spacer(minLength: 0)

            if event.canDelete {
                if event.deleteRequiresConfirmation {
                    if event.isRecurring {
                        Menu {
                            Button("Cancel This Meeting\u{2026}", role: .destructive) {
                                confirmCancelScope = .singleOrThis
                            }
                            Button("Cancel All Meetings\u{2026}", role: .destructive) {
                                confirmCancelScope = .allEvents
                            }
                        } label: {
                            StitchMenuPillLabel(title: "Cancel\u{2026}", isDark: FlashThemeStore.shared.isDarkTheme)
                        }
                        .menuStyle(.borderlessButton)
                        .accessibilityIdentifier("flash.calendar.inspector.cancel")
                    } else {
                        Button("Cancel Meeting\u{2026}", role: .destructive) {
                            confirmCancelScope = .singleOrThis
                        }
                        .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                        .accessibilityIdentifier("flash.calendar.inspector.cancel")
                    }
                } else if event.isRecurring {
                    Menu {
                        Button("Delete This Event", role: .destructive) {
                            model.deleteEvent(event, allEvents: false, confirmed: true)
                        }
                        Button("Delete All Events", role: .destructive) {
                            model.deleteEvent(event, allEvents: true, confirmed: true)
                        }
                    } label: {
                        StitchMenuPillLabel(title: "Delete", isDark: FlashThemeStore.shared.isDarkTheme)
                    }
                    .menuStyle(.borderlessButton)
                    .accessibilityIdentifier("flash.calendar.inspector.delete")
                } else {
                    Button("Delete", role: .destructive) {
                        model.deleteEvent(event, allEvents: false, confirmed: true)
                    }
                    .buttonStyle(StitchSecondaryButtonStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                    .accessibilityIdentifier("flash.calendar.inspector.delete")
                }
            }
        }
    }
}
