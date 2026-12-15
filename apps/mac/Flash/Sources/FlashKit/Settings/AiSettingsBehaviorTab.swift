import SwiftUI

/// Tab 3 of Settings > AI: Launcher Quick AI triggers, Selection AI & Chat global hotkeys
/// (with inline clear buttons), AI Chat ergonomics, and MCP Tools auto-surface controls.
struct AiSettingsBehaviorTab: View {
    @Bindable var model: AiSettingsModel
    var settings: SettingsModel?
    let isDark: Bool

    private var surfaceModeOptions: [(value: Bool, title: String)] {
        [(true, "Inline in Launcher"), (false, "Floating Window")]
    }

    private var sendKeyOptions: [(value: Bool, title: String)] {
        [(true, "Enter"), (false, "\u{2318}\u{21A9}")]
    }

    var body: some View {
        launcherIntegrationCard
        shortcutsCard
        chatAndMcpCard
    }

    private var launcherIntegrationCard: some View {
        StitchSectionCard(
            "Launcher Quick AI",
            footer: "Empty query + Tab always opens Clipboard History regardless of Quick AI settings."
        ) {
            StitchToggleRow(
                "Press Tab on Query to Ask AI",
                subtitle: "Off: Tab opens Clipboard History even with typed text",
                isOn: Binding(get: { model.quickAiTab }, set: { model.setQuickAiTab($0) }),
                identifier: "flash.settings.ai.quickAiTab"
            )
            StitchToggleRow(
                "Enable \"? \" Prefix for Instant Quick AI",
                subtitle: "Start any Root Search query with \"? \" to stream an answer immediately",
                isOn: Binding(get: { model.quickPrefixEnabled }, set: { model.setQuickPrefixEnabled($0) }),
                identifier: "flash.settings.ai.quickPrefix"
            )
            StitchSettingRow(
                "Quick AI Surface",
                subtitle: "Show answers inline inside the Launcher or in a floating window",
                compact: true
            ) {
                StitchSegmentedControl(
                    options: surfaceModeOptions,
                    selection: Binding(get: { model.quickInlineMode }, set: { model.setQuickInlineMode($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.ai.quickInlineMode"
                )
            }
        }
    }

    private var shortcutsCard: some View {
        StitchSectionCard(
            "Global Hotkeys & Selection AI",
            footer: "Assign system-wide shortcuts to open Quick AI, AI Chat, or act on selected text in any app."
        ) {
            if let settings {
                hotkeyRow(
                    title: "Selection AI Palette",
                    subtitle: "Open the compact action palette over highlighted text",
                    key: AiBuiltinCommand.selectionPaletteKey,
                    identifier: "flash.settings.ai.hotkey.selectionPalette",
                    settings: settings
                )
                hotkeyRow(
                    title: "AI Quick Fix (Instant Replace)",
                    subtitle: "Fix spelling & grammar and paste back over the selection",
                    key: AiBuiltinCommand.quickFixKey,
                    identifier: "flash.settings.ai.hotkey.quickFix",
                    settings: settings
                )
                hotkeyRow(
                    title: "AI Chat Window",
                    subtitle: "Open or focus the dedicated AI Chat workspace",
                    key: AiBuiltinCommand.chatKey,
                    identifier: "flash.settings.ai.hotkey.chat",
                    settings: settings
                )
                hotkeyRow(
                    title: "Ask AI (Quick AI)",
                    subtitle: "Jump straight into Quick AI from anywhere",
                    key: AiBuiltinCommand.quickAiKey,
                    identifier: "flash.settings.ai.hotkey.quickAi",
                    settings: settings
                )
            }
            StitchToggleRow(
                "Allow Clipboard Fallback for Selection Read",
                subtitle: "Uses a snapshot/restore copy fallback in apps that don't expose Accessibility text",
                isOn: Binding(get: { model.selectionCopyFallback }, set: { model.setSelectionCopyFallback($0) }),
                identifier: "flash.settings.ai.copyFallback"
            )
        }
    }

    private func hotkeyRow(
        title: String, subtitle: String, key: String, identifier: String, settings: SettingsModel
    ) -> some View {
        VStack(alignment: .leading, spacing: OnboardingMetrics.tinyGap) {
            StitchSettingRow(title, subtitle: subtitle, compact: true) {
                StitchRecorderPill(
                    model: settings,
                    control: .hotkey(key),
                    combo: settings.hotkey(for: key),
                    identifier: identifier,
                    isDark: isDark
                )
            }
            ControlNote(error: settings.errors[.hotkey(key)], warning: settings.warnings[.hotkey(key)])
        }
    }

    private var chatAndMcpCard: some View {
        StitchSectionCard(
            "AI Chat & MCP Tools",
            footer: "Mutating or destructive MCP tools always require explicit per-call approval."
        ) {
            StitchToggleRow(
                "Pin AI Chat Window Above Other Apps",
                subtitle: "Off by default so AI Chat behaves like a normal native window",
                isOn: Binding(get: { model.chatPinned }, set: { model.setChatPinned($0) }),
                identifier: "flash.settings.ai.chatPinned"
            )
            StitchSettingRow(
                "Send Message Key",
                subtitle: "Choose Enter (Shift+Enter for newline) or \u{2318}\u{21A9}",
                compact: true
            ) {
                StitchSegmentedControl(
                    options: sendKeyOptions,
                    selection: Binding(get: { model.chatSendOnEnter }, set: { model.setChatSendOnEnter($0) }),
                    isDark: isDark,
                    identifier: "flash.settings.ai.chatSendOnEnter"
                )
            }
            StitchToggleRow(
                "Auto-Surface Connected MCP Tools in AI Chat",
                subtitle: "Offers ACL-allowed MCP Hub tools automatically without typing @mcp",
                isOn: Binding(get: { model.autoMcpTools }, set: { model.setAutoMcpTools($0) }),
                identifier: "flash.settings.ai.autoMcpTools"
            )
            StitchToggleRow(
                "Auto-Allow Read-Only MCP Tools in Active Chat",
                subtitle: "Skips repeated approval prompts for read-only tools during a session",
                isOn: Binding(
                    get: { model.mcpAllowReadonlySession },
                    set: { model.setMcpAllowReadonlySession($0) }),
                identifier: "flash.settings.ai.mcpReadonly"
            )
            if let settings {
                HStack {
                    Spacer(minLength: 0)
                    StitchPillButton(
                        title: "Configure MCP Servers \u{2192}",
                        isDark: isDark,
                        identifier: "flash.settings.ai.openMcp"
                    ) { settings.focus(.mcpHub) }
                }
            }
        }
    }
}
