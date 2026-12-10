import CFlash
import Foundation

/// What a clip holds; same numbers as `FlashClipKind`.
public enum ClipKind: UInt32, Sendable {
    case text = 1
    case image = 2
    case files = 3
}

/// One copy as the app saw it. The app drops secret-marked copies before calling.
public enum ClipContent: Sendable {
    case text(String, html: Data? = nil, rtf: Data? = nil)
    case image(png: Data)
    case files([String])
}

/// One clip as `clip(id:)` reads it; paths are absolute and present only when the file exists.
public struct Clip: Sendable, Equatable {
    /// The 64-char hex id a `pasteClip` action carries.
    public let id: String
    public let kind: ClipKind
    /// Plain text; for files the paths joined by "\n"; empty for images.
    public let text: String
    /// The paths of a files clip, in the order they were copied; empty otherwise.
    public let filePaths: [String]
    public let sourceApp: String?
    public let imagePath: String?
    public let htmlPath: String?
    public let rtfPath: String?
    public let copiedAt: Date
    public let lastUsedAt: Date
}

/// Which clips `clearClips` removes.
public enum ClipClear: Sendable {
    case all
    case lastUsedBefore(Date)
    case unpinned
    case unpinnedLastUsedBefore(Date)
}

private func unixMs(_ date: Date) -> Int64 {
    Int64((date.timeIntervalSince1970 * 1000).rounded(.down))
}

private func date(_ ms: Int64) -> Date {
    Date(timeIntervalSince1970: Double(ms) / 1000)
}

extension Core {
    /// Hands one copy to the core. It hashes and folds the item before returning and never waits
    /// for the disk, so call it off the main thread. A copy the core does not keep (blank, too
    /// large, from an ignored app) still returns normally.
    public func clipboardChanged(_ content: ClipContent, sourceApp: String? = nil) throws(FlashError) {
        var packer = TextPacker()
        let kind: ClipKind
        let textSpan: TextPacker.Span
        let htmlSpan: TextPacker.Span
        let rtfSpan: TextPacker.Span
        let pngSpan: TextPacker.Span
        let pathSpans: [TextPacker.Span]
        switch content {
        case .text(let value, let htmlData, let rtfData):
            kind = .text
            textSpan = packer.append(value)
            htmlSpan = packer.append(htmlData)
            rtfSpan = packer.append(rtfData)
            pngSpan = packer.append(nil)
            pathSpans = []
        case .image(let data):
            kind = .image
            textSpan = packer.append("")
            htmlSpan = packer.append(nil)
            rtfSpan = packer.append(nil)
            pngSpan = packer.append(data)
            pathSpans = []
        case .files(let list):
            kind = .files
            textSpan = packer.append("")
            htmlSpan = packer.append(nil)
            rtfSpan = packer.append(nil)
            pngSpan = packer.append(nil)
            pathSpans = list.map { packer.append($0) }
        }
        let sourceSpan = packer.append(sourceApp ?? "")
        // One packed buffer backs text, source, blobs and every file path for the call.
        try packer.withBytes { (all) throws(FlashError) in
            let pathSlices = pathSpans.map { TextPacker.slice($0, in: all) }
            try pathSlices.withUnsafeBufferPointer { (list) throws(FlashError) in
                var item = FlashClipItem(
                    struct_size: UInt32(MemoryLayout<FlashClipItem>.size),
                    kind: kind.rawValue,
                    text: TextPacker.slice(textSpan, in: all),
                    html: TextPacker.flashBytes(htmlSpan, in: all),
                    rtf: TextPacker.flashBytes(rtfSpan, in: all),
                    png: TextPacker.flashBytes(pngSpan, in: all),
                    paths: list.baseAddress, path_count: list.count,
                    source_app: TextPacker.slice(sourceSpan, in: all))
                try check { flash_clipboard_changed(handle, &item, $0) }
            }
        }
    }

