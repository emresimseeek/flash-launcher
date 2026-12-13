import SwiftUI

/// Flash AI Chat — shadcn AI Elements–inspired minimal obsidian interface:
/// seamless 1px-divided sidebar on the left, centered reading column with compact neutral
/// hug-content user bubbles & cardless Markdown replies, and a clean distraction-free prompt
/// composer with a `+` context attachment menu.
///
/// `⌘N` new thread, `⌘F` search threads, `↩` send, `Esc` stops a running reply or closes.
struct AiChatView: View {
    enum Field: Hashable {
        case search
        case composer
        case rename
    }

    private struct StarterPrompt: Identifiable {
        let id: String
        let title: String
        let symbol: String
        let tone: FlashIconTone
        let prompt: String
    }

    private static let starterPrompts: [StarterPrompt] = [
        StarterPrompt(
            id: "clipboard", title: "Summarize @clipboard",
            symbol: "doc.on.clipboard", tone: .amber, prompt: "Summarize @clipboard into concise key points"),
        StarterPrompt(
            id: "screen", title: "Explain @screen",
            symbol: "camera.viewfinder", tone: .sky, prompt: "Explain what is on @screen"),
        StarterPrompt(
            id: "selection", title: "Review @selection",
            symbol: "chevron.left.forwardslash.chevron.right", tone: .violet,
            prompt: "Review @selection for bugs and clarity"),
        StarterPrompt(
            id: "mcp", title: "Query @mcp tools",
            symbol: "server.rack", tone: .emerald, prompt: "Inspect my workspace using @mcp"),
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

            HStack(spacing: 0) {
                sidebar
                Rectangle()
                    .fill(FlashStyle.strokeDivider)
                    .frame(width: AiMetrics.dividerWidth)
                    .ignoresSafeArea()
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

    // MARK: Seamless Flat Sidebar

    private var sidebar: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            FlashStyle.clear.frame(height: SettingsSidebarMetrics.trafficLightClearance)

            HStack(spacing: AiMetrics.spaceExtraSmall) {
                AiPillButton(
                    title: "New Thread", symbol: "square.and.pencil",
                    help: "New Thread (\u{2318}N)",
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
                        Text(model.query.isEmpty ? "No threads yet" : "No matching threads")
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
        .background(AiMetrics.sidebarSurfaceFill(dark: isDark))
    }

    private var searchField: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
        return HStack(spacing: AiMetrics.spaceSmall) {
            Image(systemName: "magnifyingglass")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
            TextField("Search threads", text: $model.query)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.settingsRow)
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
        .background(shape.fill(AiMetrics.quietSurfaceFill(dark: isDark)))
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
    }

    private func sectionLabel(_ title: String) -> some View {
        Text(title)
            .font(FlashTextStyle.settingsCaption)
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
            TextField("Thread title", text: $model.renameText)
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
                        if selected {
                            Capsule()
                                .fill(FlashStyle.accentFill)
                                .frame(width: AiMetrics.activeBarWidth, height: AiMetrics.activeBarHeight)
                        }
                        if chat.pinned {
                            Image(systemName: "pin.fill")
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                        }
                        Text(chat.title)
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(selected ? FlashStyle.textPrimary : FlashStyle.textSecondary)
                            .lineLimit(AiMetrics.rowTitleLines)
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(StitchPlainButtonStyle())

                if hovered || selected {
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
                        ? AiMetrics.selectedThreadFill(dark: isDark)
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
            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(height: AiMetrics.dividerWidth)
            messageList
            floatingComposer
                .padding(.horizontal, AiMetrics.spaceLarge)
                .padding(.bottom, AiMetrics.spaceLarge)
                .padding(.top, AiMetrics.spaceSmall)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var header: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Text(model.chat?.title ?? "New Thread")
                .font(FlashTextStyle.settingsRow)
                .foregroundStyle(FlashStyle.textPrimary)
                .lineLimit(AiMetrics.singleLine)
            if model.liveReply != nil {
                AiStreamingPulseView()
            }
            Spacer(minLength: 0)
            if let chat = model.chat, !chat.model.isEmpty {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    Image(systemName: AiProviderID.symbolName(chat.provider))
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashStyle.accentText)
                    Text(chat.model)
                        .font(AiMetrics.microPillFont)
                        .foregroundStyle(FlashStyle.textPrimary)
                }
                .padding(.horizontal, AiMetrics.microPillPadH)
                .padding(.vertical, AiMetrics.microPillPadV)
                .background(
                    Capsule()
                        .fill(AiMetrics.neutralBadgeFill(dark: isDark))
                        .overlay(
                            Capsule().strokeBorder(
                                AiMetrics.neutralBadgeBorder(dark: isDark),
                                lineWidth: AiMetrics.dividerWidth))
                )
            }
            Button {
                model.newChat()
                focus = .composer
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                    .background(Circle().fill(AiMetrics.quietSurfaceFill(dark: isDark)))
            }
            .buttonStyle(StitchPlainButtonStyle())
            .help("New Thread (\u{2318}N)")
        }
        .padding(.horizontal, AiMetrics.spaceLarge)
        .frame(height: SettingsSidebarMetrics.detailHeaderHeight)
    }

