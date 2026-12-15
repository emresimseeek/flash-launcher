import Foundation
import SwiftUI

/// Column alignment parsed from a Markdown table delimiter row.
public enum AiTableAlignment: Equatable, Sendable {
    case leading
    case center
    case trailing

    var horizontalAlignment: HorizontalAlignment {
        switch self {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }

    var frameAlignment: Alignment {
        switch self {
        case .leading: .leading
        case .center: .center
        case .trailing: .trailing
        }
    }
}

/// One unordered list item with zero-based nesting depth.
public struct AiMarkdownListItem: Equatable, Sendable {
    public var indent: Int
    public var text: String

    public init(indent: Int, text: String) {
        self.indent = indent
        self.text = text
    }
}

/// One ordered list item with its parsed ordinal and zero-based nesting depth.
public struct AiMarkdownOrderedItem: Equatable, Sendable {
    public var indent: Int
    public var number: Int
    public var text: String

    public init(indent: Int, number: Int, text: String) {
        self.indent = indent
        self.number = number
        self.text = text
    }
}

/// One GFM task-list item (`- [ ]` / `- [x]`) with zero-based nesting depth.
public struct AiMarkdownTaskItem: Equatable, Sendable {
    public var indent: Int
    public var checked: Bool
    public var text: String

    public init(indent: Int, checked: Bool, text: String) {
        self.indent = indent
        self.checked = checked
        self.text = text
    }
}

/// One parsed Markdown block emitted by `AiMarkdownParser`.
/// Conforming to `Equatable` enables per-block SwiftUI view memoization during live streaming.
public enum AiMarkdownBlock: Equatable, Sendable, Identifiable {
    case heading(id: Int, level: Int, text: String)
    case paragraph(id: Int, text: String)
    case bulletList(id: Int, items: [AiMarkdownListItem])
    case orderedList(id: Int, items: [AiMarkdownOrderedItem])
    case taskList(id: Int, items: [AiMarkdownTaskItem])
    case quote(id: Int, text: String)
    case code(id: Int, language: String?, text: String, isClosed: Bool)
    case table(id: Int, headers: [String], alignments: [AiTableAlignment], rows: [[String]])
    case horizontalRule(id: Int)

