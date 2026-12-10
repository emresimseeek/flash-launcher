import CFlash
import Foundation

/// Helper packing `SnippetRenderRequest` (including `argumentValues`) into a temporary C struct.
func withNativeRenderRequest<R>(
    _ request: SnippetRenderRequest,
    _ body: (FlashSnippetRenderRequest) throws(FlashError) -> R
) throws(FlashError) -> R {
    var packer = TextPacker()
    let wordsSpan = packer.append(request.dateWords)
    let argSpans = request.argumentValues.map { packer.append($0) }
    let flags: UInt32 =
        request.clipboardUnrecorded ? UInt32(FLASH_SNIPPET_RENDER_FLAG_CLIPBOARD_UNRECORDED) : 0
    return try packer.withBytes { (all) throws(FlashError) -> R in
        let argSlices = argSpans.map { TextPacker.slice($0, in: all) }
        return try argSlices.withUnsafeBufferPointer { (buf) throws(FlashError) -> R in
            let raw = FlashSnippetRenderRequest(
                struct_size: UInt32(MemoryLayout<FlashSnippetRenderRequest>.size),
                flags: flags,
                utc_offset_s: request.utcOffsetSeconds,
                reserved: 0,
                date_words: TextPacker.slice(wordsSpan, in: all),
                argument_values: buf.count > 0 ? buf.baseAddress : nil,
                argument_count: UInt32(buf.count),
                reserved2: 0
            )
            return try body(raw)
        }
    }
}

/// One encoded QR code returned by `QRCode.encode(_:)`.
public struct QRCode: Sendable, Equatable {
    /// Modules per side (`21...177`).
    public let size: Int
    /// QR version (`1...40`).
    public let version: Int
    /// `size * size` ASCII `'0'`/`'1'` bytes, rows top to bottom.
    public let modules: String

    public init(size: Int, version: Int, modules: String) {
        self.size = size
        self.version = version
        self.modules = modules
    }

    /// Stateless Level M QR encoder.
    public static func encode(_ text: String) throws(FlashError) -> QRCode {
        var text = text
        var block: UnsafeMutablePointer<FlashListHeader>?
        try text.withTypedUTF8 { (bytes) throws(FlashError) in
            try check { flash_qr_encode(bytes.baseAddress, bytes.count, &block, $0) }
        }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_QR_CODE.rawValue,
            minimumRecordSize: MemoryLayout<FlashQrRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count == 1 else {
                throw FlashError(kind: .internal, message: "qr encode returned \(list.count) records")
            }
            let raw = list.record(0, as: FlashQrRecord.self)
            return QRCode(size: Int(raw.size), version: Int(raw.version), modules: try list.text(raw.modules))
        }
    }
}

/// Source format for `Core.previewImport` / `Core.applyImport`.
public enum ImportSource: UInt32, Sendable, Equatable {
    case file = 1
    case alfred = 2
    case espanso = 3
    case textExpanderCsv = 4
}

/// Resolution status of one candidate item in an import preview.
public enum ImportStatus: UInt32, Sendable, Equatable {
    case new = 1
    case duplicate = 2
    case withoutKeyword = 3
    case invalid = 4
    case overCap = 5
}

/// Export format for `Core.export(_:)`.
public enum ExportKind: UInt32, Sendable, Equatable {
    case snippetsJson = 1
    case quicklinksJson = 2
    case backup = 3
}

/// One input file passed to `Core.previewImport` / `Core.applyImport`.
public struct ImportFile: Sendable, Equatable {
    public let name: String
    public let bytes: Data

    public init(name: String, bytes: Data) {
        self.name = name
        self.bytes = bytes
    }
}

/// Summary counts returned by import preview/apply and backup restore.
public struct ImportCounts: Sendable, Equatable {
    public let added: UInt32
    public let duplicates: UInt32
    public let withoutKeyword: UInt32
    public let invalid: UInt32
    public let overCap: UInt32
    public let keptPlaceholders: UInt32
    public let optionsIgnored: UInt32
    public let configSkipped: UInt32

    public init(
        added: UInt32 = 0, duplicates: UInt32 = 0, withoutKeyword: UInt32 = 0, invalid: UInt32 = 0,
        overCap: UInt32 = 0, keptPlaceholders: UInt32 = 0, optionsIgnored: UInt32 = 0, configSkipped: UInt32 = 0
    ) {
        self.added = added
        self.duplicates = duplicates
        self.withoutKeyword = withoutKeyword
        self.invalid = invalid
        self.overCap = overCap
        self.keptPlaceholders = keptPlaceholders
        self.optionsIgnored = optionsIgnored
        self.configSkipped = configSkipped
    }

    init(native: FlashImportCounts) {
        self.init(
            added: native.added, duplicates: native.duplicates, withoutKeyword: native.without_keyword,
            invalid: native.invalid, overCap: native.over_cap, keptPlaceholders: native.kept_placeholders,
            optionsIgnored: native.options_ignored, configSkipped: native.config_skipped)
    }
}

