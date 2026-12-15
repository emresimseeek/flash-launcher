import AppKit
import SwiftUI
import UniformTypeIdentifiers

/// Modular AI Chat composer card: attachment thumbnail strip (`⌘V` image paste + file drag-and-drop
/// + Flash Notes), `/` slash preset popover, `@` context autocomplete, inline `Tools (N)` MCP
/// server selector pill, and synced ready-only model switcher.
struct AiComposerView: View {
    @Bindable var model: AiChatModel
    var focus: FocusState<AiChatView.Field?>.Binding
    @State private var isDropTargeted = false
    @State private var showsToolsPopover = false
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var activeContextTags: [AiContextTag] {
        var tags = AiContextTag.mentioned(in: model.composer)
        if model.image != nil, !tags.contains(.screen) {
            tags.append(.screen)
        }
        return tags
    }

    private var canSend: Bool {
        !model.composer.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !model.attachments.isEmpty || model.image != nil
    }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.composerRadius, style: .continuous)
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            if !model.filteredSlashCommands.isEmpty {
                slashPopover
            } else if !model.filteredMentionTags.isEmpty {
                mentionPopover
            }

            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                if !model.attachments.isEmpty || !activeContextTags.isEmpty {
                    attachmentStrip
                }

                TextField(
                    "Ask anything\u{2026} type / for presets, @ for context, or \u{2318}V to paste an image",
                    text: $model.composer,
                    axis: .vertical
                )
                .lineLimit(AiMetrics.promptMinLines...AiMetrics.composerMaxLines)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.body)
                .frame(minHeight: AiMetrics.composerInputMinHeight, alignment: .topLeading)
                .focused(focus, equals: .composer)
                .onSubmit {
                    if model.ai.chatSendOnEnter {
                        model.send()
                    }
                }
                .onChange(of: model.composer) { _, _ in model.composerChanged() }
                .onPasteCommand(of: [.image, .png, .tiff, .fileURL]) { providers in
                    handlePasteProviders(providers)
                }
                .accessibilityIdentifier("flash.ai.chat.composer")

                toolbarRow
            }
            .padding(.horizontal, AiMetrics.composerPadH)
            .padding(.vertical, AiMetrics.composerPadV)
            .background(shape.fill(AiMetrics.composerSurfaceFill(dark: isDark)))
            .clipShape(shape)
            .overlay(
                shape.strokeBorder(
                    isDropTargeted
                        ? FlashStyle.accentFill
                        : AiMetrics.composerBorder(focused: focus.wrappedValue == .composer, dark: isDark),
                    lineWidth: AiMetrics.dividerWidth)
            )
            .shadow(
                color: AiMetrics.composerShadow(dark: isDark),
                radius: AiMetrics.composerShadowRadius,
                y: AiMetrics.composerShadowY
            )
            .onDrop(of: [.fileURL], isTargeted: $isDropTargeted) { providers in
                handleDropProviders(providers)
            }
        }
        .frame(maxWidth: AiMetrics.contentMaxWidth)
    }

    // MARK: Popovers (`/` presets and `@` context)

    private var slashPopover: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
        return ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(model.filteredSlashCommands) { cmd in
                    Button {
                        model.applySlashCommand(cmd)
                        focus.wrappedValue = .composer
                    } label: {
                        HStack(spacing: AiMetrics.spaceSmall) {
                            Image(systemName: CommandSymbols.byIconKey[cmd.icon] ?? "wand.and.sparkles")
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                            Text(cmd.title)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                                .lineLimit(AiMetrics.singleLine)
                            Spacer(minLength: 0)
                            if !cmd.slug.isEmpty {
                                Text("/\(cmd.slug)")
                                    .font(AiMetrics.codeLanguageFont)
                                    .foregroundStyle(FlashStyle.textTertiary)
                            }
                        }
                        .padding(.horizontal, AiMetrics.spaceSmall)
                        .padding(.vertical, AiMetrics.spaceExtraSmall)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.ai.chat.slash.\(cmd.id)")
                }
            }
            .padding(AiMetrics.spaceSmall)
        }
        .frame(maxWidth: AiMetrics.composerPopoverWidth, maxHeight: AiMetrics.composerPopoverMaxHeight)
        .background(shape.fill(AiMetrics.popoverSurfaceFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
        .accessibilityIdentifier("flash.ai.chat.slashPopover")
    }

    private var mentionPopover: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous)
        return ScrollView(.vertical, showsIndicators: false) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(model.filteredMentionTags) { tag in
                    Button {
                        model.insertMentionTag(tag)
                        focus.wrappedValue = .composer
                    } label: {
                        HStack(spacing: AiMetrics.spaceSmall) {
                            Image(systemName: tag.symbol)
                                .font(FlashTextStyle.badge)
                                .foregroundStyle(FlashStyle.accentText)
                            Text(tag.rawValue)
                                .font(FlashTextStyle.settingsRow)
                                .foregroundStyle(FlashStyle.textPrimary)
                            Spacer(minLength: 0)
                        }
                        .padding(.horizontal, AiMetrics.spaceSmall)
                        .padding(.vertical, AiMetrics.spaceExtraSmall)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(StitchPlainButtonStyle())
                    .accessibilityIdentifier("flash.ai.chat.mention.\(tag.rawValue.dropFirst())")
                }
            }
            .padding(AiMetrics.spaceSmall)
        }
        .frame(maxWidth: AiMetrics.composerPopoverWidth, maxHeight: AiMetrics.composerPopoverMaxHeight)
        .background(shape.fill(AiMetrics.popoverSurfaceFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
        .accessibilityIdentifier("flash.ai.chat.mentionPopover")
    }

    // MARK: Attachment Thumbnail Strip

    private var attachmentStrip: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: AiMetrics.spaceSmall) {
                ForEach(model.attachments) { att in
                    if att.kind == "image", let thumb = decodeImage(base64: att.content) {
                        imageThumbnailChip(att: att, image: thumb)
                    } else {
                        fileAttachmentChip(att)
                    }
                }
                ForEach(activeContextTags) { tag in
                    contextTagChip(tag)
                }
            }
        }
        .accessibilityIdentifier("flash.ai.chat.attachments")
    }

    private func imageThumbnailChip(att: AiAttachment, image: NSImage) -> some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.composerThumbRadius, style: .continuous)
        return ZStack(alignment: .topTrailing) {
            Image(nsImage: image)
                .resizable()
                .aspectRatio(contentMode: .fill)
                .frame(width: AiMetrics.attachmentThumbSize, height: AiMetrics.attachmentThumbSize)
                .clipShape(shape)
                .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
            Button {
                model.removeAttachment(id: att.id)
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .background(Circle().fill(FlashStyle.bgCard))
            }
            .buttonStyle(StitchPlainButtonStyle())
            .frame(width: AiMetrics.composerRemoveBadgeSize, height: AiMetrics.composerRemoveBadgeSize)
            .help("Remove Image")
        }
    }

    private func fileAttachmentChip(_ att: AiAttachment) -> some View {
        let symbol = att.kind == "note" ? "note.text" : "doc.text"
        return Button {
            model.removeAttachment(id: att.id)
        } label: {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: symbol).font(FlashTextStyle.badge)
                Text(att.label.isEmpty ? att.kind : att.label)
                    .font(AiMetrics.microPillFont)
                    .lineLimit(AiMetrics.singleLine)
                Image(systemName: "xmark").font(FlashTextStyle.badge)
            }
            .foregroundStyle(FlashStyle.textPrimary)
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
        .buttonStyle(StitchPlainButtonStyle())
        .help("Remove \(att.label)")
    }

    private func contextTagChip(_ tag: AiContextTag) -> some View {
        Button {
            if tag == .screen, model.image != nil { model.image = nil }
            if AiContextTag.mentioned(in: model.composer).contains(tag) { model.toggle(tag) }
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
                            AiMetrics.accentBadgeBorder(dark: isDark), lineWidth: AiMetrics.dividerWidth))
            )
        }
        .buttonStyle(StitchPlainButtonStyle())
        .accessibilityIdentifier("flash.ai.tag.\(tag.rawValue.dropFirst())")
    }

    // MARK: Bottom Toolbar

    private var toolbarRow: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            attachMenu

            if !model.availableMcpServers.isEmpty {
                mcpToolsPill
            }

            AiModelPicker(
                models: model.ai.usableModels,
                defaultLabel: model.defaultModelLabel,
                defaultProvider: model.activeProviderID,
                selection: $model.model,
                onManageModels: model.onOpenSettings
            )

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

            sendOrStopButton
        }
    }

    private var attachMenu: some View {
        let active = Set(activeContextTags)
        let recentNotes = model.ai.recentNotes()
        return Menu {
            Button {
                pickFile()
            } label: {
                Label("Attach File\u{2026}", systemImage: "paperclip")
            }
            Button {
                if !model.pasteImageFromPasteboard() {
                    model.statusText = "No image in clipboard"
                }
            } label: {
                Label("Paste Image from Clipboard", systemImage: "photo.on.rectangle")
            }
            if !recentNotes.isEmpty {
                Menu {
                    ForEach(recentNotes) { note in
                        Button(note.title.isEmpty ? "Untitled Note" : note.title) {
                            model.attachNote(note)
                        }
                    }
                } label: {
                    Label("Attach Flash Note\u{2026}", systemImage: "note.text")
                }
            }
            Divider()
            ForEach(AiContextTag.allCases) { tag in
                Button {
                    model.toggle(tag)
                    focus.wrappedValue = .composer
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
                                AiMetrics.neutralBadgeBorder(dark: isDark), lineWidth: AiMetrics.dividerWidth))
                )
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("Attach files, images, notes, or @context")
        .accessibilityIdentifier("flash.ai.chat.attach")
    }

    private var mcpToolsPill: some View {
        let count = model.enabledMcpServerCount
        let isCli = model.isActiveProviderCli
        let active = count > 0 && !isCli
        return AiPillButton(
            title: isCli ? "Tools" : "Tools (\(count))",
            symbol: "wrench.and.screwdriver",
            active: active,
            help: isCli
                ? "MCP tools are available with Local HTTP & Cloud API models."
                : "Select MCP Tool Servers",
            identifier: "flash.ai.chat.mcpTools"
        ) {
            if !isCli { showsToolsPopover.toggle() }
        }
        .opacity(isCli ? AiMetrics.dimmedOpacity : AiMetrics.visible)
        .popover(isPresented: $showsToolsPopover, arrowEdge: .top) {
            VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                Toggle("Enable MCP Tools in Chat", isOn: $model.useMcpTools)
                    .font(FlashTextStyle.captionMedium)
                Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
                ScrollView(.vertical, showsIndicators: false) {
                    VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                        ForEach(model.availableMcpServers) { server in
                            Toggle(
                                server.name,
                                isOn: Binding(
                                    get: { model.selectedMcpServers.contains(server.name) },
                                    set: { _ in model.toggleMcpServer(server.name) }
                                )
                            )
                            .font(FlashTextStyle.settingsRow)
                            .disabled(!model.useMcpTools)
                        }
                    }
                }
                .frame(maxHeight: AiMetrics.mcpPopoverMaxHeight)
            }
            .padding(AiMetrics.spaceMedium)
            .frame(width: AiMetrics.mcpPopoverWidth)
        }
    }

    @ViewBuilder
    private var sendOrStopButton: some View {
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
            .help(model.ai.chatSendOnEnter ? "Send (\u{21A9})" : "Send (\u{2318}\u{21A9})")
            .accessibilityIdentifier("flash.ai.chat.send")
        }
    }

    // MARK: Paste & File Drop Helpers

    private func pickFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = true
        guard panel.runModal() == .OK else { return }
        for url in panel.urls {
            _ = model.attachFile(path: url.path)
        }
    }

    private func handleDropProviders(_ providers: [NSItemProvider]) -> Bool {
        var accepted = false
        for provider in providers where provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            accepted = true
            provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { item, _ in
                let url: URL? =
                    if let data = item as? Data {
                        URL(dataRepresentation: data, relativeTo: nil)
                    } else {
                        item as? URL
                    }
                guard let path = url?.path else { return }
                Task { @MainActor in
                    _ = model.attachFile(path: path)
                }
            }
        }
        return accepted
    }

    private func handlePasteProviders(_ providers: [NSItemProvider]) {
        if model.pasteImageFromPasteboard() { return }
        _ = handleDropProviders(providers)
    }

    private func decodeImage(base64: String) -> NSImage? {
        guard let data = Data(base64Encoded: base64) else { return nil }
        return NSImage(data: data)
    }
}