    public var id: Int {
        switch self {
        case .heading(let id, _, _), .paragraph(let id, _), .bulletList(let id, _),
            .orderedList(let id, _), .taskList(let id, _), .quote(let id, _),
            .code(let id, _, _, _), .table(let id, _, _, _), .horizontalRule(let id):
            return id
        }
    }
}

/// Single-pass, streaming-safe Markdown block parser supporting headings, paragraphs, tables,
/// ordered lists, nested bullets, task lists, blockquotes, horizontal rules, and unclosed fences.
public enum AiMarkdownParser {
    /// Parses `markdown` into stable sequential blocks suitable for incremental streaming display.
    public static func parse(_ markdown: String) -> [AiMarkdownBlock] {
        let normalized =
            markdown
            .replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        var blocks: [AiMarkdownBlock] = []
        var nextID = 0
        var i = 0
        let count = lines.count

        func takeID() -> Int {
            defer { nextID += 1 }
            return nextID
        }

        while i < count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if trimmed.isEmpty {
                i += 1
                continue
            }

            // Streaming-safe fenced code block (``` or ~~~)
            if let fence = parseFenceStart(line) {
                i += 1
                var codeLines: [String] = []
                var closed = false
                while i < count {
                    if isFenceClose(lines[i], char: fence.char, minCount: fence.length) {
                        closed = true
                        i += 1
                        break
                    }
                    codeLines.append(lines[i])
                    i += 1
                }
                blocks.append(
                    .code(
                        id: takeID(), language: fence.language, text: codeLines.joined(separator: "\n"),
                        isClosed: closed))
                continue
            }

            // ATX heading (#, ##, ###)
            if let heading = parseHeading(trimmed) {
                blocks.append(.heading(id: takeID(), level: heading.level, text: heading.text))
                i += 1
                continue
            }

            // Horizontal rule (---, ***, ___)
            if isHorizontalRule(trimmed) {
                blocks.append(.horizontalRule(id: takeID()))
                i += 1
                continue
            }

            // GFM pipe table (header row + delimiter row + body rows)
            if i + 1 < count,
                let alignments = parseTableDelimiter(lines[i + 1]),
                let headers = parseTableRow(line),
                !headers.isEmpty
            {
                let colCount = max(headers.count, alignments.count)
                let paddedHeaders = padRow(headers, to: colCount)
                let paddedAlignments = padAlignments(alignments, to: colCount)
                i += 2
                var rows: [[String]] = []
                while i < count {
                    let rowTrimmed = lines[i].trimmingCharacters(in: .whitespaces)
                    if rowTrimmed.isEmpty || !rowTrimmed.contains("|") { break }
                    guard let cells = parseTableRow(lines[i]) else { break }
                    rows.append(padRow(cells, to: colCount))
                    i += 1
                }
                blocks.append(
                    .table(id: takeID(), headers: paddedHeaders, alignments: paddedAlignments, rows: rows))
                continue
            }

            // Blockquote (> ...)
            if trimmed.hasPrefix(">") {
                var quoteLines: [String] = []
                while i < count {
                    let qTrimmed = lines[i].trimmingCharacters(in: .whitespaces)
                    guard qTrimmed.hasPrefix(">") else { break }
                    var content = String(qTrimmed.dropFirst())
                    if content.hasPrefix(" ") { content.removeFirst() }
                    quoteLines.append(content)
                    i += 1
                }
                blocks.append(.quote(id: takeID(), text: quoteLines.joined(separator: "\n")))
                continue
            }

            // Task list (- [ ] / - [x])
            if parseTaskItem(line) != nil {
                var items: [AiMarkdownTaskItem] = []
                while i < count, let item = parseTaskItem(lines[i]) {
                    items.append(item)
                    i += 1
                }
                blocks.append(.taskList(id: takeID(), items: items))
                continue
            }

            // Unordered bullet list (supports nested indentation)
            if parseBulletItem(line) != nil {
                var items: [AiMarkdownListItem] = []
                while i < count {
                    if parseTaskItem(lines[i]) != nil { break }
                    guard let item = parseBulletItem(lines[i]) else { break }
                    items.append(item)
                    i += 1
                }
                blocks.append(.bulletList(id: takeID(), items: items))
                continue
            }

            // Ordered list (1. / 2) with optional nesting)
            if parseOrderedItem(line) != nil {
                var items: [AiMarkdownOrderedItem] = []
                while i < count, let item = parseOrderedItem(lines[i]) {
                    items.append(item)
                    i += 1
                }
                blocks.append(.orderedList(id: takeID(), items: items))
                continue
            }

            // Paragraph: collect consecutive plain lines until a block boundary
            var paraLines: [String] = [trimmed]
            i += 1
            while i < count {
                let nextLine = lines[i]
                let nextTrimmed = nextLine.trimmingCharacters(in: .whitespaces)
                if nextTrimmed.isEmpty || isBlockBoundary(lines: lines, index: i) {
                    break
                }
                paraLines.append(nextTrimmed)
                i += 1
            }
            blocks.append(.paragraph(id: takeID(), text: paraLines.joined(separator: "\n")))
        }

        return blocks
    }