    /// The clip with this id; a clip still queued for the disk is written first.
    public func clip(id: String) throws(FlashError) -> Clip {
        var id = id
        var block: UnsafeMutablePointer<FlashListHeader>?
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_clip_get(handle, bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_CLIP.rawValue, minimumRecordSize: MemoryLayout<FlashClipRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count == 1, let kind = ClipKind(rawValue: list.record(0, as: FlashClipRecord.self).kind)
            else {
                throw FlashError(kind: .internal, message: "clip block is invalid")
            }
            let raw = list.record(0, as: FlashClipRecord.self)
            let text = try list.text(raw.text)
            let optional = { (ref: FlashTextRef) throws(FlashError) -> String? in
                let value = try list.text(ref)
                return value.isEmpty ? nil : value
            }
            return Clip(
                id: try list.text(raw.id), kind: kind, text: text,
                filePaths: kind == .files
                    ? text.split(separator: "\n", omittingEmptySubsequences: false).map(String.init) : [],
                sourceApp: try optional(raw.source_app), imagePath: try optional(raw.image_path),
                htmlPath: try optional(raw.html_path), rtfPath: try optional(raw.rtf_path),
                copiedAt: date(raw.copied_at_ms), lastUsedAt: date(raw.last_used_at_ms))
        }
    }

    /// Removes one clip and its files; an unknown id throws `.notFound`.
    public func deleteClip(id: String) throws(FlashError) {
        var id = id
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_clip_delete(handle, bytes.baseAddress, bytes.count, $0) }
        }
    }

    /// Pins or unpins one clip; an unknown id throws `.notFound` and exceeding 50 pins throws
    /// `.invalidArgument`.
    public func setClipPinned(id: String, pinned: Bool) throws(FlashError) {
        var id = id
        try id.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_clip_set_pinned(handle, bytes.baseAddress, bytes.count, pinned ? 1 : 0, $0) }
        }
    }

    /// Removes clips and returns how many went.
    @discardableResult
    public func clearClips(_ mode: ClipClear) throws(FlashError) -> UInt64 {
        var removed: UInt64 = 0
        switch mode {
        case .all:
            try check { flash_clip_clear(handle, FLASH_CLIP_CLEAR_ALL.rawValue, 0, &removed, $0) }
        case .lastUsedBefore(let before):
            let ms = unixMs(before)
            try check { flash_clip_clear(handle, FLASH_CLIP_CLEAR_LAST_USED_BEFORE.rawValue, ms, &removed, $0) }
        case .unpinned:
            try check { flash_clip_clear(handle, FLASH_CLIP_CLEAR_UNPINNED.rawValue, 0, &removed, $0) }
        case .unpinnedLastUsedBefore(let before):
            let ms = unixMs(before)
            try check {
                flash_clip_clear(handle, FLASH_CLIP_CLEAR_UNPINNED_LAST_USED_BEFORE.rawValue, ms, &removed, $0)
            }
        }
        return removed
    }

    /// Unstable test hook: caps the RAM mirror at `items` (0 = the default 2000).
    func testSetClipMirrorCap(_ items: UInt32) throws(FlashError) {
        try check { flash_test_set_clip_mirror_cap(handle, items, $0) }
    }

    /// Sets or clears (`""`) the custom title of clipboard entry `id`.
    public func setClipTitle(id: String, title: String) throws(FlashError) {
        var id = id
        var title = title
        try id.withTypedUTF8 { (idBytes) throws(FlashError) in
            try title.withTypedUTF8 { (titleBytes) throws(FlashError) in
                try check {
                    flash_clip_set_title(
                        handle, idBytes.baseAddress, idBytes.count, titleBytes.baseAddress, titleBytes.count, $0)
                }
            }
        }
    }

    /// Returns the fixed recent-delete windows for Delete Entries….
    public func clipRecentWindows() throws(FlashError) -> [ClipRecentWindow] {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_clip_recent_windows(handle, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_CLIP_WINDOWS.rawValue,
            minimumRecordSize: MemoryLayout<FlashClipWindowRecord>.size
        ) { (list) throws(FlashError) in
            var out: [ClipRecentWindow] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashClipWindowRecord.self)
                out.append(ClipRecentWindow(withinMs: raw.within_ms, title: try list.text(raw.title)))
            }
            return out
        }
    }

    /// Deletes unpinned clipboard entries last used within the last `withinMs` milliseconds.
    @discardableResult
    public func deleteRecentClips(withinMs: Int64) throws(FlashError) -> UInt64 {
        var removed: UInt64 = 0
        try check { flash_clip_delete_recent(handle, withinMs, &removed, $0) }
        return removed
    }
}

/// One recent-delete window returned by `Core.clipRecentWindows()`.
public struct ClipRecentWindow: Sendable, Equatable {
    public let withinMs: Int64
    public let title: String

    public init(withinMs: Int64, title: String) {
        self.withinMs = withinMs
        self.title = title
    }
}
