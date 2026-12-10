import CFlash
import Foundation

/// One screenshot record handed to `Core.setScreenshots` and `Core.screenshotsLatest`.
public struct ScreenshotRecord: Sendable, Equatable {
    public let createdMs: Int64
    public let sizeBytes: UInt64
    public let path: String

    public init(createdMs: Int64, sizeBytes: UInt64, path: String) {
        self.createdMs = createdMs
        self.sizeBytes = sizeBytes
        self.path = path
    }
}

extension Core {
    /// Replaces the RAM-only screenshots feed (`[]` clears it without posting `.resultsStale`).
    public func setScreenshots(_ records: [ScreenshotRecord]) throws(FlashError) {
        let stride = MemoryLayout<FlashScreenshotRecord>.stride
        if records.isEmpty {
            try check { flash_screenshots_set(handle, nil, 0, stride, $0) }
            return
        }
        try Self.withPackedScreenshots(records) { base, count throws(FlashError) in
            try check {
                flash_screenshots_set(handle, base, count, stride, $0)
            }
        }
    }

    /// Picks the newest valid image among `records` (`arg` = `"paste"` or `"copy"`) and returns
    /// `.pasteImage` or `.copyImage`. Does not disturb the screenshots scope feed.
    public func screenshotsLatest(_ records: [ScreenshotRecord], arg: String) throws(FlashError) -> FlashAction {
        let stride = MemoryLayout<FlashScreenshotRecord>.stride
        let argBytes = Array(arg.utf8)
        var raw = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try Self.withPackedScreenshots(records) { base, count throws(FlashError) in
            try argBytes.withUnsafeBufferPointer { argPtr throws(FlashError) in
                try check {
                    flash_screenshots_latest(
                        handle,
                        base,
                        count,
                        stride,
                        argPtr.baseAddress,
                        argBytes.count,
                        &raw,
                        $0
                    )
                }
            }
        }
        return try FlashAction(taking: raw)
    }

    private static func withPackedScreenshots(
        _ records: [ScreenshotRecord],
        _ body: (UnsafePointer<FlashScreenshotRecord>?, Int) throws(FlashError) -> Void
    ) throws(FlashError) {
        if records.isEmpty {
            try body(nil, 0)
            return
        }
        var packer = TextPacker()
        var pathSpans: [TextPacker.Span] = []
        pathSpans.reserveCapacity(records.count)
        for rec in records {
            pathSpans.append(packer.append(rec.path))
        }
        try packer.withBytes { buf throws(FlashError) in
            let native = zip(records, pathSpans).map { rec, span in
                FlashScreenshotRecord(
                    created_ms: rec.createdMs,
                    size_bytes: rec.sizeBytes,
                    path: TextPacker.slice(span, in: buf)
                )
            }
            try native.withUnsafeBufferPointer { ptr throws(FlashError) in
                try body(ptr.baseAddress, records.count)
            }
        }
    }
}

/// Purpose of a `FlashEvent.imageTextWanted` request; same numbers as `FlashImageTextPurpose`.
public enum ImageTextPurpose: UInt32, Sendable, Equatable {
    case screenArea = 1
    case clip = 2
    case screenshot = 3
}

/// Recognition level requested by `FlashEvent.imageTextWanted`; same numbers as `FlashImageTextLevel`.
public enum ImageTextLevel: UInt32, Sendable, Equatable {
    case accurate = 0
    case fast = 1
}

/// Status reported by `Core.imageTextRecognized`; same numbers as `FlashImageTextStatus`.
public enum ImageTextStatus: UInt32, Sendable, Equatable {
    case read = 1
    case notRead = 2
}

/// Owned copy of a `FlashImageTextRequest` delivered by `FlashEvent.imageTextWanted`.
public struct ImageTextRequest: Sendable, Equatable {
    public let purpose: ImageTextPurpose
    public let requestID: UInt64
    public let path: String
    public let level: ImageTextLevel

    public init(
        purpose: ImageTextPurpose,
        requestID: UInt64,
        path: String,
        level: ImageTextLevel = .accurate
    ) {
        self.purpose = purpose
        self.requestID = requestID
        self.path = path
        self.level = level
    }
}

extension Core {
    /// Answers a `FlashEvent.imageTextWanted` request with the recognized lines and receives the
    /// follow-up action (`copyText` or `showMessage`).
    public func imageTextRecognized(
        requestID: UInt64,
        status: ImageTextStatus,
        text: String
    ) throws(FlashError) -> FlashAction {
        let textBytes = Array(text.utf8)
        var raw = CFlash.FlashAction(kind: 0, arg: FlashStr(ptr: nil, len: 0))
        try textBytes.withUnsafeBufferPointer { textPtr throws(FlashError) in
            try check {
                flash_image_text_recognized(
                    handle,
                    requestID,
                    status.rawValue,
                    textPtr.baseAddress,
                    textBytes.count,
                    &raw,
                    $0
                )
            }
        }
        return try FlashAction(taking: raw)
    }
}
