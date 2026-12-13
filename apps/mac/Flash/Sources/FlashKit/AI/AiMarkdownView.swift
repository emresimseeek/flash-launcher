import AppKit
import SwiftUI

/// Renders an AI reply with the Notes Markdown parser; every fenced code block gets its own
/// one-click Copy button.
struct AiMarkdownView: View {
    let text: String
    @State private var copiedBlock: Int?

    var body: some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            ForEach(NotesWindowModel.parseMarkdownBlocks(text)) { block in
                blockView(block)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func blockView(_ block: MarkdownPreviewBlock) -> some View {
        switch block {
        case .heading1(_, let text):
            inline(text).font(FlashTextStyle.heading)
        case .heading2(_, let text):
            inline(text).font(FlashTextStyle.subheading)
        case .heading3(_, let text):
            inline(text).font(FlashTextStyle.settingsSection)
        case .bullet(_, let text):
            HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                Text("\u{2022}").font(FlashTextStyle.body).foregroundStyle(FlashStyle.accentText)
                inline(text).font(FlashTextStyle.body)
            }
        case .quote(_, let text):
            HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                Rectangle().fill(FlashStyle.accentFill).frame(width: AiMetrics.quoteBarWidth)
                inline(text).font(FlashTextStyle.body).foregroundStyle(FlashStyle.textSecondary)
            }
        case .code(let id, let code):
            codeBlock(id: id, code: code)
        case .paragraph(_, let text):
            inline(text).font(FlashTextStyle.body)
        }
    }

    private func inline(_ text: String) -> Text {
        Text(NotesWindowModel.inlineAttributedMarkdown(text)).foregroundStyle(FlashStyle.textPrimary)
    }

    private func codeBlock(id: Int, code: String) -> some View {
        VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
            HStack {
                Spacer(minLength: 0)
                Button {
                    Self.copy(code)
                    copiedBlock = id
                } label: {
                    Label(
                        copiedBlock == id ? "Copied" : "Copy",
                        systemImage: copiedBlock == id ? "checkmark" : "doc.on.doc"
                    )
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textSecondary)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Copy Code")
                .accessibilityIdentifier("flash.ai.copyCode.\(id)")
            }
            Text(code)
                .font(FlashTextStyle.code)
                .foregroundStyle(FlashStyle.textPrimary)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(AiMetrics.spaceSmall)
        .background(
            RoundedRectangle(cornerRadius: AiMetrics.controlRadius, style: .continuous).fill(FlashStyle.bgCard)
        )
    }

    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// A small rounded pill button shared by the AI windows.
struct AiPillButton: View {
    let title: String
    let symbol: String
    var active = false
    var help = ""
    var identifier = ""
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: symbol).font(FlashTextStyle.badge)
                if !title.isEmpty {
                    Text(title).font(FlashTextStyle.onboardingCaption)
                }
            }
            .foregroundStyle(active ? FlashStyle.textPrimary : FlashStyle.textSecondary)
            .padding(.horizontal, AiMetrics.pillPadH)
            .frame(height: AiMetrics.pillHeight)
            .background(
                RoundedRectangle(cornerRadius: AiMetrics.pillRadius, style: .continuous)
                    .fill(active ? FlashStyle.fillSelected : FlashStyle.fillControl)
            )
            .overlay(
                RoundedRectangle(cornerRadius: AiMetrics.pillRadius, style: .continuous)
                    .strokeBorder(
                        active ? FlashStyle.strokeControl : FlashStyle.clear, lineWidth: AiMetrics.dividerWidth)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(StitchPlainButtonStyle())
        .help(help)
        .accessibilityIdentifier(identifier)
    }
}

/// The `@context` chips: a tap puts the tag into the prompt, or takes it out again.
struct AiContextChips: View {
    let prompt: String
    let hasImage: Bool
    let toggle: (AiContextTag) -> Void

    var body: some View {
        let active = Set(AiContextTag.mentioned(in: prompt))
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            ForEach(AiContextTag.allCases) { tag in
                AiPillButton(
                    title: tag.rawValue, symbol: tag.symbol,
                    active: active.contains(tag) || (tag == .screen && hasImage),
                    help: "Attach \(tag.rawValue)", identifier: "flash.ai.tag.\(tag.rawValue.dropFirst())"
                ) { toggle(tag) }
            }
        }
    }

    /// `prompt` with `tag` added at the end, or removed when it is already there.
    static func toggled(_ tag: AiContextTag, in prompt: String) -> String {
        if AiContextTag.mentioned(in: prompt).contains(tag) {
            let parts = prompt.components(separatedBy: " ").filter { $0.lowercased() != tag.rawValue }
            return parts.joined(separator: " ").trimmingCharacters(in: .whitespaces)
        }
        let base = prompt.trimmingCharacters(in: .whitespaces)
        return base.isEmpty ? tag.rawValue + " " : base + " " + tag.rawValue + " "
    }
}

/// Picks the model for one prompt; the default model first.
struct AiModelPicker: View {
    let models: [AiModelInfo]
    let defaultLabel: String
    @Binding var selection: AiModelInfo?

    var body: some View {
        Menu {
            Button("Default (\(defaultLabel))") { selection = nil }
            Divider()
            ForEach(AiProviderID.local + AiProviderID.cloud, id: \.self) { provider in
                let list = models.filter { $0.providerID == provider }
                if !list.isEmpty {
                    Section(AiProviderID.displayName(provider)) {
                        ForEach(list, id: \.key) { model in
                            Button(model.name) { selection = model }
                        }
                    }
                }
            }
        } label: {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: "cpu").font(FlashTextStyle.badge)
                Text(selection?.name ?? defaultLabel)
                    .font(FlashTextStyle.onboardingCaption)
                    .lineLimit(AiMetrics.singleLine)
            }
            .foregroundStyle(FlashStyle.textSecondary)
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityIdentifier("flash.ai.modelPicker")
    }
}
