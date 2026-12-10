import CFlash

/// A named text with a typed keyword; the keyword expands while typing anywhere.
public struct Snippet: Sendable, Equatable, Identifiable {
    /// Never reused, even after the snippet is removed.
    public let id: Int64
    public let name: String
    public let keyword: String
    public let text: String
    /// LF-joined normalized tags; empty when none.
    public let tags: String
    /// True when the keyword conflicts with an older snippet's: listed and searchable, never
    /// expands.
    public let isDisabled: Bool

    public init(
        id: Int64, name: String, keyword: String, text: String, tags: String = "", isDisabled: Bool = false
    ) {
        self.id = id
        self.name = name
        self.keyword = keyword
        self.text = text
        self.tags = tags
        self.isDisabled = isDisabled
    }

    /// Individual tag labels split on LF.
    public var tagList: [String] {
        tags.isEmpty ? [] : tags.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
    }
}

/// Input to `Core.putSnippet(_:)`.
public struct SnippetInput: Sendable, Equatable {
    public var id: Int64
    public var name: String
    public var keyword: String
    public var text: String
    public var tags: String

    public init(id: Int64 = 0, name: String, keyword: String = "", text: String, tags: String = "") {
        self.id = id
        self.name = name
        self.keyword = keyword
        self.text = text
        self.tags = tags
    }
}

/// One `{argument}` declaration returned by `Core.itemArguments(itemKey:)`.
public struct ArgumentSpec: Sendable, Equatable {
    public let name: String
    public let defaultValue: String
    public let options: [String]
    public let isRequired: Bool

    public init(name: String, defaultValue: String = "", options: [String] = [], isRequired: Bool = false) {
        self.name = name
        self.defaultValue = defaultValue
        self.options = options
        self.isRequired = isRequired
    }
}

/// One key the key monitor saw.
public enum KeyEvent: Sendable {
    /// A typed character, as one Unicode scalar.
    case character(Unicode.Scalar)
    case backspace
    case enter
    /// A caret move, a click, IME marked text: anything that ends a word.
    case other
}

/// How the app inserts an expansion.
public enum ExpandMode: Sendable {
    /// By synthetic key presses.
    case type
    /// By a clipboard paste.
    case paste
}

/// What a typed key means for the app.
public enum KeyDecision: Sendable, Equatable {
    case none
    /// Delete `erase` characters before the caret, then insert `text` as `mode` says.
    case expand(erase: Int, text: String, mode: ExpandMode)
    /// Delete `erase` characters before the caret, render `template` off the key thread with
    /// `Core.renderSnippet(_:request:)`, and insert the rendered text.
    case expandTemplate(erase: Int, template: String)
    /// Like `.expand`, then re-emit the kept delimiter character.
    case expandThenKey(erase: Int, text: String, mode: ExpandMode)
    /// Like `.expandTemplate`, then re-emit the kept delimiter character.
    case expandTemplateThenKey(erase: Int, template: String)
    /// Prompt for `{argument}` values for snippet `snippetId`, then erase `erase` chars and insert.
    case expandArguments(erase: Int, snippetId: String)
    /// Like `.expandArguments`, then re-emit the kept delimiter character.
    case expandArgumentsThenKey(erase: Int, snippetId: String)
}

/// Per-call OS facts for rendering a snippet template or quicklink.
public struct SnippetRenderRequest: Sendable, Equatable {
    /// Local time minus UTC now, in seconds (`-86399...86399`).
    public var utcOffsetSeconds: Int32
    /// True when the user's current clipboard is not in history.
    public var clipboardUnrecorded: Bool
    /// 67 LF-separated locale lines, or empty for built-in English.
    public var dateWords: String
    /// Optional `{argument}` values in `Core.itemArguments(itemKey:)` order (at most 3).
    public var argumentValues: [String]

    public init(
        utcOffsetSeconds: Int32 = 0, clipboardUnrecorded: Bool = false, dateWords: String = "",
        argumentValues: [String] = []
    ) {
        self.utcOffsetSeconds = utcOffsetSeconds
        self.clipboardUnrecorded = clipboardUnrecorded
        self.dateWords = dateWords
        self.argumentValues = argumentValues
    }
}

/// Output of `Core.renderSnippet(_:request:)`.
public struct RenderedSnippet: Sendable, Equatable {
    /// The rendered text to insert or copy.
    public let text: String
    /// Position in `text` where the caret should end (`text.endIndex` when none).
    public let cursorAt: String.Index
    /// Insertion mode decided from the rendered `text`.
    public let mode: ExpandMode

