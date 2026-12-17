import SwiftUI

/// Flash AI Chat — calm native workspace with collapsible date-grouped sidebar, opt-in Pin on Top
/// toggle, smart auto-scroll, hover message actions, collapsible persisted MCP tool pills, and
/// modular composer (`AiComposerView`).
///
/// `⌘N` new thread, `⌘F` search threads, `⌘\` toggle sidebar, `⌘⇧P` pin on top, `⌘E` export `.md`,
/// `↩` or `⌘↩` send, `Esc` stops a running reply or closes.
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
    @State private var hoveredStarterID: String?
    @State private var isPinnedToBottom = true

    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        ZStack {
            FlashStyle.bgWindow
                .ignoresSafeArea()
                .allowsHitTesting(false)

            HStack(spacing: 0) {
                if model.isSidebarVisible {
                    AiChatSidebarView(model: model, focus: $focus)
                    Rectangle()
                        .fill(FlashStyle.strokeDivider)
                        .frame(width: AiMetrics.dividerWidth)
                        .ignoresSafeArea()
                }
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

    // MARK: Conversation Pane

    private var conversation: some View {
        VStack(spacing: 0) {
            header
            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(height: AiMetrics.dividerWidth)
            messageList
            AiComposerView(model: model, focus: $focus)
                .padding(.horizontal, AiMetrics.spaceLarge)
                .padding(.bottom, AiMetrics.spaceLarge)
                .padding(.top, AiMetrics.spaceSmall)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var header: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            if !model.isSidebarVisible {
                FlashStyle.clear.frame(width: SettingsSidebarMetrics.trafficLightClearance)
            }
            headerIconButton(
                symbol: "sidebar.left", active: model.isSidebarVisible,
                help: "Toggle Sidebar (\u{2318}\\)", identifier: "flash.ai.chat.toggleSidebar"
            ) { model.isSidebarVisible.toggle() }

            if let chat = model.chat {
                Button {
                    model.beginRename(chat)
                } label: {
                    Text(chat.title)
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.textPrimary)
                        .lineLimit(AiMetrics.singleLine)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Click to rename thread")
            } else {
                Text("New Thread")
                    .font(FlashTextStyle.settingsRow)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(AiMetrics.singleLine)
            }

            if model.liveReply != nil {
                AiStreamingPulseView()
            }

            Spacer(minLength: 0)

            if let onPromote = model.onPromoteToSparks, let chatID = model.selectedChatID {
                headerIconButton(
                    symbol: "sparkles", active: false,
                    help: "Promote to Flash Sparks", identifier: "flash.ai.chat.promoteSparks"
                ) { onPromote(chatID) }
            }

            headerIconButton(
                symbol: model.isPinned ? "pin.fill" : "pin",
                active: model.isPinned,
                help: model.isPinned ? "Unpin Window (\u{2318}\u{21E7}P)" : "Pin Above Windows (\u{2318}\u{21E7}P)",
                identifier: "flash.ai.chat.pinWindow"
            ) { model.togglePinWindow() }

            headerIconButton(
                symbol: "square.and.arrow.up", active: false,
                help: "Export Markdown (\u{2318}E)", identifier: "flash.ai.chat.export"
            ) { _ = model.exportChat() }
            .disabled(model.selectedChatID == nil)

            if let onOpenSettings = model.onOpenSettings {
                headerIconButton(
                    symbol: "gearshape", active: false,
                    help: "AI Settings", identifier: "flash.ai.chat.settings"
                ) { onOpenSettings() }
            }
        }
        .padding(.horizontal, AiMetrics.spaceLarge)
        .frame(height: SettingsSidebarMetrics.detailHeaderHeight)
    }

    private func headerIconButton(
        symbol: String, active: Bool, help: String, identifier: String, action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(FlashTextStyle.badge)
                .foregroundStyle(active ? FlashStyle.accentText : FlashStyle.textSecondary)
                .frame(width: AiMetrics.actionCircleSize, height: AiMetrics.actionCircleSize)
                .background(Circle().fill(AiMetrics.chipFill(active: active, dark: isDark)))
                .overlay(
                    Circle().strokeBorder(
                        AiMetrics.chipBorder(active: active, dark: isDark), lineWidth: AiMetrics.dividerWidth))
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(help)
        .accessibilityIdentifier(identifier)
    }

    // MARK: Message List with Smart Auto-Scroll

    private var messageList: some View {
        ScrollViewReader { proxy in
            ZStack(alignment: .bottom) {
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: AiMetrics.messageSpacing) {
                        if model.messages.isEmpty, model.liveReply == nil {
                            emptyStateView
                        }
                        ForEach(model.messages) { message in
                            if message.isUser {
                                AiChatUserMessageView(model: model, message: message)
                            } else {
                                AiChatAssistantMessageView(
                                    model: model,
                                    id: message.id,
                                    message: message,
                                    text: message.content,
                                    modelName: message.model.isEmpty ? model.defaultModelLabel : message.model,
                                    toolEvents: message.toolEvents,
                                    isStreaming: false)
                            }
                        }
                        if let live = model.liveReply {
                            if !live.pendingToolCalls.isEmpty || !live.toolEvents.isEmpty {
                                AiToolApprovalView(
                                    streamId: live.streamId,
                                    pendingCalls: live.pendingToolCalls,
                                    toolEvents: live.toolEvents,
                                    allowsReadOnlySession: true
                                ) { callId, allow, allowReadOnly in
                                    _ = model.approveToolCall(
                                        callId: callId, allow: allow, allowReadOnlySession: allowReadOnly)
                                }
                            }
                            if !live.text.isEmpty || live.isStreaming {
                                AiChatAssistantMessageView(
                                    model: model,
                                    id: "live-\(live.streamId)",
                                    message: nil,
                                    text: live.text,
                                    modelName: live.model.isEmpty ? model.defaultModelLabel : live.model,
                                    toolEvents: [],
                                    isStreaming: live.isStreaming)
                            }
                        }
                        if let failed = failedReply {
                            Text(failed).font(FlashTextStyle.note).foregroundStyle(FlashStyle.statusDanger)
                        }
                        FlashStyle.clear
                            .frame(height: AiMetrics.dividerWidth)
                            .id(BottomAnchor.bottom)
                            .onAppear { isPinnedToBottom = true }
                            .onDisappear { isPinnedToBottom = false }
                    }
                    .frame(maxWidth: AiMetrics.contentMaxWidth)
                    .frame(maxWidth: .infinity)
                    .padding(.horizontal, AiMetrics.spaceLarge)
                    .padding(.vertical, AiMetrics.spaceLarge)
                }
                .onChange(of: model.liveReply?.text) { _, _ in
                    if isPinnedToBottom {
                        proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
                    }
                }
                .onChange(of: model.liveReply?.pendingToolCalls.count) { _, _ in
                    if isPinnedToBottom {
                        proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
                    }
                }
                .onChange(of: model.messages.count) { _, _ in
                    isPinnedToBottom = true
                    proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
                }
                .onChange(of: model.selectedChatID) { _, _ in
                    isPinnedToBottom = true
                    proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
                }

                if !isPinnedToBottom, !model.messages.isEmpty || model.liveReply != nil {
                    AiPillButton(
                        title: "Jump to bottom", symbol: "arrow.down",
                        help: "Scroll to latest message", identifier: "flash.ai.chat.jumpBottom"
                    ) {
                        isPinnedToBottom = true
                        proxy.scrollTo(BottomAnchor.bottom, anchor: .bottom)
                    }
                    .padding(.bottom, AiMetrics.scrollJumpBottomPad)
                }
            }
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
                Text("Ask your local CLI agents, local models, or cloud keys. Type / for presets or drop files below.")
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
        guard let selectedChatID = model.selectedChatID else { return nil }
        if let failed = model.ai.streamsByID.values.first(where: {
            $0.mode == "chat" && $0.chatId == selectedChatID && $0.isFailed
        }) {
            return failed.error.isEmpty ? "The model could not answer" : failed.error
        }
        let stream = model.ai.stream
        guard stream.mode == "chat", stream.chatId == selectedChatID, stream.isFailed else { return nil }
        return stream.error.isEmpty ? "The model could not answer" : stream.error
    }

    // MARK: Keys

    private var shortcuts: some View {
        ZStack {
            Button("") {
                model.newChat()
                focus = .composer
            }
            .keyboardShortcut("n", modifiers: .command)
            Button("") {
                if !model.isSidebarVisible { model.isSidebarVisible = true }
                focus = .search
            }
            .keyboardShortcut("f", modifiers: .command)
            Button("") { model.isSidebarVisible.toggle() }
                .keyboardShortcut("\\", modifiers: .command)
            Button("") { model.togglePinWindow() }
                .keyboardShortcut("p", modifiers: [.command, .shift])
            Button("") { _ = model.exportChat() }
                .keyboardShortcut("e", modifiers: .command)
                .disabled(model.selectedChatID == nil)
            Button("") { model.send() }
                .keyboardShortcut(.return, modifiers: .command)
        }
        .opacity(AiMetrics.hidden)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