    /// Parses inline Markdown (bold, italic, strikethrough, links, inline code with pill tint).
    @MainActor
    public static func inlineAttributed(_ text: String, dark: Bool) -> AttributedString {
        let options = AttributedString.MarkdownParsingOptions(
            interpretedSyntax: .inlineOnlyPreservingWhitespace)
        guard var parsed = try? AttributedString(markdown: text, options: options) else {
            return AttributedString(text)
        }
        let codeTint = AiMetrics.inlineCodeFill(dark: dark)
        for run in parsed.runs {
            if let intent = run.inlinePresentationIntent, intent.contains(.code) {
                parsed[run.range].font = FlashTextStyle.code
                parsed[run.range].backgroundColor = codeTint
            }
            if run.link != nil {
                parsed[run.range].foregroundColor = FlashStyle.accentText
            }
        }
        return parsed
    }

    // MARK: Line Helpers

    private static func isBlockBoundary(lines: [String], index: Int) -> Bool {
        let line = lines[index]
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        if parseFenceStart(line) != nil || parseHeading(trimmed) != nil || isHorizontalRule(trimmed)
            || trimmed.hasPrefix(">") || parseTaskItem(line) != nil || parseBulletItem(line) != nil
            || parseOrderedItem(line) != nil
        {
            return true
        }
        if index + 1 < lines.count, parseTableDelimiter(lines[index + 1]) != nil, parseTableRow(line) != nil {
            return true
        }
        return false
    }

    private static func leadingSpaceCount(_ line: String) -> Int {
        var spaces = 0
        for ch in line {
            if ch == " " {
                spaces += 1
            } else if ch == "\t" {
                spaces += 2
            } else {
                break
            }
        }
        return spaces
    }

    private static func parseFenceStart(_ line: String) -> (char: Character, length: Int, language: String?)? {
        guard leadingSpaceCount(line) <= 3 else { return nil }
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard let first = trimmed.first, first == "`" || first == "~" else { return nil }
        var len = 0
        for ch in trimmed {
            if ch == first { len += 1 } else { break }
        }
        guard len >= 3 else { return nil }
        let rest = String(trimmed.dropFirst(len)).trimmingCharacters(in: .whitespaces)
        // Backtick info string cannot contain backticks (that would be inline code, e.g. ```foo```).
        if first == "`", rest.contains("`") { return nil }
        let lang = rest.split(separator: " ").first.map(String.init)
        return (first, len, (lang?.isEmpty == false) ? lang?.lowercased() : nil)
    }

    private static func isFenceClose(_ line: String, char: Character, minCount: Int) -> Bool {
        guard leadingSpaceCount(line) <= 3 else { return false }
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.count >= minCount else { return false }
        return trimmed.allSatisfy { $0 == char }
    }

    private static func parseHeading(_ trimmed: String) -> (level: Int, text: String)? {
        var hashes = 0
        for ch in trimmed {
            if ch == "#" { hashes += 1 } else { break }
        }
        guard (1...6).contains(hashes) else { return nil }
        let after = trimmed.dropFirst(hashes)
        guard after.first == " " else { return nil }
        let text = String(after.dropFirst()).trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        return (min(hashes, 3), text)
    }

    private static func isHorizontalRule(_ trimmed: String) -> Bool {
        let compact = trimmed.filter { $0 != " " && $0 != "\t" }
        guard compact.count >= 3, let first = compact.first, first == "-" || first == "*" || first == "_" else {
            return false
        }
        return compact.allSatisfy { $0 == first }
    }

    private static func parseTaskItem(_ line: String) -> AiMarkdownTaskItem? {
        let spaces = leadingSpaceCount(line)
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.count >= 5,
            let marker = trimmed.first, marker == "-" || marker == "*" || marker == "+"
        else { return nil }
        let rest = trimmed.dropFirst()
        guard rest.first == " " else { return nil }
        let box = rest.dropFirst()
        if box.hasPrefix("[ ] ") || box == "[ ]" {
            let text = String(box.dropFirst(3)).trimmingCharacters(in: .whitespaces)
            return AiMarkdownTaskItem(indent: spaces / 2, checked: false, text: text)
        }
        if box.hasPrefix("[x] ") || box.hasPrefix("[X] ") || box == "[x]" || box == "[X]" {
            let text = String(box.dropFirst(3)).trimmingCharacters(in: .whitespaces)
            return AiMarkdownTaskItem(indent: spaces / 2, checked: true, text: text)
        }
        return nil
    }

