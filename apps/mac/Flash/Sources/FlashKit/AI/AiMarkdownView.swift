import AppKit
import SwiftUI

/// Renders an AI reply using `AiMarkdownParser` with per-block Equatable memoization so streaming
/// ticks never re-highlight or re-layout completed blocks.
struct AiMarkdownView: View {
    let text: String
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let blocks = AiMarkdownParser.parse(text)
        VStack(alignment: .leading, spacing: AiMetrics.spaceSmall) {
            ForEach(blocks) { block in
                AiMarkdownBlockView(block: block, isDark: isDark)
                    .equatable()
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// Memoized individual block view so SwiftUI skips unchanged blocks during live streaming.
private struct AiMarkdownBlockView: View, Equatable {
    let block: AiMarkdownBlock
    let isDark: Bool

    nonisolated static func == (lhs: AiMarkdownBlockView, rhs: AiMarkdownBlockView) -> Bool {
        lhs.block == rhs.block && lhs.isDark == rhs.isDark
    }

    var body: some View {
        switch block {
        case .heading(_, let level, let text):
            inline(text).font(headingFont(level))
        case .paragraph(_, let text):
            inline(text).font(FlashTextStyle.body)
        case .bulletList(_, let items):
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                        Text(bulletGlyph(for: item.indent))
                            .font(FlashTextStyle.body)
                            .foregroundStyle(FlashStyle.accentText)
                        inline(item.text).font(FlashTextStyle.body)
                    }
                    .padding(.leading, CGFloat(item.indent) * AiMetrics.listIndentStep)
                }
            }
        case .orderedList(_, let items):
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                        Text("\(item.number).")
                            .font(FlashTextStyle.captionMedium)
                            .foregroundStyle(FlashStyle.accentText)
                            .frame(minWidth: AiMetrics.listMarkerMinWidth, alignment: .trailing)
                        inline(item.text).font(FlashTextStyle.body)
                    }
                    .padding(.leading, CGFloat(item.indent) * AiMetrics.listIndentStep)
                }
            }
        case .taskList(_, let items):
            VStack(alignment: .leading, spacing: AiMetrics.spaceExtraSmall) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                        Image(systemName: item.checked ? "checkmark.square.fill" : "square")
                            .font(FlashTextStyle.settingsRow)
                            .foregroundStyle(item.checked ? FlashStyle.statusSuccess : FlashStyle.textTertiary)
                        inline(item.text)
                            .font(FlashTextStyle.body)
                            .strikethrough(item.checked)
                            .foregroundStyle(item.checked ? FlashStyle.textTertiary : FlashStyle.textPrimary)
                    }
                    .padding(.leading, CGFloat(item.indent) * AiMetrics.listIndentStep)
                }
            }
        case .quote(_, let text):
            HStack(alignment: .top, spacing: AiMetrics.spaceSmall) {
                Rectangle().fill(FlashStyle.accentFill).frame(width: AiMetrics.quoteBarWidth)
                inline(text).font(FlashTextStyle.body).foregroundStyle(FlashStyle.textSecondary)
            }
        case .code(let id, let language, let code, _):
            AiCodeBlockView(id: id, language: language, code: code, isDark: isDark)
        case .table(_, let headers, let alignments, let rows):
            AiMarkdownTableView(headers: headers, alignments: alignments, rows: rows, isDark: isDark)
        case .horizontalRule:
            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(height: AiMetrics.dividerWidth)
                .padding(.vertical, AiMetrics.hrVerticalPad)
        }
    }

    private func headingFont(_ level: Int) -> Font {
        switch level {
        case 1: FlashTextStyle.heading
        case 2: FlashTextStyle.subheading
        default: FlashTextStyle.settingsSection
        }
    }

    private func bulletGlyph(for indent: Int) -> String {
        switch indent % 3 {
        case 0: "\u{2022}"
        case 1: "\u{25E6}"
        default: "\u{25AA}"
        }
    }

    private func inline(_ text: String) -> Text {
        Text(AiMarkdownParser.inlineAttributed(text, dark: isDark)).foregroundStyle(FlashStyle.textPrimary)
    }
}

/// Recessed code card with language badge, Wrap Lines toggle, and auto-resetting Copy button.
private struct AiCodeBlockView: View {
    let id: Int
    let language: String?
    let code: String
    let isDark: Bool

