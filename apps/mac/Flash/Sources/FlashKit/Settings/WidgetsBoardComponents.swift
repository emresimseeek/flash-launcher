import SwiftUI
import UniformTypeIdentifiers

/// Active Widgets Board: native drag-and-drop reordering (+ accessible Up/Down), colorful
/// `FlashSquircleIcon`, slot pill (`#1`–`#9`), inline `S · M · W` size toggle pills, per-widget
/// Configure popover, and remove button.
struct WidgetsActiveBoardCard: View {
    @Bindable var model: ThemeStudioModel
    @Binding var draggedWidgetId: String?
    @State private var configuringWidgetId: String?

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }
    private var activeIds: [String] { model.activeWidgetSlotIds }

    var body: some View {
        StitchSectionCard(
            "Active Widgets",
            footer: "Drag handles or use arrows to reorder slots 1\u{2013}9. Pick S, M, or W to shape your Bento grid."
        ) {
            if activeIds.isEmpty {
                Text("No active widgets yet. Add any widget from the gallery below.")
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
            } else {
                VStack(spacing: WidgetMetrics.tightGap) {
                    ForEach(Array(activeIds.enumerated()), id: \.element) { index, widgetId in
                        activeRow(widgetId: widgetId, slot: index + 1)
                            .onDrag {
                                draggedWidgetId = widgetId
                                return NSItemProvider(object: widgetId as NSString)
                            }
                            .onDrop(
                                of: [UTType.plainText],
                                delegate: WidgetBoardDropDelegate(
                                    targetId: widgetId,
                                    draggedId: $draggedWidgetId,
                                    onMove: { src, dst in
                                        model.reorderWidget(sourceId: src, toTargetId: dst)
                                    }
                                )
                            )
                    }
                }
            }
        }
        .onChange(of: model.focusedConfigWidgetId) { _, next in
            if let next {
                configuringWidgetId = next
                model.focusedConfigWidgetId = nil
            }
        }
        .onAppear {
            if let focused = model.focusedConfigWidgetId {
                configuringWidgetId = focused
                model.focusedConfigWidgetId = nil
            }
        }
    }

    private func activeRow(widgetId: String, slot: Int) -> some View {
        let desc = descriptor(for: widgetId)
        let currentSize = model.resolvedWidgetSize(for: widgetId)
        let rowShape = RoundedRectangle(cornerRadius: WidgetMetrics.galleryCardRadius, style: .continuous)
        let canMoveUp = canMove(widgetId: widgetId, up: true)
        let canMoveDown = canMove(widgetId: widgetId, up: false)

        return HStack(spacing: SettingsMetrics.rowSpacing) {
            Image(systemName: "line.3.horizontal")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textTertiary)
                .accessibilityHidden(true)

            FlashSquircleIcon(
                systemName: desc.symbol,
                tone: WidgetMetrics.iconTone(for: widgetId),
                size: SettingsMetrics.rowIconBox,
                cornerRadius: SettingsMetrics.keycapRadius)

            slotBadge(slot: slot)

            VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
                Text(desc.title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text(liveCaption(for: widgetId, fallback: desc.subtitle))
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }

            Spacer(minLength: 0)

            sizeTogglePills(widgetId: widgetId, selectedSize: currentSize)

            if desc.isConfigurable {
                configureButton(widgetId: widgetId, title: desc.title)
            }

            HStack(spacing: WidgetMetrics.microGap) {
                reorderButton("chevron.up", label: "Move \(desc.title) Up", disabled: !canMoveUp) {
                    model.moveWidget(widgetId, up: true)
                }
                reorderButton("chevron.down", label: "Move \(desc.title) Down", disabled: !canMoveDown) {
                    model.moveWidget(widgetId, up: false)
                }
                Button {
                    model.toggleWidget(widgetId, enabled: false)
                } label: {
                    Image(systemName: "minus.circle.fill")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textTertiary)
                        .frame(width: StudioMetrics.reorderButtonSize, height: StudioMetrics.reorderButtonSize)
                        .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Remove \(desc.title)")
                .accessibilityIdentifier("flash.settings.widgets.remove.\(widgetId)")
            }
        }
        .padding(.horizontal, WidgetMetrics.boardRowPadH)
        .padding(.vertical, WidgetMetrics.boardRowPadV)
        .background(
            rowShape
                .fill(WidgetMetrics.previewCardFill(dark: isDark))
                .overlay(
                    rowShape.strokeBorder(
                        WidgetMetrics.previewCardBorder(dark: isDark),
                        lineWidth: WidgetMetrics.borderWidth))
        )
        .accessibilityIdentifier("flash.settings.widgets.boardRow.\(widgetId)")
    }

    private func slotBadge(slot: Int) -> some View {
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return Text("#\(slot)")
            .font(WidgetMetrics.keycapFont)
            .foregroundStyle(FlashStyle.textSecondary)
            .frame(minWidth: WidgetMetrics.boardSlotPillMinW)
            .padding(.vertical, WidgetMetrics.shortcutPadV)
            .background(shape.fill(WidgetMetrics.statusPillBackground(tone: "slate", statusKind: "idle", dark: isDark)))
    }

    private func sizeTogglePills(widgetId: String, selectedSize: String) -> some View {
        let tiers: [(wire: String, label: String)] = [
            ("compact", "S"),
            ("medium", "M"),
            ("wide", "W"),
        ]
        let outer = RoundedRectangle(cornerRadius: WidgetMetrics.inlinePillRadius, style: .continuous)
        let inner = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return HStack(spacing: WidgetMetrics.microGap) {
            ForEach(tiers, id: \.wire) { tier in
                let isSelected = selectedSize == tier.wire
                Button {
                    model.setWidgetSize(id: widgetId, size: tier.wire)
                } label: {
                    Text(tier.label)
                        .font(WidgetMetrics.keycapFont)
                        .foregroundStyle(isSelected ? FlashStyle.textPrimary : FlashStyle.textTertiary)
                        .frame(width: WidgetMetrics.sizePillWidth, height: WidgetMetrics.sizePillHeight)
                        .background(
                            inner.fill(
                                isSelected
                                    ? FlashStyle.onboardingKeycapFill(dark: isDark, prominent: true)
                                    : FlashStyle.clear)
                        )
                        .contentShape(inner)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Set \(widgetId) size to \(tier.wire)")
                .accessibilityIdentifier("flash.settings.widgets.size.\(widgetId).\(tier.wire)")
            }
        }
        .padding(WidgetMetrics.shortcutPadV)
        .background(
            outer
                .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: false))
                .overlay(
                    outer.strokeBorder(
                        WidgetMetrics.previewCardBorder(dark: isDark),
                        lineWidth: WidgetMetrics.borderWidth))
        )
    }

    private func configureButton(widgetId: String, title: String) -> some View {
        Button {
            configuringWidgetId = widgetId
        } label: {
            Image(systemName: "slider.horizontal.3")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(width: StudioMetrics.reorderButtonSize, height: StudioMetrics.reorderButtonSize)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityLabel("Configure \(title)")
        .accessibilityIdentifier("flash.settings.widgets.configure.\(widgetId)")
        .popover(
            isPresented: Binding(
                get: { configuringWidgetId == widgetId },
                set: { shown in if !shown { configuringWidgetId = nil } }
            ),
            arrowEdge: .trailing
        ) {
            WidgetConfigPopoverView(model: model, widgetId: widgetId, title: title)
        }
    }

    private func reorderButton(_ symbol: String, label: String, disabled: Bool, action: @escaping () -> Void)
        -> some View
    {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(disabled ? FlashStyle.textTertiary : FlashStyle.textSecondary)
                .frame(width: StudioMetrics.reorderButtonSize, height: StudioMetrics.reorderButtonSize)
                .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(disabled)
        .accessibilityLabel(label)
    }

    private func canMove(widgetId: String, up: Bool) -> Bool {
        if widgetId.hasPrefix("plugin:") {
            let pid = String(widgetId.dropFirst("plugin:".count))
            guard let idx = model.widgetPluginSlots.firstIndex(of: pid) else { return false }
            return up ? idx > 0 : idx + 1 < model.widgetPluginSlots.count
        }
        guard let idx = model.widgetOrder.firstIndex(of: widgetId) else { return false }
        return up ? idx > 0 : idx + 1 < model.widgetOrder.count
    }

    private func descriptor(for widgetId: String) -> WidgetOptionDescriptor {
        if let builtin = ThemeStudioModel.allWidgetDescriptors.first(where: { $0.id == widgetId }) {
            return builtin
        }
        let pluginId = widgetId.hasPrefix("plugin:") ? String(widgetId.dropFirst("plugin:".count)) : widgetId
        let pluginTitle = model.installedPlugins.first(where: { $0.id == pluginId })?.name ?? pluginId
        return WidgetOptionDescriptor(
            id: widgetId,
            title: pluginTitle,
            subtitle: "Installed plugin slot",
            symbol: "puzzlepiece.extension",
            category: .utilities,
            defaultSize: "compact",
            isConfigurable: false
        )
    }

    private func liveCaption(for widgetId: String, fallback: String) -> String {
        if let live = model.widgetCards.first(where: { $0.id == widgetId }), !live.subtitle.isEmpty {
            return live.subtitle
        }
        return fallback
    }
}

