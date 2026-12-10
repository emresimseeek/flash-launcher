import CFlash

private let listHeaderLength = MemoryLayout<FlashListHeader>.size

/// Bounds-checked slice inside a block's text area.
func readBlockBytes(
    base: UnsafeRawPointer,
    textOffset: Int,
    totalLength: Int,
    ref: FlashTextRef,
    label: String
) throws(FlashError) -> UnsafeRawBufferPointer {
    let start = textOffset + Int(ref.offset)
    let end = start + Int(ref.len)
    guard end <= totalLength else {
        throw FlashError(
            kind: .internal,
            message: "\(label) text out of bounds",
            details: "text \(start)..<\(end), block \(totalLength) bytes"
        )
    }
    return UnsafeRawBufferPointer(start: base + start, count: Int(ref.len))
}

/// Bounds-checked UTF-8 string inside a block's text area.
func readBlockText(
    base: UnsafeRawPointer,
    textOffset: Int,
    totalLength: Int,
    ref: FlashTextRef,
    label: String
) throws(FlashError) -> String {
    String(
        decoding: try readBlockBytes(
            base: base, textOffset: textOffset, totalLength: totalLength, ref: ref, label: label),
        as: UTF8.self)
}

/// Reads a list block in place, checks every bound, copies the records out and frees the
/// block, whatever happens.
struct ListBlock {
    let header: FlashListHeader
    private let base: UnsafeRawPointer

    /// Calls `body` with the block, then frees it with `flash_list_free`. `kind` is a
    /// `FLASH_LIST_KIND_*` raw value (the enum name is ambiguous in Swift).
    static func read<T>(
        _ block: UnsafeMutablePointer<FlashListHeader>?, kind: UInt32, minimumRecordSize: Int,
        _ body: (ListBlock) throws(FlashError) -> T
    ) throws(FlashError) -> T {
        guard let block else {
            throw FlashError(kind: .internal, message: "list function returned no block")
        }
        defer { flash_list_free(block) }
        let header = block.pointee
        let total = Int(header.total_len)
        let recordSize = Int(header.record_size)
        guard header.layout_version == 1,
            header.list_kind == kind,
            recordSize >= minimumRecordSize,
            total >= listHeaderLength,
            Int(header.text_offset) == listHeaderLength + recordSize * Int(header.item_count),
            Int(header.text_offset) <= total
        else {
            throw FlashError(
                kind: .internal, message: "list block header is invalid",
                details: "version \(header.layout_version), kind \(header.list_kind), total \(total)")
        }
        return try body(ListBlock(header: header, base: UnsafeRawPointer(block)))
    }

    var count: Int { Int(header.item_count) }

    /// The raw record `index`, read unaligned at its `record_size` stride.
    func record<R>(_ index: Int, as type: R.Type) -> R {
        base.loadUnaligned(
            fromByteOffset: listHeaderLength + Int(header.record_size) * index, as: R.self)
    }

    /// A text of the block's text area, bounds-checked against `total_len`.
    func text(_ ref: FlashTextRef) throws(FlashError) -> String {
        try readBlockText(
            base: base, textOffset: Int(header.text_offset), totalLength: Int(header.total_len),
            ref: ref, label: "list block")
    }
}
