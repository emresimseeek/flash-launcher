import CFlash

/// A named URL or path template.
public struct Quicklink: Sendable, Equatable, Identifiable {
    /// Never reused, even after the quicklink is removed.
    public let id: Int64
    public let name: String
    public let urlTemplate: String
    /// Stable id of the Open With app; empty for default.
    public let openWith: String
    /// LF-joined normalized tags; empty when none.
    public let tags: String
    /// True when `openWith` names no currently installed app.
    public let isAppMissing: Bool
    /// True when this web quicklink opens in Flash's web panel by default.
    public let opensInFlash: Bool
    /// True when opening this URL quicklink prefers focusing an existing matching browser tab.
    public let preferExistingTab: Bool

    public init(
        id: Int64, name: String, urlTemplate: String, openWith: String = "", tags: String = "",
        isAppMissing: Bool = false, opensInFlash: Bool = false, preferExistingTab: Bool = false
    ) {
        self.id = id
        self.name = name
        self.urlTemplate = urlTemplate
        self.openWith = openWith
        self.tags = tags
        self.isAppMissing = isAppMissing
        self.opensInFlash = opensInFlash
        self.preferExistingTab = preferExistingTab
    }

    /// Individual tag labels split on LF.
    public var tagList: [String] {
        tags.isEmpty ? [] : tags.split(separator: "\n", omittingEmptySubsequences: true).map(String.init)
    }
}

/// Input to `Core.putQuicklink(_:)`.
public struct QuicklinkInput: Sendable, Equatable {
    public var id: Int64
    public var name: String
    public var link: String
    public var openWith: String
    public var tags: String
    public var opensInFlash: Bool
    public var preferExistingTab: Bool

    public init(
        id: Int64 = 0, name: String, link: String, openWith: String = "", tags: String = "",
        opensInFlash: Bool = false, preferExistingTab: Bool = false
    ) {
        self.id = id
        self.name = name
        self.link = link
        self.openWith = openWith
        self.tags = tags
        self.opensInFlash = opensInFlash
        self.preferExistingTab = preferExistingTab
    }
}

/// Whether a quicklink target is a URL or a filesystem path.
public enum QuicklinkLinkKind: UInt32, Sendable, Equatable {
    case url = 1
    case path = 2
}

/// Output of `Core.linkTarget(_:)`.
public struct LinkTarget: Sendable, Equatable {
    public let kind: QuicklinkLinkKind
    public let target: String

    public init(kind: QuicklinkLinkKind, target: String) {
        self.kind = kind
        self.target = target
    }
}

/// Output of `Core.renderQuicklink(id:request:)`.
public struct RenderedQuicklink: Sendable, Equatable {
    public let link: String
    public let launch: String
    public let kind: QuicklinkLinkKind
    public let opensInFlash: Bool
    public let preferExistingTab: Bool

    public init(
        link: String, launch: String, kind: QuicklinkLinkKind, opensInFlash: Bool = false,
        preferExistingTab: Bool = false
    ) {
        self.link = link
        self.launch = launch
        self.kind = kind
        self.opensInFlash = opensInFlash
        self.preferExistingTab = preferExistingTab
    }
}

extension Core {
    /// Adds a quicklink and returns its id once it is on disk.
    @discardableResult
    public func addQuicklink(name: String, urlTemplate: String) throws(FlashError) -> Int64 {
        var name = name
        var url = urlTemplate
        var id: Int64 = 0
        try name.withTypedUTF8 { (nameBytes) throws(FlashError) in
            try url.withTypedUTF8 { (urlBytes) throws(FlashError) in
                try check {
                    flash_quicklink_add(
                        handle, nameBytes.baseAddress, nameBytes.count, urlBytes.baseAddress, urlBytes.count, &id, $0)
                }
            }
        }
        return id
    }

    /// Adds (`input.id == 0`) or updates (`input.id > 0`) a quicklink with optional Open With and tags.
    @discardableResult
    public func putQuicklink(_ input: QuicklinkInput) throws(FlashError) -> Int64 {
        var packer = TextPacker()
        let nameSpan = packer.append(input.name)
        let linkSpan = packer.append(input.link)
        let openWithSpan = packer.append(input.openWith)
        let tagsSpan = packer.append(input.tags)
        var id: Int64 = 0
        try packer.withBytes { (all) throws(FlashError) in
            var raw = FlashQuicklinkInput(
                struct_size: UInt32(MemoryLayout<FlashQuicklinkInput>.size),
                reserved: 0,
                id: input.id,
                name: TextPacker.slice(nameSpan, in: all),
                link: TextPacker.slice(linkSpan, in: all),
                open_with: TextPacker.slice(openWithSpan, in: all),
                tags: TextPacker.slice(tagsSpan, in: all),
                opens_in: input.opensInFlash
                    ? UInt32(FLASH_QUICKLINK_OPENS_IN_FLASH)
                    : UInt32(FLASH_QUICKLINK_OPENS_IN_DEFAULT),
                reserved2: 0,
                flags: input.preferExistingTab
                    ? UInt32(FLASH_QUICKLINK_INPUT_FLAG_PREFER_EXISTING_TAB)
                    : 0,
                reserved3: 0
            )
            try check { flash_quicklink_put(handle, &raw, &id, $0) }
        }
        return id
    }

