import AppKit
import FlashCore
import Foundation
import Observation
import SwiftUI

/// Observable state for the zero-friction Inline Quick AI surface embedded inside `LauncherPanel`.
/// Routes to the configured fast Quick-AI model (`[ai_routing]`), supports follow-ups, native
/// context chips (`@clipboard`, `@selection`, `@window`, `@notes`, `@calendar`), and 1-keystroke
/// Paste / Copy / Chat / Pop-Out actions.
@MainActor
@Observable
public final class AiInlineQuickModel {
    /// Native-only context chips offered inside Inline Quick AI (zero `@browser`).
    public static let nativeContextTags: [AiContextTag] = [
        .clipboard, .selection, .window, .notes, .calendar,
    ]

    @ObservationIgnored public let ai: AiController

    public var prompt = ""
    public var followUp = ""
    public var lastSubmittedPrompt = ""
    public var model: AiModelInfo?
    public var activeTags: Set<AiContextTag> = []
    public var selection = ""
    public var frontApp = ""
    public var windowTitle = ""
    public private(set) var streamID: UInt64?
    public var statusText: String?
    public var isCopied = false
    public private(set) var startedAt: Date?
    public private(set) var elapsedSeconds: Double?
    /// True when the user entered inline mode by typing the `"? "` prefix in the launcher field.
    public var enteredByPrefix = false

    @ObservationIgnored public var onPaste: (@MainActor (String) -> Void)?
    @ObservationIgnored public var onContinueInChat: (@MainActor (AiChat) -> Void)?
    @ObservationIgnored public var onPopOut: (@MainActor (AiInlineQuickModel) -> Void)?
    @ObservationIgnored public var onDismiss: (@MainActor () -> Void)?
    @ObservationIgnored public var onOpenSettings: (@MainActor () -> Void)?

    public init(ai: AiController) {
        self.ai = ai
    }

    public var reply: AiStreamState? {
        guard let streamID else { return nil }
        return ai.stream(id: streamID)
    }

    public var isStreaming: Bool { reply?.isStreaming ?? false }
    public var isAwaitingToolApproval: Bool { reply?.isAwaitingToolApproval ?? false }
    public var isActiveStream: Bool { reply?.isActive ?? false }
    public var hasReply: Bool { !(reply?.text.isEmpty ?? true) }
    public var replyText: String { reply?.text ?? "" }

    public var defaultModelLabel: String {
        ai.quickDefaultModelLabel
    }

    public var activeProviderID: String {
        model?.providerID ?? ai.effectiveQuickProvider
    }

    public var activeModelID: String {
        model?.id ?? ai.effectiveQuickModel
    }

    public var displayModelName: String {
        if let liveModel = reply?.model, !liveModel.isEmpty {
            return ai.models.first { $0.id == liveModel }?.name ?? liveModel
        }
        return model?.name ?? (defaultModelLabel.isEmpty ? "Flash AI" : defaultModelLabel)
    }

    public var elapsedLabel: String? {
        if let elapsed = elapsedSeconds {
            return String(format: "%.1fs", max(0.1, elapsed))
        }
        return nil
    }

    public func syncCompletionTiming() {
        guard let reply, reply.isFinished, elapsedSeconds == nil, let startedAt else { return }
        elapsedSeconds = Date().timeIntervalSince(startedAt)
    }

    // MARK: Actions

    public func toggleTag(_ tag: AiContextTag) {
        if activeTags.contains(tag) {
            activeTags.remove(tag)
        } else {
            activeTags.insert(tag)
        }
    }

