import SwiftUI

/// The floating Liquid Glass AI Chat window: inset floating glass sidebar on the left, spacious
/// cardless assistant Markdown conversation on the right, and a floating glass bottom composer bar.
///
/// `⌘N` new chat, `⌘F` search chats, `↩` send, `Esc` stops a running reply or closes.
struct AiChatView: View {
    enum Field: Hashable {
        case search
        case composer
        case rename
    }

    private struct StarterPrompt: Identifiable {
        let id: String
        let title: String
        let subtitle: String
        let symbol: String
        let tone: FlashIconTone
        let prompt: String
    }

    private static let starterPrompts: [StarterPrompt] = [
        StarterPrompt(
            id: "clipboard", title: "Summarize clipboard", subtitle: "Distill copied text into key bullets",
            symbol: "doc.on.clipboard", tone: .indigo, prompt: "Summarize @clipboard into concise key points"),
        StarterPrompt(
            id: "screen", title: "Explain my screen", subtitle: "Analyze what is currently visible",
            symbol: "camera.viewfinder", tone: .coral, prompt: "Explain what is on @screen"),
        StarterPrompt(
            id: "selection", title: "Review selected code", subtitle: "Spot bugs, edge cases, and polish",
            symbol: "chevron.left.forwardslash.chevron.right", tone: .teal,
            prompt: "Review @selection for bugs and clarity"),
        StarterPrompt(
            id: "mcp", title: "Query workspace tools", subtitle: "Ask connected MCP servers",
            symbol: "server.rack", tone: .violet, prompt: "Inspect my workspace using @mcp"),
    ]

    @Bindable var model: AiChatModel
    @FocusState private var focus: Field?
    @State private var hoveredChatID: String?
    @State private var hoveredReplyID: String?
    @State private var copiedReplyID: String?
    @State private var hoveredStarterID: String?

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ZStack {
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)
            FlashStyle.settingsWindowFill(dark: isDark)
                .ignoresSafeArea()
                .allowsHitTesting(false)

