import FlashCore
import Foundation
import Observation

/// The rules the core checks a snippet against, mirrored for instant feedback. The core stays the
/// authority: its refusal (a keyword clash, for one) is shown as it says it.
public enum SnippetRules {
    public static let maxNameBytes = 256
    public static let minKeyword = 2
    public static let maxKeyword = 64
    public static let maxKeywordBytes = 256
    public static let maxTextBytes = 65_536

    public static func nameError(_ name: String) -> String? {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return "A name is needed" }
        if trimmed.utf8.count > maxNameBytes { return "A name has at most 256 bytes" }
        if trimmed.unicodeScalars.contains(where: isControl) { return "A name may not contain control characters" }
        return nil
    }

    public static func keywordError(_ keyword: String) -> String? {
        if keyword.isEmpty { return nil }
        let scalars = keyword.unicodeScalars
        if scalars.count < minKeyword { return "A keyword needs at least 2 characters" }
        if scalars.count > maxKeyword || keyword.utf8.count > maxKeywordBytes {
            return "A keyword has at most 64 characters"
        }
        if scalars.contains(where: { $0.properties.isWhitespace }) { return "A keyword may not contain whitespace" }
        if scalars.contains(where: isControl) { return "A keyword may not contain control characters" }
        if scalars.contains(where: isCombining) { return "A keyword may not contain combining marks" }
        return nil
    }

    public static func textError(_ text: String) -> String? {
        if text.isEmpty { return "A text is needed" }
        if text.utf8.count > maxTextBytes { return "A text has at most 65 536 bytes" }
        let allowed: Set<UInt32> = [0x0A, 0x0D, 0x09]
        if text.unicodeScalars.contains(where: { isControl($0) && !allowed.contains($0.value) }) {
            return "Only line breaks and tabs may be control characters"
        }
        return nil
    }

    /// Rust's `char::is_control`: the general category Cc.
    static func isControl(_ scalar: Unicode.Scalar) -> Bool {
        scalar.properties.generalCategory == .control
    }

    static func isCombining(_ scalar: Unicode.Scalar) -> Bool {
        switch scalar.properties.generalCategory {
        case .nonspacingMark, .spacingMark, .enclosingMark: return true
        default: return false
        }
    }
}

/// The Snippets page: the list, its search, the edit form, the expansion switch and the paste
/// threshold. Writes go to the core on a utility task, since they wait for the disk.
@MainActor
@Observable
public final class SnippetEditorModel {
    /// Placeholder items offered in the Snippets editor's "Insert Placeholder" menu.
    public struct PlaceholderMenuItem: Sendable, Equatable {
        public let title: String
        public let snippet: String
    }

    public static let placeholderMenuItems: [PlaceholderMenuItem] = [
        PlaceholderMenuItem(title: "Date", snippet: "{date}"),
        PlaceholderMenuItem(title: "Time", snippet: "{time}"),
        PlaceholderMenuItem(title: "Date & Time", snippet: "{datetime}"),
        PlaceholderMenuItem(title: "Day of Week", snippet: "{day}"),
        PlaceholderMenuItem(title: "Clipboard", snippet: "{clipboard}"),
        PlaceholderMenuItem(title: "Cursor", snippet: "{cursor}"),
        PlaceholderMenuItem(title: "UUID", snippet: "{uuid}"),
        PlaceholderMenuItem(title: "Snippet", snippet: "{snippet name=\"\"}"),
        PlaceholderMenuItem(title: "Argument", snippet: "{argument name=\"\"}"),
    ]

    /// Rendered preview shown under the editor when at least one placeholder renders.
    public struct Preview: Sendable, Equatable {
        public let before: String
        public let after: String
        public let hasCursor: Bool

        public var displayText: String {
            hasCursor ? "\(before)|\(after)" : before
        }
    }

    @ObservationIgnored private var core: CoreClient
    @ObservationIgnored private let dateWords: DateWordsProvider
    @ObservationIgnored private var previewGeneration: UInt64 = 0
    /// A write finished: the watcher reads the list again, and the first expandable save without the
    /// grant may open the permission sheet.
    @ObservationIgnored public var onSaved: (@MainActor ([Snippet]) -> Void)?
    @ObservationIgnored public var onExpandChanged: (@MainActor (Bool) -> Void)?
    @ObservationIgnored public var onOpenPermission: (@MainActor () -> Void)?
    @ObservationIgnored public var onOpenPasteboardPane: (@MainActor () -> Void)?
    /// Runs a core write off main; inline in the tests.
    @ObservationIgnored public var runWrite: (@escaping @Sendable () -> Void, @escaping @MainActor () -> Void) -> Void

