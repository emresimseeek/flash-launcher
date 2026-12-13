import SwiftUI

/// The floating AI Chat window: chats on the left, the open conversation on the right.
///
/// `⌘N` new chat, `⌘F` search chats, `↩` send, `Esc` stops a running reply or closes.
struct AiChatView: View {
    enum Field: Hashable {
        case search
        case composer
        case rename
    }

    @Bindable var model: AiChatModel
    @FocusState private var focus: Field?

    var body: some View {
        HStack(spacing: 0) {
            sidebar
                .frame(width: AiMetrics.sidebarWidth)
                .background(FlashStyle.bgSidebar)
            Rectangle().fill(FlashStyle.strokeDivider).frame(width: AiMetrics.dividerWidth)
            conversation
        }
        .background(FlashStyle.bgWindow)
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onAppear { focus = .composer }
        .accessibilityIdentifier("flash.ai.chat")
    }

    // MARK: Sidebar

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceSmall) {
                AiPillButton(
                    title: "New Chat", symbol: "square.and.pencil", help: "New Chat (\u{2318}N)",
                    identifier: "flash.ai.chat.new"
                ) {
                    model.newChat()
                    focus = .composer
                }
                Spacer(minLength: 0)
                AiPillButton(
                    title: "", symbol: "archivebox", active: model.showsArchived, help: "Show Archived",
                    identifier: "flash.ai.chat.archived"
                ) { model.showsArchived.toggle() }
            }
            HStack(spacing: AiMetrics.spaceSmall) {
                Image(systemName: "magnifyingglass").foregroundStyle(FlashStyle.textTertiary)
                TextField("Search chats", text: $model.query)
                    .textFieldStyle(.plain)
                    .font(FlashTextStyle.body)
                    .focused($focus, equals: .search)
                    .accessibilityIdentifier("flash.ai.chat.search")
            }
            .padding(.horizontal, AiMetrics.spaceSmall)
            .frame(height: AiMetrics.searchFieldHeight)
            .background(
                RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous).fill(FlashStyle.fillField))
            ScrollView {
                VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                    if !model.pinnedChats.isEmpty {
                        sectionLabel("Pinned")
                        ForEach(model.pinnedChats) { chatRow($0) }
                    }
                    if !model.recentChats.isEmpty {
                        sectionLabel(model.showsArchived ? "Archived" : "Recent")
                        ForEach(model.recentChats) { chatRow($0) }
                    }
                    if model.chats.isEmpty {
                        Text(model.query.isEmpty ? "No chats yet" : "No chat matches")
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                    }
                }
            }
        }
        .padding(AiMetrics.spaceMedium)
    }

    private func sectionLabel(_ title: String) -> some View {
        Text(title)
            .font(FlashTextStyle.captionMedium)
            .foregroundStyle(FlashStyle.textTertiary)
            .padding(.top, AiMetrics.spaceSmall)
    }

    @ViewBuilder
    private func chatRow(_ chat: AiChat) -> some View {
        let selected = model.selectedChatID == chat.id
        if model.renamingChatID == chat.id {
            TextField("Chat title", text: $model.renameText)
                .textFieldStyle(StitchInputFieldStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                .focused($focus, equals: .rename)
                .onSubmit { model.commitRename() }
                .onAppear { focus = .rename }
                .accessibilityIdentifier("flash.ai.chat.rename")
        } else {
            Button {
                model.select(chat.id)
                focus = .composer
            } label: {
                HStack(spacing: AiMetrics.spaceSmall) {
                    if chat.pinned {
                        Image(systemName: "pin").font(FlashTextStyle.badge).foregroundStyle(FlashStyle.accentText)
                    }
                    Text(chat.title)
                        .font(FlashTextStyle.body)
                        .lineLimit(AiMetrics.rowTitleLines)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, AiMetrics.spaceSmall)
                .frame(height: AiMetrics.pillHeight)
                .background(
                    RoundedRectangle(cornerRadius: AiMetrics.pillRadius, style: .continuous)
                        .fill(selected ? FlashStyle.fillSelected : FlashStyle.clear)
                )
                .contentShape(Rectangle())
            }
            .buttonStyle(StitchPlainButtonStyle())
            .contextMenu {
                Button("Rename") { model.beginRename(chat) }
                Button(chat.pinned ? "Unpin" : "Pin") { model.togglePin(chat) }
                Button(chat.archived ? "Unarchive" : "Archive") { model.toggleArchive(chat) }
                Divider()
                Button("Delete", role: .destructive) { model.delete(chat) }
            }
            .accessibilityIdentifier("flash.ai.chat.row.\(chat.id)")
        }
    }

    // MARK: Conversation

    private var conversation: some View {
        VStack(spacing: 0) {
            header
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
            messageList
            Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
            composer
        }
    }

    private var header: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Text(model.chat?.title ?? "New Chat")
                .font(FlashTextStyle.settingsSection)
                .lineLimit(AiMetrics.singleLine)
            Spacer(minLength: 0)
            AiModelPicker(models: model.ai.usableModels, defaultLabel: model.defaultModelLabel, selection: $model.model)
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.toolbarHeight)
        .background(FlashStyle.bgElevated)
    }

    private var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                VStack(alignment: .leading, spacing: AiMetrics.spaceMedium) {
                    if model.messages.isEmpty, model.liveReply == nil {
                        Text(
                            "Ask anything. Attach @clipboard, @selection, @notes, @calendar, @files, @browser, @screen or @mcp."
                        )
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                    }
                    ForEach(model.messages) { message in
                        bubble(text: message.content, isUser: message.isUser, tags: message.contextTags)
                    }
                    if let live = model.liveReply {
                        if !live.pendingToolCalls.isEmpty || !live.toolEvents.isEmpty {
                            AiToolApprovalView(
                                streamId: live.streamId,
                                pendingCalls: live.pendingToolCalls,
                                toolEvents: live.toolEvents
                            ) { callId, allow in
                                _ = model.approveToolCall(callId: callId, allow: allow)
                            }
                        }
                        if !live.text.isEmpty || live.isStreaming {
                            bubble(text: live.text.isEmpty ? "Thinking\u{2026}" : live.text, isUser: false, tags: [])
                        }
                    }
                    if let failed = failedReply {
                        Text(failed).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                    }
                    FlashStyle.clear.frame(height: AiMetrics.dividerWidth).id(BottomAnchor.bottom)
                }
                .frame(maxWidth: AiMetrics.contentMaxWidth)
                .frame(maxWidth: .infinity)
                .padding(AiMetrics.spaceLarge)
            }
            .onChange(of: model.liveReply?.text) { _, _ in proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom) }
            .onChange(of: model.liveReply?.pendingToolCalls.count) { _, _ in
                proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
            }
            .onChange(of: model.messages.count) { _, _ in proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom) }
        }
        .accessibilityIdentifier("flash.ai.chat.messages")
    }

    private enum BottomAnchor: Hashable { case bottom }

    private var failedReply: String? {
        let stream = model.ai.stream
        guard stream.mode == "chat", stream.chatId == model.selectedChatID, stream.isFailed else { return nil }
        return stream.error.isEmpty ? "The model could not answer" : stream.error
    }

    private func bubble(text: String, isUser: Bool, tags: [String]) -> some View {
        HStack(spacing: 0) {
            if isUser { Spacer(minLength: AiMetrics.bubbleInset) }
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                if isUser {
                    Text(text).font(FlashTextStyle.body).textSelection(.enabled)
                } else {
                    AiMarkdownView(text: text)
                }
                if !tags.isEmpty {
                    Text(tags.joined(separator: "  ")).font(FlashTextStyle.note).foregroundStyle(
                        FlashStyle.textTertiary)
                }
            }
            .padding(AiMetrics.spaceSmall)
            .background(
                RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
                    .fill(isUser ? FlashStyle.fillSelected : FlashStyle.bgCard))
            if !isUser { Spacer(minLength: AiMetrics.bubbleInset) }
        }
    }

    private var composer: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            ScrollView(.horizontal, showsIndicators: false) {
                AiContextChips(prompt: model.composer, hasImage: model.image != nil) { model.toggle($0) }
            }
            HStack(alignment: .bottom, spacing: AiMetrics.spaceSmall) {
                TextField("Message Flash AI", text: $model.composer, axis: .vertical)
                    .lineLimit(AiMetrics.promptMinLines...AiMetrics.composerMaxLines)
                    .textFieldStyle(StitchInputFieldStyle(isDark: FlashThemeStore.shared.isDarkTheme))
                    .focused($focus, equals: .composer)
                    .onSubmit { model.send() }
                    .onChange(of: model.composer) { _, _ in model.composerChanged() }
                    .accessibilityIdentifier("flash.ai.chat.composer")
                AiPillButton(title: "", symbol: "mic", help: "Dictate", identifier: "flash.ai.chat.dictate") {
                    model.onDictate?()
                }
                if model.liveReply != nil {
                    AiPillButton(
                        title: "Stop", symbol: "stop.circle.fill", help: "Stop (Esc)", identifier: "flash.ai.chat.stop"
                    ) {
                        model.stop()
                    }
                } else {
                    AiPillButton(
                        title: "Send", symbol: "arrow.up.circle.fill", help: "Send (\u{21A9})",
                        identifier: "flash.ai.chat.send"
                    ) {
                        model.send()
                    }
                }
            }
            if let status = model.statusText ?? model.ai.errorText {
                Text(status).font(FlashTextStyle.note).foregroundStyle(FlashStyle.textSecondary)
            }
        }
        .padding(AiMetrics.spaceMedium)
        .background(FlashStyle.bgElevated)
    }

    // MARK: Keys

    private var shortcuts: some View {
        ZStack {
            Button("") {
                model.newChat()
                focus = .composer
            }
            .keyboardShortcut("n", modifiers: .command)
            Button("") { focus = .search }
                .keyboardShortcut("f", modifiers: .command)
        }
        .opacity(AiMetrics.hidden)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
