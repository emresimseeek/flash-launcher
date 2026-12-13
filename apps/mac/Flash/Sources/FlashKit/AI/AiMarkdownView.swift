import AppKit
import SwiftUI

/// Renders an AI reply with the Notes Markdown parser; every fenced code block renders inside a
/// distinct recessed card with a lowercase monospace language header and auto-resetting Copy pill.
struct AiMarkdownView: View {
    let text: String
    @State private var copiedBlock: Int?
    private var isDark: Bool { FlashThemeStore.shared.isDarkTheme }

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
        case .code(let id, let language, let code):
            codeBlock(id: id, language: language, code: code)
        case .paragraph(_, let text):
            inline(text).font(FlashTextStyle.body)
        }
    }

    private func inline(_ text: String) -> Text {
        Text(NotesWindowModel.inlineAttributedMarkdown(text)).foregroundStyle(FlashStyle.textPrimary)
    }

    private func codeBlock(id: Int, language: String?, code: String) -> some View {
        let shape = RoundedRectangle(cornerRadius: AiMetrics.codeCardRadius, style: .continuous)
        let isCopied = copiedBlock == id
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: AiMetrics.spaceSmall) {
                Text((language?.isEmpty == false) ? (language ?? "code") : "code")
                    .font(AiMetrics.codeLanguageFont)
                    .foregroundStyle(FlashStyle.textTertiary)
                Spacer(minLength: 0)
                Button {
                    Self.copy(code)
                    copiedBlock = id
                    Task { @MainActor in
                        try? await Task.sleep(for: AiMetrics.copyResetDelay)
                        if copiedBlock == id {
                            copiedBlock = nil
                        }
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

            ScrollView(.horizontal, showsIndicators: false) {
                Text(AiSyntaxHighlighter.highlight(code, language: language, dark: isDark))
                    .font(FlashTextStyle.code)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(AiMetrics.spaceMedium)
            }
        }
        .background(shape.fill(AiMetrics.codeCardFill(dark: isDark)))
        .clipShape(shape)
        .overlay(shape.strokeBorder(FlashStyle.strokeDivider, lineWidth: AiMetrics.dividerWidth))
    }

    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }
}

/// Fast, single-pass, zero-dependency syntax highlighter for fenced AI code blocks.
/// Highlights keywords, types, strings, numbers, attributes/macros, and comments in O(n)
/// so live-streaming replies stay 60fps without regex backtracking.
enum AiSyntaxHighlighter {
    private static let keywords: Set<String> = [
        // Swift / Rust / TS / JS / Python / C# / Go / SQL common keywords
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

            // Line comment: // or # (for Python/Shell/YAML/TOML)
            if (c == "/" && i + 1 < n && chars[i + 1] == "/")
                || (supportsHashComment && c == "#")
            {
                let start = i
                while i < n && chars[i] != "\n" { i += 1 }
                append(start, i, color: cmtColor)
                continue
            }

            // Block comment: /* ... */
            if c == "/" && i + 1 < n && chars[i + 1] == "*" {
                let start = i
                i += 2
                while i + 1 < n && !(chars[i] == "*" && chars[i + 1] == "/") { i += 1 }
                i = min(n, i + 2)
                append(start, i, color: cmtColor)
                continue
            }

            // String literal: "...", '...', `...`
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

            // Attribute or macro: @MainActor, #expect, #include
            if (c == "@" || c == "#") && i + 1 < n && isIdentStart(chars[i + 1]) {
                let start = i
                i += 1
                while i < n && isIdentPart(chars[i]) { i += 1 }
                append(start, i, color: attrColor)
                continue
            }

            // Number literal
            if c.isNumber && (i == 0 || !isIdentPart(chars[i - 1])) {
                let start = i
                i += 1
                while i < n && (chars[i].isHexDigit || chars[i] == "." || chars[i] == "_" || chars[i] == "x") {
                    i += 1
                }
                append(start, i, color: numColor)
                continue
            }

            // Identifier: keyword, type (UpperCamelCase), or plain identifier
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

            // Dot-prefixed member (.horizontal, .padding) -> subtle accent attribute tint
            if c == "." && i + 1 < n && isIdentStart(chars[i + 1]) {
                append(i, i + 1, color: baseColor)
                i += 1
                let start = i
                while i < n && isIdentPart(chars[i]) { i += 1 }
                append(start, i, color: attrColor)
                continue
            }

            // Plain punctuation / whitespace run
            let start = i
            i += 1
            while i < n && !isSpecialStart(chars[i], hashComment: supportsHashComment) {
                i += 1
            }
            append(start, i, color: baseColor)
        }

        return result
    }

    private static func isIdentStart(_ c: Character) -> Bool {
        c.isLetter || c == "_"
    }

    private static func isIdentPart(_ c: Character) -> Bool {
        c.isLetter || c.isNumber || c == "_"
    }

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

/// Sleek glass capsule model/agent selector grouped cleanly by Local Agent CLIs, Local, and Cloud.
struct AiModelPicker: View {
    let models: [AiModelInfo]
    let defaultLabel: String
    var defaultProvider: String = ""
    @Binding var selection: AiModelInfo?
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
            Button("Default (\(defaultLabel))") { selection = nil }
            providerGroup("Local Agent CLIs", ids: AiProviderID.cli)
            providerGroup("Local Models", ids: AiProviderID.local)
            providerGroup("Cloud Providers", ids: AiProviderID.cloud)
        } label: {
            HStack(spacing: AiMetrics.spaceExtraSmall) {
                Image(systemName: activeSymbol)
                    .font(FlashTextStyle.badge)
                    .foregroundStyle(FlashStyle.accentText)
                Text(selection?.name ?? defaultLabel)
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
                        Button(model.name) { selection = model }
                    }
                }
            }
        }
    }
}
