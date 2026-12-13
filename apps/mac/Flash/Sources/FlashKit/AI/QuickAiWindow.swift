import SwiftUI

/// The floating Quick AI window.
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

    var body: some View {
        VStack(spacing: 0) {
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
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onAppear { focus = model.showsCommands ? .commandSearch : .prompt }
        .onChange(of: model.showsCommands) { _, shows in focus = shows ? .commandSearch : .prompt }
        .onChange(of: model.reply?.status) { _, status in
            // A finished reply takes the keys, so ↩ pastes and ⌘C copies it.
            if status == "done" { focus = nil }
        }
        .accessibilityIdentifier("flash.ai.quick")
    }

    // MARK: Prompt

    private var promptBar: some View {
        HStack(alignment: .center, spacing: AiMetrics.spaceSmall) {
            Image(systemName: "sparkles")
                .font(FlashTextStyle.heading)
                .foregroundStyle(FlashStyle.accentText)
            TextField(
                "Ask anything\u{2026} use @clipboard, @selection, @notes, @browser, @screen, @mcp", text: $model.prompt,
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
                ProgressView()
            }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .padding(.vertical, AiMetrics.spaceMedium)
        .background(FlashStyle.bgElevated)
    }

    private var chipsBar: some View {
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            ScrollView(.horizontal, showsIndicators: false) {
                AiContextChips(prompt: model.prompt, hasImage: model.image != nil) { model.toggle($0) }
            }
            AiModelPicker(models: model.ai.usableModels, defaultLabel: model.defaultModelLabel, selection: $model.model)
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
            ScrollView {
                VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                    if let reply = model.reply {
                        if reply.isFailed {
                            Text(reply.error.isEmpty ? "The model could not answer" : reply.error)
                                .font(FlashTextStyle.body)
                                .foregroundStyle(FlashStyle.statusDanger)
                        }
                        if reply.text.isEmpty, reply.isStreaming {
                            Text("Thinking\u{2026}").font(FlashTextStyle.note).foregroundStyle(FlashStyle.textTertiary)
                        }
                        if !reply.pendingToolCalls.isEmpty || !reply.toolEvents.isEmpty {
                            AiToolApprovalView(
                                streamId: reply.streamId,
                                pendingCalls: reply.pendingToolCalls,
                                toolEvents: reply.toolEvents
                            ) { callId, allow in
                                _ = model.approveToolCall(callId: callId, allow: allow)
                            }
                        }
                        AiMarkdownView(text: reply.text)
                        if !reply.contextTags.isEmpty {
                            Text(reply.contextTags.joined(separator: "  "))
                                .font(FlashTextStyle.note)
                                .foregroundStyle(FlashStyle.textTertiary)
                        }
                    } else {
                        Text(
                            "Local models answer for free and privately. Add your own key in Settings > AI for cloud models."
                        )
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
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

    private var historyList: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                if model.history.isEmpty {
                    Text("No past prompts").font(FlashTextStyle.note).foregroundStyle(FlashStyle.textTertiary)
                }
                ForEach(model.history) { item in
                    Button {
                        model.use(item)
                        focus = .prompt
                    } label: {
                        VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                            Text(item.prompt).font(FlashTextStyle.body).lineLimit(AiMetrics.rowTitleLines)
                            Text(item.response).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
                                .lineLimit(AiMetrics.rowTitleLines)
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(AiMetrics.spaceSmall)
                        .background(
                            RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
                                .fill(FlashStyle.bgCard)
                        )
                        .contentShape(Rectangle())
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
                AiPillButton(
                    title: "Stop", symbol: "stop.circle.fill", help: "Stop (Esc)", identifier: "flash.ai.quick.stop"
                ) {
                    model.ai.cancel()
                }
            }
            AiPillButton(
                title: "Copy", symbol: "doc.on.doc", help: "Copy Reply (\u{2318}C)", identifier: "flash.ai.quick.copy"
            ) {
                model.copyReply()
            }
            .disabled(!model.hasReply)
            AiPillButton(
                title: "Paste", symbol: "arrow.turn.down.left", help: "Paste into the App (\u{21A9})",
                identifier: "flash.ai.quick.paste"
            ) { model.pasteReply() }
            .disabled(!model.hasReply || model.isActiveStream)
            AiPillButton(
                title: "Continue in Chat", symbol: "bubble.left.and.text.bubble.right",
                help: "Continue in AI Chat (\u{2318}\u{21A9})",
                identifier: "flash.ai.quick.continue"
            ) { model.continueInChat() }
            .disabled(model.reply == nil)
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.footerHeight)
        .background(FlashStyle.bgElevated)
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
