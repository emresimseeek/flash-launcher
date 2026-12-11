import AppKit
import SwiftUI

/// Raycast's Settings > Appearance > Theme dropdown: the active theme's swatch and name in a pill;
/// pressing it lists "Dark Themes" and "Light Themes". Picking one saves `[ui] theme`, and every
/// open window repaints through `FlashThemedRoot` and the launcher's theme refresh.
struct ThemePickerButton: View {
    @Bindable var model: SettingsModel
    let isDark: Bool
    @State private var isOpen = false

    private var current: FlashThemeMode { FlashThemeMode.resolve(model.theme) }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsMetrics.pillButtonRadius, style: .continuous)
        Button {
            isOpen.toggle()
        } label: {
            HStack(spacing: OnboardingMetrics.smallGap) {
                ThemeSwatch(mode: current)
                Text(current.displayName)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(1)
                Image(systemName: isOpen ? "chevron.up" : "chevron.down")
                    .font(FlashTextStyle.storeChevron)
                    .foregroundStyle(FlashStyle.textSecondary)
            }
            .padding(.horizontal, SettingsMetrics.pillButtonPadH)
            .padding(.vertical, SettingsMetrics.pillButtonPadV)
            .background(
                shape
                    .fill(FlashStyle.onboardingCardFill(dark: isDark, selected: true))
                    .overlay(
                        shape.strokeBorder(
                            FlashStyle.onboardingCardBorder(dark: isDark, selected: isOpen),
                            lineWidth: PageMetrics.dividerWidth)
                    )
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.settings.theme")
        .accessibilityLabel("Theme")
        .accessibilityValue(current.displayName)
        .popover(isPresented: $isOpen, arrowEdge: .bottom) {
            ThemeMenuList(selected: current) { mode in
                isOpen = false
                model.setTheme(mode.rawValue)
            }
        }
    }
}

/// The dropdown's grouped list.
private struct ThemeMenuList: View {
    let selected: FlashThemeMode
    let onPick: (FlashThemeMode) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            section("Dark Themes", FlashThemeMode.darkThemes)
            StitchDivider(isDark: FlashThemeStore.shared.isDarkTheme)
                .padding(.vertical, SettingsSidebarMetrics.themeMenuPad)
            section("Light Themes", FlashThemeMode.lightThemes)
        }
        .padding(SettingsSidebarMetrics.themeMenuPad)
        .frame(width: SettingsSidebarMetrics.themeMenuWidth)
    }

    private func section(_ title: String, _ modes: [FlashThemeMode]) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(title)
                .font(FlashTextStyle.settingsCaption)
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(.horizontal, SettingsSidebarMetrics.rowPadH)
                .frame(height: SettingsSidebarMetrics.themeMenuSectionHeight, alignment: .leading)
            ForEach(modes, id: \.rawValue) { mode in
                ThemeMenuRow(mode: mode, selected: mode == selected) { onPick(mode) }
            }
        }
    }
}

private struct ThemeMenuRow: View {
    let mode: FlashThemeMode
    let selected: Bool
    let action: () -> Void
    @State private var hovered = false

    var body: some View {
        let isDark = FlashThemeStore.shared.isDarkTheme
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.rowRadius, style: .continuous)
        Button(action: action) {
            HStack(spacing: SettingsSidebarMetrics.iconLabelGap) {
                ThemeSwatch(mode: mode)
                Text(mode.displayName)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                Spacer(minLength: 0)
                if selected {
                    Image(systemName: "checkmark")
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.accentFill)
                }
            }
            .padding(.horizontal, SettingsSidebarMetrics.rowPadH)
            .frame(height: SettingsSidebarMetrics.themeMenuRowHeight)
            .background(
                shape.fill(
                    selected || hovered ? FlashStyle.settingsSidebarSelection(dark: isDark) : FlashStyle.clear)
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { hovered = $0 }
        .accessibilityIdentifier("flash.settings.theme.\(mode.rawValue)")
    }
}

/// A theme's swatch: its window colour as a disc with its accent as the centre dot.
struct ThemeSwatch: View {
    let mode: FlashThemeMode

    var body: some View {
        let store = FlashThemeStore.shared
        ZStack {
            Circle().fill(store.previewBackground(for: mode))
            Circle()
                .fill(store.previewAccent(for: mode))
                .frame(width: SettingsSidebarMetrics.themeSwatchInner, height: SettingsSidebarMetrics.themeSwatchInner)
        }
        .overlay(Circle().strokeBorder(store.previewStroke(for: mode), lineWidth: PageMetrics.dividerWidth))
        .frame(width: SettingsSidebarMetrics.themeSwatch, height: SettingsSidebarMetrics.themeSwatch)
    }
}

/// The accent swatches; `Default` shows the active theme's own accent.
struct AccentSwatchRow: View {
    @Bindable var model: SettingsModel

    var body: some View {
        let store = FlashThemeStore.shared
        HStack(spacing: PanelMetrics.spaceS) {
            ForEach(FlashAccentChoice.allCases, id: \.rawValue) { choice in
                let selected = model.accent == choice.rawValue
                Button {
                    model.setAccent(choice.rawValue)
                } label: {
                    Circle()
                        .fill(store.swatchColor(for: choice))
                        .frame(width: AppearanceControlMetrics.swatchSize, height: AppearanceControlMetrics.swatchSize)
                        .overlay(
                            Circle().strokeBorder(
                                selected ? FlashStyle.textPrimary : FlashStyle.clear,
                                lineWidth: AppearanceControlMetrics.swatchStrokeWidth)
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help(choice.displayName)
                .accessibilityIdentifier("flash.settings.accent.\(choice.rawValue)")
                .accessibilityLabel(choice.displayName)
            }
        }
    }
}
