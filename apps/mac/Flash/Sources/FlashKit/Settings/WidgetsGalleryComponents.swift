import FlashCore
import SwiftUI

/// 2-Column Visual Widget Gallery showing miniature styled previews of all 9 built-in widgets
/// grouped by category (`Essentials`, `Live Info`, `Utilities`) plus automatic Installed Plugins
/// discovery with 1-click `+ Add` / `✓ Added` buttons.
struct WidgetsVisualGallerySection: View {
    @Bindable var model: ThemeStudioModel
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private let columns = [
        GridItem(.flexible(), spacing: WidgetMetrics.galleryColumnsSpacing),
        GridItem(.flexible(), spacing: WidgetMetrics.galleryColumnsSpacing),
    ]

    var body: some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.sectionGap) {
            ForEach(WidgetCategory.allCases, id: \.self) { category in
                let items = ThemeStudioModel.allWidgetDescriptors.filter { $0.category == category }
                StitchSectionCard(category.rawValue) {
                    LazyVGrid(columns: columns, spacing: WidgetMetrics.galleryColumnsSpacing) {
                        ForEach(items) { desc in
                            galleryCard(desc: desc)
                        }
                    }
                }
            }

            installedPluginsGallery
        }
    }

    private func galleryCard(desc: WidgetOptionDescriptor) -> some View {
        let isAdded = model.isWidgetEnabled(desc.id)
        let cardShape = RoundedRectangle(cornerRadius: WidgetMetrics.galleryCardRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: WidgetMetrics.innerGap) {
            miniPreview(for: desc)
                .frame(maxWidth: .infinity)
                .frame(height: WidgetMetrics.galleryPreviewHeight)

            HStack(alignment: .center, spacing: WidgetMetrics.tightGap) {
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text(desc.title)
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(1)
                    Text(desc.subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(1)
                }
                Spacer(minLength: 0)
                addToggleButton(
                    isAdded: isAdded,
                    accessibilityText: isAdded ? "Remove \(desc.title)" : "Add \(desc.title)",
                    identifier: "flash.settings.widgets.gallery.\(desc.id)"
                ) {
                    model.toggleWidget(desc.id, enabled: !isAdded)
                }
            }
        }
        .padding(WidgetMetrics.galleryCardPad)
        .background(
            cardShape
                .fill(WidgetMetrics.previewCardFill(dark: isDark))
                .overlay(
                    cardShape.strokeBorder(
                        WidgetMetrics.previewCardBorder(dark: isDark),
                        lineWidth: WidgetMetrics.borderWidth))
        )
    }

    @ViewBuilder
    private var installedPluginsGallery: some View {
        StitchSectionCard(
            "Installed Plugins",
            footer: "Installed plugins appear automatically and can be pinned as live Root Search widget slots."
        ) {
            if model.installedPlugins.isEmpty {
                Text(
                    "No external plugins installed yet. Install extensions from the Flash Store to add plugin widgets."
                )
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
            } else {
                LazyVGrid(columns: columns, spacing: WidgetMetrics.galleryColumnsSpacing) {
                    ForEach(model.installedPlugins, id: \.id) { plugin in
                        pluginGalleryCard(plugin: plugin)
                    }
                }
            }
        }
    }

    private func pluginGalleryCard(plugin: InstalledPlugin) -> some View {
        let isAdded = model.isPluginWidgetEnabled(plugin.id)
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.galleryCardRadius, style: .continuous)
        return HStack(spacing: WidgetMetrics.innerGap) {
            FlashSquircleIcon(
                systemName: "puzzlepiece.extension",
                tone: .slate,
                size: SettingsMetrics.rowIconBox,
                cornerRadius: SettingsMetrics.keycapRadius)
            VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                Text(plugin.name.isEmpty ? plugin.id : plugin.name)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Text(plugin.description.isEmpty ? plugin.id : plugin.description)
                    .font(FlashTextStyle.settingsCaption)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
            addToggleButton(
                isAdded: isAdded,
                accessibilityText: isAdded ? "Remove \(plugin.name)" : "Add \(plugin.name)",
                identifier: "flash.settings.widgets.gallery.plugin.\(plugin.id)"
            ) {
                model.togglePluginWidget(plugin.id, enabled: !isAdded)
            }
        }
        .padding(WidgetMetrics.galleryCardPad)
        .background(
            shape
                .fill(WidgetMetrics.previewCardFill(dark: isDark))
                .overlay(
                    shape.strokeBorder(
                        WidgetMetrics.previewCardBorder(dark: isDark),
                        lineWidth: WidgetMetrics.borderWidth))
        )
    }

    private func addToggleButton(
        isAdded: Bool,
        accessibilityText: String,
        identifier: String,
        action: @escaping () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.inlinePillRadius, style: .continuous)
        return Button(action: action) {
            HStack(spacing: WidgetMetrics.microGap) {
                Image(systemName: isAdded ? "checkmark" : "plus")
                    .font(WidgetMetrics.microFont)
                Text(isAdded ? "Added" : "Add")
                    .font(WidgetMetrics.inlinePillFont)
            }
            .foregroundStyle(
                isAdded
                    ? WidgetMetrics.statusPillForeground(tone: "emerald", statusKind: "done", dark: isDark)
                    : FlashStyle.textPrimary
            )
            .padding(.horizontal, WidgetMetrics.inlinePillPadH)
            .frame(height: WidgetMetrics.inlinePillHeight)
            .background(
                shape.fill(
                    isAdded
                        ? WidgetMetrics.statusPillBackground(tone: "emerald", statusKind: "done", dark: isDark)
                        : WidgetMetrics.inlineControlFill(
                            style: "secondary", tone: "indigo", hovered: false, dark: isDark)
                )
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityLabel(accessibilityText)
        .accessibilityIdentifier(identifier)
    }

    // MARK: - Miniature Styled Widget Previews

    private func miniPreview(for desc: WidgetOptionDescriptor) -> some View {
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.cardRadius, style: .continuous)
        return VStack(alignment: .leading, spacing: WidgetMetrics.tightGap) {
            HStack(spacing: WidgetMetrics.tightGap) {
                FlashSquircleIcon(
                    systemName: desc.symbol,
                    tone: WidgetMetrics.iconTone(for: desc.id),
                    size: WidgetMetrics.iconBoxSize,
                    cornerRadius: WidgetMetrics.iconBoxRadius)
                Text(desc.title.uppercased())
                    .font(WidgetMetrics.eyebrowFont)
                    .tracking(WidgetMetrics.eyebrowTracking)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .lineLimit(1)
                Spacer(minLength: 0)
                miniBadge(for: desc.id)
            }
            miniBody(for: desc.id)
        }
        .padding(WidgetMetrics.galleryPreviewPad)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .background(
            ZStack {
                shape.fill(WidgetMetrics.cardBaseFill(dark: isDark))
                shape.strokeBorder(WidgetMetrics.topSpecularSheen(dark: isDark), lineWidth: WidgetMetrics.borderWidth)
            }
        )
        .overlay(
            shape.strokeBorder(
                WidgetMetrics.cardBorderColor(tone: desc.id, statusKind: "idle", hovered: false, dark: isDark),
                lineWidth: WidgetMetrics.borderWidth)
        )
    }

    private func miniBadge(for id: String) -> some View {
        let text: String
        let kind: String
        switch id {
        case "now_playing": (text, kind) = ("Playing", "live")
        case "next_event": (text, kind) = ("In 12m", "urgent")
        case "weather": (text, kind) = ("22\u{00B0}C", "live")
        case "system_monitor": (text, kind) = ("18%", "live")
        case "focus_timer": (text, kind) = ("25:00", "live")
        case "world_clock": (text, kind) = ("Global", "idle")
        case "pinned_notes": (text, kind) = ("2 tasks", "idle")
        case "clipboard_quick": (text, kind) = ("2m ago", "idle")
        default: (text, kind) = ("3 chats", "idle")
        }
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.shortcutRadius, style: .continuous)
        return Text(text)
            .font(WidgetMetrics.statusPillFont)
            .foregroundStyle(WidgetMetrics.statusPillForeground(tone: id, statusKind: kind, dark: isDark))
            .padding(.horizontal, WidgetMetrics.shortcutPadH)
            .padding(.vertical, WidgetMetrics.shortcutPadV)
            .background(shape.fill(WidgetMetrics.statusPillBackground(tone: id, statusKind: kind, dark: isDark)))
    }

    @ViewBuilder
    private func miniBody(for id: String) -> some View {
        switch id {
        case "now_playing":
            HStack(spacing: WidgetMetrics.innerGap) {
                FlashSquircleIcon(
                    systemName: "music.note", tone: .rose, size: WidgetMetrics.artworkCompactSize,
                    cornerRadius: WidgetMetrics.artworkRadius)
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text("Midnight City").font(WidgetMetrics.cardTitleFont).foregroundStyle(FlashStyle.textPrimary)
                    Text("M83 \u{00B7} Spotify").font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                Image(systemName: "pause.fill").font(WidgetMetrics.secondaryGlyphFont).foregroundStyle(
                    FlashStyle.textPrimary)
            }
        case "next_event":
            HStack(spacing: WidgetMetrics.tightGap) {
                RoundedRectangle(cornerRadius: WidgetMetrics.accentBarRadius)
                    .fill(WidgetMetrics.toneColor("indigo", dark: isDark))
                    .frame(width: WidgetMetrics.accentBarWidth)
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text("Design Sync").font(WidgetMetrics.cardTitleFont).foregroundStyle(FlashStyle.textPrimary)
                    Text("15:00 \u{2013} 15:30").font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                miniPill("Join", tone: "indigo")
            }
        case "weather":
            HStack(spacing: WidgetMetrics.innerGap) {
                Image(systemName: "cloud.sun.fill")
                    .font(WidgetMetrics.heroFont)
                    .foregroundStyle(WidgetMetrics.weatherGlyphColor(code: 1, isDay: true, dark: isDark))
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text("22\u{00B0}").font(WidgetMetrics.heroFont).foregroundStyle(FlashStyle.textPrimary)
                    Text("H:25\u{00B0} L:16\u{00B0}").font(WidgetMetrics.microFont).foregroundStyle(
                        FlashStyle.textSecondary)
                }
            }
        case "system_monitor":
            HStack(spacing: WidgetMetrics.innerGap) {
                miniRingPreview(label: "CPU", value: "18")
                miniRingPreview(label: "RAM", value: "62")
                miniRingPreview(label: "BAT", value: "88")
            }
        case "focus_timer":
            HStack(spacing: WidgetMetrics.microGap) {
                miniPill("5m", tone: "slate")
                miniPill("15m", tone: "slate")
                miniPill("25m", tone: "coral")
                miniPill("45m", tone: "slate")
            }
        case "world_clock":
            HStack(spacing: WidgetMetrics.innerGap) {
                miniCityColumn(code: "IST", time: "17:32", working: true)
                miniCityColumn(code: "LON", time: "14:32", working: true)
                miniCityColumn(code: "NYC", time: "09:32", working: true)
            }
        case "pinned_notes":
            VStack(alignment: .leading, spacing: WidgetMetrics.microGap) {
                HStack(spacing: WidgetMetrics.tightGap) {
                    Image(systemName: "circle").font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textTertiary)
                    Text("Ship Bento widgets").font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textPrimary)
                }
                HStack(spacing: WidgetMetrics.tightGap) {
                    Image(systemName: "checkmark.circle.fill").font(WidgetMetrics.microFont)
                        .foregroundStyle(WidgetMetrics.toneColor("amber", dark: isDark))
                    Text("Verify design tokens").font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textSecondary)
                }
            }
        case "clipboard_quick":
            HStack(spacing: WidgetMetrics.tightGap) {
                Circle()
                    .fill(WidgetMetrics.toneColor("teal", dark: isDark))
                    .frame(width: WidgetMetrics.colorSwatchSize, height: WidgetMetrics.colorSwatchSize)
                Text("#D6CFC2").font(WidgetMetrics.cardTitleFont).foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                miniPill("Copy", tone: "teal")
            }
        default:
            HStack(spacing: WidgetMetrics.tightGap) {
                VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
                    Text("Architecture Review").font(WidgetMetrics.cardTitleFont).foregroundStyle(
                        FlashStyle.textPrimary)
                    Text("local \u{00B7} llama3.2").font(WidgetMetrics.microFont).foregroundStyle(
                        FlashStyle.textSecondary)
                }
                Spacer(minLength: 0)
                miniPill("+ New", tone: "violet")
            }
        }
    }

    private func miniPill(_ text: String, tone: String) -> some View {
        let shape = RoundedRectangle(cornerRadius: WidgetMetrics.inlinePillRadius, style: .continuous)
        return Text(text)
            .font(WidgetMetrics.inlinePillFont)
            .foregroundStyle(
                WidgetMetrics.inlineControlForeground(style: tone == "slate" ? "secondary" : "primary", dark: isDark)
            )
            .padding(.horizontal, WidgetMetrics.inlinePillPadH)
            .frame(height: WidgetMetrics.inlinePillHeight)
            .background(
                shape.fill(
                    WidgetMetrics.inlineControlFill(
                        style: tone == "slate" ? "secondary" : "primary", tone: tone, hovered: false, dark: isDark))
            )
    }

    private func miniRingPreview(label: String, value: String) -> some View {
        VStack(spacing: WidgetMetrics.titleSubtitleGap) {
            ZStack {
                Circle()
                    .stroke(WidgetMetrics.gaugeTrackColor(dark: isDark), lineWidth: WidgetMetrics.ringCompactStroke)
                Circle()
                    .trim(from: 0, to: 0.65)
                    .stroke(
                        WidgetMetrics.toneColor("emerald", dark: isDark), lineWidth: WidgetMetrics.ringCompactStroke)
                Text(value).font(WidgetMetrics.ringValueFont).foregroundStyle(FlashStyle.textPrimary)
            }
            .frame(width: WidgetMetrics.ringCompactSize, height: WidgetMetrics.ringCompactSize)
            Text(label).font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textTertiary)
        }
    }

    private func miniCityColumn(code: String, time: String, working: Bool) -> some View {
        VStack(alignment: .leading, spacing: WidgetMetrics.titleSubtitleGap) {
            HStack(spacing: WidgetMetrics.microGap) {
                Circle()
                    .fill(WidgetMetrics.workingHoursDotColor(isWorking: working, dark: isDark))
                    .frame(width: WidgetMetrics.statusDotSize, height: WidgetMetrics.statusDotSize)
                Text(code).font(WidgetMetrics.microFont).foregroundStyle(FlashStyle.textSecondary)
            }
            Text(time).font(WidgetMetrics.cardTitleFont).monospacedDigit().foregroundStyle(FlashStyle.textPrimary)
        }
    }
}