    public init(text: String, cursorAt: String.Index, mode: ExpandMode) {
        self.text = text
        self.cursorAt = cursorAt
        self.mode = mode
    }
}

extension Core {
    /// Adds a snippet and returns its id once it is on disk. A keyword that conflicts with another
    /// snippet's throws `.invalidArgument`.
    @discardableResult
    public func addSnippet(name: String, keyword: String, text: String) throws(FlashError) -> Int64 {
        var name = name
        var keyword = keyword
        var text = text
        var id: Int64 = 0
        try name.withTypedUTF8 { (n) throws(FlashError) in
            try keyword.withTypedUTF8 { (k) throws(FlashError) in
                try text.withTypedUTF8 { (t) throws(FlashError) in
                    try check {
                        flash_snippet_add(
                            handle, n.baseAddress, n.count, k.baseAddress, k.count, t.baseAddress, t.count, &id, $0)
                    }
                }
            }
        }
        return id
    }

    /// Replaces snippet `id`'s name, keyword and text.
    public func updateSnippet(id: Int64, name: String, keyword: String, text: String) throws(FlashError) {
        var name = name
        var keyword = keyword
        var text = text
        try name.withTypedUTF8 { (n) throws(FlashError) in
            try keyword.withTypedUTF8 { (k) throws(FlashError) in
                try text.withTypedUTF8 { (t) throws(FlashError) in
                    try check {
                        flash_snippet_update(
                            handle, id, n.baseAddress, n.count, k.baseAddress, k.count, t.baseAddress, t.count, $0)
                    }
                }
            }
        }
    }

    /// Removes snippet `id` and the aliases and hotkey naming it; an unknown id throws `.notFound`.
    public func removeSnippet(id: Int64) throws(FlashError) {
        try check { flash_snippet_remove(handle, id, $0) }
    }