    public var snippets: [Snippet] = []
    public var search = ""
    public var selection: Int64?
    public var name = ""
    public var keyword = ""
    public var text = ""
    public var tags = ""
    /// The snippet the form edits; nil for a new one.
    public var editingID: Int64?
    public var isEditing = false
    public var coreError: String?
    public var isExpandOn = true
    public var expansionMode = "immediately"
    public var withinWords = false
    public var threshold = 100
    public var thresholdError: String?
    public var pendingDelete: Snippet?
    public var isSaving = false
    public var preview: Preview?

    public init(
        core: CoreClient,
        dateWords: DateWordsProvider = DateWordsProvider(),
        runWrite: @escaping (@escaping @Sendable () -> Void, @escaping @MainActor () -> Void) -> Void = { work, done in
            Task(priority: .utility) {
                await Task.detached(priority: .utility) { work() }.value
                await MainActor.run { done() }
            }
        }
    ) {
        self.core = core
        self.dateWords = dateWords
        self.runWrite = runWrite
        reloadSettings()
    }

    /// The window is going away: it lets go of the core first, so quit frees the core in order.
    public func detach() { core = UnavailableCore() }

    public func reloadSettings() {
        isExpandOn = core.expandSetting()
        expansionMode = core.stringSetting("snippets.expansion") ?? "immediately"
        withinWords = core.boolSetting("snippets.within_words") ?? true
        threshold = core.intSetting("snippets.paste_threshold") ?? 100
    }

    /// Filters by name and keyword in the app; the search text never reaches the core.
    public var filtered: [Snippet] {
        let wanted = search.trimmingCharacters(in: .whitespaces)
        guard !wanted.isEmpty else { return snippets }
        return snippets.filter {
            $0.name.range(of: wanted, options: [.caseInsensitive, .diacriticInsensitive]) != nil
                || $0.keyword.range(of: wanted, options: [.caseInsensitive]) != nil
        }
    }

    public var countText: String { snippets.count == 1 ? "1 snippet" : "\(snippets.count) snippets" }

    public var nameError: String? { isEditing ? SnippetRules.nameError(name) : nil }
    public var keywordError: String? { isEditing ? (SnippetRules.keywordError(keyword) ?? coreError) : nil }
    public var textError: String? { isEditing ? SnippetRules.textError(text) : nil }
    public var canSave: Bool {
        isEditing && !isSaving && SnippetRules.nameError(name) == nil && SnippetRules.keywordError(keyword) == nil
            && SnippetRules.textError(text) == nil
    }

    public func replace(_ list: [Snippet]) {
        snippets = list
        if let selection, !list.contains(where: { $0.id == selection }) {
            self.selection = nil
        }
    }

    public func startNew(text initialText: String = "") {
        editingID = nil
        selection = nil
        name = ""
        keyword = ""
        text = initialText
        tags = ""
        coreError = nil
        previewGeneration &+= 1
        preview = nil
        isEditing = true
        if !initialText.isEmpty {
            updatePreview()
        }
    }

    public func select(_ id: Int64?) {
        selection = id
        guard let id, let entry = snippets.first(where: { $0.id == id }) else { return }
        editingID = id
        name = entry.name
        keyword = entry.keyword
        text = entry.text
        tags = TagText.toDisplay(entry.tags)
        coreError = nil
        isEditing = true
        updatePreview()
    }

    /// Inserts a placeholder token into the snippet text and refreshes the live preview.
    public func insertPlaceholder(_ token: String) {
        text.append(token)
        updatePreview()
    }

    /// Re-renders `text` off main and updates `preview` only if this is still the latest edit.
    /// Reads clipboard history as it is without triggering a watcher check.
    public func updatePreview() {
        previewGeneration &+= 1
        let gen = previewGeneration
        let source = text
        guard !source.isEmpty, SnippetRules.textError(source) == nil else {
            preview = nil
            return
        }
        let core = self.core
        let req = SnippetRenderRequest(
            utcOffsetSeconds: dateWords.utcOffsetSeconds(),
            clipboardUnrecorded: false,
            dateWords: dateWords.currentWords()
        )
        let box = PreviewOutcome()
        runWrite(
            {
                box.set(try? core.renderSnippet(source, request: req))
            },
            { [weak self] in
                guard let self, self.previewGeneration == gen else { return }
                guard let rendered = box.read() else {
                    self.preview = nil
                    return
                }
                let hasCursor = rendered.cursorAt < rendered.text.endIndex
                if rendered.text == source && !hasCursor {
                    self.preview = nil
                    return
                }
                self.preview = Preview(
                    before: String(rendered.text[..<rendered.cursorAt]),
                    after: String(rendered.text[rendered.cursorAt...]),
                    hasCursor: hasCursor
                )
            })
    }

