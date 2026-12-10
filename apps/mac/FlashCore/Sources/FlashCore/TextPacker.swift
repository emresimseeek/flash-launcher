import CFlash
import Foundation

/// Packs UTF-8 strings and binary blobs into one contiguous byte buffer for a single C call,
/// avoiding per-string allocations and deeply nested pointer-pinning closures.
struct TextPacker {
    struct Span {
        let start: Int
        let count: Int
    }

    private var bytes: [UInt8] = []

    /// Appends `text`'s UTF-8 bytes and returns its byte range inside the buffer.
    mutating func append(_ text: String) -> Span {
        let start = bytes.count
        bytes.append(contentsOf: text.utf8)
        return Span(start: start, count: bytes.count - start)
    }

    /// Appends `data`'s bytes (if non-nil) and returns its byte range inside the buffer.
    mutating func append(_ data: Data?) -> Span {
        let start = bytes.count
        if let data {
            bytes.append(contentsOf: data)
        }
        return Span(start: start, count: bytes.count - start)
    }

    /// Appends `text`'s UTF-8 bytes and returns a `FlashTextRef` into the buffer.
    mutating func appendRef(_ text: String) -> FlashTextRef {
        let span = append(text)
        return FlashTextRef(offset: UInt32(span.start), len: UInt32(span.count))
    }

    /// Lends the packed bytes as an `UnsafeBufferPointer<UInt8>` for the duration of `body`.
    func withBytes<R, E: Error>(_ body: (UnsafeBufferPointer<UInt8>) throws(E) -> R) throws(E) -> R {
        try bytes.withUnsafeBufferPointer(body)
    }

    /// Builds a `FlashStr` pointing into `buffer` at `span`.
    static func slice(_ span: Span, in buffer: UnsafeBufferPointer<UInt8>) -> FlashStr {
        FlashStr(ptr: span.count == 0 ? nil : buffer.baseAddress.map { $0 + span.start }, len: span.count)
    }

    /// Builds a `FlashBytes` pointing into `buffer` at `span` (`{nil, 0}` when empty).
    static func flashBytes(_ span: Span, in buffer: UnsafeBufferPointer<UInt8>) -> FlashBytes {
        FlashBytes(ptr: span.count == 0 ? nil : buffer.baseAddress.map { $0 + span.start }, len: span.count)
    }
}
