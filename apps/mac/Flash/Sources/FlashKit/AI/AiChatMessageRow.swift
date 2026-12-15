import SwiftUI

/// Renders one persisted user turn inside AI Chat with attachment chips, `@context` pills,
/// inline Edit & Resend editor, and hover Copy / Edit / Delete actions.
struct AiChatUserMessageView: View {
    @Bindable var model: AiChatModel
    let message: AiMessage
    @State private var hovered = false
    @State private var copied = false
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.bubbleRadius, style: .continuous)
        let isEditing = model.editingMessageID == message.id
        HStack(spacing: 0) {
            Spacer(minLength: AiMetrics.bubbleInset)
            VStack(alignment: .trailing, spacing: AiMetrics.spaceExtraSmall) {
                if !message.attachments.isEmpty || !message.contextTags.isEmpty {
                    attachmentAndTagStrip
                }

                if isEditing {
                    editBubble(shape: shape)
                } else {
                    Text(message.content)
                        .font(FlashTextStyle.body)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .textSelection(.enabled)
                        .padding(.horizontal, AiMetrics.bubblePadH)
                        .padding(.vertical, AiMetrics.bubblePadV)
                        .background(
                            shape
                                .fill(AiMetrics.userBubbleFill(dark: isDark))
                                .overlay(
                                    shape.strokeBorder(
                                        AiMetrics.userBubbleBorder(dark: isDark),
                                        lineWidth: AiMetrics.dividerWidth))
                        )
                        .frame(maxWidth: AiMetrics.bubbleMaxWidth, alignment: .trailing)

                    userHoverBar
                        .opacity(hovered || copied ? AiMetrics.visible : AiMetrics.hidden)
                }
            }
        }
        .onHover { hovered = $0 }
        .accessibilityIdentifier("flash.ai.chat.userMsg.\(message.id)")
    }

    private var attachmentAndTagStrip: some View {
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            ForEach(message.attachments) { att in
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    Image(systemName: attachmentSymbol(att.kind)).font(FlashTextStyle.badge)
                    Text(att.label.isEmpty ? att.kind : att.label).font(AiMetrics.microPillFont)
                }
                .foregroundStyle(FlashStyle.textSecondary)
                .padding(.horizontal, AiMetrics.microPillPadH)
                .padding(.vertical, AiMetrics.microPillPadV)
                .background(
                    Capsule()
                        .fill(AiMetrics.neutralBadgeFill(dark: isDark))
                        .overlay(
                            Capsule().strokeBorder(
                                AiMetrics.neutralBadgeBorder(dark: isDark), lineWidth: AiMetrics.dividerWidth))
                )
            }
            ForEach(message.contextTags, id: \.self) { tag in
                Text(tag)
                    .font(AiMetrics.microPillFont)
                    .foregroundStyle(FlashStyle.accentText)
                    .padding(.horizontal, AiMetrics.microPillPadH)
                    .padding(.vertical, AiMetrics.microPillPadV)
                    .background(
                        RoundedRectangle(cornerRadius: AiMetrics.microPillRadius, style: .continuous)
                            .fill(AiMetrics.accentBadgeFill(dark: isDark))
                            .overlay(
                                RoundedRectangle(cornerRadius: AiMetrics.microPillRadius, style: .continuous)
                                    .strokeBorder(
                                        AiMetrics.accentBadgeBorder(dark: isDark), lineWidth: AiMetrics.dividerWidth))
                    )
            }
        }
    }

    private func editBubble(shape: RoundedRectangle) -> some View {
        VStack(alignment: .trailing, spacing: AiMetrics.spaceSmall) {
            TextField("Edit message\u{2026}", text: $model.editDraftText, axis: .vertical)
                .lineLimit(AiMetrics.chatEditMinLines...AiMetrics.chatEditMaxLines)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .padding(.horizontal, AiMetrics.bubblePadH)
                .padding(.vertical, AiMetrics.bubblePadV)
                .background(
                    shape
                        .fill(AiMetrics.composerSurfaceFill(dark: isDark))
                        .overlay(
                            shape.strokeBorder(
                                FlashStyle.accentFill, lineWidth: AiMetrics.dividerWidth))
                )
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                AiPillButton(title: "Cancel", symbol: "xmark") { model.cancelEditMessage() }
                AiPillButton(
                    title: "Save & Resend", symbol: "arrow.up.circle.fill", active: true,
                    identifier: "flash.ai.chat.editCommit"
                ) { model.commitEditMessage() }
            }
        }
        .frame(maxWidth: AiMetrics.bubbleMaxWidth, alignment: .trailing)
    }

    private var userHoverBar: some View {
        HStack(spacing: AiMetrics.hoverBarSpacing) {
            hoverActionButton(
                title: "Edit", symbol: "pencil", help: "Edit & Resend",
                identifier: "flash.ai.chat.edit.\(message.id)"
            ) { model.beginEditMessage(message) }
            .disabled(model.liveReply != nil)

            hoverActionButton(
                title: copied ? "Copied" : "Copy", symbol: copied ? "checkmark" : "doc.on.doc",
                help: "Copy Message", tint: copied ? FlashStyle.statusSuccess : nil
            ) {
                AiMarkdownView.copy(message.content)
                copied = true
                Task { @MainActor in
                    try? await Task.sleep(for: AiMetrics.copyResetDelay)
                    copied = false
                }
            }

            hoverActionButton(title: "", symbol: "trash", help: "Delete Message") {
                model.deleteMessage(message)
            }
        }
    }

    private func attachmentSymbol(_ kind: String) -> String {
        switch kind {
        case "image": "photo"
        case "note": "note.text"
        case "file": "doc.text"
        default: "paperclip"
        }
    }
}

