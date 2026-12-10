import CFlash

/// One result row read from a block.
public struct ResultRecord: Sendable {
    public let slot: UInt32
    public let plugin: UInt16
    public let kind: UInt16
    public let score: Float
    public let title: String
    public let subtitle: String
    public let iconKey: String
    public let accessory: String
    /// Matched title ranges as (start, length) in UTF-16 units.
    public let matches: [(UInt16, UInt16)]
}

private let headerLength = MemoryLayout<FlashResultHeader>.size
private let recordLength = MemoryLayout<FlashResultRecord>.size

/// A result block read in place. Every read is bounds-checked against `total_len`.
public final class ResultBlock: @unchecked Sendable {
    // Immutable after init; the memory is only freed in deinit, hence @unchecked Sendable.
    private let base: UnsafeRawPointer
    private let owned: UnsafeMutablePointer<FlashResultHeader>?
    private let totalLength: Int
    private let textOffset: Int
    public let layoutVersion: UInt32
    public let queryNo: UInt64
    /// This block's number; `activate` takes it back so a row resolves against the block it was
    /// read from, the fast or the slow one.
    public let blockNo: UInt64
    public let count: Int
    /// True when the C callback that delivered this block ran off the main thread (tests only).
    let receivedOffMainThread: Bool

    private init(
        base: UnsafeRawPointer,
        owned: UnsafeMutablePointer<FlashResultHeader>?,
        header: FlashResultHeader,
        offMainThread: Bool
    ) {
        self.base = base
        self.owned = owned
        self.totalLength = Int(header.total_len)
        self.textOffset = Int(header.text_offset)
        self.layoutVersion = header.layout_version
        self.queryNo = header.query_no
        self.blockNo = header.block_no
        self.count = Int(header.item_count)
        self.receivedOffMainThread = offMainThread
    }

    /// Takes ownership of a block from the core; it is freed in `deinit`, or at once if invalid.
    convenience init(taking block: UnsafeMutablePointer<FlashResultHeader>, offMainThread: Bool) throws(FlashError) {
        let header = block.pointee
        do {
            try Self.validate(header, available: Int(header.total_len))
        } catch {
            flash_results_free(block)
            throw error
        }
        self.init(base: UnsafeRawPointer(block), owned: block, header: header, offMainThread: offMainThread)
    }

    /// A non-owning view over bytes that must outlive it; used by the bounds tests.
    convenience init(viewing bytes: UnsafeRawBufferPointer) throws(FlashError) {
        guard let base = bytes.baseAddress, bytes.count >= headerLength else {
            throw FlashError(kind: .internal, message: "result block shorter than its header")
        }
        let header = bytes.loadUnaligned(as: FlashResultHeader.self)
        try Self.validate(header, available: bytes.count)
        self.init(base: base, owned: nil, header: header, offMainThread: false)
    }

    deinit {
        if let owned {
            flash_results_free(owned)
        }
    }

    private static func validate(_ header: FlashResultHeader, available: Int) throws(FlashError) {
        let total = Int(header.total_len)
        let textOffset = Int(header.text_offset)
        guard header.layout_version == 2,
            total >= headerLength,
            total <= available,
            textOffset == headerLength + recordLength * Int(header.item_count),
            textOffset <= total
        else {
            throw FlashError(
                kind: .internal,
                message: "result block header is invalid",
                details: "version \(header.layout_version), total \(total), text offset \(textOffset)"
            )
        }
    }

    /// The row at `index`.
    public func record(at index: Int) throws(FlashError) -> ResultRecord {
        guard index >= 0, index < count else {
            throw FlashError(kind: .internal, message: "result row \(index) out of range (count \(count))")
        }
        let raw = base.loadUnaligned(fromByteOffset: headerLength + recordLength * index, as: FlashResultRecord.self)
        return ResultRecord(
            slot: raw.slot,
            plugin: raw.plugin,
            kind: raw.kind,
            score: raw.score,
            title: try text(raw.title),
            subtitle: try text(raw.subtitle),
            iconKey: try text(raw.icon_key),
            accessory: try text(raw.accessory),
            matches: try matches(raw.matches)
        )
    }

    private func bytes(_ ref: FlashTextRef) throws(FlashError) -> UnsafeRawBufferPointer {
        try readBlockBytes(
            base: base, textOffset: textOffset, totalLength: totalLength, ref: ref, label: "result block")
    }

    private func text(_ ref: FlashTextRef) throws(FlashError) -> String {
        try readBlockText(
            base: base, textOffset: textOffset, totalLength: totalLength, ref: ref, label: "result block")
    }

    private func matches(_ ref: FlashTextRef) throws(FlashError) -> [(UInt16, UInt16)] {
        let raw = try bytes(ref)
        guard raw.count % 4 == 0 else {
            throw FlashError(kind: .internal, message: "result block match ranges are not whole pairs")
        }
        return stride(from: 0, to: raw.count, by: 4).map { at in
            (
                UInt16(littleEndian: raw.loadUnaligned(fromByteOffset: at, as: UInt16.self)),
                UInt16(littleEndian: raw.loadUnaligned(fromByteOffset: at + 2, as: UInt16.self))
            )
        }
    }

    /// A copy of the whole block, for tests that tamper with the bytes.
    func bytesForTesting() -> [UInt8] {
        Array(UnsafeRawBufferPointer(start: base, count: totalLength))
    }
}