    /// Every snippet in id order.
    public func snippets() throws(FlashError) -> [Snippet] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_snippet_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_SNIPPETS.rawValue, minimumRecordSize: MemoryLayout<FlashSnippetRecord>.size
        ) { (list) throws(FlashError) in
            let hasV2 = Int(list.header.record_size) >= MemoryLayout<FlashSnippetRecordV2>.size
            var out: [Snippet] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashSnippetRecord.self)
                let tags = hasV2 ? try list.text(list.record(index, as: FlashSnippetRecordV2.self).tags) : ""
                out.append(
                    Snippet(
                        id: raw.id, name: try list.text(raw.name), keyword: try list.text(raw.keyword),
                        text: try list.text(raw.text), tags: tags,
                        isDisabled: raw.flags & UInt32(FLASH_SNIPPET_FLAG_DISABLED) != 0)
                )
            }
            return out
        }
    }

    /// Adds (`input.id == 0`) or updates (`input.id > 0`) a snippet with optional keyword and tags.
    @discardableResult
    public func putSnippet(_ input: SnippetInput) throws(FlashError) -> Int64 {
        var packer = TextPacker()
        let nameSpan = packer.append(input.name)
        let kwSpan = packer.append(input.keyword)
        let textSpan = packer.append(input.text)
        let tagsSpan = packer.append(input.tags)
        var id: Int64 = 0
        try packer.withBytes { (all) throws(FlashError) in
            var raw = FlashSnippetInput(
                struct_size: UInt32(MemoryLayout<FlashSnippetInput>.size),
                reserved: 0,
                id: input.id,
                name: TextPacker.slice(nameSpan, in: all),
                keyword: TextPacker.slice(kwSpan, in: all),
                text: TextPacker.slice(textSpan, in: all),
                tags: TextPacker.slice(tagsSpan, in: all)
            )
            try check { flash_snippet_put(handle, &raw, &id, $0) }
        }
        return id
    }

    /// Returns the `{argument}` declarations of `itemKey` (snippet, quicklink, or command).
    public func itemArguments(itemKey: String) throws(FlashError) -> [ArgumentSpec] {
        var key = itemKey
        var block: UnsafeMutablePointer<FlashListHeader>?
        try key.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_item_arguments(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_ARGUMENTS.rawValue,
            minimumRecordSize: MemoryLayout<FlashArgumentRecord>.size
        ) { (list) throws(FlashError) in
            var out: [ArgumentSpec] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashArgumentRecord.self)
                let optText = try list.text(raw.options)
                let opts =
                    optText.isEmpty
                    ? [] : optText.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
                out.append(
                    ArgumentSpec(
                        name: try list.text(raw.name),
                        defaultValue: try list.text(raw.default_value),
                        options: opts,
                        isRequired: raw.flags & UInt32(FLASH_ARGUMENT_FLAG_REQUIRED) != 0
                    )
                )
            }
            return out
        }
    }

    /// One key the user typed. Call it from one thread, for every key, in order. Almost every key
    /// is `.none`, which allocates nothing; only an expansion copies its text out of the core's
    /// borrowed buffer.
    public func keyTyped(_ key: KeyEvent) throws(FlashError) -> KeyDecision {
        let (kind, ch): (UInt32, UInt32)
        switch key {
        case .character(let scalar): (kind, ch) = (FLASH_KEY_KIND_CHAR.rawValue, scalar.value)
        case .backspace: (kind, ch) = (FLASH_KEY_KIND_BACKSPACE.rawValue, 0)
        case .enter: (kind, ch) = (FLASH_KEY_KIND_ENTER.rawValue, 0)
        case .other: (kind, ch) = (FLASH_KEY_KIND_OTHER.rawValue, 0)
        }
        var decision = FlashKeyDecision()
        try check { flash_key_typed(handle, kind, ch, &decision, $0) }
        switch decision.kind {
        case FLASH_DECISION_KIND_EXPAND.rawValue:
            let mode: ExpandMode = decision.mode == FLASH_EXPAND_MODE_PASTE.rawValue ? .paste : .type
            return .expand(erase: Int(decision.erase), text: string(decision.text), mode: mode)
        case FLASH_DECISION_KIND_EXPAND_TEMPLATE.rawValue:
            return .expandTemplate(erase: Int(decision.erase), template: string(decision.text))
        case FLASH_DECISION_KIND_EXPAND_THEN_KEY.rawValue:
            let mode: ExpandMode = decision.mode == FLASH_EXPAND_MODE_PASTE.rawValue ? .paste : .type
            return .expandThenKey(erase: Int(decision.erase), text: string(decision.text), mode: mode)
        case FLASH_DECISION_KIND_EXPAND_TEMPLATE_THEN_KEY.rawValue:
            return .expandTemplateThenKey(erase: Int(decision.erase), template: string(decision.text))
        case FLASH_DECISION_KIND_EXPAND_ARGUMENTS.rawValue:
            return .expandArguments(erase: Int(decision.erase), snippetId: string(decision.text))
        case FLASH_DECISION_KIND_EXPAND_ARGUMENTS_THEN_KEY.rawValue:
            return .expandArgumentsThenKey(erase: Int(decision.erase), snippetId: string(decision.text))
        default:
            return .none
        }
    }

    /// Renders a snippet template off the key thread using the per-call OS facts in `request`.
    /// Requires a core started with `.snippetTemplates`.
    public func renderSnippet(
        _ text: String, request: SnippetRenderRequest = SnippetRenderRequest()
    ) throws(FlashError) -> RenderedSnippet {
        var text = text
        var block: UnsafeMutablePointer<FlashListHeader>?
        try text.withTypedUTF8 { (t) throws(FlashError) in
            try withNativeRenderRequest(request) { (raw) throws(FlashError) in
                var copy = raw
                try check {
                    flash_snippet_render(handle, t.baseAddress, t.count, &copy, &block, $0)
                }
            }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_SNIPPET_RENDER.rawValue,
            minimumRecordSize: MemoryLayout<FlashSnippetRenderRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count == 1 else {
                throw FlashError(kind: .internal, message: "snippet render returned \(list.count) records")
            }
            let raw = list.record(0, as: FlashSnippetRenderRecord.self)
            let rendered = try list.text(raw.text)
            let byteOffset = Int(raw.cursor_at)
            let utf8 = rendered.utf8
            guard byteOffset <= utf8.count,
                let utf8Index = utf8.index(utf8.startIndex, offsetBy: byteOffset, limitedBy: utf8.endIndex),
                utf8Index.samePosition(in: rendered.unicodeScalars) != nil
            else {
                throw FlashError(kind: .internal, message: "snippet render cursor_at out of bounds")
            }
            // Round down when a cursor sits inside an extended grapheme cluster (e.g. \r + \n or e + combining mark).
            let cursorIndex: String.Index
            if let exact = utf8Index.samePosition(in: rendered) {
                cursorIndex = exact
            } else {
                cursorIndex = rendered.index(before: rendered.index(after: utf8Index))
            }
            let mode: ExpandMode = raw.mode == FLASH_EXPAND_MODE_PASTE.rawValue ? .paste : .type
            return RenderedSnippet(text: rendered, cursorAt: cursorIndex, mode: mode)
        }
    }
}