/// Renders one assistant reply (persisted or live-streaming) with collapsible persisted MCP tool
/// pills, full Markdown rendering, and a hover action bar (Copy, Paste, Regenerate, Retry with
/// Model, Save to Notes, Delete).
struct AiChatAssistantMessageView: View {
    @Bindable var model: AiChatModel
    let id: String
    let message: AiMessage?
    let text: String
    let modelName: String
    let toolEvents: [AiToolEvent]
    let isStreaming: Bool
    @State private var hovered = false
    @State private var copied = false
    @State private var savedNote = false
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceSmall) {
                ZStack {
                    Circle()
                        .fill(FlashIconTone.magenta.swiftUIGradient)
                        .overlay(
                            Circle().strokeBorder(
                                AiMetrics.jewelRimBorder,
                                lineWidth: AiMetrics.dividerWidth))
                    Image(systemName: "sparkles")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashIconTone.glyphSwiftUIColor)
                }
                .frame(width: AiMetrics.avatarSize, height: AiMetrics.avatarSize)

                Text(modelName.isEmpty ? "Flash AI" : modelName)
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(FlashStyle.textSecondary)

                if isStreaming {
                    AiStreamingPulseView()
                }
                Spacer(minLength: 0)
            }

            if !toolEvents.isEmpty {
                AiToolEventsView(toolEvents: toolEvents)
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
            }

            if text.isEmpty && isStreaming {
                AiStreamingPulseView(label: "Thinking\u{2026}")
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
            } else {
                AiMarkdownView(text: text)
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
            }

            if !text.isEmpty, !isStreaming {
                assistantHoverBar
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
                    .opacity(hovered || copied || savedNote ? AiMetrics.visible : AiMetrics.hidden)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onHover { hovered = $0 }
        .accessibilityIdentifier("flash.ai.chat.assistantMsg.\(id)")
    }

    private var assistantHoverBar: some View {
        HStack(spacing: AiMetrics.hoverBarSpacing) {
            hoverActionButton(
                title: copied ? "Copied" : "Copy", symbol: copied ? "checkmark" : "doc.on.doc",
                help: "Copy Markdown", tint: copied ? FlashStyle.statusSuccess : nil,
                identifier: "flash.ai.chat.copy.\(id)"
            ) {
                AiMarkdownView.copy(text)
                copied = true
                Task { @MainActor in
                    try? await Task.sleep(for: AiMetrics.copyResetDelay)
                    copied = false
                }
            }

            hoverActionButton(
                title: "Paste", symbol: "arrow.turn.down.left", help: "Paste to Last App",
                identifier: "flash.ai.chat.paste.\(id)"
            ) { model.pasteMessageToLastApp(text) }

            hoverActionButton(
                title: "Regenerate", symbol: "arrow.clockwise", help: "Regenerate Reply",
                identifier: "flash.ai.chat.regenerate.\(id)"
            ) { model.regenerate() }
            .disabled(model.liveReply != nil)

            if !model.ai.usableModels.isEmpty {
                retryWithModelMenu
            }

            if let message {
                hoverActionButton(
                    title: savedNote ? "Saved" : "Save to Notes",
                    symbol: savedNote ? "checkmark" : "note.text.badge.plus",
                    help: "Save Reply to Flash Notes",
                    tint: savedNote ? FlashStyle.statusSuccess : nil,
                    identifier: "flash.ai.chat.saveNote.\(id)"
                ) {
                    model.saveMessageToNotes(message)
                    savedNote = true
                    Task { @MainActor in
                        try? await Task.sleep(for: AiMetrics.copyResetDelay)
                        savedNote = false
                    }
                }

                hoverActionButton(title: "", symbol: "trash", help: "Delete Reply") {
                    model.deleteMessage(message)
                }
            }
        }
    }

    private var retryWithModelMenu: some View {
        Menu {
            ForEach(model.ai.usableModels, id: \.key) { candidate in
                Button("\(candidate.name) (\(AiProviderID.displayName(candidate.providerID)))") {
                    model.regenerate(provider: candidate.providerID, model: candidate.id)
                }
            }
        } label: {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: "arrow.triangle.2.circlepath").font(FlashTextStyle.badge)
                Text("Retry with Model").font(FlashTextStyle.badge)
            }
            .foregroundStyle(FlashStyle.textSecondary)
            .padding(.horizontal, AiMetrics.microPillPadH)
            .padding(.vertical, AiMetrics.microPillPadV)
            .background(Capsule().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .disabled(model.liveReply != nil)
        .help("Retry with Another Model")
        .accessibilityIdentifier("flash.ai.chat.retryModel.\(id)")
    }
}

@MainActor
private func hoverActionButton(
    title: String, symbol: String, help: String, tint: Color? = nil, identifier: String = "",
    action: @escaping () -> Void
) -> some View {
    let isDark = FlashThemeStore.shared.isDarkTheme
    return Button(action: action) {
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            Image(systemName: symbol).font(FlashTextStyle.badge)
            if !title.isEmpty {
                Text(title).font(FlashTextStyle.badge)
            }
        }
        .foregroundStyle(tint ?? FlashStyle.textSecondary)
        .padding(.horizontal, AiMetrics.microPillPadH)
        .padding(.vertical, AiMetrics.microPillPadV)
        .background(Capsule().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
    }
    .buttonStyle(StitchPlainButtonStyle())
    .help(help)
    .accessibilityIdentifier(identifier)
}
