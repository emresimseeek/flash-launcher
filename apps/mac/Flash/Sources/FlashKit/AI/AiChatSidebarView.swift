import SwiftUI

/// Collapsible date-grouped left sidebar for Flash AI Chat (Pinned, Today, Yesterday, This Week,
/// Older) with thread search, archive toggle, and quick hover/context menus.
struct AiChatSidebarView: View {
    @Bindable var model: AiChatModel
    var focus: FocusState<AiChatView.Field?>.Binding
    @State private var hoveredChatID: String?
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            FlashStyle.clear.frame(height: SettingsSidebarMetrics.trafficLightClearance)

            HStack(spacing: AiMetrics.spaceExtraSmall) {
                AiPillButton(
                    title: "New Thread", symbol: "square.and.pencil",
                    help: "New Thread (\u{2318}N)",
                    identifier: "flash.ai.chat.new"
                ) {
                    model.newChat()
                    focus.wrappedValue = .composer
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
                    if model.showsArchived {
                        if !model.recentChats.isEmpty {
                            sectionLabel("Archived")
                            ForEach(model.recentChats) { chatRow($0) }
                        }
                    } else {
                        ForEach(model.groupedRecentChats, id: \.bucket) { group in
                            sectionLabel(group.bucket.rawValue)
                            ForEach(group.chats) { chatRow($0) }
                        }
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
        .accessibilityIdentifier("flash.ai.chat.sidebar")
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
                .focused(focus, equals: .search)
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
                .focused(focus, equals: .rename)
                .onSubmit { model.commitRename() }
                .onAppear { focus.wrappedValue = .rename }
                .accessibilityIdentifier("flash.ai.chat.rename")
        } else {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Button {
                    model.select(chat.id)
                    focus.wrappedValue = .composer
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
                        } else if !chat.provider.isEmpty {
                            Image(systemName: AiProviderID.symbolName(chat.provider))
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.textTertiary)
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
                        chatMenuItems(chat)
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
                chatMenuItems(chat)
            }
            .accessibilityIdentifier("flash.ai.chat.row.\(chat.id)")
        }
    }

    @ViewBuilder
    private func chatMenuItems(_ chat: AiChat) -> some View {
        Button("Rename") { model.beginRename(chat) }
        Button(chat.pinned ? "Unpin" : "Pin") { model.togglePin(chat) }
        Button("Export Markdown\u{2026}") { _ = model.exportChat(chat) }
        Button(chat.archived ? "Unarchive" : "Archive") { model.toggleArchive(chat) }
        Divider()
        Button("Delete", role: .destructive) { model.delete(chat) }
    }
}