    public func revert() {
        if let editingID {
            select(editingID)
        } else {
            startNew()
        }
    }

    /// Keyword edits clear the core's last refusal, which was about the old keyword.
    public func keywordChanged() { coreError = nil }

    public func save() {
        guard canSave else { return }
        isSaving = true
        let core = self.core
        let (id, name, keyword, text, tags) = (
            editingID, self.name, self.keyword, self.text, TagText.toCore(self.tags)
        )
        let outcome = SaveOutcome()
        runWrite(
            {
                do throws(FlashError) {
                    let saved = try core.putSnippet(
                        SnippetInput(id: id ?? 0, name: name, keyword: keyword, text: text, tags: tags))
                    outcome.set(id: saved, error: nil)
                    outcome.setList((try? core.snippetList()) ?? [])
                } catch {
                    outcome.set(id: nil, error: error.message)
                }
            },
            { [weak self] in
                guard let self else { return }
                self.isSaving = false
                let result = outcome.read()
                if let error = result.error {
                    // The core's own words, under the Keyword field; the edit stays.
                    self.coreError = error
                    return
                }
                self.replace(result.list)
                if let saved = result.id { self.select(saved) }
                self.onSaved?(result.list)
            })
    }

    public func requestDelete(_ id: Int64? = nil) {
        guard let target = id ?? selection, let entry = snippets.first(where: { $0.id == target }) else { return }
        pendingDelete = entry
    }

    public var deleteQuestion: String {
        "Delete “\(pendingDelete?.name ?? "")”? Its alias and hotkey are removed too."
    }

    public func confirmDelete() {
        guard let entry = pendingDelete else { return }
        pendingDelete = nil
        let core = self.core
        let outcome = SaveOutcome()
        runWrite(
            {
                do throws(FlashError) {
                    try core.removeSnippet(id: entry.id)
                    outcome.set(id: nil, error: nil)
                } catch {
                    outcome.set(id: nil, error: error.message)
                }
                outcome.setList((try? core.snippetList()) ?? [])
            },
            { [weak self] in
                guard let self else { return }
                let result = outcome.read()
                self.replace(result.list)
                if self.editingID == entry.id {
                    self.isEditing = false
                    self.editingID = nil
                }
                self.onSaved?(result.list)
            })
    }

    public func cancelDelete() { pendingDelete = nil }

    public func setExpand(_ on: Bool) {
        isExpandOn = on
        onExpandChanged?(on)
    }

    public func setExpansionMode(_ mode: String) {
        do {
            try core.setSetting("snippets.expansion", TomlList.encodeString(mode))
            expansionMode = mode
        } catch {
            thresholdError = error.message
        }
    }

    public func setWithinWords(_ on: Bool) {
        do {
            try core.setSetting("snippets.within_words", on ? "true" : "false")
            withinWords = on
        } catch {
            thresholdError = error.message
        }
    }

    public func setThreshold(_ value: Int) {
        do {
            try core.setSetting("snippets.paste_threshold", String(value))
            threshold = value
            thresholdError = nil
        } catch {
            thresholdError = error.message
        }
    }
}

/// A write's result, handed from the utility task back to main.
final class SaveOutcome: @unchecked Sendable {
    // Written on the utility task, read on main after it ended; the lock orders the two.
    private let lock = NSLock()
    private var id: Int64?
    private var error: String?
    private var list: [Snippet] = []

    func set(id: Int64?, error: String?) {
        lock.lock()
        self.id = id
        self.error = error
        lock.unlock()
    }

    func setList(_ list: [Snippet]) {
        lock.lock()
        self.list = list
        lock.unlock()
    }

    func read() -> (id: Int64?, error: String?, list: [Snippet]) {
        lock.lock()
        defer { lock.unlock() }
        return (id, error, list)
    }
}

final class PreviewOutcome: @unchecked Sendable {
    private let lock = NSLock()
    private var rendered: RenderedSnippet?

    func set(_ value: RenderedSnippet?) {
        lock.lock()
        rendered = value
        lock.unlock()
    }

    func read() -> RenderedSnippet? {
        lock.lock()
        defer { lock.unlock() }
        return rendered
    }
}
