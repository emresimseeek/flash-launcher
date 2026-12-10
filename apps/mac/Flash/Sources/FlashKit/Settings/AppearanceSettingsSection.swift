import FlashCore
import SwiftUI

private struct SkinToneOption: Identifiable, Sendable {
    let value: String
    let title: String
    let sampleGlyph: String
    var id: String { value }

    static let all: [SkinToneOption] = [
        SkinToneOption(value: "default", title: "Default", sampleGlyph: "\u{1F44B}"),
        SkinToneOption(value: "light", title: "Light", sampleGlyph: "\u{1F44B}\u{1F3FB}"),
        SkinToneOption(value: "medium_light", title: "Medium Light", sampleGlyph: "\u{1F44B}\u{1F3FC}"),
        SkinToneOption(value: "medium", title: "Medium", sampleGlyph: "\u{1F44B}\u{1F3FD}"),
        SkinToneOption(value: "medium_dark", title: "Medium Dark", sampleGlyph: "\u{1F44B}\u{1F3FE}"),
        SkinToneOption(value: "dark", title: "Dark", sampleGlyph: "\u{1F44B}\u{1F3FF}"),
    ]
}

/// Accent color, window size, and emoji skin tone settings controls.
struct AppearanceSettingsSection: View {
    @Bindable var model: SettingsModel
    private let themeStore = FlashThemeStore.shared

    var body: some View {
        Section("Appearance") {
            LabeledContent("Accent color") {
                accentSwatchRow
            }
            ControlNote(error: model.errors[.accent], warning: nil)

            Picker("Window size", selection: Binding(get: { model.windowSize }, set: { model.setWindowSize($0) })) {
                ForEach(FlashLauncherSize.allCases, id: \.rawValue) { size in
                    Text(size.displayName).tag(size.rawValue)
                }
            }
            .accessibilityIdentifier("flash.settings.window-size")
            ControlNote(error: model.errors[.windowSize], warning: nil)

            LabeledContent("Emoji skin tone") {
                skinToneRow
            }
            ControlNote(error: model.errors[.emojiSkinTone], warning: nil)
        }
    }

    private var accentSwatchRow: some View {
        HStack(spacing: PanelMetrics.spaceS) {
            ForEach(FlashAccentChoice.allCases, id: \.rawValue) { choice in
                let selected = model.accent == choice.rawValue
                Button {
                    model.setAccent(choice.rawValue)
                } label: {
                    Circle()
                        .fill(themeStore.swatchColor(for: choice))
                        .frame(width: AppearanceControlMetrics.swatchSize, height: AppearanceControlMetrics.swatchSize)
                        .overlay(
                            Circle()
                                .strokeBorder(
                                    selected ? FlashStyle.textPrimary : FlashStyle.strokeControl,
                                    lineWidth: selected
                                        ? AppearanceControlMetrics.swatchStrokeWidth
                                        : PanelMetrics.dividerWidth
                                )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help(choice.displayName)
                .accessibilityIdentifier("flash.settings.accent.\(choice.rawValue)")
                .accessibilityLabel(choice.displayName)
            }
        }
    }

    private var skinToneRow: some View {
        HStack(spacing: PanelMetrics.spaceXS) {
            ForEach(SkinToneOption.all) { option in
                let selected = model.emojiSkinTone == option.value
                Button {
                    model.setEmojiSkinTone(option.value)
                } label: {
                    Text(option.sampleGlyph)
                        .font(EmojiGridMetrics.previewGlyphFont)
                        .frame(
                            width: AppearanceControlMetrics.tonePillSize,
                            height: AppearanceControlMetrics.tonePillSize
                        )
                        .background(
                            RoundedRectangle(cornerRadius: PanelMetrics.controlRadius)
                                .fill(selected ? FlashStyle.fillSelected : FlashStyle.fillControl)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: PanelMetrics.controlRadius)
                                .strokeBorder(
                                    selected ? FlashStyle.accentFill : FlashStyle.strokeControl,
                                    lineWidth: selected
                                        ? AppearanceControlMetrics.swatchStrokeWidth
                                        : PanelMetrics.dividerWidth
                                )
                        )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help(option.title)
                .accessibilityIdentifier("flash.settings.skin-tone.\(option.value)")
                .accessibilityLabel(option.title)
            }
        }
    }
}
