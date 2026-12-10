import CFlash

/// Which OS lookup produced an answer; same numbers as `FlashLookupKind`.
public enum LookupKind: UInt32, Sendable, Equatable {
    case translate = 1
    case define = 2
}

/// Outcome of an OS lookup reported by the app; same numbers as `FlashLookupStatus`.
public enum LookupStatus: UInt32, Sendable, Equatable {
    case ok = 0
    case noResult = 1
    case notInstalled = 2
    case unsupported = 3
    case sameLanguage = 4
    case undetected = 5
    case tooLong = 6
    case failed = 7
}

/// One lookup answer sent to `Core.lookupAnswer(_:)`.
public struct LookupAnswer: Sendable, Equatable {
    public var kind: LookupKind
    public var status: LookupStatus
    public var source: String
    public var result: String
    public var term: String
    public var fromName: String
    public var toName: String

    public init(
        kind: LookupKind,
        status: LookupStatus,
        source: String,
        result: String = "",
        term: String = "",
        fromName: String = "",
        toName: String = ""
    ) {
        self.kind = kind
        self.status = status
        self.source = source
        self.result = result
        self.term = term
        self.fromName = fromName
        self.toName = toName
    }
}

extension Core {
    /// Stores a RAM-only Translate or Define Word answer and marks the matching lookup scope stale.
    public func lookupAnswer(_ answer: LookupAnswer) throws(FlashError) {
        try check { err in
            withFlashStr(answer.source) { src in
                withFlashStr(answer.result) { res in
                    withFlashStr(answer.term) { trm in
                        withFlashStr(answer.fromName) { from in
                            withFlashStr(answer.toName) { to in
                                var raw = FlashLookupAnswer(
                                    struct_size: UInt32(MemoryLayout<FlashLookupAnswer>.size),
                                    kind: answer.kind.rawValue,
                                    status: answer.status.rawValue,
                                    reserved: 0,
                                    source: src,
                                    result: res,
                                    term: trm,
                                    from_name: from,
                                    to_name: to
                                )
                                return flash_lookup_answer(handle, &raw, err)
                            }
                        }
                    }
                }
            }
        }
    }

    /// Drops both stored lookup answers and bumps both generations.
    public func clearLookups() throws(FlashError) {
        try check { err in flash_lookup_clear(handle, err) }
    }
}

func withFlashStr<T>(_ string: String, _ body: (FlashStr) -> T) -> T {
    if string.isEmpty {
        return body(FlashStr(ptr: nil, len: 0))
    }
    var copy = string
    return copy.withUTF8 { buf in
        body(FlashStr(ptr: buf.baseAddress, len: buf.count))
    }
}