// MARK: - Drag & Drop Delegate

private struct WidgetBoardDropDelegate: DropDelegate {
    let targetId: String
    @Binding var draggedId: String?
    let onMove: @MainActor (String, String) -> Void

    func performDrop(info: DropInfo) -> Bool {
        defer { draggedId = nil }
        guard let source = draggedId, source != targetId else { return false }
        onMove(source, targetId)
        return true
    }
}

// MARK: - Per-Widget Configure Popover

struct WidgetConfigPopoverView: View {
    @Bindable var model: ThemeStudioModel
    let widgetId: String
    let title: String

    @State private var weatherCity: String = ""
    @State private var weatherUnit: String = "c"
    @State private var weatherStatus: String = ""
    @State private var clockPreset: String = "global_remote"
    @State private var clockHour12: Bool = false
    @State private var timerDefaultSecs: Int = 1500
    @State private var notesMode: String = "auto"
    @State private var monitorStyle: String = "sparkline"

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.sectionGap) {
            Text("\(title) Settings")
                .font(FlashTextStyle.settingsRow)
                .foregroundStyle(FlashStyle.textPrimary)

            switch widgetId {
            case "weather":
                weatherForm
            case "world_clock":
                worldClockForm
            case "focus_timer":
                focusTimerForm
            case "pinned_notes":
                notesTasksForm
            case "system_monitor":
                systemMonitorForm
            default:
                EmptyView()
            }
        }
        .padding(WidgetMetrics.cardPaddingH)
        .frame(width: WidgetMetrics.popoverWidth)
        .onAppear { loadCurrentConfig() }
    }

    private var weatherForm: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            Text("City (geocoded on Save via Open-Meteo)")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            TextField("e.g. Istanbul, London, Tokyo", text: $weatherCity)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .onSubmit { saveWeatherConfig() }
            StitchSegmentedControl(
                options: [
                    (value: "c", title: "\u{00B0}C"),
                    (value: "f", title: "\u{00B0}F"),
                ],
                selection: $weatherUnit,
                isDark: isDark
            )
            if !weatherStatus.isEmpty {
                Text(weatherStatus)
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            HStack {
                Spacer()
                StitchPillButton(title: "Save City", isDark: isDark) {
                    saveWeatherConfig()
                }
            }
        }
    }

    private var worldClockForm: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            StitchSegmentedControl(
                options: [
                    (value: "global_remote", title: "Global"),
                    (value: "europe_us", title: "EU+US"),
                    (value: "istanbul_apac", title: "APAC"),
                ],
                selection: Binding(
                    get: { clockPreset },
                    set: {
                        clockPreset = $0
                        model.setWidgetConfig(id: "world_clock", config: ["preset": $0, "hour_12": clockHour12])
                    }),
                isDark: isDark
            )
            StitchToggleRow(
                "12-Hour Clock",
                subtitle: "Display AM/PM instead of 24-hour time",
                isOn: Binding(
                    get: { clockHour12 },
                    set: {
                        clockHour12 = $0
                        model.setWidgetConfig(id: "world_clock", config: ["preset": clockPreset, "hour_12": $0])
                    })
            )
        }
    }

    private var focusTimerForm: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            Text("Default Quick-Start Preset")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            StitchSegmentedControl(
                options: [
                    (value: 300, title: "5m"),
                    (value: 900, title: "15m"),
                    (value: 1500, title: "25m"),
                    (value: 2700, title: "45m"),
                ],
                selection: Binding(
                    get: { timerDefaultSecs },
                    set: {
                        timerDefaultSecs = $0
                        model.setWidgetConfig(id: "focus_timer", config: ["default_preset_secs": $0])
                    }),
                isDark: isDark
            )
        }
    }

    private var notesTasksForm: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            Text("Display Mode")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            StitchSegmentedControl(
                options: [
                    (value: "auto", title: "Auto"),
                    (value: "notes", title: "Notes"),
                    (value: "tasks", title: "Tasks"),
                ],
                selection: Binding(
                    get: { notesMode },
                    set: {
                        notesMode = $0
                        model.setWidgetConfig(id: "pinned_notes", config: ["mode": $0])
                    }),
                isDark: isDark
            )
        }
    }

    private var systemMonitorForm: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            Text("Visualization Style")
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            StitchSegmentedControl(
                options: [
                    (value: "sparkline", title: "Sparkline"),
                    (value: "rings", title: "Rings"),
                ],
                selection: Binding(
                    get: { monitorStyle },
                    set: {
                        monitorStyle = $0
                        model.setWidgetConfig(id: "system_monitor", config: ["style": $0])
                    }),
                isDark: isDark
            )
        }
    }

    private func loadCurrentConfig() {
        let cfg = model.widgetConfigObject(for: widgetId)
        weatherCity = cfg["city"]?.stringValue ?? ""
        weatherUnit = cfg["unit"]?.stringValue ?? "c"
        clockPreset = cfg["preset"]?.stringValue ?? "global_remote"
        clockHour12 = cfg["hour_12"]?.boolValue ?? false
        timerDefaultSecs = cfg["default_preset_secs"]?.intValue ?? FloatingTimerMetrics.focus25Seconds
        notesMode = cfg["mode"]?.stringValue ?? "auto"
        monitorStyle = cfg["style"]?.stringValue ?? "sparkline"
    }

    private func saveWeatherConfig() {
        let trimmed = weatherCity.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            model.setWidgetConfig(id: "weather", config: ["city": "", "unit": weatherUnit])
            weatherStatus = "Cleared weather city"
            return
        }
        weatherStatus = "Locating \(trimmed)\u{2026}"
        Task { @MainActor in
            if let resolved = await WeatherWidgetService.shared.geocodeCity(trimmed) {
                weatherCity = resolved.name
                model.setWidgetConfig(id: "weather", config: ["city": resolved.name, "unit": weatherUnit])
                _ = await WeatherWidgetService.shared.fetchWeather(
                    city: resolved.name,
                    latitude: resolved.latitude,
                    longitude: resolved.longitude,
                    forceRefresh: true
                )
                weatherStatus = "Saved \(resolved.displayName)"
            } else {
                model.setWidgetConfig(id: "weather", config: ["city": trimmed, "unit": weatherUnit])
                weatherStatus = "Saved \(trimmed)"
            }
        }
    }
}