    /// Renames or retargets quicklink `id`.
    public func updateQuicklink(id: Int64, name: String, urlTemplate: String) throws(FlashError) {
        var name = name
        var url = urlTemplate
        try name.withTypedUTF8 { (nameBytes) throws(FlashError) in
            try url.withTypedUTF8 { (urlBytes) throws(FlashError) in
                try check {
                    flash_quicklink_update(
                        handle, id, nameBytes.baseAddress, nameBytes.count, urlBytes.baseAddress, urlBytes.count, $0)
                }
            }
        }
    }

    /// Removes quicklink `id`; an unknown id throws `.notFound`.
    public func removeQuicklink(id: Int64) throws(FlashError) {
        try check { flash_quicklink_remove(handle, id, $0) }
    }

    /// Every quicklink in id order.
    public func quicklinks() throws(FlashError) -> [Quicklink] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_quicklink_list(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_QUICKLINKS.rawValue, minimumRecordSize: MemoryLayout<FlashQuicklinkRecord>.size
        ) { (list) throws(FlashError) in
            let hasV2 = Int(list.header.record_size) >= MemoryLayout<FlashQuicklinkRecordV2>.size
            var out: [Quicklink] = []
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashQuicklinkRecord.self)
                let openWith: String
                let tags: String
                let isMissing: Bool
                let opensInFlash: Bool
                let preferExistingTab: Bool
                if hasV2 {
                    let v2 = list.record(index, as: FlashQuicklinkRecordV2.self)
                    openWith = try list.text(v2.open_with)
                    tags = try list.text(v2.tags)
                    isMissing = v2.flags & UInt32(FLASH_QUICKLINK_FLAG_APP_MISSING) != 0
                    opensInFlash = v2.flags & UInt32(FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH) != 0
                    preferExistingTab =
                        v2.flags & UInt32(FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB) != 0
                } else {
                    openWith = ""
                    tags = ""
                    isMissing = false
                    opensInFlash = false
                    preferExistingTab = false
                }
                out.append(
                    Quicklink(
                        id: raw.id, name: try list.text(raw.name), urlTemplate: try list.text(raw.url_template),
                        openWith: openWith, tags: tags, isAppMissing: isMissing, opensInFlash: opensInFlash,
                        preferExistingTab: preferExistingTab))
            }
            return out
        }
    }

    /// Classifies `link` (URL vs path) and returns a sample target for Open With probing.
    public func linkTarget(_ link: String) throws(FlashError) -> LinkTarget {
        var link = link
        var rawKind: UInt32 = 0
        var rawTarget = FlashStr(ptr: nil, len: 0)
        try link.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_link_target(handle, bytes.baseAddress, bytes.count, &rawKind, &rawTarget, $0) }
        }
        let target = string(rawTarget)
        flash_string_free(rawTarget)
        guard let kind = QuicklinkLinkKind(rawValue: rawKind) else {
            throw FlashError(kind: .internal, message: "unknown link target kind \(rawKind)")
        }
        return LinkTarget(kind: kind, target: target)
    }

    /// Renders quicklink `id` with `request` (including `argumentValues`).
    public func renderQuicklink(
        id: Int64, request: SnippetRenderRequest = SnippetRenderRequest()
    ) throws(FlashError) -> RenderedQuicklink {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try withNativeRenderRequest(request) { (raw) throws(FlashError) in
            var copy = raw
            try check { flash_quicklink_render(handle, id, &copy, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_QUICKLINK_RENDER.rawValue,
            minimumRecordSize: MemoryLayout<FlashQuicklinkRenderRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count == 1 else {
                throw FlashError(kind: .internal, message: "quicklink render returned \(list.count) records")
            }
            let hasV2 = Int(list.header.record_size) >= MemoryLayout<FlashQuicklinkRenderRecordV2>.size
            let raw = list.record(0, as: FlashQuicklinkRenderRecord.self)
            guard let kind = QuicklinkLinkKind(rawValue: raw.kind) else {
                throw FlashError(kind: .internal, message: "unknown quicklink kind \(raw.kind)")
            }
            let v2Flags = hasV2 ? list.record(0, as: FlashQuicklinkRenderRecordV2.self).flags : 0
            let opensInFlash = (v2Flags & UInt32(FLASH_QUICKLINK_FLAG_OPENS_IN_FLASH)) != 0
            let preferExistingTab = (v2Flags & UInt32(FLASH_QUICKLINK_FLAG_PREFER_EXISTING_TAB)) != 0
            return RenderedQuicklink(
                link: try list.text(raw.link), launch: try list.text(raw.launch), kind: kind,
                opensInFlash: opensInFlash, preferExistingTab: preferExistingTab)
        }
    }
}