    @discardableResult
    public func ask(_ rawPrompt: String) -> Bool {
        let trimmed = rawPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return false }
        ai.ensureLoaded()
        guard ai.isEnabled else {
            statusText = "Flash AI is off: Settings > AI"
            return false
        }
        prompt = trimmed
        lastSubmittedPrompt = trimmed
        let tagStrings = Self.nativeContextTags.filter { activeTags.contains($0) }.map(\.rawValue)
        let request = AiAskRequest(
            prompt: trimmed,
            selection: selection,
            provider: activeProviderID,
            model: activeModelID,
            contextTags: tagStrings,
            frontApp: frontApp,
            windowTitle: windowTitle,
            useMcp: ai.autoMcpTools
        )
        guard let snapshot = ai.ask(request) else {
            statusText = ai.errorText ?? "Flash AI could not start"
            return false
        }
        streamID = snapshot.streamId
        startedAt = Date()
        elapsedSeconds = nil
        statusText = nil
        isCopied = false
        return true
    }

    @discardableResult
    public func submitFollowUp() -> Bool {
        let next = followUp.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !next.isEmpty, !isActiveStream else { return false }
        let priorReply = replyText.trimmingCharacters(in: .whitespacesAndNewlines)
        let combined: String
        if !lastSubmittedPrompt.isEmpty, !priorReply.isEmpty {
            combined =
                "Previous question: \(lastSubmittedPrompt)\nPrevious answer:\n\(priorReply)\n\nFollow-up: \(next)"
        } else {
            combined = next
        }
        followUp = ""
        return ask(combined)
    }

    public func copyReply() {
        guard hasReply else { return }
        AiMarkdownView.copy(replyText)
        isCopied = true
        statusText = "Copied"
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: AiMetrics.copyResetDelay)
            guard let self else { return }
            self.isCopied = false
            if self.statusText == "Copied" { self.statusText = nil }
        }
    }

    public func pasteReply() {
        guard hasReply, !isActiveStream else { return }
        onPaste?(replyText)
    }

    public func continueInChat() {
        guard reply != nil else { return }
        if isActiveStream { ai.cancel(streamID: streamID) }
        guard let chat = ai.promoteQuickToChat(streamID: streamID) else {
            statusText = ai.errorText ?? "Nothing to continue yet"
            return
        }
        onContinueInChat?(chat)
    }

    public func popOut() {
        onPopOut?(self)
    }

    @discardableResult
    public func stopOrDismiss() -> Bool {
        if isActiveStream {
            ai.cancel(streamID: streamID)
            return true
        }
        onDismiss?()
        return true
    }

    @discardableResult
    public func approveToolCall(callId: String, allow: Bool) -> Bool {
        guard let reply else { return false }
        return ai.approveToolCall(streamId: reply.streamId, callId: callId, allow: allow)
    }

    public func reset() {
        prompt = ""
        followUp = ""
        lastSubmittedPrompt = ""
        streamID = nil
        statusText = nil
        isCopied = false
        startedAt = nil
        elapsedSeconds = nil
        enteredByPrefix = false
    }
}