            HStack(spacing: 0) {
                sidebar
                    .padding([.top, .leading, .bottom], SettingsSidebarMetrics.inset)
                conversation
            }
            .ignoresSafeArea()
        }
        .scrollEdgeEffectHidden()
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onAppear { focus = .composer }
        .accessibilityIdentifier("flash.ai.chat")
    }

    // MARK: Inset Floating Liquid Glass Sidebar

    private var sidebar: some View {
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.radius, style: .continuous)
        return VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            FlashStyle.clear.frame(height: SettingsSidebarMetrics.trafficLightClearance)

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
            .padding(.horizontal, SettingsSidebarMetrics.padH)

            searchField
                .padding(.horizontal, SettingsSidebarMetrics.padH)

            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: SettingsSidebarMetrics.rowGap) {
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
                            .padding(.horizontal, AiMetrics.spaceSmall)
                            .padding(.top, AiMetrics.spaceSmall)
                    }
                }
                .padding(.horizontal, SettingsSidebarMetrics.padH)
                .padding(.bottom, SettingsSidebarMetrics.bottomPad)
            }
        }
        .frame(width: AiMetrics.sidebarWidth)
        .frame(maxHeight: .infinity, alignment: .top)
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.settingsSidebarRim(dark: isDark), lineWidth: AiMetrics.dividerWidth))
        .background(AiGlassBackdrop(cornerRadius: SettingsSidebarMetrics.radius, isDark: isDark, isSidebar: true))
    }

    private var searchField: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
        return HStack(spacing: AiMetrics.spaceSmall) {
            Image(systemName: "magnifyingglass")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
            TextField("Search chats", text: $model.query)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .focused($focus, equals: .search)
                .accessibilityIdentifier("flash.ai.chat.search")
            if !model.query.isEmpty {
                Button {
                    model.query = ""
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .accessibilityLabel("Clear Search")
            }
        }
        .padding(.horizontal, AiMetrics.spaceSmall)
        .frame(height: AiMetrics.searchFieldHeight)
        .background(shape.fill(FlashStyle.fillField))
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
    }

    private func sectionLabel(_ title: String) -> some View {
        Text(title)
            .font(FlashTextStyle.captionMedium)
            .foregroundStyle(FlashStyle.textTertiary)
            .padding(.horizontal, AiMetrics.spaceSmall)
            .padding(.top, AiMetrics.spaceSmall)
    }

    @ViewBuilder
    private func chatRow(_ chat: AiChat) -> some View {
        let selected = model.selectedChatID == chat.id
        let hovered = hoveredChatID == chat.id
        let shape = RoundedRectangle(cornerRadius: SettingsSidebarMetrics.rowRadius, style: .continuous)
        if model.renamingChatID == chat.id {
            TextField("Chat title", text: $model.renameText)
                .textFieldStyle(StitchInputFieldStyle(isDark: isDark))
                .focused($focus, equals: .rename)
                .onSubmit { model.commitRename() }
                .onAppear { focus = .rename }
                .accessibilityIdentifier("flash.ai.chat.rename")
        } else {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Button {
                    model.select(chat.id)
                    focus = .composer
                } label: {
                    HStack(spacing: AiMetrics.spaceSmall) {
                        if chat.pinned {
                            Image(systemName: "pin.fill")
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        VStack(alignment: .leading, spacing: AiMetrics.dividerWidth) {
                            Text(chat.title)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .lineLimit(AiMetrics.rowTitleLines)
                            if !chat.model.isEmpty {
                                Text(chat.model)
                                    .font(FlashTextStyle.settingsCaption)
                                    .foregroundStyle(FlashStyle.textTertiary)
                                    .lineLimit(AiMetrics.singleLine)
                            }
                        }
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())

                if hovered || selected {
                    Button {
                        model.togglePin(chat)
                    } label: {
                        Image(systemName: chat.pinned ? "pin.slash" : "pin")
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(width: AiMetrics.sidebarRowActionSize, height: AiMetrics.sidebarRowActionSize)
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help(chat.pinned ? "Unpin" : "Pin")

                    Menu {
                        Button("Rename") { model.beginRename(chat) }
                        Button(chat.pinned ? "Unpin" : "Pin") { model.togglePin(chat) }
                        Button(chat.archived ? "Unarchive" : "Archive") { model.toggleArchive(chat) }
                        Divider()
                        Button("Delete", role: .destructive) { model.delete(chat) }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(FlashTextStyle.badge)
                            .foregroundStyle(FlashStyle.textSecondary)
                            .frame(width: AiMetrics.sidebarRowActionSize, height: AiMetrics.sidebarRowActionSize)
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                }
            }
            .padding(.horizontal, SettingsSidebarMetrics.rowPadH)
            .frame(height: AiMetrics.sidebarRowHeight)
            .background(
                shape.fill(
                    selected
                        ? FlashStyle.settingsSidebarSelection(dark: isDark)
                        : (hovered ? FlashStyle.settingsSidebarHover(dark: isDark) : FlashStyle.clear))
            )
            .contentShape(shape)
            .onHover { isInside in
                hoveredChatID = isInside ? chat.id : (hoveredChatID == chat.id ? nil : hoveredChatID)
            }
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

    // MARK: Conversation Pane

    private var conversation: some View {
        VStack(spacing: 0) {
            header
            messageList
            floatingComposer
                .padding(.horizontal, AiMetrics.spaceMedium)
                .padding(.bottom, AiMetrics.spaceMedium)
                .padding(.top, AiMetrics.spaceExtraSmall)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var header: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Text(model.chat?.title ?? "New Chat")
                .font(FlashTextStyle.settingsSection)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(AiMetrics.singleLine)
            if model.liveReply != nil {
                AiStreamingPulseView()
            }
            Spacer(minLength: 0)
            if let chat = model.chat, !chat.model.isEmpty {
                Text(chat.model)
                    .font(AiMetrics.microPillFont)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .padding(.horizontal, AiMetrics.microPillPadH)
                    .padding(.vertical, AiMetrics.microPillPadV)
                    .background(Capsule().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
            }
        }
        .padding(.horizontal, AiMetrics.spaceLarge)
        .frame(height: SettingsSidebarMetrics.detailHeaderHeight)
    }

    private var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: AiMetrics.spaceLarge) {
                    if model.messages.isEmpty, model.liveReply == nil {
                        emptyStateView
                    }
                    ForEach(model.messages) { message in
                        if message.isUser {
                            userBubble(text: message.content, tags: message.contextTags)
                        } else {
                            assistantReply(
                                id: message.id,
                                text: message.content,
                                modelName: message.model.isEmpty ? model.defaultModelLabel : message.model,
                                isStreaming: false)
                        }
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
                            assistantReply(
                                id: "live-\(live.streamId)",
                                text: live.text,
                                modelName: live.model.isEmpty ? model.defaultModelLabel : live.model,
                                isStreaming: live.isStreaming)
                        }
                    }
                    if let failed = failedReply {
                        Text(failed).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                    }
                    FlashStyle.clear.frame(height: AiMetrics.dividerWidth).id(BottomAnchor.bottom)
                }
                .frame(maxWidth: AiMetrics.contentMaxWidth)
                .frame(maxWidth: .infinity)
                .padding(.horizontal, AiMetrics.spaceLarge)
                .padding(.vertical, AiMetrics.spaceMedium)
            }
            .onChange(of: model.liveReply?.text) { _, _ in proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom) }
            .onChange(of: model.liveReply?.pendingToolCalls.count) { _, _ in
                proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
            }
            .onChange(of: model.messages.count) { _, _ in proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom) }
        }
        .clipped()
        .accessibilityIdentifier("flash.ai.chat.messages")
    }

    private enum BottomAnchor: Hashable { case bottom }

    private var emptyStateView: some View {
        VStack(spacing: AiMetrics.spaceLarge) {
            VStack(spacing: AiMetrics.spaceSmall) {
                FlashSquircleIcon(
                    systemName: "sparkles", tone: .magenta,
                    size: AiMetrics.heroIconSize, cornerRadius: AiMetrics.heroIconRadius)
                Text("What can Flash help with?")
                    .font(FlashTextStyle.heading)
                    .foregroundStyle(FlashStyle.textPrimary)
                Text("Ask local CLI agents, local models, or cloud models with @context attachments.")
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
            }

            let columns = Array(
                repeating: GridItem(.flexible(), spacing: AiMetrics.spaceSmall),
                count: AiMetrics.starterColumnsCount)
            LazyVGrid(columns: columns, spacing: AiMetrics.spaceSmall) {
                ForEach(Self.starterPrompts) { starter in
                    starterCard(starter)
                }
            }
            .frame(maxWidth: AiMetrics.starterMaxWidth)
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, AiMetrics.spaceLarge)
    }

    private func starterCard(_ starter: StarterPrompt) -> some View {
        let hovered = hoveredStarterID == starter.id
        let shape = RoundedRectangle(cornerRadius: AiMetrics.starterCardRadius, style: .continuous)
        return Button {
            model.composer = starter.prompt
            focus = .composer
        } label: {
            HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                FlashSquircleIcon(
                    systemName: starter.symbol, tone: starter.tone,
                    size: SettingsMetrics.rowIconBox, cornerRadius: SettingsMetrics.keycapRadius)
                VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                    Text(starter.title)
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(AiMetrics.singleLine)
                    Text(starter.subtitle)
                        .font(FlashTextStyle.settingsCaption)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(AiMetrics.singleLine)
                }
                Spacer(minLength: 0)
            }
            .padding(.horizontal, AiMetrics.starterCardPadH)
            .padding(.vertical, AiMetrics.starterCardPadV)
            .background(
                shape
                    .fill(AiMetrics.starterCardFill(hovered: hovered, dark: isDark))
                    .overlay(
                        shape.strokeBorder(
                            AiMetrics.starterCardBorder(hovered: hovered, dark: isDark),
                            lineWidth: AiMetrics.dividerWidth))
            )
            .contentShape(shape)
        }
        .buttonStyle(StitchPlainButtonStyle())
        .onHover { inside in
            hoveredStarterID = inside ? starter.id : (hoveredStarterID == starter.id ? nil : hoveredStarterID)
        }
    }

    private var failedReply: String? {
        let stream = model.ai.stream
        guard stream.mode == "chat", stream.chatId == model.selectedChatID, stream.isFailed else { return nil }
        return stream.error.isEmpty ? "The model could not answer" : stream.error
    }

    // MARK: Message Views

    private func userBubble(text: String, tags: [String]) -> some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.bubbleRadius, style: .continuous)
        return HStack(spacing: 0) {
            Spacer(minLength: AiMetrics.bubbleInset)
            VStack(alignment: .trailing, spacing: AiMetrics.spaceExtraSmall) {
                if !tags.isEmpty {
                    HStack(spacing: AiMetrics.spaceExtraSmall) {
                        ForEach(tags, id: \.self) { tag in
                            Text(tag)
                                .font(AiMetrics.microPillFont)
                                .foregroundStyle(FlashStyle.accentText)
                                .padding(.horizontal, AiMetrics.microPillPadH)
                                .padding(.vertical, AiMetrics.microPillPadV)
                                .background(
                                    RoundedRectangle(cornerRadius: AiMetrics.microPillRadius, style: .continuous)
                                        .fill(AiMetrics.chipFill(active: true, dark: isDark))
                                )
                        }
                    }
                }
                Text(text)
                    .font(FlashTextStyle.body)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .textSelection(.enabled)
                    .padding(.horizontal, AiMetrics.spaceMedium)
                    .padding(.vertical, AiMetrics.spaceSmall)
                    .frame(maxWidth: AiMetrics.bubbleMaxWidth, alignment: .leading)
                    .background(
                        shape
                            .fill(AiMetrics.userBubbleFill(dark: isDark))
                            .overlay(
                                shape.strokeBorder(
                                    AiMetrics.userBubbleBorder(dark: isDark),
                                    lineWidth: AiMetrics.dividerWidth))
                    )
            }
        }
    }

    private func assistantReply(id: String, text: String, modelName: String, isStreaming: Bool) -> some View {
        let hovered = hoveredReplyID == id
        let isCopied = copiedReplyID == id
        return VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceSmall) {
                ZStack {
                    Circle().fill(AiMetrics.avatarFill(dark: isDark))
                    Image(systemName: "sparkles")
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.accentText)
                }
                .frame(width: AiMetrics.avatarSize, height: AiMetrics.avatarSize)

                Text(modelName.isEmpty ? "Flash AI" : modelName)
                    .font(FlashTextStyle.captionMedium)
                    .foregroundStyle(FlashStyle.textSecondary)

                if isStreaming {
                    AiStreamingPulseView()
                }
                Spacer(minLength: 0)

                if !text.isEmpty, !isStreaming {
                    Button {
                        AiMarkdownView.copy(text)
                        copiedReplyID = id
                        Task { @MainActor in
                            try? await Task.sleep(for: AiMetrics.copyResetDelay)
                            if copiedReplyID == id { copiedReplyID = nil }
                        }
                    } label: {
                        HStack(spacing: AiMetrics.spaceExtraSmall) {
                            Image(systemName: isCopied ? "checkmark" : "doc.on.doc")
                                .font(FlashTextStyle.badge)
                            Text(isCopied ? "Copied" : "Copy Reply")
                                .font(FlashTextStyle.badge)
                        }
                        .foregroundStyle(isCopied ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                        .padding(.horizontal, AiMetrics.microPillPadH)
                        .padding(.vertical, AiMetrics.microPillPadV)
                        .background(Capsule().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .opacity(hovered || isCopied ? AiMetrics.visible : AiMetrics.hidden)
                }
            }

            if text.isEmpty && isStreaming {
                AiStreamingPulseView(label: "Thinking\u{2026}")
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
            } else {
                AiMarkdownView(text: text)
                    .padding(.leading, AiMetrics.avatarSize + AiMetrics.spaceSmall)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .onHover { inside in
            hoveredReplyID = inside ? id : (hoveredReplyID == id ? nil : hoveredReplyID)
        }
    }

    // MARK: Floating Bottom Glass Composer

    private var floatingComposer: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.composerRadius, style: .continuous)
        let canSend = !model.composer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    AiContextChips(prompt: model.composer, hasImage: model.image != nil) { model.toggle($0) }
                    if model.image != nil {
                        Button {
                            model.image = nil
                        } label: {
                            HStack(spacing: AiMetrics.spaceExtraSmall) {
                                Image(systemName: "photo").font(FlashTextStyle.badge)
                                Text("Screen attached").font(AiMetrics.microPillFont)
                                Image(systemName: "xmark").font(FlashTextStyle.badge)
                            }
                            .foregroundStyle(FlashStyle.accentText)
                            .padding(.horizontal, AiMetrics.microPillPadH)
                            .frame(height: AiMetrics.pillHeight)
                            .background(Capsule().fill(AiMetrics.chipFill(active: true, dark: isDark)))
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                    }
                }
                .padding(.trailing, AiMetrics.chipFadeTrailingInset)
            }
            .mask(AiMetrics.chipTrailingFadeMask)

            TextField("Message Flash AI\u{2026}", text: $model.composer, axis: .vertical)
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.composerMaxLines)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .focused($focus, equals: .composer)
                .onSubmit { model.send() }
                .onChange(of: model.composer) { _, _ in model.composerChanged() }
                .accessibilityIdentifier("flash.ai.chat.composer")

            HStack(spacing: AiMetrics.spaceSmall) {
                AiModelPicker(
                    models: model.ai.usableModels,
                    defaultLabel: model.defaultModelLabel,
                    defaultProvider: model.chat?.provider ?? model.ai.defaultProvider,
                    selection: $model.model)
                Spacer(minLength: 0)
                if let status = model.statusText ?? model.ai.errorText {
                    Text(status)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .lineLimit(AiMetrics.singleLine)
                }
                Button {
                    model.onDictate?()
                } label: {
                    Image(systemName: "mic")
                        .font(FlashTextStyle.captionMedium)
                        .foregroundStyle(FlashStyle.textSecondary)
                        .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                        .background(Circle().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Dictate")
                .accessibilityIdentifier("flash.ai.chat.dictate")

                if model.liveReply != nil {
                    Button {
                        model.stop()
                    } label: {
                        Image(systemName: "stop.fill")
                            .font(FlashTextStyle.captionMedium)
                            .foregroundStyle(FlashStyle.accentOnFill)
                            .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                            .background(Circle().fill(FlashStyle.statusDanger))
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .help("Stop (Esc)")
                    .accessibilityIdentifier("flash.ai.chat.stop")
                } else {
                    Button {
                        model.send()
                    } label: {
                        Image(systemName: "arrow.up")
                            .font(FlashTextStyle.captionMedium)
                            .foregroundStyle(canSend ? FlashStyle.accentOnFill : FlashStyle.textTertiary)
                            .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                            .background(
                                Circle().fill(
                                    canSend ? FlashStyle.accentFill : AiMetrics.quietSurfaceFill(dark: isDark))
                            )
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .disabled(!canSend)
                    .help("Send (\u{21A9})")
                    .accessibilityIdentifier("flash.ai.chat.send")
                }
            }
        }
        .padding(.horizontal, AiMetrics.composerPadH)
        .padding(.vertical, AiMetrics.composerPadV)
        .frame(maxWidth: AiMetrics.contentMaxWidth)
        .background(AiGlassBackdrop(cornerRadius: AiMetrics.composerRadius, isDark: isDark))
        .clipShape(shape)
        .overlay(shape.strokeBorder(AiMetrics.composerBorder(dark: isDark), lineWidth: AiMetrics.dividerWidth))
        .shadow(
            color: AiMetrics.composerShadow(dark: isDark),
            radius: AiMetrics.composerShadowRadius,
            y: AiMetrics.composerShadowY)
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
