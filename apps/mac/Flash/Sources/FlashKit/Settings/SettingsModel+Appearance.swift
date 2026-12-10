import FlashCore
import Foundation

extension SettingsModel {
    func reloadUIVisualSettings() {
        appearance = core.stringSetting("ui.appearance") ?? defaultString("ui.appearance")
        windowMode = core.stringSetting("ui.window_mode") ?? defaultString("ui.window_mode")
        let nextTheme = core.stringSetting("ui.theme") ?? defaultString("ui.theme")
        theme = nextTheme.isEmpty ? "default" : nextTheme
        let nextAccent = core.stringSetting("ui.accent") ?? defaultString("ui.accent")
        accent = nextAccent.isEmpty ? "default" : nextAccent
        let nextSize = core.stringSetting("ui.window_size") ?? defaultString("ui.window_size")
        windowSize = nextSize.isEmpty ? "default" : nextSize
        showsSuggestions = core.boolSetting("ui.suggestions") ?? defaultBool("ui.suggestions")
        suggestionCount = core.intSetting("ui.suggestion_count") ?? defaultInt("ui.suggestion_count")
    }

    func reloadEmojiSettings() {
        let nextTone = core.stringSetting("emoji.skin_tone") ?? defaultString("emoji.skin_tone")
        emojiSkinTone = nextTone.isEmpty ? "default" : nextTone
    }

    public func setTheme(_ value: String) {
        write(.theme) { () throws(FlashError) in try core.setSetting("ui.theme", Self.tomlString(value)) }
        theme = value
        onAppearance?(value)
    }

    public func setAccent(_ value: String) {
        write(.accent) { () throws(FlashError) in try core.setSetting("ui.accent", Self.tomlString(value)) }
        accent = value
        onAppearance?(value)
    }

    public func setWindowSize(_ value: String) {
        write(.windowSize) { () throws(FlashError) in try core.setSetting("ui.window_size", Self.tomlString(value)) }
        windowSize = value
        onAppearance?(value)
    }

    public func setEmojiSkinTone(_ value: String) {
        write(.emojiSkinTone) { () throws(FlashError) in
            try core.setSetting("emoji.skin_tone", Self.tomlString(value))
        }
        emojiSkinTone = value
    }
}