    private static func parseBulletItem(_ line: String) -> AiMarkdownListItem? {
        let spaces = leadingSpaceCount(line)
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard let marker = trimmed.first, marker == "-" || marker == "*" || marker == "+" else { return nil }
        let rest = trimmed.dropFirst()
        guard rest.first == " " else { return nil }
        let text = String(rest.dropFirst()).trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        return AiMarkdownListItem(indent: spaces / 2, text: text)
    }

    private static func parseOrderedItem(_ line: String) -> AiMarkdownOrderedItem? {
        let spaces = leadingSpaceCount(line)
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        var digits = ""
        var idx = trimmed.startIndex
        while idx < trimmed.endIndex, trimmed[idx].isASCII, trimmed[idx].isNumber {
            digits.append(trimmed[idx])
            idx = trimmed.index(after: idx)
        }
        guard !digits.isEmpty, digits.count <= 6, let number = Int(digits), idx < trimmed.endIndex else {
            return nil
        }
        let delim = trimmed[idx]
        guard delim == "." || delim == ")" else { return nil }
        let next = trimmed.index(after: idx)
        guard next < trimmed.endIndex, trimmed[next] == " " else { return nil }
        let text = String(trimmed[trimmed.index(after: next)...]).trimmingCharacters(in: .whitespaces)
        guard !text.isEmpty else { return nil }
        return AiMarkdownOrderedItem(indent: spaces / 2, number: number, text: text)
    }

    private static func parseTableRow(_ line: String) -> [String]? {
        var trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.contains("|") else { return nil }
        if trimmed.hasPrefix("|") { trimmed.removeFirst() }
        if trimmed.hasSuffix("|") && !trimmed.hasSuffix("\\|") { trimmed.removeLast() }
        var cells: [String] = []
        var current = ""
        var escaped = false
        for ch in trimmed {
            if escaped {
                current.append(ch)
                escaped = false
            } else if ch == "\\" {
                escaped = true
            } else if ch == "|" {
                cells.append(current.trimmingCharacters(in: .whitespaces))
                current = ""
            } else {
                current.append(ch)
            }
        }
        if escaped { current.append("\\") }
        cells.append(current.trimmingCharacters(in: .whitespaces))
        return cells.isEmpty ? nil : cells
    }

    private static func parseTableDelimiter(_ line: String) -> [AiTableAlignment]? {
        guard let cells = parseTableRow(line), !cells.isEmpty else { return nil }
        var alignments: [AiTableAlignment] = []
        for raw in cells {
            let cell = raw.trimmingCharacters(in: .whitespaces)
            guard cell.count >= 3 else { return nil }
            let leftColon = cell.hasPrefix(":")
            let rightColon = cell.hasSuffix(":")
            let core = cell.dropFirst(leftColon ? 1 : 0).dropLast(rightColon ? 1 : 0)
            guard !core.isEmpty, core.allSatisfy({ $0 == "-" }) else { return nil }
            if leftColon && rightColon {
                alignments.append(.center)
            } else if rightColon {
                alignments.append(.trailing)
            } else {
                alignments.append(.leading)
            }
        }
        return alignments
    }

    private static func padRow(_ row: [String], to count: Int) -> [String] {
        if row.count == count { return row }
        if row.count > count { return Array(row.prefix(count)) }
        return row + Array(repeating: "", count: count - row.count)
    }

    private static func padAlignments(_ alignments: [AiTableAlignment], to count: Int) -> [AiTableAlignment] {
        if alignments.count == count { return alignments }
        if alignments.count > count { return Array(alignments.prefix(count)) }
        return alignments + Array(repeating: .leading, count: count - alignments.count)
    }
}
