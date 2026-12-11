import Foundation

/// Whether the empty window leads with the release-notes row: after an update, until the user
/// opens or dismisses it. A fresh install has nothing new to tell, so it just remembers the
/// version.
@MainActor
public final class WhatsNew {
    public static let storeKey = "lastSeenVersion"
    /// What a build without its own CHANGELOG.md section carries.
    public static let placeholder = "No release notes for this build."

    private let store: KeyValueStore
    public let version: String
    public let notes: String
    public private(set) var showsRow: Bool
    /// The row came or went.
    public var onChange: (@MainActor () -> Void)?

    public init(store: KeyValueStore, version: String, notes: String) {
        self.store = store
        self.version = version
        self.notes = notes
        let seen = store.string(forKey: Self.storeKey)
        let placeholderOnly = notes.trimmingCharacters(in: .whitespacesAndNewlines) == Self.placeholder
        if let seen, seen != version, !placeholderOnly {
            showsRow = true
        } else {
            showsRow = false
            // A fresh install, or notes that say nothing: the version counts as seen.
            if seen != version {
                store.set(version, forKey: Self.storeKey)
            }
        }
    }

    /// Opening the notes, or Dismiss in the action list.
    public func markSeen() {
        store.set(version, forKey: Self.storeKey)
        guard showsRow else { return }
        showsRow = false
        onChange?()
    }

    /// The bundled notes, or the placeholder when the file is missing.
    public static func bundledNotes(bundle: Bundle = .main) -> String {
        guard let url = bundle.url(forResource: "WhatsNew", withExtension: "md"),
            let text = try? String(contentsOf: url, encoding: .utf8)
        else { return placeholder }
        return text
    }
}

/// One line of the release notes as the window draws it. SwiftUI's `Text` renders inline
/// Markdown only, so block structure (headings, bullets) is read here line by line.
public enum NotesLine: Equatable, Sendable {
    case heading(String)
    case subheading(String)
    case bullet(String)
    case text(String)
    case blank

    public static func classify(_ text: String) -> [NotesLine] {
        text.split(separator: "\n", omittingEmptySubsequences: false).map { raw in
            let line = String(raw)
            if line.hasPrefix("### ") { return .subheading(String(line.dropFirst(4))) }
            if line.hasPrefix("## ") { return .heading(String(line.dropFirst(3))) }
            if line.hasPrefix("- ") || line.hasPrefix("* ") { return .bullet(String(line.dropFirst(2))) }
            if line.trimmingCharacters(in: .whitespaces).isEmpty { return .blank }
            return .text(line)
        }
    }

    /// Replaces raw GitHub pull-request and compare URLs with compact clickable Markdown links so
    /// auto-generated release notes wrap cleanly inside the What's New window.
    public static func compactGitHubLinks(_ text: String) -> String {
        var out = text
        if let prRegex = try? NSRegularExpression(
            pattern: #"(?<!\()https://github\.com/[^/\s]+/[^/\s]+/pull/(\d+)"#)
        {
            let range = NSRange(out.startIndex..., in: out)
            out = prRegex.stringByReplacingMatches(in: out, range: range, withTemplate: "[#$1]($0)")
        }
        if let cmpRegex = try? NSRegularExpression(
            pattern: #"(?<!\()https://github\.com/[^/\s]+/[^/\s]+/compare/([^\s)]+)"#)
        {
            let range = NSRange(out.startIndex..., in: out)
            out = cmpRegex.stringByReplacingMatches(in: out, range: range, withTemplate: "[$1]($0)")
        }
        return out
    }

    /// The line's inline Markdown (bold, links, code); plain text when it does not parse.
    public static func inline(_ text: String) -> AttributedString {
        let formatted = compactGitHubLinks(text)
        return
            (try? AttributedString(
                markdown: formatted,
                options: AttributedString.MarkdownParsingOptions(interpretedSyntax: .inlineOnlyPreservingWhitespace)
            )) ?? AttributedString(formatted)
    }
}