/// One preview item returned by `Core.previewImport` / `Core.applyImport`.
public struct ImportItem: Sendable, Equatable {
    public let kind: UInt32
    public let status: ImportStatus
    public let name: String
    public let keyword: String
    public let preview: String
    public let link: String
    public let tags: String

    public init(
        kind: UInt32, status: ImportStatus, name: String, keyword: String, preview: String, link: String, tags: String
    ) {
        self.kind = kind
        self.status = status
        self.name = name
        self.keyword = keyword
        self.preview = preview
        self.link = link
        self.tags = tags
    }
}

/// Combined counts and preview items returned by `Core.previewImport` / `Core.applyImport`.
public struct ImportPreview: Sendable, Equatable {
    public let counts: ImportCounts
    public let items: [ImportItem]

    public init(counts: ImportCounts, items: [ImportItem]) {
        self.counts = counts
        self.items = items
    }
}

/// Output of `Core.export(_:)`.
public struct ExportedFile: Sendable, Equatable {
    public let bytes: String
    public let fileName: String

    public init(bytes: String, fileName: String) {
        self.bytes = bytes
        self.fileName = fileName
    }
}

extension Core {
    /// Parses and plans an import without modifying snippets or quicklinks.
    public func previewImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview {
        try runImport(source: source, files: files, apply: false)
    }

    /// Parses, plans, and commits an import.
    public func applyImport(source: ImportSource, files: [ImportFile]) throws(FlashError) -> ImportPreview {
        try runImport(source: source, files: files, apply: true)
    }

    private func runImport(source: ImportSource, files: [ImportFile], apply: Bool) throws(FlashError) -> ImportPreview {
        var packer = TextPacker()
        let spans = files.map { (packer.append($0.name), packer.append($0.bytes)) }
        var rawCounts = FlashImportCounts()
        var block: UnsafeMutablePointer<FlashListHeader>?
        try packer.withBytes { (all) throws(FlashError) in
            let nativeFiles = spans.map { (nameSpan, bytesSpan) in
                FlashImportFile(
                    name: TextPacker.slice(nameSpan, in: all),
                    bytes: TextPacker.flashBytes(bytesSpan, in: all)
                )
            }
            try nativeFiles.withUnsafeBufferPointer { (buf) throws(FlashError) in
                var req = FlashImportRequest(
                    struct_size: UInt32(MemoryLayout<FlashImportRequest>.size),
                    source: source.rawValue,
                    files: buf.count > 0 ? buf.baseAddress : nil,
                    file_count: buf.count
                )
                try check {
                    if apply {
                        flash_import_apply(handle, &req, &rawCounts, &block, $0)
                    } else {
                        flash_import_preview(handle, &req, &rawCounts, &block, $0)
                    }
                }
            }
        }
        let items = try ListBlock.read(
            block, kind: FLASH_LIST_KIND_IMPORT_PREVIEW.rawValue,
            minimumRecordSize: MemoryLayout<FlashImportItemRecord>.size
        ) { (list) throws(FlashError) in
            var out: [ImportItem] = []
            out.reserveCapacity(list.count)
            for index in 0..<list.count {
                let raw = list.record(index, as: FlashImportItemRecord.self)
                guard let status = ImportStatus(rawValue: raw.status) else { continue }
                out.append(
                    ImportItem(
                        kind: raw.kind, status: status, name: try list.text(raw.name),
                        keyword: try list.text(raw.keyword), preview: try list.text(raw.preview),
                        link: try list.text(raw.link), tags: try list.text(raw.tags))
                )
            }
            return out
        }
        return ImportPreview(counts: ImportCounts(native: rawCounts), items: items)
    }

    /// Exports snippets JSON, quicklinks JSON, or a full Flash backup JSON.
    public func export(_ kind: ExportKind) throws(FlashError) -> ExportedFile {
        var block: UnsafeMutablePointer<FlashListHeader>?
        try check { flash_export(handle, kind.rawValue, &block, $0) }
        return try ListBlock.read(
            block, kind: FLASH_LIST_KIND_EXPORT.rawValue,
            minimumRecordSize: MemoryLayout<FlashExportRecord>.size
        ) { (list) throws(FlashError) in
            guard list.count == 1 else {
                throw FlashError(kind: .internal, message: "export returned \(list.count) records")
            }
            let raw = list.record(0, as: FlashExportRecord.self)
            return ExportedFile(bytes: try list.text(raw.bytes), fileName: try list.text(raw.file_name))
        }
    }

    /// Restores a Flash backup JSON (same-OS replaces config + items; other-OS merges items).
    public func restoreBackup(_ json: Data) throws(FlashError) -> ImportCounts {
        var rawCounts = FlashImportCounts()
        try json.withTypedUnsafeBytes { (raw) throws(FlashError) in
            let ptr = raw.baseAddress?.assumingMemoryBound(to: UInt8.self)
            try check { flash_backup_restore(handle, ptr, raw.count, &rawCounts, $0) }
        }
        return ImportCounts(native: rawCounts)
    }
}
