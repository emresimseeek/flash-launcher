import AppKit
import FlashCore
import Foundation
import SwiftUI

/// Compact floating Selection AI Palette view: selection preview strip, ad-hoc instruction input,
/// 1-keystroke presets + recent Translate language pills, live inline Markdown streaming preview,
/// and Replace / Insert Below / Copy / Retry / Continue in Chat actions.
struct AiSelectionPaletteView: View {
    enum Field: Hashable {
        case prompt
        case translateLanguage
    }

    @Bindable var model: AiSelectionPaletteModel
    @FocusState private var focus: Field?
    @State private var hoveredPresetID: String?
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ZStack {
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)
            FlashStyle.settingsWindowFill(dark: isDark)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            VStack(spacing: 0) {
                selectionPreviewStrip
                hairline
                promptHeader
                hairline
                if model.reply != nil {
                    resultPane
                    hairline
                    resultActionBar
                } else {
                    if model.showsTranslateInput {
                        translateInputBar
                        hairline
                    }
                    presetList
                    hairline
                    pickerFooter
                }
            }
        }
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onAppear { focus = .prompt }
        .onChange(of: model.showsTranslateInput) { _, shows in
            focus = shows ? .translateLanguage : .prompt
        }
        .accessibilityIdentifier("flash.ai.selectionPalette")
    }

    private var selectionPreviewStrip: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Image(systemName: "scissors")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.accentText)
            Text(previewMetaText)
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textSecondary)
                .lineLimit(AiMetrics.singleLine)
            Text("\"\(model.selectionPreviewLine)\"")
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textTertiary)
                .lineLimit(AiMetrics.singleLine)
                .truncationMode(.tail)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .padding(.vertical, AiMetrics.spaceSmall)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private var previewMetaText: String {
        let words = model.wordCount == 1 ? "1 word" : "\(model.wordCount) words"
        if model.sourceApp.isEmpty { return words }
        return "\(words) from \(model.sourceApp)"
    }

    private var promptHeader: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Image(systemName: "sparkles")
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.accentText)
            TextField(
                "Type an instruction or pick an action\u{2026}",
                text: $model.customPrompt,
                axis: .vertical
            )
            .lineLimit(AiMetrics.selectionPromptMinLines...AiMetrics.selectionPromptMaxLines)
            .textFieldStyle(.plain)
            .font(FlashTextStyle.body)
            .focused($focus, equals: .prompt)
            .onSubmit { model.submitInput() }
            .onKeyPress(.downArrow) {
                guard model.reply == nil else { return .ignored }
                model.moveSelection(1)
                return .handled
            }
            .onKeyPress(.upArrow) {
                guard model.reply == nil else { return .ignored }
                model.moveSelection(-1)
                return .handled
            }
            .accessibilityIdentifier("flash.ai.selectionPalette.prompt")

            AiModelPicker(
                models: model.ai.usableModels,
                defaultLabel: model.defaultModelLabel,
                defaultProvider: model.ai.effectiveQuickProvider,
                selection: $model.model,
                onManageModels: model.onOpenSettings
            )
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .padding(.vertical, AiMetrics.spaceSmall)
    }

    private var translateInputBar: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Text("Translate to:")
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(FlashStyle.textSecondary)
                ForEach(model.recentTranslateLanguages, id: \.self) { lang in
                    AiPillButton(
                        title: lang, symbol: "globe",
                        identifier: "flash.ai.selectionPalette.lang.\(lang.lowercased())"
                    ) {
                        _ = model.runTranslate(language: lang)
                    }
                }
                Spacer(minLength: 0)
            }
            HStack(spacing: AiMetrics.spaceSmall) {
                TextField("Or type any language (e.g. Japanese, French)\u{2026}", text: $model.translateLanguage)
                    .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                    .focused($focus, equals: .translateLanguage)
                    .onSubmit { _ = model.runTranslate(language: model.translateLanguage) }
                    .accessibilityIdentifier("flash.ai.selectionPalette.translateInput")
                AiPillButton(
                    title: "Translate", symbol: "arrow.right", active: true,
                    identifier: "flash.ai.selectionPalette.translateGo"
                ) {
                    _ = model.runTranslate(language: model.translateLanguage)
                }
            }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .padding(.vertical, AiMetrics.spaceSmall)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private var presetList: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(Array(model.filteredPresets.enumerated()), id: \.element.id) { index, preset in
                    presetRow(preset, index: index)
                }
                if model.filteredPresets.isEmpty {
                    HStack(spacing: AiMetrics.spaceSmall) {
                        Image(systemName: "return")
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(FlashStyle.accentText)
                        Text("Press \u{21A9} to run \"\(model.customPrompt)\" on the selection")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textSecondary)
                    }
                    .padding(AiMetrics.spaceSmall)
                }
            }
            .padding(AiMetrics.spaceSmall)
        }
        .frame(maxHeight: AiMetrics.selectionListMaxHeight)
        .accessibilityIdentifier("flash.ai.selectionPalette.presets")
    }

    private func presetRow(_ preset: AiCommand, index: Int) -> some View {
        let selected = model.selectedPreset?.id == preset.id
        let hovered = hoveredPresetID == preset.id
        let shape = RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
        return HStack(spacing: AiMetrics.spaceSmall) {
            Button {
                model.selectedPresetID = preset.id
                model.triggerPreset(preset)
            } label: {
                HStack(spacing: AiMetrics.spaceSmall) {
                    if index < 9 {
                        Text("\(index + 1)")
                            .font(AiMetrics.keycapFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .frame(width: AiMetrics.selectionKeyBadgeWidth)
                    }
                    Image(systemName: CommandSymbols.byIconKey[preset.icon] ?? "wand.and.sparkles")
                        .font(FlashTextStyle.captionMedium)
                        .foregroundStyle(FlashStyle.accentText)
                    Text(preset.title)
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(AiMetrics.singleLine)
                    if !preset.isBuiltin {
                        Text("Custom")
                            .font(AiMetrics.microPillFont)
                            .foregroundStyle(FlashStyle.textTertiary)
                            .padding(.horizontal, AiMetrics.microPillPadH)
                            .padding(.vertical, AiMetrics.microPillPadV)
                            .background(Capsule().fill(AiMetrics.neutralBadgeFill(dark: isDark)))
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())

            if preset.id == AiBuiltinCommand.translate {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    ForEach(model.recentTranslateLanguages, id: \.self) { lang in
                        Button {
                            _ = model.runTranslate(language: lang)
                        } label: {
                            Text(lang)
                                .font(AiMetrics.microPillFont)
                                .foregroundStyle(FlashStyle.accentText)
                                .padding(.horizontal, AiMetrics.microPillPadH)
                                .padding(.vertical, AiMetrics.microPillPadV)
                                .background(
                                    Capsule().fill(AiMetrics.accentBadgeFill(dark: isDark))
                                )
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                    }
                }
            }
        }
        .padding(.horizontal, AiMetrics.spaceSmall)
        .frame(height: AiMetrics.selectionPresetRowHeight)
        .background(
            shape.fill(
                selected
                    ? FlashStyle.fillSelected
                    : (hovered ? FlashStyle.fillHover : FlashStyle.clear))
        )
        .onHover { inside in
            hoveredPresetID = inside ? preset.id : (hoveredPresetID == preset.id ? nil : hoveredPresetID)
        }
        .accessibilityIdentifier("flash.ai.selectionPalette.preset.\(preset.id)")
    }

    private var resultPane: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                    if let reply = model.reply {
                        if reply.isFailed {
                            Text(reply.error.isEmpty ? "The model could not answer" : reply.error)
                                .font(FlashTextStyle.body)
                                .foregroundStyle(FlashStyle.statusDanger)
                        }
                        if reply.text.isEmpty && reply.isStreaming {
                            AiStreamingPulseView(label: "Working on selection\u{2026}")
                        }
                        if !reply.text.isEmpty {
                            AiMarkdownView(text: reply.text)
                        }
                    }
                    FlashStyle.clear.frame(height: AiMetrics.dividerWidth).id(ResultAnchor.bottom)
                }
                .padding(AiMetrics.spaceMedium)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(maxHeight: AiMetrics.selectionResultMaxHeight)
            .onChange(of: model.replyText) { _, _ in
                proxy.scrollTo(ResultAnchor.bottom, anchor: .bottom)
            }
        }
        .accessibilityIdentifier("flash.ai.selectionPalette.result")
    }

    private enum ResultAnchor: Hashable { case bottom }

    private var pickerFooter: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            if let status = model.statusText ?? model.ai.errorText {
                Text(status)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(AiMetrics.singleLine)
            } else {
                Text("\u{21A9} Run  \u{00B7}  \u{2191}\u{2193} Navigate  \u{00B7}  Esc Close")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.inlineFooterHeight)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private var resultActionBar: some View {
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            AiPillButton(
                title: "", symbol: "chevron.left", help: "Back to Presets (Esc)",
                identifier: "flash.ai.selectionPalette.back"
            ) { model.backToPresets() }

            if model.isActiveStream {
                AiPillButton(
                    title: "Stop", symbol: "stop.circle.fill",
                    identifier: "flash.ai.selectionPalette.stop"
                ) { _ = model.cancelOrClose() }
            }

            Spacer(minLength: 0)

            AiPillButton(
                title: "Retry", symbol: "arrow.clockwise",
                help: "Retry (\u{2318}R)", identifier: "flash.ai.selectionPalette.retry"
            ) { _ = model.retry() }

            AiPillButton(
                title: model.isCopied ? "Copied" : "Copy",
                symbol: model.isCopied ? "checkmark" : "doc.on.doc",
                help: "Copy (\u{2318}C)", identifier: "flash.ai.selectionPalette.copy"
            ) { model.copyResult() }
            .disabled(!model.hasReply)

            AiPillButton(
                title: "Insert Below", symbol: "text.insert",
                help: "Insert Below (\u{21E7}\u{21A9})", identifier: "flash.ai.selectionPalette.insertBelow"
            ) { model.insertBelowSelection() }
            .disabled(!model.hasReply || model.isActiveStream)

            AiPillButton(
                title: "Chat", symbol: "bubble.left.and.text.bubble.right",
                help: "Continue in Chat (\u{2318}\u{21A9})", identifier: "flash.ai.selectionPalette.chat"
            ) { model.continueInChat() }
            .disabled(model.reply == nil)

            AiPillButton(
                title: "Replace", symbol: "arrow.turn.down.left", active: true,
                help: "Replace Selection (\u{21A9})", identifier: "flash.ai.selectionPalette.replace"
            ) { model.replaceSelection() }
            .disabled(!model.hasReply || model.isActiveStream)
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.footerHeight)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private var hairline: some View {
        Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
    }

    private var shortcuts: some View {
        ZStack {
            Button("") { model.replaceSelection() }
                .keyboardShortcut(.return, modifiers: [])
                .disabled(model.reply == nil || !model.hasReply || model.isActiveStream)
            Button("") { model.insertBelowSelection() }
                .keyboardShortcut(.return, modifiers: .shift)
                .disabled(model.reply == nil || !model.hasReply || model.isActiveStream)
            Button("") { model.continueInChat() }
                .keyboardShortcut(.return, modifiers: .command)
                .disabled(model.reply == nil)
            Button("") { _ = model.retry() }
                .keyboardShortcut("r", modifiers: .command)
                .disabled(model.lastAction == nil)
            Button("") { model.copyResult() }
                .keyboardShortcut("c", modifiers: [.command, .shift])
                .disabled(!model.hasReply)
        }
        .opacity(AiMetrics.hidden)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// Owns the floating System-Wide Selection AI Palette window while it is open.
@MainActor
public final class AiSelectionPaletteController {
    private let hosted: HostedWindowController
    private let ai: AiController

    public private(set) var model: AiSelectionPaletteModel?
    public var isOpen: Bool { hosted.isOpen }
    public var window: NSWindow? { hosted.window }

    public var onReplace: (@MainActor (_ text: String, _ bundleID: String?) -> Void)?
    public var onInsertBelow: (@MainActor (_ original: String, _ insertion: String, _ bundleID: String?) -> Void)?
    public var onContinueInChat: (@MainActor (AiChat) -> Void)?
    public var onOpenSettings: (@MainActor () -> Void)?

    public var orderFront: @MainActor (NSWindow) -> Void {
        get { hosted.orderFront }
        set { hosted.orderFront = newValue }
    }

    public init(
        ai: AiController, activator: AppActivator, scheduler: Scheduler, probe: TimingProbe?, registry: HostedWindows
    ) {
        self.ai = ai
        hosted = HostedWindowController(
            spec: HostedWindowSpec(
                title: "Selection AI",
                identifier: "flash.ai.selectionPalette",
                size: NSSize(width: AiMetrics.selectionPaletteWidth, height: AiMetrics.selectionPaletteMaxHeight),
                autosaveName: nil,
                minSize: NSSize(width: AiMetrics.selectionPaletteWidth, height: AiMetrics.selectionPaletteMinHeight),
                unifiedToolbar: false,
                cornerRadius: SettingsSidebarMetrics.windowCornerRadius,
                contentIgnoresSafeArea: true
            ),
            activator: activator, scheduler: scheduler, probe: probe, registry: registry)
        hosted.onClose = { [weak self] in self?.model = nil }
        hosted.onCancel = { [weak self] in self?.model?.cancelOrClose() ?? false }
    }

    @discardableResult
    public func show(
        selection: String, sourceApp: String = "", targetBundleID: String? = nil, anchorNearCursor: Bool = true
    ) -> AiSelectionPaletteModel {
        ai.ensureLoaded()
        let active = AiSelectionPaletteModel(
            ai: ai, selection: selection, sourceApp: sourceApp, targetBundleID: targetBundleID)
        active.onReplace = { [weak self] text, bundleID in
            self?.close()
            self?.onReplace?(text, bundleID)
        }
        active.onInsertBelow = { [weak self] original, insertion, bundleID in
            self?.close()
            self?.onInsertBelow?(original, insertion, bundleID)
        }
        active.onContinueInChat = { [weak self] chat in
            self?.close()
            self?.onContinueInChat?(chat)
        }
        active.onClose = { [weak self] in self?.close() }
        active.onOpenSettings = { [weak self] in self?.onOpenSettings?() }
        model = active
        hosted.show(AiSelectionPaletteView(model: active), model: active)
        if let window = hosted.window {
            window.level = .floating
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            if anchorNearCursor {
                positionNearCursor(window)
            }
        }
        return active
    }

    public func close() {
        hosted.close()
        model = nil
    }

    private func positionNearCursor(_ window: NSWindow) {
        let mouse = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { $0.frame.contains(mouse) } ?? NSScreen.main
        guard let visible = screen?.visibleFrame else { return }
        let size = window.frame.size
        let margin = AiMetrics.paletteScreenMargin
        var x = mouse.x - size.width / AiMetrics.halfDivisor
        var y = mouse.y - size.height - AiMetrics.paletteAnchorOffsetY
        x = min(max(x, visible.minX + margin), visible.maxX - size.width - margin)
        y = min(max(y, visible.minY + margin), visible.maxY - size.height - margin)
        window.setFrameOrigin(NSPoint(x: x.rounded(), y: y.rounded()))
    }
}