/// Inline Quick AI SwiftUI surface rendered directly beneath the LauncherPanel search row.
struct AiInlineQuickView: View {
    @Bindable var model: AiInlineQuickModel
    @FocusState private var followUpFocused: Bool
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        VStack(spacing: 0) {
            contextAndModelBar
            hairline
            replyArea
            if model.reply != nil && !model.isActiveStream {
                hairline
                followUpBar
            }
            hairline
            footerBar
        }
        .foregroundStyle(FlashStyle.textPrimary)
        .background(shortcuts)
        .onChange(of: model.reply?.status) { _, _ in
            model.syncCompletionTiming()
        }
        .accessibilityIdentifier("flash.ai.inline")
    }

    private var contextAndModelBar: some View {
        HStack(spacing: AiMetrics.inlineChipGap) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: AiMetrics.inlineChipGap) {
                    ForEach(AiInlineQuickModel.nativeContextTags) { tag in
                        let active = model.activeTags.contains(tag)
                        AiPillButton(
                            title: tag.rawValue,
                            symbol: tag.symbol,
                            active: active,
                            help: "Include \(tag.rawValue) context",
                            identifier: "flash.ai.inline.tag.\(tag.rawValue.dropFirst())"
                        ) {
                            model.toggleTag(tag)
                        }
                    }
                }
                .padding(.trailing, AiMetrics.chipFadeTrailingInset)
            }
            .mask(AiMetrics.chipTrailingFadeMask)

            AiModelPicker(
                models: model.ai.usableModels,
                defaultLabel: model.defaultModelLabel,
                defaultProvider: model.ai.effectiveQuickProvider,
                selection: $model.model,
                onManageModels: model.onOpenSettings
            )

            AiPillButton(
                title: "Pop Out",
                symbol: "arrow.up.forward.square",
                help: "Pop Out to Floating Window (\u{2318}\u{21E7}O)",
                identifier: "flash.ai.inline.popout"
            ) {
                model.popOut()
            }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.inlineHeaderHeight)
    }

    private var replyArea: some View {
        ScrollViewReader { proxy in
            ScrollView(.vertical, showsIndicators: false) {
                VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
                    if let reply = model.reply {
                        if reply.isFailed {
                            Text(reply.error.isEmpty ? "The model could not answer" : reply.error)
                                .font(FlashTextStyle.body)
                                .foregroundStyle(FlashStyle.statusDanger)
                        }
                        if !reply.pendingToolCalls.isEmpty || !reply.toolEvents.isEmpty {
                            AiToolApprovalView(
                                streamId: reply.streamId,
                                pendingCalls: reply.pendingToolCalls,
                                toolEvents: reply.toolEvents
                            ) { callId, allow, _ in
                                _ = model.approveToolCall(callId: callId, allow: allow)
                            }
                        }
                        if reply.text.isEmpty && reply.isStreaming {
                            AiStreamingPulseView(label: "Thinking\u{2026}")
                        }
                        if !reply.text.isEmpty {
                            AiMarkdownView(text: reply.text)
                        }
                    } else {
                        VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                            HStack(spacing: AiMetrics.spaceSmall) {
                                Image(systemName: "sparkles")
                                    .font(FlashTextStyle.captionMedium)
                                    .foregroundStyle(FlashStyle.accentText)
                                Text("Press \u{21A9} to ask \(model.displayModelName)")
                                    .font(FlashTextStyle.settingsRow)
                                    .foregroundStyle(FlashStyle.textPrimary)
                            }
                            Text(
                                "Attach native context above with @clipboard, @selection, @window, @notes, or @calendar."
                            )
                            .font(FlashTextStyle.note)
                            .foregroundStyle(FlashStyle.textTertiary)
                        }
                    }
                    FlashStyle.clear.frame(height: AiMetrics.dividerWidth).id(Anchor.bottom)
                }
                .padding(.horizontal, AiMetrics.spaceLarge)
                .padding(.vertical, AiMetrics.spaceMedium)
                .frame(maxWidth: .infinity, minHeight: AiMetrics.inlineReplyMinHeight, alignment: .topLeading)
            }
            .onChange(of: model.replyText) { _, _ in
                proxy.scrollTo(Anchor.bottom, anchor: .bottom)
            }
        }
        .frame(maxHeight: .infinity)
        .accessibilityIdentifier("flash.ai.inline.reply")
    }

    private enum Anchor: Hashable { case bottom }

    private var followUpBar: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            Image(systemName: "arrow.turn.down.right")
                .font(FlashTextStyle.badge)
                .foregroundStyle(FlashStyle.textTertiary)
            TextField("Ask a follow-up\u{2026}", text: $model.followUp)
                .textFieldStyle(.plain)
                .font(FlashTextStyle.settingsRow)
                .focused($followUpFocused)
                .onSubmit { _ = model.submitFollowUp() }
                .accessibilityIdentifier("flash.ai.inline.followup")
            if !model.followUp.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                Button {
                    _ = model.submitFollowUp()
                } label: {
                    Image(systemName: "arrow.up.circle.fill")
                        .font(FlashTextStyle.settingsRow)
                        .foregroundStyle(FlashStyle.accentText)
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Send Follow-up")
            }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.inlineFollowUpHeight)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private var footerBar: some View {
        HStack(spacing: AiMetrics.spaceSmall) {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: "sparkles")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.accentText)
                Text(model.displayModelName)
                    .font(FlashTextStyle.note)
                    .foregroundStyle(FlashStyle.textSecondary)
                    .lineLimit(AiMetrics.singleLine)
                if let elapsed = model.elapsedLabel {
                    Text("\u{00B7} \(elapsed)")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
                if let status = model.statusText ?? model.ai.errorText {
                    Text("\u{00B7} \(status)")
                        .font(FlashTextStyle.note)
                        .foregroundStyle(model.isCopied ? FlashStyle.statusSuccess : FlashStyle.textSecondary)
                        .lineLimit(AiMetrics.singleLine)
                }
            }
            Spacer(minLength: 0)
            if model.isActiveStream {
                footerActionButton(
                    title: "Stop", keycap: "Esc", symbol: "stop.circle.fill",
                    identifier: "flash.ai.inline.stop", disabled: false
                ) { _ = model.stopOrDismiss() }
            }
            footerActionButton(
                title: "Paste", keycap: "\u{21A9}", symbol: "arrow.turn.down.left",
                identifier: "flash.ai.inline.paste", disabled: !model.hasReply || model.isActiveStream
            ) { model.pasteReply() }
            footerActionButton(
                title: model.isCopied ? "Copied" : "Copy", keycap: "\u{2318}C",
                symbol: model.isCopied ? "checkmark" : "doc.on.doc",
                identifier: "flash.ai.inline.copy", disabled: !model.hasReply
            ) { model.copyReply() }
            footerActionButton(
                title: "Chat", keycap: "\u{2318}\u{21A9}", symbol: "bubble.left.and.text.bubble.right",
                identifier: "flash.ai.inline.chat", disabled: model.reply == nil
            ) { model.continueInChat() }
        }
        .padding(.horizontal, AiMetrics.spaceMedium)
        .frame(height: AiMetrics.inlineFooterHeight)
        .background(AiMetrics.quietSurfaceFill(dark: isDark))
    }

    private func footerActionButton(
        title: String, keycap: String, symbol: String, identifier: String, disabled: Bool,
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
            .foregroundStyle(disabled ? FlashStyle.textTertiary : FlashStyle.textPrimary)
            .padding(.horizontal, AiMetrics.pillPadH)
            .frame(height: AiMetrics.pillHeight)
            .background(shape.fill(AiMetrics.chipFill(active: false, dark: isDark)))
            .overlay(
                shape.strokeBorder(
                    AiMetrics.chipBorder(active: false, dark: isDark),
                    lineWidth: AiMetrics.dividerWidth))
        }
        .buttonStyle(StitchPlainButtonStyle())
        .disabled(disabled)
        .accessibilityIdentifier(identifier)
    }

    private var hairline: some View {
        Rectangle().fill(FlashStyle.strokeDivider).frame(height: AiMetrics.dividerWidth)
    }

    private var shortcuts: some View {
        ZStack {
            Button("") { model.continueInChat() }
                .keyboardShortcut(.return, modifiers: .command)
            Button("") { model.copyReply() }
                .keyboardShortcut("c", modifiers: .command)
                .disabled(followUpFocused || !model.hasReply)
            Button("") { model.popOut() }
                .keyboardShortcut("o", modifiers: [.command, .shift])
        }
        .opacity(AiMetrics.hidden)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}

/// AppKit host view mounted lazily inside `PanelContentView` while Inline Quick AI is active.
@MainActor
public final class AiInlineQuickHostView: NSView {
    public private(set) var model: AiInlineQuickModel?
    private var hosting: NSHostingView<AnyView>?

    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    @available(*, unavailable)
    public required init?(coder: NSCoder) {
        nil
    }

    public func attach(model: AiInlineQuickModel) {
        self.model = model
        let root = AnyView(AiInlineQuickView(model: model).flashThemed())
        if let hosting {
            hosting.rootView = root
        } else {
            let host = NSHostingView(rootView: root)
            host.translatesAutoresizingMaskIntoConstraints = true
            host.autoresizingMask = [.width, .height]
            host.frame = bounds
            addSubview(host)
            hosting = host
        }
    }

    public override func layout() {
        super.layout()
        hosting?.frame = bounds
    }
}