    @State private var isCopied = false
    @State private var wrapLines = false

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.codeCardRadius, style: .continuous)
        let highlighted = AiSyntaxHighlighter.highlight(code, language: language, dark: isDark)
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: AiMetrics.spaceSmall) {
                Text((language?.isEmpty == false) ? (language ?? "code") : "code")
                    .font(AiMetrics.codeLanguageFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                Spacer(minLength: 0)
                Button {
                    wrapLines.toggle()
                } label: {
                    HStack(spacing: AiMetrics.spaceExtraSmall) {
                        Image(systemName: "arrow.uturn.left")
                            .font(FlashTextStyle.badge)
                        Text(wrapLines ? "Wrapped" : "Wrap")
                            .font(FlashTextStyle.badge)
                    }
                    .foregroundStyle(wrapLines ? FlashStyle.accentText : FlashStyle.textSecondary)
                    .padding(.horizontal, AiMetrics.microPillPadH)
                    .padding(.vertical, AiMetrics.microPillPadV)
                    .background(
                        Capsule()
                            .fill(AiMetrics.chipFill(active: wrapLines, dark: isDark))
                    )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Toggle Wrap Lines")
                .accessibilityIdentifier("flash.ai.wrapCode.\(id)")

                Button {
                    AiMarkdownView.copy(code)
                    isCopied = true
                    Task { @MainActor in
                        try? await Task.sleep(for: AiMetrics.copyResetDelay)
                        isCopied = false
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
                    .background(
                        Capsule()
                            .fill(AiMetrics.quietSurfaceFill(dark: isDark))
                    )
                }
                .buttonStyle(StitchPlainButtonStyle())
                .help("Copy Code")
                .accessibilityIdentifier("flash.ai.copyCode.\(id)")
            }
            .padding(.horizontal, AiMetrics.spaceMedium)
            .frame(height: AiMetrics.codeHeaderHeight)
            .background(AiMetrics.codeHeaderFill(dark: isDark))

            Rectangle()
                .fill(FlashStyle.strokeDivider)
                .frame(height: AiMetrics.dividerWidth)

            if wrapLines {
                Text(highlighted)
                    .font(FlashTextStyle.code)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(AiMetrics.spaceMedium)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    Text(highlighted)
                        .font(FlashTextStyle.code)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(AiMetrics.spaceMedium)
                }
            }
        }
        .background(shape.fill(AiMetrics.codeCardFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
    }
}

/// Fast, single-pass, zero-dependency syntax highlighter for fenced AI code blocks.
/// Highlights keywords, types, strings, numbers, attributes/macros, and comments in O(n)
/// so live-streaming replies stay 60fps without regex backtracking.
enum AiSyntaxHighlighter {
    private static let keywords: Set<String> = [
        "func", "struct", "class", "enum", "protocol", "extension", "actor", "let", "var",
        "const", "static", "private", "public", "internal", "fileprivate", "open", "final",
        "override", "mutating", "some", "any", "where", "if", "else", "guard", "switch",
        "case", "default", "for", "in", "while", "repeat", "break", "continue", "return",
        "throw", "throws", "rethrows", "try", "catch", "defer", "do", "import", "as", "is",
        "nil", "true", "false", "self", "Self", "super", "init", "deinit", "async", "await",
        "fn", "pub", "impl", "trait", "mod", "use", "match", "mut", "ref", "move", "crate",
        "unsafe", "extern", "type", "interface", "export", "from", "function", "new", "this",
        "null", "undefined", "void", "typeof", "keyof", "readonly", "def", "elif", "lambda",
        "pass", "with", "yield", "None", "True", "False", "and", "or", "not", "namespace",
        "using", "record", "sealed", "virtual", "abstract", "package", "go", "chan", "select",
        "SELECT", "FROM", "WHERE", "INSERT", "INTO", "UPDATE", "DELETE", "JOIN", "ORDER", "BY",
    ]

    private static let hashCommentLanguages: Set<String> = [
        "py", "python", "sh", "bash", "zsh", "shell", "yaml", "yml", "toml", "ruby", "rb", "r",
    ]

    @MainActor
    static func highlight(_ code: String, language: String?, dark: Bool) -> AttributedString {
        var result = AttributedString()
        let lang = language?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        let supportsHashComment = hashCommentLanguages.contains(lang)
        let chars = Array(code)
        let n = chars.count
        var i = 0

        func append(_ start: Int, _ end: Int, color: Color) {
            var seg = AttributedString(String(chars[start..<end]))
            seg.foregroundColor = color
            result.append(seg)
        }

        let baseColor = FlashStyle.textPrimary
        let kwColor = AiMetrics.syntaxKeyword(dark: dark)
        let typeColor = AiMetrics.syntaxType(dark: dark)
        let strColor = AiMetrics.syntaxString(dark: dark)
        let numColor = AiMetrics.syntaxNumber(dark: dark)
        let attrColor = AiMetrics.syntaxAttribute(dark: dark)
        let cmtColor = AiMetrics.syntaxComment(dark: dark)

        while i < n {
            let c = chars[i]

            if (c == "/" && i + 1 < n && chars[i + 1] == "/") || (supportsHashComment && c == "#") {
                let start = i
                while i < n && chars[i] != "\n" { i += 1 }
                append(start, i, color: cmtColor)
                continue
            }

            if c == "/" && i + 1 < n && chars[i + 1] == "*" {
                let start = i
                i += 2
                while i + 1 < n && !(chars[i] == "*" && chars[i + 1] == "/") { i += 1 }
                i = min(n, i + 2)
                append(start, i, color: cmtColor)
                continue
            }

            if c == "\"" || c == "'" || c == "`" {
                let quote = c
                let start = i
                i += 1
                while i < n {
                    if chars[i] == "\\" && i + 1 < n {
                        i += 2
                        continue
                    }
                    if chars[i] == quote {
                        i += 1
                        break
                    }
                    if chars[i] == "\n" && quote != "`" { break }
                    i += 1
                }
                append(start, i, color: strColor)
                continue
            }

            if (c == "@" || c == "#") && i + 1 < n && isIdentStart(chars[i + 1]) {
                let start = i
                i += 1
                while i < n && isIdentPart(chars[i]) { i += 1 }
                append(start, i, color: attrColor)
                continue
            }

            if c.isNumber && (i == 0 || !isIdentPart(chars[i - 1])) {
                let start = i
                i += 1
                while i < n && (chars[i].isHexDigit || chars[i] == "." || chars[i] == "_" || chars[i] == "x") {
                    i += 1
                }
                append(start, i, color: numColor)
                continue
            }

            if isIdentStart(c) {
                let start = i
                i += 1
                while i < n && isIdentPart(chars[i]) { i += 1 }
                let word = String(chars[start..<i])
                if keywords.contains(word) {
                    append(start, i, color: kwColor)
                } else if let first = word.first, first.isUppercase, word.count > 1 {
                    append(start, i, color: typeColor)
                } else {
                    append(start, i, color: baseColor)
                }
                continue
            }

            if c == "." && i + 1 < n && isIdentStart(chars[i + 1]) {
                append(i, i + 1, color: baseColor)
                i += 1
                let start = i
                while i < n && isIdentPart(chars[i]) { i += 1 }
                append(start, i, color: attrColor)
                continue
            }

            let start = i
            i += 1
            while i < n && !isSpecialStart(chars[i], hashComment: supportsHashComment) {
                i += 1
            }
            append(start, i, color: baseColor)
        }

        return result
    }

    private static func isIdentStart(_ c: Character) -> Bool { c.isLetter || c == "_" }
    private static func isIdentPart(_ c: Character) -> Bool { c.isLetter || c.isNumber || c == "_" }

    private static func isSpecialStart(_ c: Character, hashComment: Bool) -> Bool {
        isIdentStart(c) || c.isNumber || c == "/" || c == "\"" || c == "'" || c == "`"
            || c == "@" || c == "#" || c == "." || (hashComment && c == "#")
    }
}

/// Animated 3-dot staggered pulse indicator shown while Flash AI is thinking / streaming.
struct AiStreamingPulseView: View {
    var label: String? = nil

    var body: some View {
        TimelineView(.animation) { timeline in
            let t = timeline.date.timeIntervalSinceReferenceDate
            HStack(spacing: AiMetrics.spaceSmall) {
                HStack(spacing: AiMetrics.spaceExtraSmall) {
                    ForEach(0..<AiMetrics.pulseDotCount, id: \.self) { index in
                        let wave = (sin(t * AiMetrics.pulseSpeed - Double(index) * AiMetrics.pulsePhaseStep) + 1) / 2
                        let opacity =
                            AiMetrics.pulseOpacityLow
                            + wave * (AiMetrics.pulseOpacityHigh - AiMetrics.pulseOpacityLow)
                        let scale =
                            AiMetrics.pulseScaleLow
                            + CGFloat(wave) * (AiMetrics.pulseScaleHigh - AiMetrics.pulseScaleLow)
                        Circle()
                            .fill(FlashStyle.accentFill)
                            .frame(width: AiMetrics.pulseDotSize, height: AiMetrics.pulseDotSize)
                            .scaleEffect(scale)
                            .opacity(opacity)
                    }
                }
                if let label, !label.isEmpty {
                    Text(label)
                        .font(FlashTextStyle.note)
                        .foregroundStyle(FlashStyle.textTertiary)
                }
            }
        }
        .accessibilityLabel(label ?? "Streaming")
    }
}

/// Real macOS Liquid Glass backdrop hosted inside SwiftUI panels (AI sidebar, floating composer).
struct AiGlassBackdrop: NSViewRepresentable {
    let cornerRadius: CGFloat
    let isDark: Bool
    var isSidebar: Bool = false

    func makeNSView(context: Context) -> GlassBackdropView {
        if isSidebar {
            return GlassBackdropView(
                cornerRadius: cornerRadius,
                fill: { FlashStyle.settingsSidebarGlassFill(for: $0) })
        }
        return GlassBackdropView(
            cornerRadius: cornerRadius,
            fill: { AiMetrics.composerGlassFill(for: $0) })
    }

    func updateNSView(_ view: GlassBackdropView, context: Context) {
        view.applyColors()
    }
}

/// A small rounded glass pill button shared by the AI windows.
struct AiPillButton: View {
    let title: String
    let symbol: String
    var active = false
    var help = ""
    var identifier = ""
    let action: () -> Void
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.pillRadius, style: .continuous)
        Button(action: action) {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: symbol).font(FlashTextStyle.badge)
                if !title.isEmpty {
                    Text(title).font(FlashTextStyle.onboardingCaption)
                }
            }
            .foregroundStyle(active ? FlashStyle.accentText : FlashStyle.textSecondary)
            .padding(.horizontal, AiMetrics.pillPadH)
            .frame(height: AiMetrics.pillHeight)
            .background(shape.fill(AiMetrics.chipFill(active: active, dark: isDark)))
            .overlay(
                shape.strokeBorder(
                    AiMetrics.chipBorder(active: active, dark: isDark),
                    lineWidth: AiMetrics.dividerWidth)
            )
            .contentShape(shape)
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
    var tags: [AiContextTag] = AiContextTag.allCases
    let toggle: (AiContextTag) -> Void

    var body: some View {
        let active = Set(AiContextTag.mentioned(in: prompt))
        HStack(spacing: AiMetrics.spaceExtraSmall) {
            ForEach(tags) { tag in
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

/// Sleek glass capsule model/agent selector grouped cleanly by Local Agent CLIs, Local, and Cloud.
/// Shows ONLY ready models with concise capability badges and an optional `Manage Models...` footer.
struct AiModelPicker: View {
    let models: [AiModelInfo]
    let defaultLabel: String
    var defaultProvider: String = ""
    @Binding var selection: AiModelInfo?
    var onManageModels: (() -> Void)? = nil
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

    private var activeSymbol: String {
        if let selection {
            return AiProviderID.symbolName(selection.providerID)
        }
        if !defaultProvider.isEmpty {
            return AiProviderID.symbolName(defaultProvider)
        }
        return "cpu"
    }

    var body: some View {
        let shape = Capsule(style: .continuous)
        Menu {
            Button("Default (\(defaultLabel.isEmpty ? "Auto" : defaultLabel))") { selection = nil }
            providerGroup("Local Agent CLIs", ids: AiProviderID.cli)
            providerGroup("Local Models", ids: AiProviderID.local)
            providerGroup("Cloud Providers", ids: AiProviderID.cloud)
            if models.isEmpty {
                Divider()
                Text("No ready providers yet")
            }
            if let onManageModels {
                Divider()
                Button("Manage Models\u{2026}") { onManageModels() }
            }
        } label: {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: activeSymbol)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.accentText)
                Text(selection?.name ?? (defaultLabel.isEmpty ? "Auto" : defaultLabel))
                    .font(FlashTextStyle.onboardingCaption)
                    .foregroundStyle(FlashStyle.textPrimary)
                    .lineLimit(AiMetrics.singleLine)
                Image(systemName: "chevron.up.chevron.down")
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.textTertiary)
            }
            .padding(.horizontal, AiMetrics.pillPadH)
            .frame(height: AiMetrics.pillHeight)
            .background(
                shape
                    .fill(AiMetrics.quietSurfaceFill(dark: isDark))
                    .overlay(
                        shape.strokeBorder(
                            AiMetrics.chipBorder(active: false, dark: isDark),
                            lineWidth: AiMetrics.dividerWidth))
            )
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityIdentifier("flash.ai.modelPicker")
    }

    @ViewBuilder
    private func providerGroup(_ title: String, ids: [String]) -> some View {
        let matching = ids.filter { provider in models.contains(where: { $0.providerID == provider }) }
        if !matching.isEmpty {
            Divider()
            ForEach(matching, id: \.self) { provider in
                let list = models.filter { $0.providerID == provider }
                Section("\(title) \u{00B7} \(AiProviderID.displayName(provider))") {
                    ForEach(list, id: \.key) { model in
                        Button(modelTitle(model)) { selection = model }
                    }
                }
            }
        }
    }

    private func modelTitle(_ model: AiModelInfo) -> String {
        var tags: [String] = []
        if model.supportsVision { tags.append("Vision") }
        if model.supportsTools { tags.append("Tools") }
        if tags.isEmpty { return model.name }
        return "\(model.name) (\(tags.joined(separator: ", ")))"
    }
}