    private var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: AiMetrics.messageSpacing) {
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
                .padding(.vertical, AiMetrics.spaceLarge)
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
        let iconShape = RoundedRectangle(cornerRadius: AiMetrics.heroIconRadius, style: .continuous)
        return VStack(spacing: AiMetrics.spaceLarge) {
            VStack(spacing: AiMetrics.spaceSmall) {
                ZStack {
                    iconShape
                        .fill(FlashIconTone.magenta.swiftUIGradient)
                        .overlay(
                            iconShape.strokeBorder(
                                AiMetrics.jewelRimBorder,
                                lineWidth: AiMetrics.dividerWidth))
                    Image(systemName: "sparkles")
                        .font(FlashTextStyle.settingsSection)
                        .foregroundStyle(FlashIconTone.glyphSwiftUIColor)
                }
                .frame(width: AiMetrics.heroIconSize, height: AiMetrics.heroIconSize)
                .shadow(
                    color: AiMetrics.heroGlowColor(dark: isDark),
                    radius: AiMetrics.heroGlowRadius,
                    y: AiMetrics.heroGlowY)

                Text("What should we work on?")
                    .font(FlashTextStyle.heading)
                    .foregroundStyle(FlashStyle.textPrimary)
                Text("Ask your local CLI agents, local models, or cloud keys. Press + to attach context.")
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
        .padding(.top, AiMetrics.emptyStateTopPad)
    }

    private func starterCard(_ starter: StarterPrompt) -> some View {
        let hovered = hoveredStarterID == starter.id
        let shape = RoundedRectangle(cornerRadius: AiMetrics.starterCardRadius, style: .continuous)
        let iconShape = RoundedRectangle(cornerRadius: AiMetrics.starterIconRadius, style: .continuous)
        return Button {
            model.composer = starter.prompt
            focus = .composer
        } label: {
            HStack(spacing: AiMetrics.spaceSmall) {
                ZStack {
                    iconShape
                        .fill(starter.tone.swiftUIGradient)
                        .overlay(
                            iconShape.strokeBorder(
                                AiMetrics.jewelRimBorder,
                                lineWidth: AiMetrics.dividerWidth))
                    Image(systemName: starter.symbol)
                        .font(FlashTextStyle.badge)
                        .foregroundStyle(FlashIconTone.glyphSwiftUIColor)
                }
                .frame(width: AiMetrics.starterIconSize, height: AiMetrics.starterIconSize)

                Text(starter.title)
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(AiMetrics.singleLine)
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
                                        .fill(AiMetrics.accentBadgeFill(dark: isDark))
                                        .overlay(
                                            RoundedRectangle(
                                                cornerRadius: AiMetrics.microPillRadius, style: .continuous
                                            )
                                            .strokeBorder(
                                                AiMetrics.accentBadgeBorder(dark: isDark),
                                                lineWidth: AiMetrics.dividerWidth))
                                )
                        }
                    }
                }
                Text(text)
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
            }
        }
    }

    private func assistantReply(id: String, text: String, modelName: String, isStreaming: Bool) -> some View {
        let hovered = hoveredReplyID == id
        let isCopied = copiedReplyID == id
        return VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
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
                            Text(isCopied ? "Copied" : "Copy")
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

    // MARK: Shadcn Prompt Input Composer

    private var activeContextTags: [AiContextTag] {
        var tags = AiContextTag.mentioned(in: model.composer)
        if model.image != nil, !tags.contains(.screen) {
            tags.append(.screen)
        }
        return tags
    }

    private var floatingComposer: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.composerRadius, style: .continuous)
        let canSend = !model.composer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        let attached = activeContextTags
        return VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            if !attached.isEmpty {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    ForEach(attached) { tag in
                        Button {
                            if tag == .screen, model.image != nil {
                                model.image = nil
                            }
                            if AiContextTag.mentioned(in: model.composer).contains(tag) {
                                model.toggle(tag)
                            }
                        } label: {
                            HStack(spacing: AiMetrics.spaceExtraSmall) {
                                Image(systemName: tag.symbol).font(FlashTextStyle.badge)
                                Text(tag.rawValue).font(AiMetrics.microPillFont)
                                Image(systemName: "xmark").font(FlashTextStyle.badge)
                            }
                            .foregroundStyle(FlashStyle.accentText)
                            .padding(.horizontal, AiMetrics.microPillPadH)
                            .padding(.vertical, AiMetrics.microPillPadV)
                            .background(
                                Capsule()
                                    .fill(AiMetrics.accentBadgeFill(dark: isDark))
                                    .overlay(
                                        Capsule().strokeBorder(
                                            AiMetrics.accentBadgeBorder(dark: isDark),
                                            lineWidth: AiMetrics.dividerWidth))
                            )
                        }
                        .buttonStyle(StitchPlainButtonStyle())
                        .accessibilityIdentifier("flash.ai.tag.\(tag.rawValue.dropFirst())")
                    }
                    Spacer(minLength: 0)
                }
            }

            TextField("Ask anything\u{2026}", text: $model.composer, axis: .vertical)
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.composerMaxLines)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .frame(minHeight: AiMetrics.composerInputMinHeight, alignment: .topLeading)
                .focused($focus, equals: .composer)
                .onSubmit { model.send() }
                .onChange(of: model.composer) { _, _ in model.composerChanged() }
                .accessibilityIdentifier("flash.ai.chat.composer")

            HStack(spacing: AiMetrics.spaceSmall) {
                contextAttachMenu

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
                                    canSend ? FlashStyle.accentFill : AiMetrics.sendButtonIdleFill(dark: isDark))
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
        .background(shape.fill(AiMetrics.composerSurfaceFill(dark: isDark)))
        .clipShape(shape)
        .overlay(
            shape.strokeBorder(
                AiMetrics.composerBorder(focused: focus == .composer, dark: isDark),
                lineWidth: AiMetrics.dividerWidth)
        )
        .shadow(
            color: AiMetrics.composerShadow(dark: isDark),
            radius: AiMetrics.composerShadowRadius,
            y: AiMetrics.composerShadowY)
    }

    private var contextAttachMenu: some View {
        let active = Set(activeContextTags)
        return Menu {
            ForEach(AiContextTag.allCases) { tag in
                Button {
                    model.toggle(tag)
                    focus = .composer
                } label: {
                    if active.contains(tag) {
                        Label("\(tag.rawValue) (Attached)", systemImage: "checkmark")
                    } else {
                        Label(tag.rawValue, systemImage: tag.symbol)
                    }
                }
            }
        } label: {
            Image(systemName: "plus")
                .font(FlashTextStyle.captionMedium)
                .foregroundStyle(FlashStyle.textSecondary)
                .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                .background(
                    Circle()
                        .fill(AiMetrics.quietSurfaceFill(dark: isDark))
                        .overlay(
                            Circle().strokeBorder(
                                AiMetrics.neutralBadgeBorder(dark: isDark),
                                lineWidth: AiMetrics.dividerWidth))
                )
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("Attach @context")
        .accessibilityIdentifier("flash.ai.chat.attach")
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
