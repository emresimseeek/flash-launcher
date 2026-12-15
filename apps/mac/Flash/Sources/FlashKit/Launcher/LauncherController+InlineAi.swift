import AppKit
import FlashCore

extension LauncherController {
    /// True while Inline Quick AI is presented right inside `LauncherPanel`.
    public var isShowingInlineQuickAi: Bool {
        content.showsInlineQuickAi
    }

    /// Presents the Inline Quick AI surface inside the Launcher panel without closing the panel.
    public func presentInlineQuickAi(model: AiInlineQuickModel, fieldText: String? = nil) {
        content.inlineQuickAi.attach(model: model)
        content.showsClipboardHint = false
        content.showsInlineQuickAi = true
        if let fieldText {
            content.field.stringValue = fieldText
            if let editor = content.field.currentEditor() {
                let end = (fieldText as NSString).length
                editor.selectedRange = NSRange(location: end, length: 0)
            }
        }
        content.show(.list)
        if !grown {
            grown = true
            setPanelFrame()
        }
        content.needsLayout = true
    }

    /// Dismisses Inline Quick AI and restores the normal Root Search surface.
    public func dismissInlineQuickAi(clearField: Bool = false) {
        guard content.showsInlineQuickAi else { return }
        content.showsInlineQuickAi = false
        content.showsClipboardHint = session.scope == .root
        if clearField {
            content.field.stringValue = ""
            session.textChanged("")
        }
        refreshContent()
    }

    /// Routes `"? "` prefix typing in Root Search directly into Inline Quick AI.
    func handleInlineQuickAiTextChange(_ currentText: String) -> Bool {
        guard session.scope == .root, !isPresentingWebPanel else { return false }
        if currentText.hasPrefix("? ") {
            let prompt = String(currentText.dropFirst(2))
            if onInlineQuickAiPrefix?(prompt, false) == true {
                growIfNeeded()
                return true
            }
            return false
        }
        if content.showsInlineQuickAi {
            if let inlineModel = content.inlineQuickAi.model {
                if inlineModel.enteredByPrefix {
                    dismissInlineQuickAi(clearField: false)
                    return false
                }
                inlineModel.prompt = currentText
            }
            return true
        }
        return false
    }

    /// Handles `↩` (ask or paste finished reply) and `Esc` (stop stream, then dismiss inline AI)
    /// while Inline Quick AI is active inside `LauncherPanel`.
    func handleInlineQuickAiCommand(_ commandSelector: Selector) -> Bool {
        guard content.showsInlineQuickAi, let inlineModel = content.inlineQuickAi.model else {
            return false
        }
        switch commandSelector {
        case #selector(NSResponder.insertNewline(_:)):
            let raw = content.field.stringValue
            let stripped = raw.hasPrefix("? ") ? String(raw.dropFirst(2)) : raw
            let trimmed = stripped.trimmingCharacters(in: .whitespacesAndNewlines)
            if inlineModel.hasReply && !inlineModel.isActiveStream
                && (trimmed.isEmpty || trimmed == inlineModel.lastSubmittedPrompt)
            {
                inlineModel.pasteReply()
                return true
            }
            if !trimmed.isEmpty {
                _ = inlineModel.ask(trimmed)
            }
            return true
        case #selector(NSResponder.cancelOperation(_:)):
            if inlineModel.isActiveStream {
                _ = inlineModel.stopOrDismiss()
                return true
            }
            dismissInlineQuickAi(clearField: true)
            return true
        default:
            return false
        }
    }
}
