import SwiftUI

/// The floating Liquid Glass Quick AI window.
///
/// `↩` asks (in the prompt) or pastes the reply into the app in front (once it is done),
/// `⌘C` copies the reply, `⌘↩` continues in AI Chat, `⌘Y` shows past prompts, `⌘K` opens
/// AI Commands, `Esc` stops a running reply or closes.
struct QuickAiView: View {
    enum Field: Hashable {
        case prompt
        case commandSearch
        case commandArgument
    }

    @Bindable var model: QuickAiModel
    @FocusState private var focus: Field?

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
                FlashStyle.clear.frame(height: AiMetrics.quickTopClearance)
                promptBar
                hairline
                chipsBar
                hairline
                if model.showsCommands {
                    AiCommandsView(model: model, focus: $focus)
                } else if model.showsHistory {
                    historyList
                } else {
                    replyPane
                }
                hairline
                footer
            }
            .ignoresSafeArea()
        }
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onAppear { focus = model.showsCommands ? .commandSearch : .prompt }
        .onChange(of: model.showsCommands) { _, shows in focus = shows ? .commandSearch : .prompt }
        .accessibilityIdentifier("flash.ai.quick")
    }

    // MARK: Prompt

    private var promptBar: some View {
        HStack(alignment: .center, spacing: AiMetrics.spaceSmall) {
            ZStack {
                Circle().fill(AiMetrics.avatarFill(dark: isDark))
                Image(systemName: "sparkles")
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(FlashStyle.accentText)
            }
            .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)

            TextField(
                "Ask anything\u{2026} use @clipboard, @selection, @window, @notes, @screen, @mcp", text: $model.prompt,
                axis: .vertical
            )
            .lineLimit(AiMetrics.promptMinLines...AiMetrics.promptMaxLines)
            .textFieldStyle(.plain)
            .font(FlashTextStyle.heading)
            .focused($focus, equals: .prompt)
            .onSubmit { model.submit() }
            .onChange(of: model.prompt) { _, _ in model.promptChanged() }
            .accessibilityIdentifier("flash.ai.quick.prompt")

            if model.isStreaming {
                AiStreamingPulseView()
            }
        }
        .padding(.horizontal, AiMetrics.spaceLarge)
        .padding(.vertical, AiMetrics.spaceMedium)
    }

    private var chipsBar: some View {
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            ScrollView(.horizontal, showsIndicators: false) {
                AiContextChips(prompt: model.prompt, hasImage: model.image != nil) { model.toggle($0) }
                    .padding(.trailing, AiMetrics.chipFadeTrailingInset)
            }
            .mask(AiMetrics.chipTrailingFadeMask)
            AiModelPicker(
                models: model.ai.usableModels,
                defaultLabel: model.defaultModelLabel,
                defaultProvider: model.ai.effectiveQuickProvider,
                selection: $model.model)
            AiPillButton(
                title: "", symbol: "mic", help: "Dictate to AI", identifier: "flash.ai.quick.dictate"
            ) { model.onDictate?() }
            AiPillButton(
                title: "", symbol: "clock.arrow.circlepath", active: model.showsHistory,
                help: "Prompt History (\u{2318}Y)",
                identifier: "flash.ai.quick.history"
            ) { model.toggleHistory() }
            AiPillButton(
                title: "", symbol: "wand.and.sparkles", active: model.showsCommands, help: "AI Commands (\u{2318}K)",
                identifier: "flash.ai.quick.commands"
            ) { model.toggleCommands() }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .padding(.vertical, AiMetrics.spaceSmall)
    }

    // MARK: Reply

    private var replyPane: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: AiMetrics.spaceMedium) {
                    if let reply = model.reply {
                        if reply.isFailed {
                            Text(reply.error.isEmpty ? "The model could not answer" : reply.error)
                                .font(FlashTextStyle.body)
                                .foregroundStyle(FlashStyle.statusDanger)
                        }
                        if reply.text.isEmpty, reply.isStreaming {
                            AiStreamingPulseView(label: "Thinking\u{2026}")
                        }
                        if !reply.pendingToolCalls.isEmpty || !reply.toolEvents.isEmpty {
                            AiToolApprovalView(
                                streamId: reply.streamId,
                                pendingCalls: reply.pendingToolCalls,
                                toolEvents: reply.toolEvents
                            ) { callId, allow, allowReadOnly in
                                _ = model.approveToolCall(
                                    callId: callId, allow: allow, allowReadOnlySession: allowReadOnly)
                            }
                        }
                        if !reply.text.isEmpty {
                            AiMarkdownView(text: reply.text)
                        }
                        if !reply.contextTags.isEmpty {
                            HStack(spacing: AiMetrics.spaceExtraSmall) {
                                ForEach(reply.contextTags, id: \.self) { tag in
                                    Text(tag)
                                        .font(AiMetrics.microPillFont)
                                        .foregroundStyle(FlashStyle.accentText)
                                        .padding(.horizontal, AiMetrics.microPillPadH)
                                        .padding(.vertical, AiMetrics.microPillPadV)
                                        .background(
                                            RoundedRectangle(
                                                cornerRadius: AiMetrics.microPillRadius, style: .continuous
                                            )
                                            .fill(AiMetrics.chipFill(active: true, dark: isDark))
                                        )
                                }
                            }
                        }
                    } else {
                        quickEmptyState
                    }
                    FlashStyle.clear.frame(height: AiMetrics.dividerWidth).id(ReplyAnchor.bottom)
                }
                .padding(AiMetrics.spaceLarge)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .onChange(of: model.replyText) { _, _ in proxy.scrollTo(ReplyAnchor.bottom, anchor: .bottom) }
        }
        .accessibilityIdentifier("flash.ai.quick.reply")
    }

    private enum ReplyAnchor: Hashable { case bottom }

    private static let quickStarters: [(title: String, symbol: String, prompt: String)] = [
        ("Summarize @clipboard", "doc.on.clipboard", "Summarize @clipboard in 3 bullet points"),
        ("Review @selection", "selection.pin.in.out", "Review @selection for clarity and bugs"),
        ("Explain @window", "macwindow", "What am I looking at in @window?"),
        ("Search @notes", "note.text", "Find relevant info from @notes"),
    ]

    private var quickEmptyState: some View {
        let columns = Array(
            repeating: GridItem(.flexible(), spacing: AiMetrics.spaceSmall),
            count: AiMetrics.quickStarterColumns)
        return VStack(alignment: .leading, spacing: AiMetrics.spaceMedium) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                Text("Ask Quick AI")
                    .font(FlashTextStyle.subheading)
                    .foregroundStyle(FlashStyle.textPrimary)
                Text(
                    "Type a prompt, pick a quick starter below, or press \u{2318}K for presets. Typing a follow-up keeps focus ready."
                )
                .font(FlashTextStyle.note)
                .foregroundStyle(FlashStyle.textTertiary)
            }
            LazyVGrid(columns: columns, spacing: AiMetrics.spaceSmall) {
                ForEach(Self.quickStarters, id: \.title) { starter in
                    let shape = RoundedRectangle(cornerRadius: AiMetrics.starterCardRadius, style: .continuous)
                    Button {
                        model.prompt = starter.prompt
                        focus = .prompt
                    } label: {
                        HStack(spacing: AiMetrics.spaceSmall) {
                            Image(systemName: starter.symbol)
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                            Text(starter.title)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .lineLimit(AiMetrics.singleLine)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, AiMetrics.starterCardPadH)
                        .padding(.vertical, AiMetrics.starterCardPadV)
                        .background(
                            shape.fill(AiMetrics.starterCardFill(hovered: false, dark: isDark))
                                .overlay(
                                    shape.strokeBorder(
                                        AiMetrics.starterCardBorder(hovered: false, dark: isDark),
                                        lineWidth: AiMetrics.dividerWidth))
                        )
                        .contentShape(shape)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                }
            }
        }
    }

    private var historyList: some View {
        ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                if model.history.isEmpty {
                    Text("No past prompts").font(FlashTextStyle.note).foregroundStyle(FlashStyle.textTertiary)
                }
                ForEach(model.history) { item in
                    let shape = RoundedRectangle(cornerRadius: AiMetrics.starterCardRadius, style: .continuous)
                    Button {
                        model.use(item)
                        focus = .prompt
                    } label: {
                        VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                            Text(item.prompt)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .lineLimit(AiMetrics.rowTitleLines)
                            Text(item.response)
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textSecondary)
                                .lineLimit(AiMetrics.rowTitleLines)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, AiMetrics.starterCardPadH)
                        .padding(.vertical, AiMetrics.starterCardPadV)
                        .background(
                            shape
                                .fill(AiMetrics.starterCardFill(hovered: false, dark: isDark))
                                .overlay(
                                    shape.strokeBorder(
                                        AiMetrics.starterCardBorder(hovered: false, dark: isDark),
                                        lineWidth: AiMetrics.dividerWidth))
                        )
                        .contentShape(shape)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                }
                if !model.history.isEmpty {
                    AiPillButton(title: "Clear History", symbol: "trash", identifier: "flash.ai.quick.clearHistory") {
                        model.clearHistory()
                    }
                }
            }
            .padding(AiMetrics.spaceMedium)
        }
        .accessibilityIdentifier("flash.ai.quick.historyList")
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            if let status = model.statusText ?? model.ai.errorText {
                Text(status)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(AiMetrics.singleLine)
            }
            Spacer(minLength: 0)
            if model.isActiveStream {
                quickFooterPill(
                    title: "Stop", keycap: "Esc", symbol: "stop.circle.fill",
                    identifier: "flash.ai.quick.stop", isDisabled: false
                ) { model.ai.cancel() }
            }
            quickFooterPill(
                title: "Copy", keycap: "\u{2318}C", symbol: "doc.on.doc",
                identifier: "flash.ai.quick.copy", isDisabled: !model.hasReply
            ) { model.copyReply() }
            quickFooterPill(
                title: "Paste", keycap: "\u{21A9}", symbol: "arrow.turn.down.left",
                identifier: "flash.ai.quick.paste", isDisabled: !model.hasReply || model.isActiveStream
            ) { model.pasteReply() }
            quickFooterPill(
                title: "Chat", keycap: "\u{2318}\u{21A9}", symbol: "bubble.left.and.text.bubble.right",
                identifier: "flash.ai.quick.continue", isDisabled: model.reply == nil
            ) { model.continueInChat() }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.footerHeight)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private func quickFooterPill(
        title: String, keycap: String, symbol: String, identifier: String, isDisabled: Bool,
        action: @escaping () -> Void
    ) -> some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.pillRadius, style: .continuous)
        return Button(action: action) {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: symbol).font(FlashTextStyle.badge)
                Text(title).font(FlashTextStyle.onboardingCaption)
                Text(keycap)
                    .font(AiMetrics.keycapFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                    .padding(.horizontal, AiMetrics.microPillPadH)
                    .padding(.vertical, AiMetrics.microPillPadV)
                    .background(
                        RoundedRectangle(cornerRadius: AiMetrics.microPillRadius, style: .continuous)
                            .fill(AiMetrics.quietSurfaceFill(dark: isDark))
                    )
            }
            .foregroundStyle(isDisabled ? FlashStyle.textTertiary : FlashStyle.textPrimary)
            .padding(.horizontal, AiMetrics.pillPadH)
            .frame(height: AiMetrics.pillHeight)
            .background(shape.fill(AiMetrics.chipFill(active: false, dark: isDark)))
            .overlay(
                shape.strokeBorder(
                    AiMetrics.chipBorder(active: false, dark: isDark),
                    lineWidth: AiMetrics.dividerWidth))
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(isDisabled)
        .accessibilityIdentifier(identifier)
    }

    private var hairline: some View {
        Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
    }

    // MARK: Keys

    private var shortcuts: some View {
        ZStack {
            Button("") { model.continueInChat() }
                .keyboardShortcut(.return, modifiers: .command)
            Button("") { model.pasteReply() }
                .keyboardShortcut(.return, modifiers: [])
                .disabled(focus != nil || !model.hasReply || model.isActiveStream)
            Button("") { model.copyReply() }
                .keyboardShortcut("c", modifiers: [.command, .shift])
                .disabled(!model.hasReply)
            Button("") { model.copyReply() }
                .keyboardShortcut("c", modifiers: .command)
                .disabled(focus != nil || !model.hasReply)
            Button("") { model.toggleHistory() }
                .keyboardShortcut("y", modifiers: .command)
            Button("") { model.toggleCommands() }
                .keyboardShortcut("k", modifiers: .command)
            Button("") { focus = .prompt }
                .keyboardShortcut("l", modifiers: .command)
        }
        .opacity(AiMetrics.hidden)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
